//! `TextSystem` trait + the supporting types every implementation agrees on.
//!
//! The trait isolates layers 1-5 of the text pipeline (discover, parse, shape,
//! layout, raster). Layer 6 (atlas + GPU upload) lives in the renderer crate
//! and consumes [`LayoutRun`] / [`GlyphImage`] outputs from this trait.
//!
//! The types are renderer-neutral so font decoders and rasterizers can
//! evolve behind this trait while consumers keep the same API.
//!
//! ## Identity domain
//!
//! [`FontId`] is the single public face identity; it is opaque and minted only
//! by a [`FontIdAllocator`] (or the reserved
//! [`FontId::BITMAP`]). Outline-affecting state — variation coordinates and the
//! outline-local affine transform — is carried in canonical fixed-point form
//! ([`VariationSettings`], [`Affine2Fixed`]) so it can key a cache directly.
//!
//! ## Render-lane propagation
//!
//! Each [`LayoutRun`] carries a [`TextRenderClass`] alongside its `font_id`, so
//! a single render-lane signal flows from font resolution through layout into
//! the renderer's command builder. Bitmap is the compatibility default.

use std::sync::atomic::AtomicU64;
use std::sync::Arc;

use crate::bidi::BaseDirection;
use crate::canonical::{Affine2Fixed, OpenTypeTag, VariationSettings};
use crate::font_id::allocate_serial;
use crate::outline::{GlyphOutline, OutlineKey};
use crate::sfnt::SfntFace;
use crate::system_fonts::{MissingGlyphHook, SystemFonts, SystemPicture};

pub use crate::font_id::{FontId, FontIdAllocator};

/// Identifies a text system's font registry at a particular revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontRegistryRevision(u64);

impl FontRegistryRevision {
    pub(crate) const BITMAP: Self = Self(0);

    pub(crate) fn value(self) -> u64 {
        self.0
    }

    pub(crate) fn from_value(value: u64) -> Self {
        Self(value)
    }

    /// Mint a fresh revision when creating a registry or changing its fonts or
    /// effective font selection policy.
    pub fn fresh() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(allocate_serial(&NEXT).expect("font registry revisions exhausted"))
    }
}

/// Backend-neutral render-lane signal carried by every [`LayoutRun`].
///
/// A renderer reads this to route a run to the appropriate command builder.
/// `Bitmap` is the compatibility default — backends that do not yet implement
/// a non-bitmap lane (web, console in Sprint 7) may ignore the other variants
/// without regressing, because the bitmap path always emits `Bitmap`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum TextRenderClass {
    /// Raster bitmap face — the permanent debug fallback / default lane.
    #[default]
    Bitmap,
    /// Slug-style GPU vector encoding.
    Slug,
    /// CPU/GPU outline fill.
    Outline,
    /// Multi-channel signed-distance-field.
    Msdf,
}

/// Horizontal alignment of a wrapped text block. The `Start`/`End` variants
/// follow logical-direction conventions (LTR locales: left/right; RTL would
/// flip them) — the bitmap implementation only sees LTR.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum TextAlign {
    #[default]
    Start,
    Center,
    End,
}

/// Pixel format of a [`GlyphImage`] returned by [`TextSystem::rasterize`].
///
/// The Sprint 2 bitmap path only emits `Alpha`; the other variants are
/// reserved for subpixel-RGB and color-bitmap paths in later sprints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum GlyphFormat {
    #[default]
    Alpha,
    SubpixelRgb,
    ColorBitmap,
}

