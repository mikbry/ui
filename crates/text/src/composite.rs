//! Font registry + backend-neutral composite/router [`TextSystem`].
//!
//! [`CompositeTextSystem`] lets bitmap and Slug (and, from #67, outline) text
//! be live in the same scene without renderer-global conditionals or
//! provider-local [`FontId`] collisions. It owns:
//!
//! - a registry-owned [`FontIdAllocator`] (the #61 shared allocator handle),
//!   which is the **only** thing that mints public [`FontId`] values, and
//! - a registry holding two maps kept in lockstep:
//!     - `(ProviderId, LocalFontId) -> FontId` (forward), and
//!     - `FontId -> FaceRecord` (reverse: provider, local id, generation,
//!       render class, source).
//!
//! ## The router never forges a `FontId`
//!
//! [`FontId`] is opaque (#61): only [`FontIdAllocator::allocate`] or the
//! reserved [`FontId::BITMAP`] can produce one. The registry mints every
//! non-bitmap id through its allocator at **registration** time and records
//! the `(ProviderId, LocalFontId)` it maps to. At **dispatch** time the router
//! reverse-looks-up the public `FontId` to recover `(ProviderId, LocalFontId)`
//! and hands the provider only its private `LocalFontId` — it never
//! reconstructs a `FontId` from a provider-local value. Provider-local face
//! IDs (`LocalFontId`) are crate-private and never leave this boundary, so
//! two providers may both use `LocalFontId(0)` without colliding.
//!
//! Provider-produced [`LayoutRun`]s carry a `RoutedRun` discriminator: a
//! `Primary` run adopts the selected face's `FontId` / registry generation /
//! [`TextRenderClass`], while a `Fallback` run keeps its provider-validated
//! fallback target. This preserves mixed SFNT/bitmap layout (the #67 contract)
//! instead of flattening every run onto the selected face.
//!
//! ## Generic-only boundary (#62)
//!
//! This module ships the registry/router and the crate-private provider
//! contract only. No concrete SFNT parser, TTF byte handling, Slug encoder, or
//! WGPU type lands here — the outline provider (`SfntTextSystem`) registers in
//! #67.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use crate::bitmap::{
    bitmap_scale, BitmapTextSystem, BITMAP_FAMILY, GLYPH_ADVANCE_PX, GLYPH_CELL_HEIGHT_PX,
};
use crate::directed::Directed;
use crate::font_id::{FontId, FontIdAllocator};
use crate::outline::{GlyphOutline, OutlineKey};
use crate::sfnt::{apply_transform, SfntError, SfntFace};
use crate::system::{
    FontQuery, FontRegistryRevision, GlyphCacheKey, GlyphFormat, GlyphImage, LayoutGlyph,
    LayoutRun, LayoutSpec, TextAlign, TextError, TextRenderClass, TextSystem,
};
use crate::system_fonts::{MissingGlyphHook, SystemFonts, SystemPicture};
use crate::system_layout::SystemState;

/// Where a registered face's data originates — modeled **separately** from
/// [`TextRenderClass`].
///
/// Source answers "where did the bytes come from"; render class answers
/// "which pipeline draws it". The two axes are orthogonal: an `Outline`-class
/// face and a `Slug`-class face can both be [`FontSource::Bytes`], and the
/// built-in bitmap is the only [`FontSource::Builtin`] face.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum FontSource {
    /// Compiled-in face owned by the implementation (the 5×7 bitmap).
    #[default]
    Builtin,
    /// A face of the operating system, reached through [`SystemFonts`].
    System,
    /// Face registered from an external byte blob. The bytes themselves stay
    /// private to the owning provider / registry; this variant only records
    /// that the face came from outside the binary.
    Bytes,
}

/// Index of a registered provider inside a [`CompositeTextSystem`].
///
/// Crate-private: callers only ever see the public [`FontId`]. `ProviderId(0)`
/// is always the built-in bitmap adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct ProviderId(pub(crate) usize);

/// A provider-local face identifier.
///
/// Never leaves the registry / provider-adapter boundary — two providers may
/// both use `LocalFontId(0)` without colliding because the registry maps each
/// `(ProviderId, LocalFontId)` pair to a distinct allocator-minted [`FontId`].
/// Crucially, the router translates `FontId -> LocalFontId` (reverse lookup)
/// and never the other way: a `LocalFontId` can never be turned back into a
/// public `FontId` by reconstruction, only by the stored mapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct LocalFontId(pub(crate) u64);

/// Errors from the crate-internal registry API (registration + reload).
///
/// Distinct from [`TextError`] (the public `TextSystem` surface) because these
/// are build-time registry-management failures, not per-call text failures.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub(crate) enum RegistryError {
    /// Reload/lookup referenced a `FontId` not in the registry.
    #[error("unknown font: {0:?}")]
    UnknownFont(FontId),
    /// The shared [`FontIdAllocator`] has exhausted the `1..=u64::MAX` space.
    #[error("font id space exhausted")]
    FontIdOverflow,
    /// A face reload would overflow `font_generation`. The generation counter
    /// never wraps into an old cache namespace — on exhaustion the existing
    /// mapping is left intact and this error is returned.
    #[error("font generation exhausted for {0:?}")]
    GenerationOverflow(FontId),
}

/// Non-forgeable proof that a fallback target is a registered face.
///
/// The registry is the single source of truth for every `(FontId,
/// TextRenderClass)` binding, so a fallback route must not let a provider name
/// an unregistered face or claim a render class that contradicts the registry.
/// This module enforces both with the type system: [`ValidatedFallback`]'s
/// field is private, so the **only** way to obtain one is [`validate`] — whose
/// only caller is the registry ([`CompositeTextSystem::validated_fallback`]).
/// The token carries just the target id; render class and generation are
/// derived from the target's `FaceRecord` at dispatch, never supplied by the
/// provider.
mod fallback {
    use super::RegistryError;
    use crate::font_id::FontId;

    /// A fallback target proven registered — mintable only via [`validate`].
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) struct ValidatedFallback(FontId);

    impl ValidatedFallback {
        /// The validated target id — always a registered face.
        pub(crate) fn target(self) -> FontId {
            self.0
        }
    }

    /// Validate `target` against `is_registered` and mint a
    /// [`ValidatedFallback`], or reject an unknown target with
    /// [`RegistryError::UnknownFont`]. The private field makes this the only
    /// construction path; providers and tests cannot bypass it.
    pub(crate) fn validate(
        target: FontId,
        is_registered: impl FnOnce(FontId) -> bool,
    ) -> Result<ValidatedFallback, RegistryError> {
        if is_registered(target) {
            Ok(ValidatedFallback(target))
        } else {
            Err(RegistryError::UnknownFont(target))
        }
    }
}

pub(crate) use fallback::ValidatedFallback;

/// How the router should label one provider-emitted [`LayoutRun`].
///
/// A provider that performs **layout-time fallback** — e.g. #67's SFNT face
/// emitting bitmap runs for glyphs it lacks (emoji, CJK supplementary, missing
/// ligatures) — classifies each run at the provider boundary and tags it so
/// the router preserves the fallback identity instead of relabeling every run
/// with the primary selected face. Crate-private: never part of the public
/// surface.
///
/// `Fallback` has no shipping constructor in #62 (the only bundled provider is
/// the single-lane bitmap adapter, which is always `Primary`); the outline
/// provider in #67 constructs it, and the mixed-fallback tests here exercise
/// it. The router already honors it — see `CompositeTextSystem::layout`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RoutedRun {
    /// Render via the provider's primary (selected) face. The router stamps the
    /// selected `FontId`, its render class, and its registry generation.
    Primary,
    /// Render via a registry-validated cross-provider fallback. The target is a
    /// [`ValidatedFallback`] (mintable only by the registry), so the route is
    /// guaranteed valid by construction. The router derives the run's render
    /// class and generation from the target's `FaceRecord` — the registry is
    /// authoritative; the provider supplies no render class here and so can
    /// never contradict it.
    Fallback(ValidatedFallback),
}

/// A provider-emitted run plus its [`RoutedRun`] discriminator. The composite
/// consumes these and returns plain public [`LayoutRun`]s with the routing
/// applied. Crate-private wrapper so the public `LayoutRun` (owned by #61's
/// `system.rs`) is not touched.
pub(crate) struct RoutedLayoutRun {
    pub(crate) routing: RoutedRun,
    pub(crate) run: LayoutRun,
}

/// Crate-private adapter every backend implements so the composite can route
/// to it. Distinct from the public [`TextSystem`] trait: its methods are keyed
/// by the provider's own `LocalFontId`, and the composite is the only caller.
///
/// "The provider-local adapter may be crate-private" (#62) — this trait, plus
/// `LocalFontId` / `ProviderId`, are exactly that boundary. Public APIs
/// continue to expose only [`FontId`]; no `GlobalFaceId` type is introduced. A
/// provider dispatches only on its own `LocalFontId`; the one public `FontId` a
/// provider ever names is a [`RoutedRun::Fallback`] target — a routing hint the
/// router re-validates, not an id the provider dispatches on.
pub(crate) trait FontProvider: Send + Sync + 'static {
    /// The render lane every face this provider exposes draws through.
    fn render_class(&self) -> TextRenderClass;

    /// Human-readable family names this provider exposes.
    fn families(&self) -> Vec<String>;

    /// Resolve a query to one of this provider's local faces, or `None` to
    /// decline (so a sibling provider can claim the query).
    fn resolve_local(&self, query: &FontQuery) -> Option<LocalFontId>;

    /// Lay out `text` for provider-local face `local`, returning each run
    /// tagged with a [`RoutedRun`] discriminator. The provider keys on `local`,
    /// **not** on `spec.font_id` (which still holds the public id).
    ///
    /// A run tagged [`RoutedRun::Primary`] is relabeled by the router to the
    /// selected face; a run tagged [`RoutedRun::Fallback`] keeps its
    /// provider-validated fallback identity. This is what makes #67's
    /// mixed SFNT/bitmap-fallback layout work: the provider — not the router —
    /// decides per run which face renders it. `resolver` supplies the registry's
    /// ordered SFNT selection context without changing public text contracts.
    fn layout_local(
        &self,
        local: LocalFontId,
        text: &str,
        spec: &LayoutSpec,
        max_width_px: Option<f32>,
        directed: Option<&Directed>,
        resolver: &crate::fallback::Resolver<'_>,
    ) -> Vec<RoutedLayoutRun>;

    /// Rasterize `key` against provider-local face `local`. The provider keys
    /// on `local`; `key.font_id` still holds the public id (the composite does
    /// not rewrite it, because it never forges a local one).
    fn rasterize_local(
        &self,
        local: LocalFontId,
        key: &GlyphCacheKey,
    ) -> Result<GlyphImage, TextError>;

    /// Resolve a glyph outline for provider-local face `local`.
    ///
    /// The default returns [`TextError::UnsupportedOutline`] — most providers
    /// (bitmap, Slug) have no CPU outline. The composite reaches an
    /// **override** for a registered outline face by routing through the
    /// reverse map; it must never silently fall back to this default for such a
    /// face.
    fn outline_local(
        &self,
        _local: LocalFontId,
        _key: &OutlineKey,
    ) -> Result<GlyphOutline, TextError> {
        Err(TextError::UnsupportedOutline)
    }

    /// Borrow this provider's decoded [`SfntFace`], if it is the SFNT provider.
    /// The default is `None` (bitmap / mock providers have no SFNT face); the
    /// SFNT provider overrides it so the registry can expose the decoded face
    /// for inspection without re-parsing.
    fn as_sfnt_face(&self) -> Option<&SfntFace> {
        None
    }

    /// `(weight, italic)` this provider's single face reports — the
    /// OpenType `usWeightClass` convention (100..=900, 400 regular) and
    /// upright/italic. The default, `(400, false)`, is "regular": correct
    /// for the bitmap face and any provider with no notion of style. The
    /// registry records this at [`CompositeTextSystem::register_face`] time
    /// so [`CompositeTextSystem::resolve_font`] (#181) can pick the closest
    /// weight/italic match among several faces sharing one family, without
    /// re-querying providers per lookup.
    fn style(&self) -> (u16, bool) {
        (400, false)
    }
}