/// Hinting level passed through to the rasterizer — the Slug (vector)
/// lane's `mikui_text::hint_outline`/`hint_outline_with_zones`. Each
/// variant beyond `None` strictly adds to the one before it; see
/// `hint_outline`'s own module docs for the from-scratch algorithm behind
/// all of this.
///
/// The Sprint 2 bitmap path ignores hinting (each glyph is a fixed 5×7 bit
/// pattern); the enum is part of the API so consumers can already key caches
/// on the requested hint mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum HintingMode {
    /// No grid-fitting at all — a true pass-through, byte-identical to the
    /// un-hinted outline.
    #[default]
    None,
    /// Snap every touched (locally-extreme) on-curve height independently
    /// to the nearest device pixel, glyph-wide (not per-contour — see
    /// `snap_levels`'s own doc for why that distinction matters). Crisper
    /// than `None`, but a stem or crossbar's two edges can round onto the
    /// same row (vanishing entirely) or drift apart by up to a pixel's
    /// rounding error, since each edge is rounded with no knowledge of its
    /// partner.
    Light,
    /// `Light`'s own baseline pass, refined: touched edges are paired into
    /// stems first (`snap_stems_and_edges`), and each pair's *width* is
    /// snapped as a whole device pixel rather than letting independent
    /// rounding decide where the gap lands. Fixes both of `Light`'s own
    /// failure modes above for any stem this pairs — real stem-width
    /// preservation, y-axis only.
    Normal,
    /// `Normal`, plus the identical pairing/width-preservation pass
    /// applied to x as well (`hint_x_axis`) — a stem's *horizontal* width
    /// (e.g. a vertical stroke's two sides) is preserved the same way
    /// `Normal` preserves a horizontal stem's vertical width. This x-axis
    /// grid-fit is only meaningful relative to a pen x that itself lands
    /// on the physical pixel grid, so `Full` also makes `mikui-vector2d-
    /// wgpu`'s own `pack` snap this glyph's pen x there (see
    /// `PlacedSlugGlyph::snap_pen_x`) — unconditional on text size, since
    /// `Full`'s own x-axis widths matter at every size `Normal`'s y-axis
    /// widths already matter at. Every hinted mode, not only `Full`, gets
    /// the same unconditional treatment on the y-axis baseline instead
    /// (`PlacedSlugGlyph::snap_baseline`), on top of `#157` Phase 3's own
    /// small-text-only baseline snap.
    Full,
    /// `Normal`'s own y-axis pass, plus font-wide cross-glyph alignment:
    /// every capital's cap-height, every x-height letter's top, and a
    /// round glyph's own natural overshoot above its flat counterpart
    /// line up on the exact same rows glyph-to-glyph, read once from a
    /// fixed reference-glyph set (see `mikui_text::compute_blue_zones`)
    /// rather than each glyph's own independently-resolved extremum. Fixes
    /// the one gap `Normal`'s own per-glyph pin leaves open: two glyphs
    /// whose true cap-heights (or x-heights) differ by only a font-design
    /// rounding artifact can still independently round to *different*
    /// device-pixel rows under `Normal`, which this consolidates onto one
    /// shared row instead. Does not include `Full`'s own x-axis pass —
    /// blue zones are a purely vertical, height-based concept with no
    /// x-axis analogue.
    Autohint,
}

/// Query passed to [`TextSystem::resolve_font`]. The Sprint 2 bitmap path
/// ignores every field and always returns [`FontId::BITMAP`]; the structure
/// exists so consumers can already write production-shaped lookups.
#[derive(Debug, Clone, Default)]
pub struct FontQuery {
    pub family: Option<String>,
    pub weight: u16,
    pub italic: bool,
    pub stretch: u16,
}

/// Per-call layout configuration. Combines font selection (id + generation),
/// type metrics (size + line height), alignment, and the same forward-compat
/// fields surfaced on [`GlyphCacheKey`].
#[derive(Debug, Clone)]
pub struct LayoutSpec {
    pub font_id: FontId,
    pub font_generation: u32,
    pub font_size_px: f32,
    pub line_height_px: f32,
    pub align: TextAlign,
    pub max_lines: Option<usize>,
    pub hinting: HintingMode,
    /// Canonical variation coordinate, keyed into the glyph cache.
    pub variations: VariationSettings,
    pub synthesis_flags: u32,
    /// Which side each paragraph starts from. It orders the glyphs; `align`
    /// still says where a line stands in its width.
    pub base_direction: BaseDirection,
}

impl Default for LayoutSpec {
    fn default() -> Self {
        Self {
            font_id: FontId::BITMAP,
            font_generation: 0,
            font_size_px: 10.0,
            line_height_px: 14.0,
            align: TextAlign::Start,
            max_lines: None,
            hinting: HintingMode::None,
            variations: VariationSettings::empty(),
            synthesis_flags: 0,
            base_direction: BaseDirection::Auto,
        }
    }
}