/// Public error from [`CompositeTextSystem::register_sfnt_face`].
///
/// Keeps the crate-private `RegistryError` off the public surface: the only
/// registry failure reachable during SFNT registration is allocator exhaustion
/// (the bitmap fallback target is always registered and generation is never
/// bumped here), surfaced as [`FontIdExhausted`](Self::FontIdExhausted).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SfntRegisterError {
    /// The narrow SFNT decoder rejected the bytes with a typed reason.
    #[error("SFNT decode failed: {0}")]
    Decode(#[from] SfntError),
    /// The shared `1..=u64::MAX` [`FontId`] space is exhausted.
    #[error("font id space exhausted while registering SFNT face")]
    FontIdExhausted,
}

/// Map a narrow-decoder [`SfntError`] onto the public [`TextError`] surface for
/// the `glyph_outline` / `rasterize` trait paths.
fn sfnt_to_text_error(err: SfntError) -> TextError {
    match err {
        SfntError::GlyphOutOfRange(gid) => TextError::UnknownGlyph(gid as u32),
        // Composite / unsupported / malformed glyph data: this face cannot
        // produce that outline. UnknownFont/Unsupported* are setup-time concerns
        // already handled at registration, so the per-glyph surface collapses to
        // "no outline available".
        _ => TextError::UnsupportedOutline,
    }
}

/// Crate-private provider adapter wrapping a decoded [`SfntFace`] behind the
/// [`FontProvider`] contract, in the [`TextRenderClass::Slug`] lane.
///
/// Exposes one local face, `LocalFontId(0)`. Its [`layout_local`](FontProvider::layout_local)
/// performs layout-time fallback segmentation using the ordered resolver.
/// Each face change starts a run with registry-validated routing, preserving
/// source clusters and absolute positions. SFNT kerning applies only between
/// consecutive glyphs selected from the same face.
struct SfntProvider {
    face: Arc<SfntFace>,
}

/// One character's width-invariant classification: which lane it draws
/// through, its glyph id in that lane, and its pixel advance at the
/// requested font size. Built once per [`FontProvider::layout_local`] call
/// (#182) so line breaking, ellipsizing, and run segmentation all read the
/// same numbers instead of re-deriving them.
#[derive(Debug, Clone, Copy)]
struct Shaped {
    is_slug: bool,
    target: Option<ValidatedFallback>,
    glyph_id: u32,
    advance_px: f32,
    /// Mirrors [`LayoutGlyph::fallback_char`] — `None` for an ordinarily
    /// classified character (its `cluster` indexes real source text), `Some`
    /// for a layout-synthesized glyph (an ellipsis) that has none.
    fallback_char: Option<char>,
    /// The character range of the ligature this character belongs to. The
    /// first one draws it; each takes an equal share of its advance.
    ligature: Option<(usize, usize)>,
    /// The glyph the next character kerns against.
    kern_glyph: u32,
}

/// The character at `at` as it is drawn when only `kept` is on the line: a
/// ligature cut by a break or an ellipsis goes back to its letters.
fn drawn(shaped: &[Shaped], plain: &[Shaped], at: usize, kept: &Range<usize>) -> Shaped {
    match shaped[at].ligature {
        Some((start, end)) if start < kept.start || end > kept.end => plain[at],
        _ => shaped[at],
    }
}

/// The level of the character `at`, if it reads left to right. A ligature or a
/// kerned pair stands only in one such level.
fn even_level(directed: Option<&Directed>, at: usize) -> Option<u8> {
    let level = directed.map_or(0, |directed| directed.level(at));
    level.is_multiple_of(2).then_some(level)
}

/// Replace each run of one face's Latin glyphs by its ligatures. The other
/// characters of a ligature keep an empty glyph, so every character still has
/// its own advance, as a browser's caret does.
fn ligate(
    chars: &[char],
    shaped: &mut [Shaped],
    spec: &LayoutSpec,
    resolver: &crate::fallback::Resolver<'_>,
    directed: Option<&Directed>,
) {
    let joins = |shaped: &[Shaped], i: usize| {
        let latin = matches!(chars[i], ' '..='\u{36f}' | '\u{1e00}'..='\u{206f}');
        latin && shaped[i].is_slug && even_level(directed, i).is_some()
    };
    let mut start = 0;
    while start < chars.len() {
        if !joins(shaped, start) {
            start += 1;
            continue;
        }
        let target = shaped[start].target;
        let mut end = start + 1;
        while end < chars.len()
            && joins(shaped, end)
            && shaped[end].target == target
            && even_level(directed, end) == even_level(directed, start)
        {
            end += 1;
        }
        let face = resolver
            .face(target.map_or(spec.font_id, |t| t.target()))
            .expect("Slug selection has an SFNT face");
        if let Some(blank) = face.glyph_index(' ').filter(|_| end - start > 1) {
            let gids: Vec<u16> = shaped[start..end]
                .iter()
                .map(|s| s.glyph_id as u16)
                .collect();
            let scale = spec.font_size_px / face.units_per_em() as f32;
            for (first, len, glyph) in crate::shaping::owned::latin_ligatures(face, &gids) {
                let (first, last) = (start + first, start + first + len);
                let share = face.advance_width(glyph) as f32 * scale / len as f32;
                for (at, part) in shaped.iter_mut().enumerate().take(last).skip(first) {
                    part.glyph_id = u32::from(if at == first { glyph } else { blank });
                    part.kern_glyph = u32::from(glyph);
                    part.advance_px = share;
                    part.ligature = Some((first, last));
                }
            }
        }
        start = end;
    }
}

impl SfntProvider {
    fn new(face: Arc<SfntFace>) -> Self {
        Self { face }
    }

    /// Classify once through the cached resolver, then scale the selected
    /// face's advance at the exact requested size for wrapping and ellipsizing.
    fn classify(
        &self,
        ch: char,
        spec: &LayoutSpec,
        resolver: &crate::fallback::Resolver<'_>,
        bmp_advance: f32,
    ) -> Shaped {
        let decision = resolver.select(ch, spec);
        let face = resolver.face(decision.target);
        Shaped {
            is_slug: face.is_some(),
            target: if decision.target == spec.font_id {
                None
            } else {
                Some(resolver.validated(decision.target))
            },
            glyph_id: decision.glyph_id,
            advance_px: face.map_or(bmp_advance, |face| {
                face.advance_width(decision.glyph_id as u16) as f32
                    * (spec.font_size_px / face.units_per_em() as f32)
            }),
            fallback_char: None,
            ligature: None,
            kern_glyph: decision.glyph_id,
        }
    }

    /// Fold the kerning of each pair whose second character is in `seconds`
    /// into the leading character's advance.
    fn kern(
        &self,
        chars: &[char],
        shaped: &mut [Shaped],
        seconds: impl Iterator<Item = usize>,
        spec: &LayoutSpec,
        resolver: &crate::fallback::Resolver<'_>,
        directed: Option<&Directed>,
    ) {
        for i in seconds {
            if chars[i - 1] == '\n' || chars[i] == '\n' {
                continue;
            }
            let level = even_level(directed, i);
            if level.is_none() || level != even_level(directed, i - 1) {
                continue;
            }
            // No pair lies inside a ligature.
            if shaped[i].ligature.is_some_and(|(start, _)| start < i) {
                continue;
            }
            if shaped[i - 1].is_slug
                && shaped[i].is_slug
                && shaped[i - 1].target == shaped[i].target
            {
                let prev_gid = shaped[i - 1].kern_glyph as u16;
                let gid = shaped[i].glyph_id as u16;
                let face = resolver
                    .face(shaped[i].target.map_or(spec.font_id, |t| t.target()))
                    .expect("Slug selection has an SFNT face");
                let kern_px = face.kerning(prev_gid, gid) as f32
                    * (spec.font_size_px / face.units_per_em() as f32);
                shaped[i - 1].advance_px += kern_px;
            }
        }
    }

    /// Build the ellipsis glyph(s) appended to a truncated line: a single
    /// `'…'` glyph when the chain maps it, otherwise three `'.'` glyphs
    /// (mirroring the bitmap lane's own `"..."` fallback in
    /// [`ellipsize_line`](crate::bitmap::wrap_text_lines)). Every returned
    /// glyph carries `fallback_char`: these are synthesized, not classified
    /// from source text, so a renderer that must degrade one to the bitmap
    /// lane for *any* reason — the layout-time classification here, or a
    /// later outline-extraction failure — has the literal character to draw
    /// without consulting `cluster`/source text, which would not describe a
    /// synthesized glyph correctly.
    fn ellipsis_glyphs(
        &self,
        spec: &LayoutSpec,
        resolver: &crate::fallback::Resolver<'_>,
        bmp_advance: f32,
    ) -> Vec<Shaped> {
        let ellipsis = self.classify('…', spec, resolver, bmp_advance);
        if ellipsis.is_slug {
            vec![Shaped {
                fallback_char: Some('…'),
                ..ellipsis
            }]
        } else {
            let dot = Shaped {
                fallback_char: Some('.'),
                ..self.classify('.', spec, resolver, bmp_advance)
            };
            vec![dot, dot, dot]
        }
    }

    /// Replace the tail of a truncated line's range with ellipsis glyphs,
    /// trimming trailing whitespace first and, when `max_width_px` is
    /// bounded, shrinking the kept content until it plus the ellipsis fits —
    /// the width-based analogue of the bitmap lane's `ellipsize_line`.
    /// Returns `(cluster, Shaped)` pairs; the ellipsis glyphs themselves
    /// carry `chars.len()` — an out-of-range sentinel cluster — plus
    /// [`Shaped::fallback_char`], because they are synthetic and correspond
    /// to **no** position in the source text. An earlier revision instead
    /// borrowed the last kept content character's cluster, on the theory
    /// that a glyph falling back to the bitmap lane should "resolve to a
    /// real character instead of panicking" — but every downstream cluster
    /// lookup already guards with `.get`/`.min(chars.len())`, so that
    /// borrowing only replaced a not-actually-needed panic guard with silent
    /// corruption: a dot/ellipsis glyph that fell back to the bitmap lane
    /// (whether by the layout-time classification here, or a later
    /// outline-extraction failure) rendered whatever real character
    /// happened to sit at the borrowed cluster instead of a dot. The
    /// out-of-range cluster alone fixed the layout-time case (every consumer
    /// of it was already `.get`/`.min`-guarded, so it just drops the glyph);
    /// `fallback_char` fixes the extraction-failure case too, by giving the
    /// renderer the literal character to draw instead of dropping it.
    #[allow(clippy::too_many_arguments)]
    fn ellipsize_range(
        &self,
        chars: &[char],
        shaped: &[Shaped],
        plain: &[Shaped],
        range: Range<usize>,
        max_width_px: Option<f32>,
        spec: &LayoutSpec,
        resolver: &crate::fallback::Resolver<'_>,
        bmp_advance: f32,
    ) -> Vec<(u32, Shaped)> {
        let mut end = range.end;
        while end > range.start && chars[end - 1].is_whitespace() {
            end -= 1;
        }

        let ellipsis = self.ellipsis_glyphs(spec, resolver, bmp_advance);
        let ellipsis_width: f32 = ellipsis.iter().map(|s| s.advance_px).sum();

        if let Some(max_width) = max_width_px.filter(|w| w.is_finite() && *w > 0.0) {
            while end > range.start {
                let kept = range.start..end;
                let content_width: f32 = kept
                    .clone()
                    .map(|i| drawn(shaped, plain, i, &kept).advance_px)
                    .sum();
                if content_width + ellipsis_width <= max_width {
                    break;
                }
                end -= 1;
            }
        }

        let synthetic_cluster = chars.len() as u32;
        let kept = range.start..end;
        let mut out: Vec<(u32, Shaped)> = kept
            .clone()
            .map(|i| (i as u32, drawn(shaped, plain, i, &kept)))
            .collect();
        out.extend(ellipsis.into_iter().map(|s| (synthetic_cluster, s)));
        out
    }
}

/// One run-in-progress while segmenting a line into Slug + fallback runs.
struct PendingRun {
    routing: RoutedRun,
    render_class: TextRenderClass,
    origin_x_px: f32,
    line_ascent_px: f32,
    line_descent_px: f32,
    line_y_baseline_px: f32,
    glyphs: Vec<LayoutGlyph>,
}