/// Per-run constants + line-level metrics. One `LayoutRun` per wrapped line
/// in the bitmap implementation; future shapers may emit one per script /
/// font-fallback segment within a line.
///
/// Run-level positions (`origin_x_px`, `origin_y_px`, `line_y_baseline_px`)
/// are expressed relative to the text box origin the caller passed to
/// [`TextSystem::layout`] — the renderer translates them into surface space.
///
/// `render_class` is the per-run render-lane signal; the bitmap path always
/// emits [`TextRenderClass::Bitmap`].
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutRun {
    pub font_id: FontId,
    pub render_class: TextRenderClass,
    pub font_generation: u32,
    pub font_size_px: f32,
    pub variations: VariationSettings,
    pub synthesis_flags: u32,
    pub hinting: HintingMode,
    pub origin_x_px: f32,
    pub origin_y_px: f32,
    pub line_y_baseline_px: f32,
    pub line_ascent_px: f32,
    pub line_descent_px: f32,
    pub glyphs: Vec<LayoutGlyph>,
}

impl LayoutRun {
    /// Compose a [`GlyphCacheKey`] from this run's per-run constants and a
    /// glyph's per-glyph deltas. Centralising the composition here means
    /// renderers never replay shaping math when keying their atlas cache.
    pub fn cache_key(&self, glyph: &LayoutGlyph) -> GlyphCacheKey {
        GlyphCacheKey {
            font_id: self.font_id,
            font_generation: self.font_generation,
            glyph_id: glyph.glyph_id,
            size_px_q26_6: (self.font_size_px * 64.0).round() as i32,
            variations: self.variations.clone(),
            format: glyph.format,
            subpixel_variant: glyph.subpixel_variant,
            synthesis_flags: self.synthesis_flags,
            hinting: self.hinting,
            transform: Affine2Fixed::IDENTITY,
        }
    }
}

/// Per-glyph layout output. `x_px` / `y_px` are **absolute positions** within
/// the parent [`LayoutRun`] (top-left of the glyph cell, relative to the run
/// origin) — consumers never replay shaping math to compose them. The
/// `*_advance` / `*_offset` fields are retained for caret hit-testing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutGlyph {
    pub glyph_id: u32,
    pub x_px: f32,
    pub y_px: f32,
    pub x_advance_px: f32,
    pub x_offset_px: f32,
    pub y_offset_px: f32,
    pub cluster: u32,
    pub subpixel_variant: u8,
    pub format: GlyphFormat,
    /// Literal character to draw when this glyph falls back to bitmap.
    /// Synthesized glyphs such as an ellipsis carry their character here.
    /// A caller retaining positioned glyphs without their source text can
    /// also carry the source character here. Prefer this field when present.
    /// Otherwise, use `cluster` to find the character in the source text.
    pub fallback_char: Option<char>,
}

/// One width-invariant shaped glyph: the output of shaping that does **not**
/// depend on the wrap width. Line breaking consumes these on each layout query
/// without re-shaping.
///
/// `ch` is retained so width-dependent line breaking can find break
/// opportunities (whitespace) and hard breaks (`'\n'`) without a second pass
/// over the source string.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapedGlyph {
    pub glyph_id: u32,
    pub x_advance_px: f32,
    pub cluster: u32,
    pub format: GlyphFormat,
    pub ch: char,
}

/// Width-invariant preparation of a string under a [`LayoutSpec`].
///
/// Produced once by [`TextSystem::prepare`] and consumed by
/// [`TextSystem::wrap`] at every width, so repeated width-dependent layout
/// never re-shapes the text. The `glyphs`, advances, and vertical line metrics
/// here are all width-independent; only line breaking and positioning (done in
/// `wrap`) depend on the wrap width.
#[derive(Debug, Clone)]
pub struct ShapedText {
    /// Original source text — retained so the default [`TextSystem::wrap`] can
    /// fall back to a full [`TextSystem::layout`] for implementations that do
    /// not override the split.
    pub text: String,
    /// Spec the text was shaped under.
    pub spec: LayoutSpec,
    /// Width-invariant shaped glyphs, one per source character (including
    /// whitespace and `'\n'` markers). Empty for the default passthrough
    /// preparation.
    pub glyphs: Vec<ShapedGlyph>,
    /// Ascent above the baseline for every line in this shaping.
    pub line_ascent_px: f32,
    /// Descent below the baseline for every line in this shaping.
    pub line_descent_px: f32,
    /// Glyph cell height used for vertical centring.
    pub glyph_height_px: f32,
}