/// Segment one already-wrapped line's `(cluster, Shaped)` glyphs into
/// alternating Slug/bitmap-fallback [`PendingRun`]s, appending them to
/// `runs`. `align_offset` is the line's pen start (0 for `Start`, the
/// computed offset for `Center`/`End`); every run on the line shares
/// `line_baseline`. An empty line (a blank paragraph, or every character
/// wrapped away) still emits one zero-glyph Slug run so the line is not
/// lost from the block's line/height accounting.
#[allow(clippy::too_many_arguments)]
fn push_line_runs(
    runs: &mut Vec<PendingRun>,
    resolver: &crate::fallback::Resolver<'_>,
    spec: &LayoutSpec,
    line_glyphs: &[(u32, Shaped)],
    align_offset: f32,
    line_baseline: f32,
    sfnt_ascent: f32,
    sfnt_descent: f32,
    bmp_height: f32,
) {
    if line_glyphs.is_empty() {
        runs.push(PendingRun {
            routing: RoutedRun::Primary,
            render_class: TextRenderClass::Slug,
            origin_x_px: align_offset,
            line_ascent_px: sfnt_ascent,
            line_descent_px: sfnt_descent,
            line_y_baseline_px: line_baseline,
            glyphs: Vec::new(),
        });
        return;
    }

    let mut current: Option<PendingRun> = None;
    let mut pen_x = align_offset;
    for (cluster, shape) in line_glyphs {
        let want_class = if shape.is_slug {
            TextRenderClass::Slug
        } else {
            TextRenderClass::Bitmap
        };

        let routing = shape.target.map_or(RoutedRun::Primary, RoutedRun::Fallback);
        // Split on face identity even when both faces use the Slug lane.
        let needs_new = current.as_ref().is_none_or(|r| r.routing != routing);
        if needs_new {
            if let Some(done) = current.take() {
                runs.push(done);
            }
            let (line_ascent_px, line_descent_px) = if shape.is_slug {
                let face = resolver
                    .face(shape.target.map_or(spec.font_id, |t| t.target()))
                    .expect("Slug selection has an SFNT face");
                let scale = spec.font_size_px / face.units_per_em() as f32;
                (
                    face.metrics().ascender as f32 * scale,
                    -(face.metrics().descender as f32) * scale,
                )
            } else {
                (bmp_height, 0.0)
            };
            current = Some(PendingRun {
                routing,
                render_class: want_class,
                origin_x_px: pen_x,
                line_ascent_px,
                line_descent_px,
                line_y_baseline_px: line_baseline,
                glyphs: Vec::new(),
            });
        }

        let run = current.as_mut().expect("a run was just ensured");
        run.glyphs.push(LayoutGlyph {
            glyph_id: shape.glyph_id,
            // Absolute x within the parent run = pen − run origin.
            x_px: pen_x - run.origin_x_px,
            y_px: 0.0,
            x_advance_px: shape.advance_px,
            x_offset_px: 0.0,
            y_offset_px: 0.0,
            cluster: *cluster,
            subpixel_variant: 0,
            format: GlyphFormat::Alpha,
            fallback_char: shape.fallback_char,
        });
        pen_x += shape.advance_px;
    }
    if let Some(done) = current.take() {
        runs.push(done);
    }
}

impl FontProvider for SfntProvider {
    fn render_class(&self) -> TextRenderClass {
        TextRenderClass::Slug
    }

    fn families(&self) -> Vec<String> {
        self.face
            .family_name()
            .map(|n| vec![n.to_string()])
            .unwrap_or_default()
    }

    fn resolve_local(&self, query: &FontQuery) -> Option<LocalFontId> {
        match (&query.family, self.face.family_name()) {
            (Some(requested), Some(face_family)) if requested == face_family => {
                Some(LocalFontId(0))
            }
            _ => None,
        }
    }

    fn style(&self) -> (u16, bool) {
        (self.face.weight_class(), self.face.is_italic())
    }

    fn layout_local(
        &self,
        _local: LocalFontId,
        text: &str,
        spec: &LayoutSpec,
        max_width_px: Option<f32>,
        directed: Option<&Directed>,
        resolver: &crate::fallback::Resolver<'_>,
    ) -> Vec<RoutedLayoutRun> {
        let upem = self.face.units_per_em() as f32;
        let sfnt_scale = spec.font_size_px / upem;
        let metrics = self.face.metrics();
        let sfnt_ascent = metrics.ascender as f32 * sfnt_scale;
        let sfnt_descent = -(metrics.descender as f32) * sfnt_scale;
        let line_height = spec.line_height_px.max(1.0);
        // #532: CSS distributes `line_height - (ascent + descent)` slack as
        // "half-leading" split evenly *above* the ascent and *below* the
        // descent — `line_baseline` below must add the top half to land the
        // baseline where a browser would, not just `sfnt_ascent` from the
        // line's top. Omitting it (the pre-#532 behavior) pinned every
        // glyph's ink to the top of its line box with all the line-height
        // slack sitting unused below the descent, rendering every line's
        // text consistently higher than its CSS/DOM reference. Confirmed
        // against shadcn's real `Input` recipe (`text-sm`: 14px font /
        // 20px line-height) via Lato's own `hhea` metrics — ascent 13.8px +
        // descent 3.0px leaves 1.6px of half-leading each side, matching
        // (within anti-aliasing/pixel-snap noise) the ~2px vertical gap
        // #532's own pixel measurement found between `shadcn.html` and
        // `webgpu.html`'s canvas pane.
        //
        // CSS 2's half-leading is explicitly signed, not a non-negative
        // slack: https://www.w3.org/TR/CSS2/visudet.html#leading. A
        // `line-height` at or below `ascent + descent` (e.g. `leading-none`
        // on a bold face, where the bold's hhea ascent/descent run wider
        // than the regular weight the `text-*` utility was sized against)
        // produces *negative* half-leading, and a browser pulls the
        // baseline up to match. Clamping to zero here (the original #532
        // revision) silently fell back to the pre-fix "top of ascent"
        // placement for exactly this case — right where #532 says the bug
        // lives — so no `.max(0.0)`.
        let half_leading = (line_height - (sfnt_ascent + sfnt_descent)) / 2.0;

        let bmp_scale = bitmap_scale(spec.font_size_px);
        let bmp_advance = GLYPH_ADVANCE_PX * bmp_scale;
        let bmp_height = GLYPH_CELL_HEIGHT_PX * bmp_scale;

        // Width-invariant classification, computed once for the whole
        // string — wrapping, ellipsizing, and run segmentation below all
        // read from this instead of re-deriving advances per pass. Entries
        // at a `'\n'` index are never read (line ranges from
        // `wrap_width_based` always stop short of it), so no special case
        // is needed here.
        let chars: Vec<char> = text.chars().collect();
        let mut shaped: Vec<Shaped> = chars
            .iter()
            .map(|&ch| self.classify(ch, spec, resolver, bmp_advance))
            .collect();

        // L4: a right to left character can have a mirrored form.
        if let Some(directed) = directed {
            for (at, (&ch, glyph)) in chars.iter().zip(&mut shaped).enumerate() {
                if let Some(mirrored) = crate::bidi::l4_mirror(ch, directed.level(at)) {
                    *glyph = Shaped {
                        fallback_char: Some(mirrored),
                        ..self.classify(mirrored, spec, resolver, bmp_advance)
                    };
                }
            }
        }
        // Ligatures first, then kerning on the glyphs that result; `plain`
        // keeps the letters for a ligature that a break cuts. Skipped across
        // a `'\n'`: a hard line break never leaves two glyphs adjacent.
        // Kerning at a word-wrap break point is a different story — wrapping
        // happens *after* this pass runs, so a pair that straddles a wrap is
        // still folded in here even though the two glyphs end up on
        // different lines. This is a deliberate scope decision: computing
        // kerning only among glyphs wrap decides to keep adjacent would make
        // wrapping and kerning mutually dependent, and the visual effect of
        // one extra/missing kern pixel at a line break is negligible.
        let mut plain = shaped.clone();
        ligate(&chars, &mut shaped, spec, resolver, directed);
        // The search for a pair is most of the work on a long text, so `plain`
        // gets it only where it is read: at the letters of a ligature.
        let letters = (1..chars.len()).filter(|&i| shaped[i - 1].ligature.is_some());
        self.kern(&chars, &mut plain, letters, spec, resolver, directed);
        self.kern(
            &chars,
            &mut shaped,
            1..chars.len(),
            spec,
            resolver,
            directed,
        );

        let max_lines = spec.max_lines.unwrap_or(usize::MAX);
        let (line_ranges, truncated) = crate::wrap::wrap_line_dependent(
            &chars,
            |i, line| drawn(&shaped, &plain, i, &line).advance_px,
            max_width_px,
            max_lines,
        );
        let last_line_index = line_ranges.len().saturating_sub(1);

        let mut runs: Vec<PendingRun> = Vec::new();
        for (line_index, range) in line_ranges.into_iter().enumerate() {
            let first = range.start;
            let mut line_glyphs: Vec<(u32, Shaped)> = if truncated && line_index == last_line_index
            {
                self.ellipsize_range(
                    &chars,
                    &shaped,
                    &plain,
                    range,
                    max_width_px,
                    spec,
                    resolver,
                    bmp_advance,
                )
            } else {
                range
                    .clone()
                    .map(|i| (i as u32, drawn(&shaped, &plain, i, &range)))
                    .collect()
            };

            if let Some(directed) = directed.filter(|_| !line_glyphs.is_empty()) {
                let kept = line_glyphs
                    .iter()
                    .filter(|(cluster, _)| (*cluster as usize) < chars.len())
                    .count();
                line_glyphs = directed.reorder(first, kept, &line_glyphs);
            }

            let line_width: f32 = line_glyphs.iter().map(|(_, s)| s.advance_px).sum();
            // Alignment only applies against a bounded width — unbounded text
            // (max_width_px == None) always renders Start, matching the
            // bitmap lane's own `max_width_px.map_or(0.0, ...)` contract.
            let align_offset = match spec.align {
                TextAlign::Start => 0.0,
                TextAlign::Center => {
                    max_width_px.map_or(0.0, |w| ((w - line_width) * 0.5).max(0.0))
                }
                TextAlign::End => max_width_px.map_or(0.0, |w| (w - line_width).max(0.0)),
            };
            // Every line shares the same ascent/descent (one face, one size),
            // so each line's baseline is just the previous lines' total
            // height plus the half-leading plus this face's ascent above its
            // own top.
            let line_baseline = line_index as f32 * line_height + half_leading + sfnt_ascent;

            push_line_runs(
                &mut runs,
                resolver,
                spec,
                &line_glyphs,
                align_offset,
                line_baseline,
                sfnt_ascent,
                sfnt_descent,
                bmp_height,
            );
        }

        // Materialize each pending run into a public LayoutRun. The composite
        // overwrites font_id / render_class / generation per the routing
        // discriminator, so the values stamped here for those three fields are
        // placeholders.
        runs.into_iter()
            .map(|pending| {
                // `line_top` recovers this run's line top from its baseline —
                // exact because every line's baseline was built as
                // `line_top + half_leading + sfnt_ascent` above.
                let line_top = (pending.line_y_baseline_px - half_leading - sfnt_ascent).max(0.0);
                // No `.max(0.0)` here, mirroring `half_leading` above: at a
                // tight `line_height` the shared baseline sits *above* a
                // flat-ascent placement (negative half-leading), and the
                // bitmap-fallback cell's top must follow it by the same
                // signed amount the Slug lane's `line_y_baseline_px` already
                // does — clamping only this one would re-decouple the two
                // render classes' vertical placement within the same line,
                // which is exactly the #532 bug class this guards against.
                let bitmap_top_origin = pending.line_y_baseline_px - pending.line_ascent_px;
                RoutedLayoutRun {
                    routing: pending.routing,
                    run: LayoutRun {
                        font_id: spec.font_id,
                        render_class: pending.render_class,
                        font_generation: spec.font_generation,
                        font_size_px: spec.font_size_px,
                        variations: spec.variations.clone(),
                        synthesis_flags: spec.synthesis_flags,
                        hinting: spec.hinting,
                        origin_x_px: pending.origin_x_px,
                        // Slug runs are baseline-relative (origin at this
                        // line's top); bitmap fallback runs draw from a top
                        // origin placed so their cell baseline lands on the
                        // shared per-line baseline.
                        origin_y_px: if pending.render_class == TextRenderClass::Bitmap {
                            bitmap_top_origin
                        } else {
                            line_top
                        },
                        line_y_baseline_px: pending.line_y_baseline_px,
                        line_ascent_px: pending.line_ascent_px,
                        line_descent_px: pending.line_descent_px,
                        glyphs: pending.glyphs,
                    },
                }
            })
            .collect()
    }

    fn rasterize_local(
        &self,
        _local: LocalFontId,
        _key: &GlyphCacheKey,
    ) -> Result<GlyphImage, TextError> {
        // A Slug/outline face has no CPU raster; its glyphs flow through
        // `outline_local` + the Slug encoder. Fallback glyphs are bitmap-face
        // glyphs and never route here.
        Err(TextError::UnsupportedRaster)
    }

    fn outline_local(
        &self,
        _local: LocalFontId,
        key: &OutlineKey,
    ) -> Result<GlyphOutline, TextError> {
        let gid = u16::try_from(key.glyph_id).map_err(|_| TextError::UnknownGlyph(key.glyph_id))?;
        let mut outline = self.face.glyph_outline(gid).map_err(sfnt_to_text_error)?;
        // The provider resolves the outline-local affine exactly once, so the
        // returned ink bounds always match the returned points (#61 contract).
        apply_transform(&mut outline, key.transform);
        Ok(outline)
    }

    fn as_sfnt_face(&self) -> Option<&SfntFace> {
        Some(&self.face)
    }
}

/// Reverse-map entry: everything the router needs to dispatch a public
/// [`FontId`] to its owning provider and rewrite outputs.
#[derive(Debug, Clone)]
struct FaceRecord {
    provider_id: ProviderId,
    local: LocalFontId,
    generation: u32,
    render_class: TextRenderClass,
    source: FontSource,
    /// `(weight, italic)` recorded from the provider at registration time
    /// (#181) — the registry's copy is what `resolve_font` matches against,
    /// so a weight/italic lookup never re-queries a provider per call.
    weight: u16,
    italic: bool,
}

/// Forward + reverse maps, plus a family index for `resolve_font`.
///
/// `by_family` maps one family name to **every** registered face sharing it,
/// in registration order — not just the most recent — so #181's
/// weight/italic resolution (`CompositeTextSystem::best_face_for`) can choose
/// among a family's regular/semibold/bold/italic faces instead of the last
/// one registered silently shadowing the rest.
#[derive(Debug, Default)]
struct FontRegistry {
    forward: HashMap<(ProviderId, LocalFontId), FontId>,
    reverse: HashMap<FontId, FaceRecord>,
    by_family: HashMap<String, Vec<FontId>>,
}

/// Checked `font_generation` bump.
///
/// Never wraps: at `u32::MAX` it returns [`RegistryError::GenerationOverflow`]
/// so the caller can leave the existing mapping intact rather than aliasing a
/// fresh generation onto a stale cache namespace.
fn next_generation(current: u32, font_id: FontId) -> Result<u32, RegistryError> {
    current
        .checked_add(1)
        .ok_or(RegistryError::GenerationOverflow(font_id))
}

/// Backend-neutral composite/router [`TextSystem`].
///
/// Seeded with the built-in 5×7 bitmap face as [`FontId::BITMAP`] /
/// `ProviderId(0)` / [`TextRenderClass::Bitmap`]. Additional providers + faces
/// register through the crate-internal registry API; every public request
/// routes by reverse lookup, and the router never constructs a [`FontId`].
pub struct CompositeTextSystem {
    providers: Vec<Box<dyn FontProvider>>,
    registry: FontRegistry,
    /// The value of a [`FontRegistryRevision`], changeable through `&self`.
    registry_revision: AtomicU64,
    pub(crate) system: SystemState,
    layouts: Arc<crate::LayoutStore>,
    /// The shared #61 allocator handle. The registry owns it and is the only
    /// thing that mints public [`FontId`] values (the bitmap face uses the
    /// reserved [`FontId::BITMAP`], not the allocator).
    allocator: FontIdAllocator,
    pub(crate) fallback: super::fallback::FallbackState,
    #[cfg(feature = "opentype-shaping")]
    bidi_labels: Option<crate::shaping::opentype::BidiLabelCache>,
}

impl std::fmt::Debug for CompositeTextSystem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompositeTextSystem")
            .field("providers", &self.providers.len())
            .field("faces", &self.registry.reverse.len())
            .finish()
    }
}

impl Default for CompositeTextSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl CompositeTextSystem {
    /// Enable OpenType shaping and visual ordering for Latin/Arabic/Hebrew
    /// labels containing right-to-left text, on one line or wrapped to a width.
    /// Each character takes the first face of the primary and its fallback
    /// chain that has it, so a line holds a run for each stretch of one face;
    /// line metrics are the primary's. A label with a character that no face
    /// has, outside the repertoire, or too wide for its one permitted line uses
    /// the regular text layout policy.
    #[cfg(feature = "opentype-shaping")]
    pub fn enable_bidi_labels(&mut self) {
        if self.bidi_labels.is_none() {
            self.bidi_labels = Some(crate::shaping::opentype::BidiLabelCache::default());
            self.invalidate_font_registry();
        }
    }

    /// Whether `text` takes the shaped label path on one line, or falls back to
    /// the regular layout policy. For tests.
    #[doc(hidden)]
    #[cfg(feature = "opentype-shaping")]
    pub fn shapes_label(&self, text: &str, spec: &LayoutSpec) -> bool {
        self.bidi_labels
            .as_ref()
            .is_some_and(|labels| labels.layout(self, text, spec, None).is_some())
    }

    /// Build a composite seeded with the built-in bitmap face:
    /// [`FontId::BITMAP`], `ProviderId(0)`, [`TextRenderClass::Bitmap`],
    /// [`FontSource::Builtin`], selectable by [`BITMAP_FAMILY`].
    pub fn new() -> Self {
        let mut system = Self {
            providers: Vec::new(),
            registry: FontRegistry::default(),
            registry_revision: AtomicU64::new(FontRegistryRevision::fresh().value()),
            system: SystemState::default(),
            layouts: Arc::default(),
            allocator: FontIdAllocator::new(),
            fallback: super::fallback::FallbackState::default(),
            #[cfg(feature = "opentype-shaping")]
            bidi_labels: None,
        };

        // Provider 0 is always the bitmap adapter; its single face is the
        // reserved FontId::BITMAP, recorded directly (the allocator only mints
        // the 1..=u64::MAX range).
        let provider_id = system.push_provider(Box::new(BitmapProvider::new()));
        debug_assert_eq!(provider_id, ProviderId(0));
        system
            .registry
            .forward
            .insert((provider_id, LocalFontId(0)), FontId::BITMAP);
        system.registry.reverse.insert(
            FontId::BITMAP,
            FaceRecord {
                provider_id,
                local: LocalFontId(0),
                generation: 0,
                render_class: TextRenderClass::Bitmap,
                source: FontSource::Builtin,
                weight: 400,
                italic: false,
            },
        );
        system
            .registry
            .by_family
            .entry(BITMAP_FAMILY.to_string())
            .or_default()
            .push(FontId::BITMAP);

        system
    }

    /// Invalidate face selection and downstream layout/paint caches together.
    /// Call only after a successful change to faces or effective fallback policy.
    pub(crate) fn invalidate_font_registry(&mut self) {
        self.fallback.invalidate();
        #[cfg(feature = "opentype-shaping")]
        if let Some(cache) = &mut self.bidi_labels {
            cache.clear();
        }
        self.refresh_revision();
    }

    fn refresh_revision(&self) {
        let revision = FontRegistryRevision::fresh().value();
        self.registry_revision.store(revision, Ordering::Release);
    }

    /// Lay `text` out, whatever is kept.
    fn lay_out(
        &self,
        text: &str,
        spec: &LayoutSpec,
        max_width_px: Option<f32>,
    ) -> (Vec<LayoutRun>, Option<Arc<[crate::TextCluster]>>) {
        // The opt-in bidi labels win when they take the text.
        #[cfg(feature = "opentype-shaping")]
        if let Some((runs, clusters)) = self
            .bidi_labels
            .as_ref()
            .and_then(|cache| cache.layout(self, text, spec, max_width_px))
        {
            return (runs, Some(clusters));
        }
        // The regular path first: it has asked for every character already,
        // so covered text costs nothing more.
        let directed = Directed::of(text, spec.base_direction);
        let (runs, lacking) = self.routed_layout(text, spec, max_width_px, directed.as_ref());
        let (runs, clusters) =
            match crate::system_layout::layout(self, text, spec, max_width_px, lacking) {
                Some((runs, clusters)) => (runs, Some(clusters)),
                None => (runs, None),
            };
        match directed {
            Some(directed) => {
                let clusters = directed.clusters(&runs, clusters);
                (runs, Some(clusters))
            }
            None => (runs, clusters),
        }
    }

    pub(crate) fn allocator(&self) -> &FontIdAllocator {
        &self.allocator
    }

    pub(crate) fn is_bitmap(&self, font_id: FontId) -> bool {
        // An unknown id degrades to the bitmap face.
        !matches!(
            self.registry.reverse.get(&font_id),
            Some(r) if r.provider_id != ProviderId(0)
        )
    }

    fn push_provider(&mut self, provider: Box<dyn FontProvider>) -> ProviderId {
        let id = ProviderId(self.providers.len());
        self.providers.push(provider);
        id
    }

    /// Register an additional provider, returning its [`ProviderId`] for use
    /// with [`register_face`](Self::register_face).
    ///
    /// Crate-internal registration API: consumed by the in-crate outline
    /// provider in #67, and exercised by the mock-provider tests here. No
    /// shipping caller exists in #62 (generic-only boundary).
    pub(crate) fn add_provider(&mut self, provider: Box<dyn FontProvider>) -> ProviderId {
        self.push_provider(provider)
    }

    /// Register the face that `provider_id` exposes at provider-local `local`,
    /// **minting a fresh public [`FontId`] from the registry-owned allocator**
    /// and indexing `families`.
    ///
    /// Forward + reverse maps are updated **atomically**: the allocator is
    /// drawn first, so on [`RegistryError::FontIdOverflow`] no map is touched
    /// and no id is leaked. Re-registering an already-mapped `(provider, local)`
    /// pair is idempotent — it returns the existing [`FontId`] without a second
    /// allocation. The router obtains the `FontId` *only* here; it never
    /// reconstructs one from `local`.
    pub(crate) fn register_face(
        &mut self,
        provider_id: ProviderId,
        local: LocalFontId,
        source: FontSource,
        families: Vec<String>,
    ) -> Result<FontId, RegistryError> {
        if let Some(&existing) = self.registry.forward.get(&(provider_id, local)) {
            return Ok(existing);
        }

        let render_class = self.providers[provider_id.0].render_class();
        let (weight, italic) = self.providers[provider_id.0].style();
        // Mint first: if the id space is exhausted we return here, before
        // mutating either map, so the registry is left exactly as it was.
        let font_id = self
            .allocator
            .allocate()
            .map_err(|_| RegistryError::FontIdOverflow)?;

        self.registry.forward.insert((provider_id, local), font_id);
        self.registry.reverse.insert(
            font_id,
            FaceRecord {
                provider_id,
                local,
                generation: 0,
                render_class,
                source,
                weight,
                italic,
            },
        );
        for family in families {
            // Append rather than overwrite: a family can hold several faces
            // (regular/semibold/bold/italic, #181), and `resolve_font` picks
            // among all of them by weight/italic, not just the latest one
            // registered under this exact name.
            self.registry
                .by_family
                .entry(family)
                .or_default()
                .push(font_id);
        }
        self.invalidate_font_registry();
        Ok(font_id)
    }