impl ShapedText {
    /// A trivial, unshaped preparation that simply retains the text and spec.
    /// The default [`TextSystem::wrap`] re-lays this out via
    /// [`TextSystem::layout`]; implementations that override `prepare`/`wrap`
    /// replace it with real width-invariant glyph data.
    pub fn unshaped(text: &str, spec: &LayoutSpec) -> Self {
        Self {
            text: text.to_string(),
            spec: spec.clone(),
            glyphs: Vec::new(),
            line_ascent_px: 0.0,
            line_descent_px: 0.0,
            glyph_height_px: 0.0,
        }
    }
}

/// 10-field cache key capturing every dimension along which two
/// rasterizations of the "same glyph" could legitimately differ.
///
/// The field count is non-negotiable per the design: if a new rasterizer
/// introduces a new dimension, it needs to live on this struct so the atlas
/// can never silently alias two distinct outputs to the same key.
///
/// `size_px_q26_6` is `font_size_px × 64` rounded to `i32`; the Q26.6 name
/// matches the standard font-metric convention even though we never go
/// negative in practice. `variations` and `transform` are canonical
/// fixed-point values, never pre-hashed summaries.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GlyphCacheKey {
    pub font_id: FontId,
    pub font_generation: u32,
    pub glyph_id: u32,
    pub size_px_q26_6: i32,
    pub variations: VariationSettings,
    pub format: GlyphFormat,
    pub subpixel_variant: u8,
    pub synthesis_flags: u32,
    pub hinting: HintingMode,
    pub transform: Affine2Fixed,
}

/// CPU-side rasterized glyph. `left_px` / `top_px` are the bearing offsets
/// from the glyph's pen origin to the top-left of the bitmap; the bitmap
/// path always reports `(0, 0)` because the 5×7 cells start at the cell
/// top-left.
///
/// `data` is shared via `Arc` so caches can hand the same allocation to
/// many call sites without copying.
#[derive(Debug, Clone)]
pub struct GlyphImage {
    pub width_px: u32,
    pub height_px: u32,
    pub left_px: i32,
    pub top_px: i32,
    pub format: GlyphFormat,
    pub data: Arc<[u8]>,
}

/// Errors surfaced by [`TextSystem`] methods.
///
/// The variants stay narrow on purpose; richer diagnostics belong in
/// implementation-specific extensions rather than the shared contract.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum TextError {
    /// Returned by implementations that do not parse external font bytes
    /// (the bitmap path, primarily).
    #[error("invalid font bytes")]
    InvalidFontBytes,
    /// The `font_id` carried by a cache key or layout spec is not known to
    /// this implementation.
    #[error("unknown font: {0:?}")]
    UnknownFont(FontId),
    /// The `glyph_id` carried by a cache key cannot be rasterized by this
    /// implementation.
    #[error("unknown glyph: {0}")]
    UnknownGlyph(u32),
    /// The `1..=u64::MAX` [`FontId`] space is exhausted; allocation never
    /// wraps onto live or reserved ids.
    #[error("font id space exhausted")]
    FontIdOverflow,
    /// This implementation does not support glyph-outline extraction (the
    /// compatibility default; e.g. the raster-only bitmap path).
    #[error("glyph outline not supported by this text system")]
    UnsupportedOutline,
    /// This face renders through vector outlines, not CPU rasterization, so
    /// [`TextSystem::rasterize`] has no bitmap to return. The dual of
    /// [`UnsupportedOutline`](Self::UnsupportedOutline): an outline/Slug face
    /// (e.g. #67's SFNT face) exposes [`glyph_outline`](TextSystem::glyph_outline)
    /// but not [`rasterize`](TextSystem::rasterize).
    #[error("CPU rasterization not supported by this (outline) text system")]
    UnsupportedRaster,
    /// A [`VariationSettings`] construction saw the same axis tag twice.
    #[error("duplicate variation axis: {0:?}")]
    DuplicateVariationAxis(OpenTypeTag),
    /// A fixed-point conversion received a non-finite or out-of-range value.
    #[error("invalid fixed-point value")]
    InvalidFixedPoint,
}

/// Domain-neutral text-system interface. Renderers consume the trait so the
/// implementation can be swapped (bitmap → SFNT → Slug) without source
/// changes on the consumer side.
///
/// Bytes of a source that are shaped together, and their bidi level. See
/// [`TextSystem::layout_with_clusters`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextCluster {
    pub bytes: std::ops::Range<usize>,
    pub level: u8,
}