    /// Reload/replace the bytes backing `font_id`, bumping `font_generation`
    /// with checked arithmetic so downstream caches cannot alias stale
    /// outlines. The public [`FontId`] identity is **preserved**.
    ///
    /// On generation exhaustion the old mapping is left intact and
    /// [`RegistryError::GenerationOverflow`] is returned. Returns the new
    /// generation on success.
    // allow: the only writer of the `font_generation` that the public
    // `font_generation()` accessor exposes to downstream cache keys; no
    // shipping reload trigger calls it yet, but the generation-bump tests
    // below exercise it. Also keeps `next_generation` and
    // `RegistryError::GenerationOverflow` live.
    #[allow(dead_code)]
    pub(crate) fn reload_face(
        &mut self,
        font_id: FontId,
        source: FontSource,
    ) -> Result<u32, RegistryError> {
        let record = self
            .registry
            .reverse
            .get_mut(&font_id)
            .ok_or(RegistryError::UnknownFont(font_id))?;
        // Compute the bump before mutating: on exhaustion the record is left
        // untouched (old generation + source intact).
        let next = next_generation(record.generation, font_id)?;
        record.generation = next;
        record.source = source;
        self.invalidate_font_registry();
        Ok(next)
    }

    /// Validate that `target` is a registered face and mint a
    /// [`ValidatedFallback`] a provider can emit as a [`RoutedRun::Fallback`].
    ///
    /// This is the **setup-time** validation boundary: an unknown target is
    /// rejected here with [`RegistryError::UnknownFont`], loudly, rather than
    /// being silently coerced to bitmap at dispatch. Because the token is the
    /// only way to construct a `Fallback` and it cannot be forged, an
    /// unregistered fallback route is unrepresentable downstream.
    pub(crate) fn validated_fallback(
        &self,
        target: FontId,
    ) -> Result<ValidatedFallback, RegistryError> {
        fallback::validate(target, |fid| self.registry.reverse.contains_key(&fid))
    }

    /// Register the TrueType or static OpenType CFF face at `index` in
    /// `bytes` as a [`TextRenderClass::Slug`] provider beside the built-in
    /// bitmap face, minting a fresh public [`FontId`].
    ///
    /// This entry point decodes the [`SfntFace`], wires the provider to a
    /// registry-validated bitmap fallback (so glyphs the face lacks split into
    /// `FontId::BITMAP` runs at layout time), and indexes the decoded family
    /// name. The returned [`FontId`] is the only identity that escapes — the
    /// provider-local face id never leaves the registry boundary.
    pub fn register_sfnt_face(
        &mut self,
        bytes: Arc<[u8]>,
        index: u32,
    ) -> Result<FontId, SfntRegisterError> {
        let face = SfntFace::parse(bytes, index)?;
        let families = face
            .family_name()
            .map(|name| vec![name.to_string()])
            .unwrap_or_default();

        let provider = SfntProvider::new(Arc::new(face));
        let provider_id = self.add_provider(Box::new(provider));
        self.register_face(provider_id, LocalFontId(0), FontSource::Bytes, families)
            .map_err(|_| SfntRegisterError::FontIdExhausted)
    }

    /// Render lane selected for a registered face, or `None` if `font_id` is
    /// unknown. Render class is a property of font/style resolution — not a
    /// renderer-global switch.
    pub fn render_class(&self, font_id: FontId) -> Option<TextRenderClass> {
        match self.registry.reverse.get(&font_id) {
            Some(record) => Some(record.render_class),
            None => self.system.face_key(font_id).map(|_| TextRenderClass::Slug),
        }
    }

    /// Origin of a registered face's data, modeled separately from its render
    /// class. `None` if `font_id` is unknown.
    pub fn font_source(&self, font_id: FontId) -> Option<FontSource> {
        match self.registry.reverse.get(&font_id) {
            Some(record) => Some(record.source),
            None => self.system.face_key(font_id).map(|_| FontSource::System),
        }
    }

    /// Current `font_generation` for a registered face — available to
    /// downstream cache keys. Bumped by `reload_face` on reload. `None` if
    /// `font_id` is unknown.
    pub fn font_generation(&self, font_id: FontId) -> Option<u32> {
        match self.registry.reverse.get(&font_id) {
            Some(record) => Some(record.generation),
            None => self.system.face_key(font_id).map(|_| 0),
        }
    }

    /// Generation of the reserved bitmap face, used when an unknown id degrades
    /// to bitmap in the infallible layout path. `0` if somehow unregistered
    /// (the seed always registers it).
    fn bitmap_generation(&self) -> u32 {
        self.registry
            .reverse
            .get(&FontId::BITMAP)
            .map_or(0, |r| r.generation)
    }

    /// `(weight, italic)` recorded for a registered face at registration time
    /// (#181), or `None` if `font_id` is unknown.
    pub fn font_style(&self, font_id: FontId) -> Option<(u16, bool)> {
        self.registry
            .reverse
            .get(&font_id)
            .map(|r| (r.weight, r.italic))
    }

    /// Pick the best weight/italic match for `query` among `candidates` — all
    /// faces registered under one family (#181's grouping key).
    ///
    /// - Candidates whose `italic` matches `query.italic` are preferred; if
    ///   none match, every candidate is considered (a non-italic face still
    ///   beats no face at all for an italic request the family never
    ///   registered).
    /// - Within that pool, the candidate whose `usWeightClass` is numerically
    ///   closest to `query.weight` wins, ties broken by registration order.
    ///   `query.weight == 0` (the [`FontQuery`] default, meaning
    ///   "unspecified") is treated as the CSS/OpenType default weight, `400`
    ///   (regular) — not as "whichever face happened to register first" —
    ///   so a family that registers Bold before Regular still resolves an
    ///   unqualified query to Regular.
    ///
    /// `candidates` is never empty in practice (`by_family` only holds
    /// non-empty vectors), but an empty slice still resolves to `None` rather
    /// than panicking.
    fn best_face_for(&self, candidates: &[FontId], query: &FontQuery) -> Option<FontId> {
        let styled: Vec<(FontId, u16, bool)> = candidates
            .iter()
            .filter_map(|&id| self.font_style(id).map(|(w, i)| (id, w, i)))
            .collect();
        if styled.is_empty() {
            return None;
        }

        let italic_matches: Vec<(FontId, u16, bool)> = styled
            .iter()
            .copied()
            .filter(|(_, _, i)| *i == query.italic)
            .collect();
        let pool = if italic_matches.is_empty() {
            styled
        } else {
            italic_matches
        };

        let target_weight = if query.weight == 0 { 400 } else { query.weight };
        pool.into_iter()
            .min_by_key(|(_, w, _)| w.abs_diff(target_weight))
            .map(|(id, _, _)| id)
    }
}

impl CompositeTextSystem {
    /// [`TextSystem::layout`] by the provider of the face, for text the bidi
    /// labels do not take.
    fn routed_layout(
        &self,
        text: &str,
        spec: &LayoutSpec,
        max_width_px: Option<f32>,
        directed: Option<&Directed>,
    ) -> (Vec<LayoutRun>, bool) {
        // Reverse-map the public FontId to its owning provider + local face.
        // layout is infallible: an unknown id — which the FontId opacity (#61)
        // makes callers unable to forge — degrades to the bitmap face rather
        // than panicking, and the rewritten run reports FontId::BITMAP.
        let (selected_id, provider_id, local, selected_generation, selected_class) =
            match self.registry.reverse.get(&spec.font_id) {
                Some(rec) => (
                    spec.font_id,
                    rec.provider_id,
                    rec.local,
                    rec.generation,
                    rec.render_class,
                ),
                None => (
                    FontId::BITMAP,
                    ProviderId(0),
                    LocalFontId(0),
                    self.bitmap_generation(),
                    TextRenderClass::Bitmap,
                ),
            };

        // Hand the provider its private local id; the spec still carries the
        // public id, which the provider ignores for identity.
        let resolver = crate::fallback::Resolver::new(self);
        let provider = &self.providers[provider_id.0];
        let routed = provider.layout_local(local, text, spec, max_width_px, directed, &resolver);

        // Apply each run's routing discriminator. `Primary` runs adopt the
        // selected face; `Fallback` runs KEEP their target so a mixed
        // SFNT/bitmap layout (the #67 contract) is not flattened onto a single
        // face. For BOTH arms every published `(FontId, TextRenderClass,
        // generation)` tuple is derived from the registry's `FaceRecord` — the
        // single source of truth — never from provider-supplied values. The
        // router never invents a FontId.
        let runs = routed
            .into_iter()
            .map(|RoutedLayoutRun { routing, mut run }| {
                let (font_id, render_class, font_generation) = match routing {
                    RoutedRun::Primary => (selected_id, selected_class, selected_generation),
                    RoutedRun::Fallback(target) => {
                        // The token is non-forgeable proof of registration, so
                        // the lookup cannot miss (the registry has no unregister
                        // path). Render class + generation come from the
                        // FaceRecord — authoritative — not from the provider.
                        let target_id = target.target();
                        let rec = self
                            .registry
                            .reverse
                            .get(&target_id)
                            .expect("ValidatedFallback guarantees the target is registered");
                        (target_id, rec.render_class, rec.generation)
                    }
                };
                run.font_id = font_id;
                run.render_class = render_class;
                run.font_generation = font_generation;
                run
            })
            .collect();
        (runs, resolver.met_lacking())
    }
}

impl TextSystem for CompositeTextSystem {
    fn font_registry_revision(&self) -> Option<FontRegistryRevision> {
        Some(FontRegistryRevision::from_value(
            self.registry_revision.load(Ordering::Acquire),
        ))
    }

    fn bitmap_geometry_revision(&self) -> Option<FontRegistryRevision> {
        self.font_registry_revision()
    }

    fn resolve_font(&self, query: &FontQuery) -> Option<FontId> {
        // Family index first: registered faces resolve directly by family,
        // picking among that family's weight/italic variants when it holds
        // more than one.
        if let Some(family) = &query.family {
            if let Some(ids) = self.registry.by_family.get(family) {
                if let Some(id) = self.best_face_for(ids, query) {
                    return Some(id);
                }
            }
        }
        // Otherwise ask each provider in registration order; the first to claim
        // the query wins, mapped back to its public id via the forward map.
        // This exercises the per-provider `(ProviderId, LocalFontId)` isolation
        // directly — the public id comes from the stored mapping, never from
        // reconstructing one out of the local id.
        for (index, provider) in self.providers.iter().enumerate() {
            if let Some(local) = provider.resolve_local(query) {
                if let Some(&id) = self.registry.forward.get(&(ProviderId(index), local)) {
                    return Some(id);
                }
            }
        }
        // Default: the built-in bitmap face.
        Some(FontId::BITMAP)
    }

    fn register_font_bytes(&self, _bytes: Arc<[u8]>, _index: u32) -> Result<FontId, TextError> {
        // Font bytes are not parsed here. Faces register through the registry
        // API at build time, not through this infallible-bytes entry point.
        Err(TextError::InvalidFontBytes)
    }

    fn layout(&self, text: &str, spec: &LayoutSpec, max_width_px: Option<f32>) -> Vec<LayoutRun> {
        self.layout_with_clusters(text, spec, max_width_px).0
    }

    fn layout_with_clusters(
        &self,
        text: &str,
        spec: &LayoutSpec,
        max_width_px: Option<f32>,
    ) -> (Vec<LayoutRun>, Option<Arc<[crate::TextCluster]>>) {
        self.layouts.get_or_lay(
            text,
            spec,
            max_width_px,
            || self.registry_revision.load(Ordering::Acquire),
            |width| self.lay_out(text, spec, width),
        )
    }

    fn layout_store(&self) -> Option<&Arc<crate::LayoutStore>> {
        Some(&self.layouts)
    }

    fn layout_parts(
        &self,
        source: &str,
        base: &LayoutSpec,
        parts: &[(std::ops::Range<usize>, LayoutSpec)],
    ) -> Option<Vec<crate::PartLayout>> {
        // As for plain text: the labels first, if they take the source and
        // every part.
        #[cfg(feature = "opentype-shaping")]
        if let Some(cache) = &self.bidi_labels {
            if cache.layout(self, source, base, None).is_some() {
                if let Some(shaped) = cache.layout_parts(self, source, base.base_direction, parts) {
                    return Some(shaped);
                }
            }
        }
        if let Some(shaped) = crate::system_layout::layout_parts(self, source, base, parts) {
            return Some(shaped);
        }
        // With a given direction a part has the levels of its source.
        let whole = Directed::of(source, base.base_direction)?;
        Some(
            parts
                .iter()
                .map(|(range, spec)| {
                    let text = &source[range.clone()];
                    let directed = whole.part(range.clone());
                    let (runs, _) = self.routed_layout(text, spec, None, Some(&directed));
                    let clusters = directed.clusters(&runs, None);
                    (runs, clusters)
                })
                .collect(),
        )
    }

    fn attach_system_fonts(&self, provider: Arc<dyn SystemFonts>) {
        if self.system.attach(provider) {
            self.refresh_revision();
        }
    }

    fn set_language(&self, language: Option<&str>) {
        if self.system.set_language(language) {
            self.refresh_revision();
        }
    }

    fn set_missing_glyph_hook(&self, hook: MissingGlyphHook) {
        self.system.set_hook(hook);
        // So that text laid out before is named again.
        self.layouts.clear();
    }

    fn system_line_breaks(&self, paragraph: &str) -> Arc<Vec<usize>> {
        crate::system_layout::line_breaks(self, paragraph)
    }

    fn is_fallback_of(&self, face: FontId, primary: FontId) -> bool {
        self.is_system_face(face) || self.fallback.chain(primary).contains(&face)
    }

    fn is_system_face(&self, font_id: FontId) -> bool {
        self.system.face_key(font_id).is_some()
    }

    fn has_system_fonts(&self) -> bool {
        self.system.is_attached()
    }

    fn system_picture(&self, font_id: FontId, glyph: u32, size_px: u32) -> Option<SystemPicture> {
        self.system.picture(font_id, glyph, size_px)
    }

    fn rasterize(&self, key: GlyphCacheKey) -> Result<GlyphImage, TextError> {
        // Fallible: an unknown id is rejected with TextError, never routed to a
        // provider fallback by accident.
        let Some(record) = self.registry.reverse.get(&key.font_id) else {
            return Err(match self.system.face_key(key.font_id) {
                Some(_) => TextError::UnsupportedRaster,
                None => TextError::UnknownFont(key.font_id),
            });
        };
        // Dispatch by the stored local id; the public key is passed through
        // unchanged (the router does not reconstruct a local FontId).
        self.providers[record.provider_id.0].rasterize_local(record.local, &key)
    }

    fn glyph_outline(&self, key: &OutlineKey) -> Result<GlyphOutline, TextError> {
        // Fallible: route through the reverse map to the owning provider. An
        // unknown id is rejected with TextError::UnknownFont, distinct from a
        // routed provider's TextError::UnsupportedOutline.
        let Some(record) = self.registry.reverse.get(&key.font_id) else {
            return self.system.outline(key);
        };
        self.providers[record.provider_id.0].outline_local(record.local, key)
    }

    /// Resolved face metrics + decoded glyph count for a registered SFNT face,
    /// or `None` if `font_id` is unknown or not an SFNT provider. Lets a caller
    /// inspect the decoded face (units-per-em, glyph count, family) without
    /// re-parsing the bytes.
    fn sfnt_face(&self, font_id: FontId) -> Option<&SfntFace> {
        let record = self.registry.reverse.get(&font_id)?;
        self.providers[record.provider_id.0].as_sfnt_face()
    }

    fn families(&self) -> Vec<String> {
        // De-duplicated union over providers, registration order preserved.
        let mut seen = HashSet::new();
        let mut names = Vec::new();
        for provider in &self.providers {
            for family in provider.families() {
                if seen.insert(family.clone()) {
                    names.push(family);
                }
            }
        }
        names
    }
}

/// Crate-private provider adapter wrapping the built-in [`BitmapTextSystem`]
/// behind the [`FontProvider`] contract. Exposes exactly one face,
/// `LocalFontId(0)`, in the [`TextRenderClass::Bitmap`] lane.
struct BitmapProvider {
    inner: BitmapTextSystem,
}

impl BitmapProvider {
    fn new() -> Self {
        Self {
            inner: BitmapTextSystem::new(),
        }
    }
}

impl FontProvider for BitmapProvider {
    fn render_class(&self) -> TextRenderClass {
        TextRenderClass::Bitmap
    }

    fn families(&self) -> Vec<String> {
        self.inner.families()
    }

    fn resolve_local(&self, query: &FontQuery) -> Option<LocalFontId> {
        // Claim an unspecified family or our own; decline other families so
        // sibling providers can claim them.
        match &query.family {
            None => Some(LocalFontId(0)),
            Some(family) if family.as_str() == BITMAP_FAMILY => Some(LocalFontId(0)),
            Some(_) => None,
        }
    }

    fn layout_local(
        &self,
        _local: LocalFontId,
        text: &str,
        spec: &LayoutSpec,
        max_width_px: Option<f32>,
        directed: Option<&Directed>,
        _resolver: &crate::fallback::Resolver<'_>,
    ) -> Vec<RoutedLayoutRun> {
        // The bitmap face has exactly one lane, so every run is Primary.
        let shaped = self.inner.prepare(text, spec);
        self.inner
            .wrap_directed(&shaped, max_width_px, directed)
            .into_iter()
            .map(|run| RoutedLayoutRun {
                routing: RoutedRun::Primary,
                run,
            })
            .collect()
    }

    fn rasterize_local(
        &self,
        _local: LocalFontId,
        key: &GlyphCacheKey,
    ) -> Result<GlyphImage, TextError> {
        self.inner.rasterize(key.clone())
    }

    // outline_local uses the trait default — the bitmap face has no CPU
    // outline (TextError::UnsupportedOutline).
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitmap::cache_key_for;
    use crate::canonical::{Affine2Fixed, VariationSettings};
    use crate::outline::{OutlineBounds, OutlineCommand};
    use crate::system::{GlyphFormat, LayoutGlyph};

    /// Build a single-glyph [`LayoutRun`] for `glyph_id` under `spec`. Shared by
    /// the mock providers; the composite overwrites identity fields per routing.
    fn run_for(glyph_id: u32, spec: &LayoutSpec) -> LayoutRun {
        LayoutRun {
            font_id: spec.font_id,
            render_class: TextRenderClass::Bitmap,
            font_generation: spec.font_generation,
            font_size_px: spec.font_size_px,
            variations: spec.variations.clone(),
            synthesis_flags: spec.synthesis_flags,
            hinting: spec.hinting,
            origin_x_px: 0.0,
            origin_y_px: 0.0,
            line_y_baseline_px: 0.0,
            line_ascent_px: 0.0,
            line_descent_px: 0.0,
            glyphs: vec![LayoutGlyph {
                glyph_id,
                x_px: 0.0,
                y_px: 0.0,
                x_advance_px: 0.0,
                x_offset_px: 0.0,
                y_offset_px: 0.0,
                cluster: 0,
                subpixel_variant: 0,
                format: GlyphFormat::Alpha,
                fallback_char: None,
            }],
        }
    }

    /// Configurable in-crate mock provider. Each instance exposes one local
    /// face (`LocalFontId(0)`); a distinct `tag` byte proves which provider a
    /// rasterize request actually reached.
    struct MockProvider {
        render_class: TextRenderClass,
        family: String,
        tag: u8,
        canned_outline: Option<GlyphOutline>,
    }

    impl FontProvider for MockProvider {
        fn render_class(&self) -> TextRenderClass {
            self.render_class
        }

        fn families(&self) -> Vec<String> {
            vec![self.family.clone()]
        }

        fn resolve_local(&self, query: &FontQuery) -> Option<LocalFontId> {
            match &query.family {
                Some(f) if f.as_str() == self.family => Some(LocalFontId(0)),
                _ => None,
            }
        }

        fn layout_local(
            &self,
            _local: LocalFontId,
            text: &str,
            spec: &LayoutSpec,
            _max_width_px: Option<f32>,
            _directed: Option<&Directed>,
            _resolver: &crate::fallback::Resolver<'_>,
        ) -> Vec<RoutedLayoutRun> {
            // Emit one Primary run with a deliberately wrong render class; the
            // composite must overwrite the identity fields to the selected face.
            let glyph_id = text.chars().next().map_or(0, |c| c as u32);
            vec![RoutedLayoutRun {
                routing: RoutedRun::Primary,
                run: run_for(glyph_id, spec),
            }]
        }

        fn rasterize_local(
            &self,
            _local: LocalFontId,
            _key: &GlyphCacheKey,
        ) -> Result<GlyphImage, TextError> {
            // 1×1 image tagged with this provider's byte, so a test can assert
            // the request routed to THIS provider and no other.
            Ok(GlyphImage {
                width_px: 1,
                height_px: 1,
                left_px: 0,
                top_px: 0,
                format: GlyphFormat::Alpha,
                data: Arc::from(vec![self.tag].into_boxed_slice()),
            })
        }

        fn outline_local(
            &self,
            _local: LocalFontId,
            key: &OutlineKey,
        ) -> Result<GlyphOutline, TextError> {
            match &self.canned_outline {
                Some(o) => Ok(o.clone()),
                None => Err(TextError::UnknownGlyph(key.glyph_id)),
            }
        }
    }

    fn mock(render_class: TextRenderClass, family: &str, tag: u8) -> Box<MockProvider> {
        Box::new(MockProvider {
            render_class,
            family: family.to_string(),
            tag,
            canned_outline: None,
        })
    }

    /// A provider that performs **layout-time fallback**, like #67's SFNT face:
    /// it renders most glyphs through its own (primary) lane but emits a
    /// cross-provider fallback run for `fallback_char`. It holds a
    /// registry-issued [`ValidatedFallback`] token — it cannot name an
    /// unregistered face and supplies no render class of its own.
    struct MixedProvider {
        primary_class: TextRenderClass,
        family: String,
        fallback_char: char,
        fallback: ValidatedFallback,
    }

    impl FontProvider for MixedProvider {
        fn render_class(&self) -> TextRenderClass {
            self.primary_class
        }

        fn families(&self) -> Vec<String> {
            vec![self.family.clone()]
        }

        fn resolve_local(&self, query: &FontQuery) -> Option<LocalFontId> {
            match &query.family {
                Some(f) if f.as_str() == self.family => Some(LocalFontId(0)),
                _ => None,
            }
        }

        fn layout_local(
            &self,
            _local: LocalFontId,
            text: &str,
            spec: &LayoutSpec,
            _max_width_px: Option<f32>,
            _directed: Option<&Directed>,
            _resolver: &crate::fallback::Resolver<'_>,
        ) -> Vec<RoutedLayoutRun> {
            // One run per char: the unsupported `fallback_char` routes to the
            // validated fallback token; every other char stays Primary.
            text.chars()
                .map(|ch| {
                    let routing = if ch == self.fallback_char {
                        RoutedRun::Fallback(self.fallback)
                    } else {
                        RoutedRun::Primary
                    };
                    RoutedLayoutRun {
                        routing,
                        run: run_for(ch as u32, spec),
                    }
                })
                .collect()
        }

        fn rasterize_local(
            &self,
            _local: LocalFontId,
            _key: &GlyphCacheKey,
        ) -> Result<GlyphImage, TextError> {
            Err(TextError::UnknownGlyph(0))
        }
    }

    /// Build a cache key for the given public `FontId` (canonical
    /// `GlyphCacheKey` is not `Copy`, so spread a fresh `cache_key_for`).
    fn key_for(font_id: FontId) -> GlyphCacheKey {
        GlyphCacheKey {
            font_id,
            ..cache_key_for('A', 10.0)
        }
    }

    // ---- Collision isolation + routing -----------------------------------