/// The runs and clusters of one styled part, both counted within the part.
pub type PartLayout = (Vec<LayoutRun>, Arc<[TextCluster]>);

/// Implementors must be `Send + Sync + 'static` so the renderer can hold an
/// `Arc<dyn TextSystem>` across threads.
pub trait TextSystem: Send + Sync + 'static {
    /// Revision for caches that depend on font selection or layout. Keep it
    /// stable across reads and issue a fresh revision when a face is added or
    /// replaced, or the effective fallback policy changes. The default `None`
    /// lets callers bypass revision-based caches for implementations that do
    /// not track registry changes.
    fn font_registry_revision(&self) -> Option<FontRegistryRevision> {
        None
    }

    /// Opt in to reuse of geometry built from bitmap layout and rasterization.
    /// The revision must uniquely identify both across systems and change
    /// whenever either output can change, including mutable glyph/atlas data.
    /// A font registry revision alone need not cover raster changes.
    fn bitmap_geometry_revision(&self) -> Option<FontRegistryRevision> {
        None
    }

    /// Resolve a font query to a registered face. Returns `None` if no face
    /// matches. The bitmap path always returns `Some(FontId::BITMAP)` because
    /// it ships exactly one face.
    fn resolve_font(&self, query: &FontQuery) -> Option<FontId>;

    /// Register a font from raw bytes. The bitmap path always returns
    /// [`TextError::InvalidFontBytes`] because it does not parse external
    /// fonts.
    fn register_font_bytes(&self, bytes: Arc<[u8]>, index: u32) -> Result<FontId, TextError>;

    /// Lay out `text` under `spec`, wrapping at `max_width_px` if set.
    /// Returns one [`LayoutRun`] per produced line.
    ///
    /// This is the one-shot composition of [`prepare`](Self::prepare) +
    /// [`wrap`](Self::wrap). Callers that lay the same text out at multiple
    /// widths should instead prepare once and wrap many times (see
    /// [`TextEngine`](crate::TextEngine)) so shaping is not repeated per width.
    fn layout(&self, text: &str, spec: &LayoutSpec, max_width_px: Option<f32>) -> Vec<LayoutRun>;

    /// [`layout`](Self::layout) together with the source clusters of its
    /// glyphs, for a caller that maps glyphs back to the source, as text
    /// selection does.
    ///
    /// The clusters are `None` when every character of the source is its own
    /// left-to-right cluster, which is the default. They are given for text
    /// shaped right to left, and for text with glyphs of the system's fonts:
    /// there a cluster can have several characters and no, one or several
    /// glyphs, and each glyph only names the first of them. The clusters are
    /// in source order and cover the whole source.
    fn layout_with_clusters(
        &self,
        text: &str,
        spec: &LayoutSpec,
        max_width_px: Option<f32>,
    ) -> (Vec<LayoutRun>, Option<std::sync::Arc<[TextCluster]>>) {
        (self.layout(text, spec, max_width_px), None)
    }

    /// Shape each styled part of `source` as a part of it: with the direction
    /// and language that the whole source has there. `parts` are byte ranges
    /// of `source`, cut at grapheme boundaries, and `base` is the spec that
    /// `source` would have as plain text. Nothing is wrapped or ordered across
    /// parts. `None`, the default, when neither plain `source` nor a part is
    /// laid out in clusters: the caller then lays the parts out one by one.
    /// A caller that lays the parts out itself asks first when
    /// [`parts_depend_on_whole`](crate::system_fonts::parts_depend_on_whole),
    /// and otherwise need only ask once one of them came back with clusters.
    fn layout_parts(
        &self,
        source: &str,
        base: &LayoutSpec,
        parts: &[(std::ops::Range<usize>, LayoutSpec)],
    ) -> Option<Vec<PartLayout>> {
        let _ = (source, base, parts);
        None
    }

    /// Perform the **width-invariant** half of layout: shape `text` under
    /// `spec` into glyphs, advances, and vertical line metrics. The result is
    /// reused by [`wrap`](Self::wrap) at every width, so width-dependent layout
    /// never re-shapes.
    ///
    /// The default returns an unshaped passthrough and pairs with the default
    /// [`wrap`](Self::wrap) (which re-lays the retained text out via
    /// [`layout`](Self::layout)). Implementations that want genuine cross-width
    /// caching override **both** `prepare` and `wrap`.
    fn prepare(&self, text: &str, spec: &LayoutSpec) -> ShapedText {
        ShapedText::unshaped(text, spec)
    }

    /// Perform the **width-dependent** half of layout: line-break and position
    /// the already-[`prepare`](Self::prepare)d glyphs at `max_width_px`,
    /// returning one [`LayoutRun`] per produced line. Never re-shapes.
    ///
    /// The default falls back to a full [`layout`](Self::layout) of the
    /// retained source text — correct, but not cached. There is no recursion:
    /// `layout` is an independently-implemented method, not a wrapper around
    /// `wrap`. Implementations overriding `prepare` must also override `wrap`
    /// to consume the prepared glyphs.
    fn wrap(&self, shaped: &ShapedText, max_width_px: Option<f32>) -> Vec<LayoutRun> {
        self.layout(&shaped.text, &shaped.spec, max_width_px)
    }

    /// Rasterize the glyph identified by `key` to a CPU-side [`GlyphImage`].
    fn rasterize(&self, key: GlyphCacheKey) -> Result<GlyphImage, TextError>;

    /// Resolve the vector outline for `key`. The compatibility default returns
    /// [`TextError::UnsupportedOutline`] so existing/custom implementors do not
    /// break merely by omitting outline support; raster-only systems (the
    /// bitmap path) keep this default. #62 routes this generically and #67
    /// implements it for SFNT.
    fn glyph_outline(&self, key: &OutlineKey) -> Result<GlyphOutline, TextError> {
        let _ = key;
        Err(TextError::UnsupportedOutline)
    }

    /// Borrow the decoded [`SfntFace`] backing `font_id`, if this
    /// implementation has one registered for it. The compatibility default
    /// returns `None` — raster-only implementations (the bitmap path) have no
    /// SFNT face to expose. [`CompositeTextSystem`](crate::CompositeTextSystem)
    /// overrides this so a `&dyn TextSystem` caller (a renderer's component
    /// call site, #171 Part B.2) can obtain a concrete face to drive
    /// `mikui-vector`'s SFNT-to-Slug extraction bridge without downcasting.
    fn sfnt_face(&self, font_id: FontId) -> Option<&SfntFace> {
        let _ = font_id;
        None
    }

    /// Draw characters that no registered face has with fonts of the system.
    /// The first provider attached stays; does nothing by default.
    fn attach_system_fonts(&self, provider: Arc<dyn SystemFonts>) {
        let _ = provider;
    }

    /// The application's language (BCP 47), or `None` for the system's. It
    /// picks the shapes of Chinese characters in system fonts, unless the
    /// text's own characters name a language. Does nothing by default.
    fn set_language(&self, language: Option<&str>) {
        let _ = language;
    }

    /// Replace what is told of a character that no font can draw. By default
    /// it is printed to standard error. Development builds only.
    fn set_missing_glyph_hook(&self, hook: MissingGlyphHook) {
        let _ = hook;
    }

    /// Byte offsets at which `paragraph` may break, as the system says for
    /// scripts written without spaces. For a caller that wraps by itself;
    /// none by default.
    fn system_line_breaks(&self, paragraph: &str) -> Arc<Vec<usize>> {
        let _ = paragraph;
        Arc::default()
    }

    /// Whether layout may take `face` for what a text in `primary` lacks. Its
    /// runs stand on the lines of `primary`.
    fn is_fallback_of(&self, face: FontId, primary: FontId) -> bool {
        let _ = primary;
        self.is_system_face(face)
    }

    /// Whether `font_id` is a face of the system, which has outlines or
    /// pictures but no [`SfntFace`].
    fn is_system_face(&self, font_id: FontId) -> bool {
        let _ = font_id;
        false
    }

    /// Whether fonts of the system are attached.
    fn has_system_fonts(&self) -> bool {
        false
    }

    /// The picture of a [`GlyphFormat::ColorBitmap`] glyph of a system face,
    /// made for `size_px` pixels per em.
    fn system_picture(&self, font_id: FontId, glyph: u32, size_px: u32) -> Option<SystemPicture> {
        let _ = (font_id, glyph, size_px);
        None
    }

    /// The layouts this system keeps between frames, if it keeps any.
    #[doc(hidden)]
    fn layout_store(&self) -> Option<&Arc<crate::LayoutStore>> {
        None
    }

    /// List the human-readable family names this implementation exposes.
    fn families(&self) -> Vec<String>;
}