    #[test]
    fn two_providers_local_zero_get_distinct_ids_and_route_correctly() {
        let mut sys = CompositeTextSystem::new();
        let pa = sys.add_provider(mock(TextRenderClass::Outline, "MockA", 11));
        let pb = sys.add_provider(mock(TextRenderClass::Slug, "MockB", 22));

        // Both providers use LocalFontId(0); the registry must mint distinct
        // public ids, neither colliding with the reserved bitmap face.
        let id_a = sys
            .register_face(pa, LocalFontId(0), FontSource::Bytes, vec!["MockA".into()])
            .unwrap();
        let id_b = sys
            .register_face(pb, LocalFontId(0), FontSource::Bytes, vec!["MockB".into()])
            .unwrap();
        assert_ne!(id_a, id_b);
        assert_ne!(id_a, FontId::BITMAP);
        assert_ne!(id_b, FontId::BITMAP);

        // resolve-by-family lands on the right global id.
        let qa = FontQuery {
            family: Some("MockA".into()),
            ..Default::default()
        };
        let qb = FontQuery {
            family: Some("MockB".into()),
            ..Default::default()
        };
        assert_eq!(sys.resolve_font(&qa), Some(id_a));
        assert_eq!(sys.resolve_font(&qb), Some(id_b));

        // rasterize routes by reverse map to the correct provider — the tag
        // byte proves which provider produced the image.
        assert_eq!(sys.rasterize(key_for(id_a)).unwrap().data[0], 11);
        assert_eq!(sys.rasterize(key_for(id_b)).unwrap().data[0], 22);
    }

    // ---- Register/resolve by family + render class -----------------------

    #[test]
    fn register_and_resolve_by_family_and_render_class() {
        let mut sys = CompositeTextSystem::new();
        let p_slug = sys.add_provider(mock(TextRenderClass::Slug, "Slugger", 1));
        let id_slug = sys
            .register_face(
                p_slug,
                LocalFontId(0),
                FontSource::Bytes,
                vec!["Slugger".into()],
            )
            .unwrap();

        let q_bitmap = FontQuery {
            family: Some(BITMAP_FAMILY.into()),
            ..Default::default()
        };
        let q_slug = FontQuery {
            family: Some("Slugger".into()),
            ..Default::default()
        };
        assert_eq!(sys.resolve_font(&q_bitmap), Some(FontId::BITMAP));
        assert_eq!(sys.resolve_font(&q_slug), Some(id_slug));
        assert_eq!(
            sys.render_class(FontId::BITMAP),
            Some(TextRenderClass::Bitmap)
        );
        assert_eq!(sys.render_class(id_slug), Some(TextRenderClass::Slug));
    }

    // ---- Unknown id rejected by fallible ops -----------------------------

    #[test]
    fn unknown_id_rejected_by_fallible_raster_and_outline() {
        let sys = CompositeTextSystem::new();
        // Fabricate an unknown id by minting one from a throwaway allocator:
        // global-backed, so it is guaranteed distinct + non-bitmap, and it is
        // never registered into `sys`.
        let bogus = FontIdAllocator::new().allocate().unwrap();
        // Ensure `bogus` is genuinely unregistered: it came from a fresh
        // allocator draw and was never inserted into this registry.
        assert!(sys.render_class(bogus).is_none());

        // GlyphImage is not PartialEq, so assert on the error directly.
        assert_eq!(
            sys.rasterize(key_for(bogus)).unwrap_err(),
            TextError::UnknownFont(bogus)
        );

        let okey = OutlineKey {
            font_id: bogus,
            font_generation: 0,
            glyph_id: 1,
            variations: VariationSettings::empty(),
            synthesis_flags: 0,
            transform: Affine2Fixed::IDENTITY,
        };
        assert_eq!(
            sys.glyph_outline(&okey).unwrap_err(),
            TextError::UnknownFont(bogus)
        );

        // The infallible layout API degrades to the bitmap face rather than
        // panicking, and reports FontId::BITMAP — not the unknown id.
        let spec = LayoutSpec {
            font_id: bogus,
            ..Default::default()
        };
        let runs = sys.layout("A", &spec, None);
        assert!(!runs.is_empty());
        assert_eq!(runs[0].font_id, FontId::BITMAP);
        assert_eq!(runs[0].render_class, TextRenderClass::Bitmap);
    }

    // ---- Layout run rewrite ----------------------------------------------

    #[test]
    fn layout_run_rewritten_to_global_id_and_render_class() {
        let mut sys = CompositeTextSystem::new();
        let p = sys.add_provider(mock(TextRenderClass::Slug, "Slugger", 7));
        let id = sys
            .register_face(p, LocalFontId(0), FontSource::Bytes, vec!["Slugger".into()])
            .unwrap();

        let spec = LayoutSpec {
            font_id: id,
            ..Default::default()
        };
        let runs = sys.layout("Q", &spec, None);
        assert_eq!(runs.len(), 1);
        // The provider emitted a Bitmap lane; the composite rewrote it to the
        // global id and the Slug lane.
        assert_eq!(runs[0].font_id, id);
        assert_ne!(runs[0].font_id, FontId::BITMAP);
        assert_eq!(runs[0].render_class, TextRenderClass::Slug);
    }

    // ---- Mixed-fallback runs preserved (the #67 contract) ----------------

    #[test]
    fn mixed_fallback_runs_are_preserved_not_relabeled() {
        // Provider B owns the bitmap-class fallback face; provider A (Outline)
        // performs layout-time fallback to it for the glyph it lacks ('🌟').
        let mut sys = CompositeTextSystem::new();

        let pb = sys.add_provider(mock(TextRenderClass::Bitmap, "FallbackFace", 9));
        let font_b = sys
            .register_face(
                pb,
                LocalFontId(0),
                FontSource::Bytes,
                vec!["FallbackFace".into()],
            )
            .unwrap();

        // Provider A is configured with a registry-issued, validated fallback
        // token — it cannot forge or name an unregistered face.
        let token = sys.validated_fallback(font_b).unwrap();
        let pa = sys.add_provider(Box::new(MixedProvider {
            primary_class: TextRenderClass::Outline,
            family: "Primary".into(),
            fallback_char: '🌟',
            fallback: token,
        }));
        let font_a = sys
            .register_face(
                pa,
                LocalFontId(0),
                FontSource::Bytes,
                vec!["Primary".into()],
            )
            .unwrap();

        let spec = LayoutSpec {
            font_id: font_a,
            ..Default::default()
        };
        let runs = sys.layout("A🌟C", &spec, None);
        assert_eq!(runs.len(), 3);

        // Primary runs adopt the selected (Outline) face...
        assert_eq!(runs[0].font_id, font_a);
        assert_eq!(runs[0].render_class, TextRenderClass::Outline);
        assert_eq!(runs[2].font_id, font_a);
        assert_eq!(runs[2].render_class, TextRenderClass::Outline);

        // ...but the fallback run KEEPS the validated bitmap target, instead of
        // being relabeled to font_a/Outline (which would break #67's contract).
        assert_eq!(runs[1].font_id, font_b);
        assert_eq!(runs[1].render_class, TextRenderClass::Bitmap);
        assert_ne!(runs[1].font_id, font_a);
    }

    #[test]
    fn fallback_to_unregistered_target_is_rejected_at_setup() {
        // The registry refuses to mint a fallback token for an unregistered
        // FontId — loudly, at setup — rather than silently coercing to bitmap
        // later. Because the token is the only way to build a Fallback route,
        // an unregistered fallback is unrepresentable downstream.
        let sys = CompositeTextSystem::new();
        let bogus = FontIdAllocator::new().allocate().unwrap();
        assert_eq!(
            sys.validated_fallback(bogus),
            Err(RegistryError::UnknownFont(bogus))
        );
    }

    #[test]
    fn fallback_render_class_is_derived_from_registry_not_provider() {
        // The fallback face is registered as Msdf; the primary is Outline. The
        // provider carries only a validated token — it cannot supply a render
        // class — so the fallback run's class is read from the registry's
        // FaceRecord (Msdf), proving the registry is authoritative and the
        // router applies no bitmap default.
        let mut sys = CompositeTextSystem::new();
        let pb = sys.add_provider(mock(TextRenderClass::Msdf, "Fb", 5));
        let font_b = sys
            .register_face(pb, LocalFontId(0), FontSource::Bytes, vec!["Fb".into()])
            .unwrap();
        let token = sys.validated_fallback(font_b).unwrap();
        let pa = sys.add_provider(Box::new(MixedProvider {
            primary_class: TextRenderClass::Outline,
            family: "Pri".into(),
            fallback_char: '*',
            fallback: token,
        }));
        let font_a = sys
            .register_face(pa, LocalFontId(0), FontSource::Bytes, vec!["Pri".into()])
            .unwrap();

        let spec = LayoutSpec {
            font_id: font_a,
            ..Default::default()
        };
        let runs = sys.layout("A*", &spec, None);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].font_id, font_a);
        assert_eq!(runs[0].render_class, TextRenderClass::Outline);
        // Fallback run: identity AND render class come from font_b's record.
        assert_eq!(runs[1].font_id, font_b);
        assert_eq!(runs[1].render_class, TextRenderClass::Msdf);
    }

    // ---- Outline routing, no trait-default fallback ----------------------

    #[test]
    fn outline_routed_through_reverse_map_not_trait_default() {
        let mut sys = CompositeTextSystem::new();
        let canned = GlyphOutline {
            units_per_em: 1000,
            ink_bounds: OutlineBounds {
                min_x: 0.0,
                min_y: 0.0,
                max_x: 100.0,
                max_y: 0.0,
            },
            commands: vec![
                OutlineCommand::MoveTo { x: 0.0, y: 0.0 },
                OutlineCommand::LineTo { x: 100.0, y: 0.0 },
                OutlineCommand::Close,
            ],
        };
        let p = sys.add_provider(Box::new(MockProvider {
            render_class: TextRenderClass::Outline,
            family: "Outliner".into(),
            tag: 1,
            canned_outline: Some(canned.clone()),
        }));
        let id = sys
            .register_face(
                p,
                LocalFontId(0),
                FontSource::Bytes,
                vec!["Outliner".into()],
            )
            .unwrap();

        let key = OutlineKey {
            font_id: id,
            font_generation: 0,
            glyph_id: 42,
            variations: VariationSettings::empty(),
            synthesis_flags: 0,
            transform: Affine2Fixed::IDENTITY,
        };
        // Returns the canned outline (provider override), proving the composite
        // reached the override and did NOT fall back to the
        // UnsupportedOutline default.
        assert_eq!(sys.glyph_outline(&key), Ok(canned));
    }

    // ---- Generation / reload ---------------------------------------------

    #[test]
    fn next_generation_is_checked_and_never_wraps() {
        assert_eq!(next_generation(0, FontId::BITMAP), Ok(1));
        assert_eq!(next_generation(41, FontId::BITMAP), Ok(42));
        assert_eq!(
            next_generation(u32::MAX, FontId::BITMAP),
            Err(RegistryError::GenerationOverflow(FontId::BITMAP))
        );
    }

    #[test]
    fn reload_bumps_generation_preserving_identity() {
        let mut sys = CompositeTextSystem::new();
        let p = sys.add_provider(mock(TextRenderClass::Outline, "Reloadable", 1));
        let id = sys
            .register_face(
                p,
                LocalFontId(0),
                FontSource::Bytes,
                vec!["Reloadable".into()],
            )
            .unwrap();
        assert_eq!(sys.font_generation(id), Some(0));
        let registered_revision = sys.font_registry_revision();

        assert_eq!(sys.reload_face(id, FontSource::Bytes), Ok(1));
        assert_eq!(sys.font_generation(id), Some(1));
        let reloaded_revision = sys.font_registry_revision();
        assert_ne!(registered_revision, reloaded_revision);
        assert_eq!(sys.reload_face(id, FontSource::Bytes), Ok(2));
        assert_eq!(sys.font_generation(id), Some(2));
        assert_ne!(reloaded_revision, sys.font_registry_revision());

        // Public identity + render class preserved across reloads.
        assert_eq!(sys.render_class(id), Some(TextRenderClass::Outline));
        let q = FontQuery {
            family: Some("Reloadable".into()),
            ..Default::default()
        };
        assert_eq!(sys.resolve_font(&q), Some(id));
    }

    #[test]
    fn reload_at_ceiling_errors_and_leaves_mapping_intact() {
        let mut sys = CompositeTextSystem::new();
        let p = sys.add_provider(mock(TextRenderClass::Outline, "Ceiling", 1));
        let id = sys
            .register_face(p, LocalFontId(0), FontSource::Bytes, vec!["Ceiling".into()])
            .unwrap();

        // Drive the generation to the ceiling via the private registry (a
        // descendant module can reach the parent's private fields).
        sys.registry.reverse.get_mut(&id).unwrap().generation = u32::MAX;
        let revision = sys.font_registry_revision();

        assert_eq!(
            sys.reload_face(id, FontSource::Builtin),
            Err(RegistryError::GenerationOverflow(id))
        );
        // Old mapping intact: generation unchanged, source not replaced.
        assert_eq!(sys.font_generation(id), Some(u32::MAX));
        assert_eq!(sys.font_source(id), Some(FontSource::Bytes));
        assert_eq!(sys.font_registry_revision(), revision);
    }

    // ---- Source vs render class are orthogonal ---------------------------

    #[test]
    fn font_source_modeled_separately_from_render_class() {
        let mut sys = CompositeTextSystem::new();
        let p = sys.add_provider(mock(TextRenderClass::Slug, "Sep", 1));
        let id = sys
            .register_face(p, LocalFontId(0), FontSource::Bytes, vec!["Sep".into()])
            .unwrap();

        // Slug render class, Bytes source — independent axes.
        assert_eq!(sys.render_class(id), Some(TextRenderClass::Slug));
        assert_eq!(sys.font_source(id), Some(FontSource::Bytes));
        // Built-in bitmap: Bitmap class + Builtin source.
        assert_eq!(
            sys.render_class(FontId::BITMAP),
            Some(TextRenderClass::Bitmap)
        );
        assert_eq!(sys.font_source(FontId::BITMAP), Some(FontSource::Builtin));
    }

    // ---- Bitmap is a first-class face ------------------------------------

    #[test]
    fn bitmap_is_font_zero_and_selectable() {
        let sys = CompositeTextSystem::new();

        assert_eq!(FontId::BITMAP.raw(), 0);
        assert_eq!(
            sys.render_class(FontId::BITMAP),
            Some(TextRenderClass::Bitmap)
        );
        assert_eq!(sys.font_source(FontId::BITMAP), Some(FontSource::Builtin));

        // Selectable by family, and the default query also lands on bitmap.
        let q = FontQuery {
            family: Some(BITMAP_FAMILY.into()),
            ..Default::default()
        };
        assert_eq!(sys.resolve_font(&q), Some(FontId::BITMAP));
        assert_eq!(
            sys.resolve_font(&FontQuery::default()),
            Some(FontId::BITMAP)
        );

        // Bitmap layout + raster still flow end-to-end through the composite.
        let spec = LayoutSpec::default();
        let runs = sys.layout("A", &spec, None);
        assert_eq!(runs[0].font_id, FontId::BITMAP);
        assert_eq!(runs[0].render_class, TextRenderClass::Bitmap);
        let img = sys.rasterize(cache_key_for('A', 10.0)).unwrap();
        assert_eq!(img.width_px, 5);
        assert_eq!(img.height_px, 7);
    }

    #[test]
    fn families_union_includes_bitmap_and_registered() {
        let mut sys = CompositeTextSystem::new();
        let p = sys.add_provider(mock(TextRenderClass::Slug, "Extra", 1));
        sys.register_face(p, LocalFontId(0), FontSource::Bytes, vec!["Extra".into()])
            .unwrap();

        let families = sys.families();
        assert!(families.contains(&BITMAP_FAMILY.to_string()));
        assert!(families.contains(&"Extra".to_string()));
    }

    // ---- #181: weight/italic family-variant selection ---------------------

    /// A synthetic one-glyph SFNT face under `family`, with the given `OS/2`
    /// weight/italic — shared by the #181 resolution tests below.
    fn variant_face(family: &str, weight: u16, italic: bool) -> Arc<[u8]> {
        use crate::sfnt::test_support::{
            os2_table, synth_font_with_extra, triangle_glyf, windows_name_table,
        };
        synth_font_with_extra(
            &triangle_glyf(),
            vec![
                (*b"OS/2", os2_table(weight, italic)),
                (*b"name", windows_name_table(&[(1, family)])),
            ],
        )
    }

    #[test]
    fn weight_and_italic_variants_of_one_family_are_all_selectable() {
        let mut sys = CompositeTextSystem::new();
        // Deliberately register Bold before Regular, to prove an
        // unspecified-weight query doesn't just take "whichever came first"
        // (#181's `best_face_for`).
        let bold = sys
            .register_sfnt_face(variant_face("Variants", 700, false), 0)
            .unwrap();
        let regular = sys
            .register_sfnt_face(variant_face("Variants", 400, false), 0)
            .unwrap();
        let semibold = sys
            .register_sfnt_face(variant_face("Variants", 600, false), 0)
            .unwrap();
        let italic = sys
            .register_sfnt_face(variant_face("Variants", 400, true), 0)
            .unwrap();
        assert_eq!(
            [bold, regular, semibold, italic]
                .iter()
                .collect::<HashSet<_>>()
                .len(),
            4,
            "each variant must mint a distinct FontId"
        );

        let q = |weight: u16, italic: bool| FontQuery {
            family: Some("Variants".into()),
            weight,
            italic,
            ..Default::default()
        };

        // Exact matches.
        assert_eq!(sys.resolve_font(&q(400, false)), Some(regular));
        assert_eq!(sys.resolve_font(&q(600, false)), Some(semibold));
        assert_eq!(sys.resolve_font(&q(700, false)), Some(bold));
        assert_eq!(sys.resolve_font(&q(400, true)), Some(italic));

        // Nearest-weight: 620 is closer to 600 (semibold) than to 700 (bold);
        // 680 is closer to 700 (bold).
        assert_eq!(sys.resolve_font(&q(620, false)), Some(semibold));
        assert_eq!(sys.resolve_font(&q(680, false)), Some(bold));

        // Unspecified weight (the FontQuery default, 0) resolves to the face
        // nearest 400 (regular) — not to bold, despite bold registering
        // first.
        assert_eq!(
            sys.resolve_font(&FontQuery {
                family: Some("Variants".into()),
                ..Default::default()
            }),
            Some(regular)
        );

        // No bold-italic was registered: an italic request still prefers the
        // family's only italic face over a closer-weight upright one —
        // italic match takes priority over weight distance.
        assert_eq!(sys.resolve_font(&q(700, true)), Some(italic));
    }

    #[test]
    fn italic_query_falls_back_to_upright_when_family_has_no_italic_face() {
        let mut sys = CompositeTextSystem::new();
        let regular = sys
            .register_sfnt_face(variant_face("UprightOnly", 400, false), 0)
            .unwrap();
        let bold = sys
            .register_sfnt_face(variant_face("UprightOnly", 700, false), 0)
            .unwrap();

        // No italic face registered at all: falls back to the nearest-weight
        // upright face rather than resolving to bitmap.
        let q = FontQuery {
            family: Some("UprightOnly".into()),
            weight: 700,
            italic: true,
            ..Default::default()
        };
        assert_eq!(sys.resolve_font(&q), Some(bold));
        assert_ne!(sys.resolve_font(&q), Some(regular));
    }

    // ---- #181: kerning through the composite's layout ----------------------

    #[test]
    fn kerning_shifts_the_second_glyph_and_folds_into_the_first_advance() {
        use crate::sfnt::test_support::{
            kern_table_format0, synth_font_with_extra, triangle_glyf, windows_name_table,
        };

        // The fixture's cmap maps only 'A' (to glyph 1); kern pair (1, 1)
        // applies between two consecutive 'A's.
        let bytes = synth_font_with_extra(
            &triangle_glyf(),
            vec![
                (*b"kern", kern_table_format0(&[(1, 1, -40)])),
                (*b"name", windows_name_table(&[(1, "Kerned")])),
            ],
        );
        let mut sys = CompositeTextSystem::new();
        let id = sys.register_sfnt_face(bytes, 0).unwrap();
        let face = sys.sfnt_face(id).unwrap().clone();

        // font_size_px == units_per_em makes the font-unit scale exactly 1.0,
        // so expected pixel values are the raw font-unit numbers.
        let spec = LayoutSpec {
            font_id: id,
            font_size_px: face.units_per_em() as f32,
            ..Default::default()
        };
        let runs = sys.layout("AA", &spec, None);
        assert_eq!(runs.len(), 1);
        let run = &runs[0];
        let advance = face.advance_width(face.glyph_index('A').unwrap()) as f32;

        assert_eq!(run.glyphs[0].x_px, 0.0);
        assert_eq!(run.glyphs[1].x_px, advance - 40.0);
        // The kern folds into the first glyph's own advance too, so a caller
        // summing advances lands on the same position `x_px` reports.
        assert_eq!(run.glyphs[0].x_advance_px, advance - 40.0);

        // 'A', an unmapped character, then 'A' again: no kerning carries
        // across the bitmap-fallback boundary.
        let runs = sys.layout("A\u{4e2d}A", &spec, None);
        assert_eq!(runs.len(), 3, "fallback boundary splits into 3 runs");
        // The second Slug run's origin is exactly the bitmap run's origin
        // plus its one glyph's advance — not that, plus a leaked kern. A
        // same-run assertion like `runs[2].glyphs[0].x_px == 0.0` would hold
        // either way (every run's first glyph sits at its own origin by
        // construction), so this checks the origin itself instead.
        assert_eq!(
            runs[2].origin_x_px,
            runs[1].origin_x_px + runs[1].glyphs[0].x_advance_px,
            "no kerning carried across the fallback run"
        );
    }

    // ---- #532: half-leading is signed, not clamped to non-negative --------

    /// Register the shared synthetic fixture and build a [`LayoutSpec`] with
    /// `font_size_px == units_per_em` (font-unit scale exactly 1.0, so the
    /// fixture's `hhea` ascender/descender of 800/-200 read directly as
    /// pixels) and the given `line_height_px`.
    fn half_leading_fixture(line_height_px: f32) -> (CompositeTextSystem, LayoutSpec) {
        use crate::sfnt::test_support::{synth_font_with_extra, triangle_glyf, windows_name_table};

        let bytes = synth_font_with_extra(
            &triangle_glyf(),
            vec![(*b"name", windows_name_table(&[(1, "HalfLeading")]))],
        );
        let mut sys = CompositeTextSystem::new();
        let id = sys.register_sfnt_face(bytes, 0).unwrap();
        let face = sys.sfnt_face(id).unwrap().clone();
        let spec = LayoutSpec {
            font_id: id,
            font_size_px: face.units_per_em() as f32,
            line_height_px,
            ..Default::default()
        };
        (sys, spec)
    }

    #[test]
    fn half_leading_is_zero_when_line_height_equals_ascent_plus_descent() {
        // Fixture: ascender 800 + descender 200 == 1000 == units_per_em, so
        // `line_height_px` at the same 1000 makes half-leading exactly 0 —
        // the baseline sits at a flat `ascent` below the line top, same as
        // before #532.
        let (sys, spec) = half_leading_fixture(1000.0);
        let runs = sys.layout("A", &spec, None);
        assert_eq!(runs[0].line_y_baseline_px, 800.0);
    }

    #[test]
    fn half_leading_is_positive_when_line_height_exceeds_ascent_plus_descent() {
        // 1400 line-height leaves 400 of slack, split 200 above / 200 below
        // per CSS 2's half-leading — this is #532's main fix, already
        // covered implicitly by the shadcn-parity measurement, asserted
        // here directly against the fixture's exact integer metrics.
        let (sys, spec) = half_leading_fixture(1400.0);
        let runs = sys.layout("A", &spec, None);
        assert_eq!(runs[0].line_y_baseline_px, 1000.0);
    }

    #[test]
    fn half_leading_is_negative_when_line_height_is_tighter_than_ascent_plus_descent() {
        // CSS 2 (https://www.w3.org/TR/CSS2/visudet.html#leading) defines
        // half-leading as `(line_height - (ascent + descent)) / 2` with no
        // floor at zero: a `line-height` tighter than the face's own
        // ascent+descent (e.g. `leading-none` on a face whose hhea metrics
        // run wider than the size it was styled at) pulls the baseline
        // *up* past a flat `ascent` offset, not just down to it. Clamping
        // this to 0.0 (the original #532 revision) silently re-introduced
        // the pre-#532 "pin to the ascent" placement for exactly this case.
        let (sys, spec) = half_leading_fixture(700.0);
        let runs = sys.layout("A", &spec, None);
        assert_eq!(runs[0].line_y_baseline_px, 650.0);
    }
}
