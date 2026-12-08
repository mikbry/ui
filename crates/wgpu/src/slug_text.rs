//! Renderer-side glue (#67, extended #171 Part B.2): turn an outline
//! (`TextRenderClass::Slug`) [`LayoutRun`] into placed GPU glyphs for the #66
//! Slug lane, and expand a component's [`Primitive::Text`] into Slug + bitmap
//! primitives when a Slug-registered face is selected.
//!
//! This is the seam between the text system and the GPU: `mikui-text` produces
//! resolved outlines (font units, y-up) and `mikui-vector2d` encodes them into
//! size-independent Slug blobs; [`place_slug_run`] places each glyph at its
//! screen-pixel pen position and hands the renderer a [`PlacedSlugGlyph`] it
//! can push into a [`Scene`](crate::Scene) as a
//! [`Primitive::SlugGlyph`]. The font-unit→pixel
//! scale and the y-up→y-down flip are applied downstream by
//! `mikui-vector2d-wgpu`'s packing — this function only computes the pen origin
//! and the per-unit scale.
//!
//! [`expand_slug_text`] is #171 Part B.2's component call site: it is the
//! function a wgpu render pass drives to route `mikui-core`/`mikui-wgpu`
//! component text (every widget that renders text lowers to a
//! [`Primitive::Text`] — there is exactly one text-bearing primitive kind in
//! this renderer, so this one seam covers Button/Card/Label/Heading/whatever
//! the widget set exposes without touching how any of them are authored)
//! through the Slug lane instead of the bitmap lane.
//!
//! `mikui-text` never names a WGPU type (it emits outlines, not primitives); the
//! conversion lives here, in the renderer crate, under the `slug` feature.

use mikui_text::{
    Affine2Fixed, FontId, HintingMode, LayoutRun, LayoutSpec, OutlineKey, TextRenderClass,
    TextSystem, VariationSettings,
};
use mikui_vector2d::{extract_slug_glyph, glyph_outline_to_path, SlugBlobCache, SlugGlyphKey};
use mikui_vector2d_wgpu::PlacedSlugGlyph;

use crate::tessellation::map_align;
use crate::types::{
    Color, Point, Primitive, Rect, Size, Text, TextAlign, TextSelection, TextStyle,
};

/// One glyph within a Slug-class run whose extraction into a
/// [`PlacedSlugGlyph`] failed — the SFNT-to-Slug bridge
/// (`mikui_vector2d::TextExtractionError`) named a composite glyph, a
/// non-quadratic curve, or missing outline data. The caller degrades this
/// specific glyph to the bitmap lane (#171 Part B.2's fallible per-glyph
/// fallback); every other glyph in the run still renders through Slug.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BitmapFallbackGlyph {
    /// Index into the source text's `chars()` (the run's
    /// [`LayoutGlyph::cluster`](mikui_text::LayoutGlyph::cluster)) — recovers
    /// the character to rasterize through the bitmap lane. Consulted only
    /// when `fallback_char` is `None`: a synthesized glyph with no
    /// corresponding source-text position (e.g. one of #182's ellipsis
    /// dots) carries an out-of-range sentinel here instead of a real index,
    /// since `fallback_char` already names its literal character directly.
    pub cluster: u32,
    /// The literal character to rasterize, copied from the run glyph's
    /// [`LayoutGlyph::fallback_char`](mikui_text::LayoutGlyph::fallback_char)
    /// when it is `Some` — a layout-synthesized glyph (an ellipsis) names
    /// its own character here because `cluster` does not index one. `None`
    /// for an ordinary glyph, whose character the caller recovers from
    /// `cluster` instead.
    pub fallback_char: Option<char>,
    /// Pen x-position of the glyph cell, already offset by the caller's
    /// `box_origin_px` and the run's origin — the same absolute coordinate
    /// frame as [`PlacedSlugGlyph::origin_px`].
    ///
    /// Fifth follow-up review: this struct no longer carries a
    /// pre-resolved `color` — the caller (`expand_text_primitive`) only
    /// resolves whether this glyph's *logical* position is selected at
    /// all (`Text::selection_position_matches`), attaching a translated
    /// `TextSelection` to the narrowed primitive rather than a flat
    /// color. The actual per-pixel color is resolved later, downstream,
    /// by `tessellation::tessellate_text`'s own per-output-pixel clip
    /// against this glyph's *actual* bitmap-rendered cell (`pen_x_px`
    /// plus the bitmap lane's own fixed advance, not the SFNT advance
    /// `place_slug_run_with` tried to place it at) — resolving a flat
    /// color here, against the wrong cell, was the root cause this round
    /// fixed.
    pub pen_x_px: f32,
}

/// Output of [`place_slug_run`]: successfully placed Slug glyphs, plus any
/// glyph that failed extraction and must fall back to the bitmap lane.
/// Empty on a non-Slug run (see [`place_slug_run`]).
#[derive(Debug, Clone, Default)]
pub struct SlugRunResult {
    pub glyphs: Vec<PlacedSlugGlyph>,
    pub bitmap_fallback: Vec<BitmapFallbackGlyph>,
}

/// Convert a Slug-lane [`LayoutRun`] into placed GPU glyphs, resolving each
/// glyph's outline through `text_system` and encoding it through `cache`.
/// Returns [`SlugRunResult::default`] (both lists empty) for a non-Slug run.
///
/// `box_origin_px` is the screen-space (y-down) top-left of the text box the run
/// was laid out against; the run's own `origin_x_px` / `line_y_baseline_px` and
/// each glyph's offsets are added to place the glyph's font-unit origin (the pen
/// point on the baseline).
///
/// Each glyph is extracted through [`extract_slug_glyph`] (#171 Part B.2
/// consuming #169/#170's Part B.1 bridge) when `text_system` exposes a
/// concrete [`SfntFace`](mikui_text::SfntFace) for `run.font_id` via
/// [`TextSystem::sfnt_face`] — the bridge checks `cache` **before** decoding,
/// so a warm cache never re-decodes or re-encodes. A `TextExtractionError`
/// (composite glyph, non-quadratic curve, or missing outline data) routes the
/// glyph into [`SlugRunResult::bitmap_fallback`] instead of being dropped.
///
/// When `text_system` has no concrete `SfntFace` to offer (a generic
/// outline-only implementer, e.g. a test mock), extraction falls back to the
/// pre-#171 generic path through [`TextSystem::glyph_outline`] +
/// [`SlugBlobCache::encode_with_units_per_em`]; a failure there has no typed
/// reason to fall back by, so it is silently skipped exactly as before #171
/// (this is also where a glyph with no outline at all — e.g. one routed here
/// by mistake — lands).
///
/// Each placed glyph's `cap_height_px` is set from `run.font_size_px` (this
/// codebase doesn't parse the SFNT `OS/2.sCapHeight` table, so nominal font
/// size is the documented proxy metric) and `origin_px` is left **unsnapped**
/// — #157 Phase 3's small-text baseline snap is applied downstream in
/// `mikui-vector2d-wgpu`'s `pack`, where the frame's fresh `device_pixel_ratio`
/// is available every render (Codex round 1 of the Phase 3 PR review
/// correctly rejected an earlier revision that baked a caller-supplied DPR in
/// here, at scene-construction time, before the real per-frame DPR is known
/// and with no re-snap on a DPI change).
pub fn place_slug_run(
    text_system: &dyn TextSystem,
    cache: &mut SlugBlobCache,
    run: &LayoutRun,
    box_origin_px: [f32; 2],
    color: Color,
) -> SlugRunResult {
    place_slug_run_with(text_system, cache, run, box_origin_px, |_glyph| color)
}

/// [`place_slug_run`], generalized to a per-glyph `color_for` (#504 review)
/// instead of one flat [`Color`] for the whole run — `expand_text_primitive`
/// is the one caller that needs this, to recolor just the glyphs a
/// [`Text::selection`] range covers without a second, independently-laid-out
/// run (see that field's own doc for why). [`place_slug_run`] itself stays a
/// thin, signature-unchanged wrapper so the one other direct caller of this
/// public API (`examples/text`) keeps compiling unchanged.
fn place_slug_run_with(
    text_system: &dyn TextSystem,
    cache: &mut SlugBlobCache,
    run: &LayoutRun,
    box_origin_px: [f32; 2],
    color_for: impl Fn(&mikui_text::LayoutGlyph) -> Color,
) -> SlugRunResult {
    if run.render_class != TextRenderClass::Slug {
        return SlugRunResult::default();
    }
    let mut result = SlugRunResult::default();
    let sfnt_face = text_system.sfnt_face(run.font_id);

    for glyph in &run.glyphs {
        let color = color_for(glyph);
        let rgba = [color.r, color.g, color.b, color.a];
        let blob_key = SlugGlyphKey::from_run(run, glyph.glyph_id, Affine2Fixed::IDENTITY);
        // Pen origin in screen space: the glyph's font-unit (0, 0) maps to the
        // baseline point at the glyph's advance position. The adapter applies
        // `bounds * scale` and the y-flip from here.
        let pen_x = box_origin_px[0] + run.origin_x_px + glyph.x_px + glyph.x_offset_px;
        let baseline_y = box_origin_px[1] + run.line_y_baseline_px - glyph.y_offset_px;

        let extracted = match sfnt_face {
            Some(face) => extract_slug_glyph(cache, blob_key, face)
                .ok()
                .map(|blob| (blob, face.units_per_em() as f32)),
            None => {
                let key = OutlineKey {
                    font_id: run.font_id,
                    font_generation: run.font_generation,
                    glyph_id: glyph.glyph_id,
                    variations: run.variations.clone(),
                    synthesis_flags: run.synthesis_flags,
                    transform: Affine2Fixed::IDENTITY,
                };
                text_system.glyph_outline(&key).ok().and_then(|outline| {
                    let units_per_em = outline.units_per_em.max(1) as f32;
                    let path = glyph_outline_to_path(&outline);
                    cache
                        .encode_with_units_per_em(blob_key, &path, units_per_em)
                        .ok()
                        .map(|blob| (blob, units_per_em))
                })
            }
        };

        match extracted {
            Some((blob, units_per_em)) => {
                result.glyphs.push(PlacedSlugGlyph {
                    blob,
                    origin_px: [pen_x, baseline_y],
                    scale_px_per_unit: run.font_size_px / units_per_em,
                    color: rgba,
                    cap_height_px: run.font_size_px,
                });
            }
            // `sfnt_face` was `Some` but extraction failed with a typed
            // `TextExtractionError`: degrade this one glyph to the bitmap lane
            // (#171 acceptance: fallible per-glyph fallback) instead of
            // dropping it. The `sfnt_face.is_none()` generic path has no typed
            // failure reason to distinguish "no outline" from "extraction
            // failed", so it stays silent-skip, matching pre-#171 behavior.
            None if sfnt_face.is_some() => {
                result.bitmap_fallback.push(BitmapFallbackGlyph {
                    cluster: glyph.cluster,
                    fallback_char: glyph.fallback_char,
                    pen_x_px: pen_x,
                });
            }
            None => {}
        }
    }
    result
}

/// Rewrite `primitives`, expanding any [`Primitive::Text`] that resolves (laid
/// out under `slug_font_id`) into at least one [`TextRenderClass::Slug`] run
/// into [`Primitive::SlugGlyph`]s — #171 Part B.2's component call site: every
/// `mikui-core`/`mikui-wgpu` widget that renders text lowers to a
/// [`Primitive::Text`], so this single seam covers the whole widget set
/// without touching how any component is authored.
///
/// Both the bitmap-lane's own [`TextRenderClass::Bitmap`] runs (e.g. #67's
/// layout-time character fallback for a glyph `slug_font_id`'s face doesn't
/// map) and any per-glyph extraction failure (see [`place_slug_run`]) degrade
/// to a narrowed [`Primitive::Text`] positioned at the failing run/glyph's pen
/// position — the widget as a whole still renders, with no user-facing
/// failure.
///
/// A [`Primitive::Text`] that lays out under `slug_font_id` with **no** Slug
/// run at all (no SFNT face registered for `slug_font_id`, or every character
/// routes to the bitmap fallback) is pushed through **unchanged** — this
/// keeps the no-Slug-font-registered path byte-identical to the pre-#171
/// bitmap-only renderer (#171 acceptance: "bitmap path is the unconditional
/// fallback"). Non-`Text` primitives always pass through unchanged.
///
/// `slug_font_id` is itself optional (#441 review follow-up): a caller with
/// only a bold/medium face registered and no regular one must still be able
/// to route *that* weight's text through Slug, rather than the whole
/// expansion being gated on the regular face specifically. A run whose
/// resolved weight has no face at all (every one of `slug_font_id`/
/// `slug_font_id_bold`/`slug_font_id_medium` applicable to it is `None`)
/// falls through to the same unchanged-primitive path as the classic
/// no-font-registered case above.
pub fn expand_slug_text(
    primitives: &[Primitive],
    slug_font_id: Option<FontId>,
    slug_font_id_bold: Option<FontId>,
    slug_font_id_medium: Option<FontId>,
    text_system: &dyn TextSystem,
    cache: &mut SlugBlobCache,
) -> Vec<Primitive> {
    let mut out = Vec::with_capacity(primitives.len());
    for primitive in primitives {
        match primitive {
            Primitive::Text(text) => {
                out.extend(expand_text_primitive(
                    text,
                    slug_font_id,
                    slug_font_id_bold,
                    slug_font_id_medium,
                    text_system,
                    cache,
                ));
            }
            other => out.push(other.clone()),
        }
    }
    out
}

fn expand_text_primitive(
    text: &Text,
    slug_font_id: Option<FontId>,
    slug_font_id_bold: Option<FontId>,
    slug_font_id_medium: Option<FontId>,
    text_system: &dyn TextSystem,
    cache: &mut SlugBlobCache,
) -> Vec<Primitive> {
    if text.content.is_empty() {
        return vec![Primitive::Text(text.clone())];
    }

    // #434/#440: a run that resolved to `FontWeight::Bold`/`Medium` (Bold
    // via a `font-semibold`/`font-bold` class; Medium via a themed
    // `Button` label's own fixed weight, or — since #440 — a generic
    // `Text` node's own `font-medium` class) routes to the renderer's
    // registered face for that weight, falling back to the regular
    // `slug_font_id` when that weight's face isn't registered — the same
    // no-op-when-absent contract `slug_font_id` itself already has against
    // an unregistered font.
    //
    // #441 review follow-up: this must mirror `WgpuLeafMeasure::
    // measure_text_inner`'s own resolution exactly, including the case
    // where `slug_font_id` (regular) itself is `None` — a bold/medium-only
    // configuration still routes that weight's text through Slug here, so
    // the paint path can't fall back to the (wider) bitmap lane for a run
    // `measure_text_inner` already measured against Slug's (narrower)
    // metrics. Only a weight with *no* applicable face at all bails to the
    // unchanged-primitive/bitmap path below.
    let font_id = match text.style.weight {
        crate::types::FontWeight::Bold => slug_font_id_bold.or(slug_font_id),
        crate::types::FontWeight::Medium => slug_font_id_medium.or(slug_font_id),
        crate::types::FontWeight::Regular => slug_font_id,
    };
    let Some(font_id) = font_id else {
        return vec![Primitive::Text(text.clone())];
    };

    let line_height = text.style.line_height_px.max(1.0);
    let max_lines = ((text.rect.size.height / line_height).floor() as usize).max(1);

    let spec = LayoutSpec {
        font_id,
        font_generation: 0,
        font_size_px: text.style.font_size_px,
        line_height_px: line_height,
        align: map_align(text.style.align),
        max_lines: Some(max_lines),
        hinting: HintingMode::None,
        variations: VariationSettings::empty(),
        synthesis_flags: 0,
    };
    let runs = text_system.layout(&text.content, &spec, Some(text.rect.size.width));

    if !runs
        .iter()
        .any(|run| run.render_class == TextRenderClass::Slug)
    {
        return vec![Primitive::Text(text.clone())];
    }

    // The provider now honors `max_width_px` (#182): given `max_lines: Some(1)`
    // above, it ellipsizes an overflowing line to fit rather than overflowing
    // — so most single-line overflow now renders through Slug with a `…`/`...`
    // tail instead of bailing here. This check remains a safety net for the
    // case the provider itself can't shrink into: a box narrower than even
    // the ellipsis glyph(s) alone.
    let total_width = runs
        .iter()
        .filter_map(|run| {
            run.glyphs
                .last()
                .map(|g| run.origin_x_px + g.x_px + g.x_advance_px)
        })
        .fold(0.0_f32, f32::max);
    if total_width > text.rect.size.width {
        return vec![Primitive::Text(text.clone())];
    }

    // The bitmap glyph cell's natural height at this font size — every
    // synthesized bitmap-fallback primitive below uses this as its
    // `line_height_px` so `BitmapTextSystem`'s own vertical centering
    // (`(line_height - glyph_height) / 2`, see `bitmap.rs::wrap`) collapses to
    // zero. Using the *original* `text.style.line_height_px` here instead
    // would double-apply a vertical offset on top of the baseline placement
    // below.
    let bmp_height =
        mikui_text::GLYPH_CELL_HEIGHT_PX * mikui_text::bitmap_scale(text.style.font_size_px);

    // #504 follow-up review: computed once across *every* run in this
    // line, not per run — the ellipsis can land in its own run, separate
    // from the real glyphs that precede it (e.g. the last kept character
    // before truncation is itself bitmap-class), so a per-run boundary
    // would see that run as having no real glyph and wrongly default to
    // `0`. Shared by both branches below, so an ellipsis glyph degrading
    // through *either* the per-glyph extraction-failure path (Slug
    // branch) or the whole-run bitmap path (the `else` branch) resolves
    // its own selection coverage against the same boundary — see
    // `Text::glyph_is_selected`'s own doc for what this means and why a
    // synthesized glyph's `cluster` can't be compared against `range`
    // directly.
    //
    // Third follow-up review: when truncation leaves *no* real glyph at
    // all (the field is narrow enough that even the first kept character
    // after the ellipsis doesn't fit), `run_truncation_boundary` returns
    // `None` rather than a wrong line-local `0` — this lane's own
    // `glyph.cluster` already indexes `text.content` directly (unlike the
    // bitmap lane's, which is line-local and translates via its own
    // `leading_ws_chars` — see `tessellation::tessellate_text`), so `0`
    // would ignore any leading whitespace `wrap_paragraph_by_width`
    // stripped before laying out the line at all, wrongly recoloring the
    // ellipsis for a selection covering only that stripped whitespace and
    // wrongly leaving it plain for a selection that starts right after it.
    let leading_ws_chars = text
        .content
        .chars()
        .take_while(|c| c.is_whitespace())
        .count() as u32;
    let truncation_boundary =
        crate::types::run_truncation_boundary(runs.iter().flat_map(|run| run.glyphs.iter()))
            .unwrap_or(leading_ws_chars);

    let chars: Vec<char> = text.content.chars().collect();
    let mut out = Vec::new();
    for run in &runs {
        // Every run in this line — Slug or Bitmap class — shares the same
        // `line_y_baseline_px` (`SfntProvider` stamps it uniformly), so this
        // is the correct "top of the bitmap cell" position regardless of
        // which run triggered the fallback. No `.max(0.0)`: at a tight
        // `line_height` (CSS's negative half-leading — #532) the shared
        // baseline sits *above* a flat-ascent placement, and `place_slug_run`
        // below follows that unclamped, so clamping only the bitmap cell's
        // top here would decouple the two render classes' vertical
        // placement within the same line whenever that triggers.
        let origin_y = text.rect.origin.y + (run.line_y_baseline_px - bmp_height);
        if run.render_class == TextRenderClass::Slug {
            // #504 review: per-glyph, not `text.style.color` flat for the
            // whole run — resolves `text.selection` against each glyph's
            // own `cluster`. Unlike the bitmap lane's own `tessellate_text`
            // (which must translate its line-local `cluster` back to a
            // `text.content`-char index first — see that function's own
            // doc), this composite/Slug provider's `cluster` already *is*
            // that index (see `TextSelection::range`'s own doc), so no
            // translation is needed here.
            let result = place_slug_run_with(
                text_system,
                cache,
                run,
                [text.rect.origin.x, text.rect.origin.y],
                |glyph| {
                    let is_synthesized = glyph.fallback_char.is_some();
                    text.glyph_color(
                        glyph.cluster,
                        is_synthesized,
                        crate::types::synthesized_cell(
                            is_synthesized,
                            text.rect.origin.x,
                            run.origin_x_px,
                            glyph,
                        ),
                        truncation_boundary,
                    )
                },
            );
            out.extend(result.glyphs.into_iter().map(Primitive::SlugGlyph));
            for fallback in result.bitmap_fallback {
                // Prefer the glyph's own literal character — set for a
                // layout-synthesized glyph (an ellipsis) whose `cluster`
                // does not index the source text at all. Only fall back to
                // the cluster-indexed lookup for an ordinary glyph (e.g. an
                // emoji outline that failed to extract), where `cluster`
                // does name the real character to draw.
                let ch = fallback
                    .fallback_char
                    .or_else(|| chars.get(fallback.cluster as usize).copied());
                if let Some(ch) = ch {
                    // Fifth follow-up review: this glyph's own real
                    // painted cell comes from the bitmap lane's own fixed
                    // advance, not the SFNT one `place_slug_run_with`
                    // measured it against — extraction failed precisely
                    // because the SFNT outline couldn't become a Slug
                    // blob, so a flat color resolved against that SFNT
                    // cell can recolor past the real highlight (reported:
                    // Lato "í" inside "íx", selecting only "í" produces a
                    // highlight quad narrower than "í"'s own bitmap cell).
                    // Only the char-index question is resolved here; a
                    // narrowed, translated `TextSelection` (carrying the
                    // same real `highlight_x`) is attached instead of a
                    // flat color, deferring the pixel question to this
                    // primitive's own recursive `tessellate_text` pass,
                    // which clips per output pixel against its own real
                    // painted geometry (see `TextSelection::highlight_x`'s
                    // own doc).
                    let is_synthesized = fallback.fallback_char.is_some();
                    let selected = text.selection_position_matches(
                        fallback.cluster,
                        is_synthesized,
                        truncation_boundary,
                    );
                    let selection = selected.then(|| {
                        let parent = text.selection.as_ref().expect(
                            "selection_position_matches only returns true when selection is Some",
                        );
                        TextSelection {
                            range: 0..1,
                            color: parent.color,
                            highlight_x: parent.highlight_x.clone(),
                        }
                    });
                    out.push(bitmap_text_primitive(
                        text,
                        fallback.pen_x_px,
                        origin_y,
                        bmp_height,
                        ch.to_string(),
                        text.style.color,
                        selection,
                    ));
                }
            }
        } else {
            // A run the composite router itself routed to bitmap (e.g. #67's
            // layout-time character fallback for an emoji the SFNT face
            // doesn't map, or #182's synthesized ellipsis dots when the face
            // maps neither '…' nor '.') — rebuild the text to draw from each
            // glyph's own `glyph_id`, not from `cluster`. `SfntProvider::
            // classify` always sets a bitmap-class glyph's `glyph_id` to
            // `normalize_bitmap_char` of the character it represents, so
            // recovering a `char` from it is exact for a genuine fallback
            // character (where it matches the source text) and, crucially,
            // also correct for a synthesized ellipsis glyph — whose
            // `cluster` is an out-of-range sentinel precisely because it has
            // no corresponding position in the source text at all.
            // Reconstructing from `chars[cluster]` instead would have
            // silently drawn whichever real character happened to sit at a
            // neighboring cluster in place of a dot.
            //
            // #504 follow-up review: also translates `text.selection` into
            // this fresh span's own local char-index space — e.g. "M中"
            // with an SFNT face mapping only "M": "中" lands here (an
            // ordinary, non-synthesized glyph, since `SfntProvider::
            // classify` only sets `fallback_char` for a synthesized
            // ellipsis, never for a genuine unmapped character — see that
            // method's own doc), and without this it always painted
            // `text.style.color` flat, regardless of selection.
            let (span, selection) =
                bitmap_fallback_span_with_selection(text, &run.glyphs, truncation_boundary);
            if !span.is_empty() {
                out.push(bitmap_text_primitive(
                    text,
                    text.rect.origin.x + run.origin_x_px,
                    origin_y,
                    bmp_height,
                    span,
                    text.style.color,
                    selection,
                ));
            }
        }
    }
    out
}

/// Each glyph's own literal character, alongside its local index within
/// the span [`bitmap_fallback_span`]/[`bitmap_fallback_span_with_selection`]
/// build from `glyphs` — shared so both stay in lockstep on which glyphs
/// actually contribute a char (a glyph whose `glyph_id` isn't a valid
/// `char` and has no `fallback_char` contributes none, so it must not
/// consume a local index either).
fn bitmap_fallback_chars(
    glyphs: &[mikui_text::LayoutGlyph],
) -> impl Iterator<Item = (u32, char, &mikui_text::LayoutGlyph)> + '_ {
    glyphs
        .iter()
        .filter_map(|g| {
            g.fallback_char
                .or_else(|| char::from_u32(g.glyph_id))
                .map(|ch| (ch, g))
        })
        .enumerate()
        .map(|(i, (ch, g))| (i as u32, ch, g))
}

/// Reconstruct the literal text a Bitmap-class run's glyphs represent from
/// each glyph's own identity, not from `cluster`/the source text. A
/// synthesized glyph (an ellipsis) names its character directly via
/// `fallback_char`; an ordinary glyph has none, so its character is instead
/// recovered from `glyph_id`, which `SfntProvider::classify` always sets to
/// `normalize_bitmap_char` of the character it stands for — exact for a
/// genuine per-character fallback, where it matches the source text 1:1.
/// Test-only (#504 follow-up review): production code now always needs
/// the selection translation too, via
/// [`bitmap_fallback_span_with_selection`], but this stays as the direct,
/// selection-agnostic regression check for the identity-reconstruction
/// behavior on its own.
#[cfg(test)]
fn bitmap_fallback_span(glyphs: &[mikui_text::LayoutGlyph]) -> String {
    bitmap_fallback_chars(glyphs).map(|(_, ch, _)| ch).collect()
}

/// [`bitmap_fallback_span`], plus translating `text.selection` into this
/// fresh span's own local char-index space (#504 follow-up review) via
/// [`Text::selection_position_matches`] — `glyphs`' own left-to-right order is
/// preserved 1:1 into `span`'s own char positions, so the selected subset
/// (if any) is still exactly one contiguous sub-range: `range` itself is
/// contiguous, and this run's glyphs appear in the same left-to-right
/// order as the source text they came from, so recoloring can only ever
/// cover a prefix, a suffix, a middle span, or the whole thing — never a
/// scattered subset a single `TextSelection` couldn't express.
fn bitmap_fallback_span_with_selection(
    text: &Text,
    glyphs: &[mikui_text::LayoutGlyph],
    truncation_boundary: u32,
) -> (String, Option<TextSelection>) {
    let mut span = String::new();
    let mut selected_start: Option<u32> = None;
    let mut selected_end: u32 = 0;
    for (local_index, ch, glyph) in bitmap_fallback_chars(glyphs) {
        span.push(ch);
        let is_synthesized = glyph.fallback_char.is_some();
        // Fifth follow-up review: only the char-index half is resolved
        // here — the pixel question is deferred to this narrowed
        // primitive's own recursive `tessellation::tessellate_text` pass,
        // which clips per output pixel against `TextSelection::
        // highlight_x` rather than per whole glyph (see that field's own
        // doc for why: a bitmap-rendered glyph's own cell can be wider
        // than this run's own glyph advance, the same class of mismatch
        // the per-glyph Slug-fallback path has).
        if text.selection_position_matches(glyph.cluster, is_synthesized, truncation_boundary) {
            selected_start.get_or_insert(local_index);
            selected_end = local_index + 1;
        }
    }
    let selection = selected_start.map(|start| {
        let parent = text
            .selection
            .as_ref()
            .expect("glyph_is_selected only returns true when selection is Some");
        TextSelection {
            range: start..selected_end,
            color: parent.color,
            // Fourth follow-up review: the real highlight quad's own pixel
            // span is unaffected by narrowing `range` into this span's own
            // local char-index space above — it's the same real quad
            // either way, so it's copied through unchanged.
            highlight_x: parent.highlight_x.clone(),
        }
    });
    (span, selection)
}

/// Build a narrowed, `Start`-aligned bitmap [`Primitive::Text`] at
/// `(origin_x_px, origin_y_px)` (already-resolved absolute positions, so no
/// re-alignment should happen) with `content`, reusing `text`'s font size and
/// color but overriding `line_height_px` — see the `bmp_height` doc comment
/// at the call site for why this must be the bitmap glyph cell's own height,
/// not the original primitive's line height.
fn bitmap_text_primitive(
    text: &Text,
    origin_x_px: f32,
    origin_y_px: f32,
    line_height_px: f32,
    content: String,
    color: Color,
    selection: Option<TextSelection>,
) -> Primitive {
    let width = (text.rect.width_end() - origin_x_px).max(1.0);
    let line_height_px = line_height_px.max(1.0);
    Primitive::Text(Text {
        rect: Rect::new(
            Point::new(origin_x_px, origin_y_px),
            Size::new(width, line_height_px),
        ),
        content,
        style: TextStyle {
            align: TextAlign::Start,
            line_height_px,
            color,
            ..text.style
        },
        // #504 follow-up review: this narrows a Slug run's own
        // bitmap-fallback span (a per-glyph SFNT-extraction failure, or a
        // whole run the composite router itself routed to bitmap) into a
        // brand-new, independent `content` string that no longer shares
        // `text`'s own cluster numbering — `color`/`selection` are each
        // caller's own already-translated resolution against *this*
        // narrowed string's local index space (see
        // `bitmap_fallback_span_with_selection`'s own doc for the
        // multi-glyph case, and this function's call sites for the
        // single-glyph one), not `text`'s own `style.color`/`selection`
        // reused as-is via `..text.style`.
        selection,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_text::{
        normalize_bitmap_char, CompositeTextSystem, FontQuery, GlyphCacheKey, GlyphFormat,
        GlyphImage, LayoutGlyph, LayoutSpec, SfntFace, TextError,
    };
    use mikui_vector2d::SlugConfig;

    const ABEL: &[u8] = include_bytes!("../../text/tests/fixtures/abel/Abel-Regular.ttf");

    /// Register Abel as a Slug-routed face and lay out a single-glyph "M" run
    /// at `font_size_px`.
    fn registered_run(font_size_px: f32) -> (CompositeTextSystem, LayoutRun) {
        let mut sys = CompositeTextSystem::new();
        let id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .expect("Abel registers");
        let spec = LayoutSpec {
            font_id: id,
            font_size_px,
            ..Default::default()
        };
        let runs = sys.layout("M", &spec, None);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].render_class, TextRenderClass::Slug);
        (sys, runs.into_iter().next().unwrap())
    }

    fn place(
        sys: &CompositeTextSystem,
        cache: &mut SlugBlobCache,
        run: &LayoutRun,
        box_origin_y: f32,
    ) -> PlacedSlugGlyph {
        let result = place_slug_run(
            sys,
            cache,
            run,
            [0.0, box_origin_y],
            Color::rgb(1.0, 1.0, 1.0),
        );
        assert!(
            result.bitmap_fallback.is_empty(),
            "M must extract cleanly on Abel"
        );
        assert_eq!(result.glyphs.len(), 1, "M is a single drawable Slug glyph");
        result.glyphs.into_iter().next().unwrap()
    }

    #[test]
    fn cap_height_px_reflects_the_run_font_size() {
        // #157 Phase 3: `place_slug_run` no longer snaps the baseline itself
        // (that moved to `mikui-vector2d-wgpu::pack`, where the frame's fresh
        // `device_pixel_ratio` is available) — it only tags each placed
        // glyph with the cap-height proxy the adapter gates on.
        let (sys, run) = registered_run(12.0);
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let glyph = place(&sys, &mut cache, &run, 10.3);
        assert_eq!(glyph.cap_height_px, 12.0);
    }

    #[test]
    fn origin_px_is_never_snapped_here_regardless_of_font_size() {
        // Snapping now happens downstream in `pack`, using a fresh
        // per-frame `device_pixel_ratio` this function never sees. Every
        // sub-pixel offset must pass straight through unchanged, for both
        // small (12px) and large (48px, matching the "Mag" demo) text — this
        // is what makes the fix immune to the staleness Codex round 1
        // flagged (a caller-supplied DPR baked in before the real one is
        // known, and never re-applied on a DPI change).
        for font_size_px in [12.0f32, 48.0] {
            let (sys, run) = registered_run(font_size_px);
            let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
            let mut values = Vec::with_capacity(50);
            for i in 0..50 {
                let box_origin_y = i as f32 * 0.01;
                values.push(place(&sys, &mut cache, &run, box_origin_y).origin_px[1]);
            }
            let mut distinct = values.clone();
            distinct.dedup();
            assert_eq!(
                distinct.len(),
                values.len(),
                "font_size_px {font_size_px}: origin_px must pass every sub-pixel \
                 offset through unchanged, got {} distinct of {}",
                distinct.len(),
                values.len()
            );
        }
    }

    #[test]
    fn extraction_reuses_the_warm_cache_without_redecoding() {
        // #171 acceptance: "cache-hit path preserved (no per-render
        // extractions when the cache is warm)". `extract_slug_glyph` checks
        // `cache` before ever touching `SfntFace`, so a second call for the
        // same run must register as a cache hit, not a second miss.
        let (sys, run) = registered_run(16.0);
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let _ = place(&sys, &mut cache, &run, 0.0);
        assert_eq!(cache.misses(), 1);
        assert_eq!(cache.hits(), 0);
        let _ = place(&sys, &mut cache, &run, 0.0);
        assert_eq!(cache.misses(), 1, "second placement must not re-decode");
        assert_eq!(cache.hits(), 1);
    }

    #[test]
    fn a_glyph_id_extraction_failure_degrades_to_bitmap_fallback_not_a_dropped_glyph() {
        // Force a typed `TextExtractionError` deterministically (an
        // out-of-`u16`-range glyph id, exactly like
        // `mikui-vector2d`'s own `sfnt_bridge` test suite) rather than relying
        // on an exotic composite-glyph fixture. Before #171 this glyph was
        // silently dropped (`continue`); it must now surface as a bitmap
        // fallback candidate instead.
        let (sys, mut run) = registered_run(16.0);
        run.glyphs[0].glyph_id = u16::MAX as u32 + 1;
        run.glyphs[0].cluster = 0;
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let result = place_slug_run(
            &sys,
            &mut cache,
            &run,
            [0.0, 0.0],
            Color::rgb(1.0, 1.0, 1.0),
        );
        assert!(
            result.glyphs.is_empty(),
            "the bogus glyph must not draw as Slug"
        );
        assert_eq!(result.bitmap_fallback.len(), 1);
        assert_eq!(result.bitmap_fallback[0].cluster, 0);
    }

    #[test]
    fn non_slug_run_returns_empty_result() {
        let (sys, mut run) = registered_run(16.0);
        run.render_class = TextRenderClass::Bitmap;
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let result = place_slug_run(
            &sys,
            &mut cache,
            &run,
            [0.0, 0.0],
            Color::rgb(1.0, 1.0, 1.0),
        );
        assert!(result.glyphs.is_empty());
        assert!(result.bitmap_fallback.is_empty());
    }

    // ---- `expand_slug_text` — #171 Part B.2's component call site ---------

    /// Builds a `Text` primitive sized to exactly one line — matching how
    /// `walker.rs::render_text`/`render_button` actually box every
    /// mikui-core widget's text today (`Size::new(content_width, line_height)`).
    /// A box tall enough for more than one line intentionally bails
    /// `expand_slug_text` to the bitmap lane; see
    /// `a_multiline_capable_box_stays_on_the_bitmap_lane`.
    fn text_primitive(content: &str, font_size_px: f32) -> (Text, Vec<Primitive>) {
        let line_height_px = font_size_px * 1.25;
        let text = Text {
            rect: Rect::new(Point::new(4.0, 8.0), Size::new(400.0, line_height_px)),
            content: content.to_string(),
            style: TextStyle {
                font: crate::types::FontFaceId(0),
                font_size_px,
                line_height_px,
                color: Color::rgb(1.0, 1.0, 1.0),
                align: TextAlign::Start,
                weight: crate::types::FontWeight::Regular,
            },
            selection: None,
        };
        let primitives = vec![Primitive::Text(text.clone())];
        (text, primitives)
    }

    #[test]
    fn a_fully_mapped_string_expands_entirely_to_slug_glyphs() {
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let (_, primitives) = text_primitive("Mag", 16.0);

        let expanded = expand_slug_text(&primitives, Some(font_id), None, None, &sys, &mut cache);
        let slug_count = expanded
            .iter()
            .filter(|p| matches!(p, Primitive::SlugGlyph(_)))
            .count();
        let bitmap_count = expanded
            .iter()
            .filter(|p| matches!(p, Primitive::Text(_)))
            .count();
        assert_eq!(slug_count, 3, "M, a, g are each one drawable Slug glyph");
        assert_eq!(
            bitmap_count, 0,
            "a fully-mapped string needs no bitmap fallback"
        );
    }

    /// #504 review regression: `Text::selection` must recolor the right
    /// glyph on the Slug lane too — the lane shadcn-parity's canvas pane
    /// actually ships through (a registered SFNT face), not just the
    /// bitmap-lane coverage in `components::text_field`'s own tests.
    #[test]
    fn selection_recolors_only_the_glyph_whose_cluster_is_in_range() {
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let (mut text, _) = text_primitive("Mag", 16.0);
        let selected_color = Color::rgb(1.0, 0.0, 0.0);
        assert_ne!(
            text.style.color, selected_color,
            "fixture must actually distinguish the two colors for this \
             test to mean anything"
        );
        // "M" is cluster 0; "a" and "g" (clusters 1, 2) stay plain.
        // `highlight_x` is irrelevant here (consulted only for a
        // synthesized glyph, and this fixture has none) — the full range
        // keeps it a no-op rather than claiming a real quad this test
        // never computes.
        text.selection = Some(TextSelection {
            range: 0..1,
            color: selected_color,
            highlight_x: f32::NEG_INFINITY..f32::INFINITY,
        });
        let primitives = vec![Primitive::Text(text.clone())];

        let expanded = expand_slug_text(&primitives, Some(font_id), None, None, &sys, &mut cache);
        let glyphs: Vec<&PlacedSlugGlyph> = expanded
            .iter()
            .filter_map(|p| match p {
                Primitive::SlugGlyph(g) => Some(g),
                _ => None,
            })
            .collect();
        assert_eq!(glyphs.len(), 3, "M, a, g are each one drawable Slug glyph");

        let rgba = |c: Color| [c.r, c.g, c.b, c.a];
        assert_eq!(
            glyphs[0].color,
            rgba(selected_color),
            "\"M\" (cluster 0, in range) must recolor"
        );
        assert_eq!(
            glyphs[1].color,
            rgba(text.style.color),
            "\"a\" (cluster 1, outside range) must stay plain"
        );
        assert_eq!(
            glyphs[2].color,
            rgba(text.style.color),
            "\"g\" (cluster 2, outside range) must stay plain"
        );
    }

    /// #504 review regression, end-to-end through the real call site:
    /// `components::text_field_editable` builds `TextSelection::range` as a
    /// plain char index into the field's own value (see that function's
    /// own doc) — correct as-is for this (Slug/composite) lane, whose own
    /// `cluster` already indexes the untouched source text, *unlike* the
    /// bitmap lane, which needs its own translation (see
    /// `tessellation::tessellate_text`'s doc). A value with its own
    /// leading whitespace (`" ab"`) is the sharpest check: if this call
    /// site ever grew a bitmap-lane-style compensation for leading
    /// whitespace, it would silently break this lane instead.
    #[test]
    fn text_field_editable_selection_recolors_the_right_glyph_through_the_slug_lane() {
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));

        let theme = crate::theme::WgpuTheme::default();
        let style = theme.input(true);
        assert_ne!(
            style.selected_text_color, style.text_color,
            "fixture theme must actually distinguish the two colors for \
             this test to mean anything"
        );
        let mut state = crate::text_edit::TextEditState::new(" ab");
        state.move_home(false);
        state.move_right(false); // past the leading space
        state.move_right(true); // select "a" — byte/char range (1, 2)
        assert_eq!(state.selection(), Some((1, 2)));

        let mut scene = crate::types::Scene::new(Size::new(240.0, 80.0));
        crate::components::text_field_editable(
            &mut scene,
            Rect::new(Point::new(10.0, 10.0), Size::new(200.0, 20.0)),
            &state,
            style,
            &sys,
            font_id,
            false,
        );

        let expanded = expand_slug_text(
            &scene.primitives,
            Some(font_id),
            None,
            None,
            &sys,
            &mut cache,
        );
        let mut glyphs: Vec<&PlacedSlugGlyph> = expanded
            .iter()
            .filter_map(|p| match p {
                Primitive::SlugGlyph(g) => Some(g),
                _ => None,
            })
            .collect();
        assert_eq!(glyphs.len(), 2, "\"a\" and \"b\" are each one Slug glyph");
        glyphs.sort_by(|a, b| a.origin_px[0].partial_cmp(&b.origin_px[0]).unwrap());

        let rgba = |c: Color| [c.r, c.g, c.b, c.a];
        assert_eq!(
            glyphs[0].color,
            rgba(style.selected_text_color),
            "\"a\" (the leftmost glyph) must recolor to selected_text_color"
        );
        assert_eq!(
            glyphs[1].color,
            rgba(style.text_color),
            "\"b\" must stay in the plain text_color"
        );
    }

    /// #504 follow-up review regression: a selection covering a character
    /// that degrades to the bitmap lane *within* an otherwise-Slug run
    /// (Abel maps "M" but not "中") must still recolor — reproduced
    /// pre-fix as: selecting "M中" recolored "M" correctly but "中" lost
    /// its selection color entirely, always painting the plain
    /// `text.style.color` regardless of `text.selection`. "中" is an
    /// *ordinary* glyph here (a real `cluster`, no `fallback_char` — see
    /// `SfntProvider::classify`'s own doc: that field only ever marks a
    /// layout-synthesized ellipsis, never a genuine unmapped character),
    /// so it must resolve through the same `range.contains` path an
    /// ordinary Slug glyph does, just by a different route (the
    /// whole-run-routed-to-bitmap branch, not a per-glyph extraction
    /// failure) — confirmed by asserting it actually lands there, not in
    /// `SlugRunResult::bitmap_fallback`.
    #[test]
    fn selection_recolors_a_character_that_falls_back_to_bitmap_within_a_slug_run() {
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        assert!(
            sys.sfnt_face(font_id).unwrap().glyph_index('中').is_none(),
            "fixture assumes Abel has no CJK coverage, so \"中\" falls back \
             to bitmap — if this ever fails, the test needs a different \
             uncovered character"
        );
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let (mut text, _) = text_primitive("M中", 16.0);
        let selected_color = Color::rgb(1.0, 0.0, 0.0);
        assert_ne!(
            text.style.color, selected_color,
            "fixture must actually distinguish the two colors for this \
             test to mean anything"
        );
        // "中" alone (cluster 1) is selected; "M" (cluster 0) stays plain —
        // the sharper check: the pre-fix bug recolored "M" fine on its
        // own, so a selection covering *only* "中" is what actually
        // exercises the bitmap-fallback path's own color resolution.
        // `highlight_x` is irrelevant here (consulted only for a
        // synthesized glyph, and this fixture has none) — the full range
        // keeps it a no-op rather than claiming a real quad this test
        // never computes.
        text.selection = Some(TextSelection {
            range: 1..2,
            color: selected_color,
            highlight_x: f32::NEG_INFINITY..f32::INFINITY,
        });
        let primitives = vec![Primitive::Text(text.clone())];

        let expanded = expand_slug_text(&primitives, Some(font_id), None, None, &sys, &mut cache);

        let rgba = |c: Color| [c.r, c.g, c.b, c.a];
        let slug_glyphs: Vec<&PlacedSlugGlyph> = expanded
            .iter()
            .filter_map(|p| match p {
                Primitive::SlugGlyph(g) => Some(g),
                _ => None,
            })
            .collect();
        assert_eq!(slug_glyphs.len(), 1, "\"M\" is the only Slug glyph");
        assert_eq!(
            slug_glyphs[0].color,
            rgba(text.style.color),
            "\"M\" (cluster 0, outside range) must stay plain"
        );

        let bitmap_texts: Vec<&Text> = expanded
            .iter()
            .filter_map(|p| match p {
                Primitive::Text(t) => Some(t),
                _ => None,
            })
            .collect();
        assert_eq!(
            bitmap_texts.len(),
            1,
            "\"中\" degrades to exactly one narrowed bitmap Text primitive"
        );
        assert_eq!(bitmap_texts[0].content, "中");
        assert_eq!(
            bitmap_texts[0].selection,
            Some(TextSelection {
                range: 0..1,
                color: selected_color,
                // Cloned through unchanged from the parent `text.selection`
                // above (`bitmap_fallback_span_with_selection`'s own doc).
                highlight_x: f32::NEG_INFINITY..f32::INFINITY,
            }),
            "the narrowed primitive's own local-index selection must cover \
             its one (translated) char"
        );
    }

    /// [`selection_recolors_a_character_that_falls_back_to_bitmap_within_a_slug_run`],
    /// but verified all the way through actual tessellated triangle
    /// colors (not just the intermediate primitive's own `selection`
    /// field) — confirms the narrowed primitive's translated, local-index
    /// `TextSelection` survives `tessellate_text`'s own further
    /// `leading_ws_chars` translation (a no-op here, since "中" has none,
    /// but exercising the real downstream consumer rather than asserting
    /// against an intermediate value is the sharper regression).
    #[test]
    fn selection_recolors_a_bitmap_fallback_character_end_to_end_through_tessellation() {
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let (mut text, _) = text_primitive("M中", 16.0);
        let selected_color = Color::rgb(1.0, 0.0, 0.0);
        text.selection = Some(TextSelection {
            range: 1..2,
            color: selected_color,
            highlight_x: f32::NEG_INFINITY..f32::INFINITY,
        });
        let primitives = vec![Primitive::Text(text.clone())];

        let expanded = expand_slug_text(&primitives, Some(font_id), None, None, &sys, &mut cache);
        let triangles = crate::tessellation::tessellate_primitives(&expanded, &sys, 1.0);

        assert!(
            triangles.iter().any(|t| t.color == selected_color),
            "\"中\"'s own tessellated triangles must paint in the \
             selected color, not just the plain text color"
        );
    }

    /// Build a bold-weight `Text` primitive — same shape as [`text_primitive`]
    /// but with `weight: FontWeight::Bold`, so #434's routing can be tested
    /// independently of the regular-weight helper's fixed `Regular`.
    fn bold_text_primitive(content: &str, font_size_px: f32) -> Vec<Primitive> {
        let line_height_px = font_size_px * 1.25;
        let text = Text {
            rect: Rect::new(Point::new(4.0, 8.0), Size::new(400.0, line_height_px)),
            content: content.to_string(),
            style: TextStyle {
                font: crate::types::FontFaceId(0),
                font_size_px,
                line_height_px,
                color: Color::rgb(1.0, 1.0, 1.0),
                align: TextAlign::Start,
                weight: crate::types::FontWeight::Bold,
            },
            selection: None,
        };
        vec![Primitive::Text(text)]
    }

    /// #434: a `Bold`-weight run with no bold face registered falls back to
    /// `slug_font_id` (the regular face) — the same no-op-when-absent
    /// contract `slug_font_id` itself already has against an unregistered
    /// font, now exercised for the weight-routing fallback specifically.
    #[test]
    fn bold_weight_with_no_bold_face_falls_back_to_regular_face() {
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let primitives = bold_text_primitive("Mag", 16.0);

        let expanded = expand_slug_text(&primitives, Some(font_id), None, None, &sys, &mut cache);
        let slug_count = expanded
            .iter()
            .filter(|p| matches!(p, Primitive::SlugGlyph(_)))
            .count();
        assert_eq!(
            slug_count, 3,
            "Bold with no bold face registered must still render via the \
             regular `slug_font_id`, not silently drop to bitmap/nothing"
        );
    }

    /// #441 review follow-up: a `Bold`-weight run must route through Slug
    /// using `slug_font_id_bold` even when `slug_font_id` (regular) is
    /// `None` — a bold-only configuration. Before this fix, `slug_font_id`
    /// was a required (non-`Option`) parameter, so the only way to express
    /// "no regular face" was a sentinel `FontId` that `sys` didn't
    /// recognize; the real-world bug this guards against lived one layer
    /// up, in the caller that decided *whether to call this function at
    /// all* (`EmbeddedRenderer::render_into` gated the call on
    /// `slug_font_id.is_some()`) — but this still pins the contract at the
    /// function boundary: `slug_font_id: None` must not, by itself, make a
    /// Bold-weight run fall back to bitmap when a bold face is available.
    #[test]
    fn bold_weight_routes_to_the_bold_face_with_no_regular_face_registered() {
        let mut sys = CompositeTextSystem::new();
        let bold_font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let primitives = bold_text_primitive("Mag", 16.0);

        let expanded = expand_slug_text(
            &primitives,
            None,
            Some(bold_font_id),
            None,
            &sys,
            &mut cache,
        );
        let slug_count = expanded
            .iter()
            .filter(|p| matches!(p, Primitive::SlugGlyph(_)))
            .count();
        assert_eq!(
            slug_count, 3,
            "Bold must render via the registered bold face even with no \
             regular face at all — `slug_font_id: None` must not force a \
             fall back to bitmap when `slug_font_id_bold` is available"
        );
    }

    /// #434: a `Bold`-weight run routes to `slug_font_id_bold`, not
    /// `slug_font_id` — proven here by passing a bold `FontId` that is
    /// real (minted by a *different* `CompositeTextSystem`) but unknown to
    /// the `sys` being queried. If the expansion ignored `style.weight` and
    /// used the known-good regular `font_id` instead (the #434 bug this
    /// test guards against), this would still produce 3 Slug glyphs; using
    /// the actually-passed (foreign, unrecognized) bold id instead produces
    /// none.
    #[test]
    fn bold_weight_routes_to_the_bold_face_not_the_regular_one() {
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let foreign_bold_font_id = CompositeTextSystem::new()
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let primitives = bold_text_primitive("Mag", 16.0);

        let expanded = expand_slug_text(
            &primitives,
            Some(font_id),
            Some(foreign_bold_font_id),
            None,
            &sys,
            &mut cache,
        );
        let slug_count = expanded
            .iter()
            .filter(|p| matches!(p, Primitive::SlugGlyph(_)))
            .count();
        assert_eq!(
            slug_count, 0,
            "Bold must route to the (foreign, unrecognized-by-`sys`) bold \
             id passed in, not silently fall back to the regular id that \
             `sys` does recognize"
        );
    }

    #[test]
    fn a_layout_time_bitmap_fallback_run_becomes_a_narrowed_bitmap_text_primitive() {
        // "M中": Abel maps 'M' but not '中', so the composite router's own
        // layout-time fallback (#67, distinct from #171's extraction-time
        // fallback) splits this into one Slug run and one Bitmap-class run —
        // exactly the mixed-run scenario `render::sfnt_slug_gpu`'s GPU test
        // exercises, but asserted here at the primitive level with no GPU.
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let (_, primitives) = text_primitive("M中", 16.0);

        let expanded = expand_slug_text(&primitives, Some(font_id), None, None, &sys, &mut cache);
        let slug_count = expanded
            .iter()
            .filter(|p| matches!(p, Primitive::SlugGlyph(_)))
            .count();
        assert_eq!(slug_count, 1, "M is the single Slug glyph");

        let bitmap_texts: Vec<&Text> = expanded
            .iter()
            .filter_map(|p| match p {
                Primitive::Text(t) => Some(t),
                _ => None,
            })
            .collect();
        assert_eq!(
            bitmap_texts.len(),
            1,
            "中 is the single bitmap-fallback span"
        );
        assert_eq!(bitmap_texts[0].content, "中");
        // The narrowed primitive starts to the right of the Slug glyph's
        // advance, inside the original box — never re-anchored at the box
        // origin (which would overlap the Slug glyph).
        assert!(bitmap_texts[0].rect.origin.x > 4.0);
    }

    #[test]
    fn bitmap_fallback_span_reads_glyph_identity_not_a_borrowed_cluster() {
        // Regression for the ellipsis-glyph-identity-loss-through-bitmap-
        // fallback bug: reproduces, without needing a font that lacks a '.'
        // glyph, the exact shape `SfntProvider::ellipsize_range` used to
        // produce — three dot glyphs (`is_slug: false`, so `glyph_id =
        // normalize_bitmap_char('.')`) all sharing one borrowed cluster that
        // points at a real, *different* character ('o', say, from the kept
        // content). The pre-fix renderer rebuilt its bitmap-fallback text
        // from `chars[cluster]` and would have drawn "o" three times (or
        // "ooo", depending on dedup) instead of "...". `bitmap_fallback_span`
        // must ignore `cluster` entirely and read each glyph's own
        // `glyph_id`, which already carries the correct identity.
        let dot_glyph_id = normalize_bitmap_char('.') as u32;
        let wrong_cluster = 5; // some real position in a hypothetical source string
        let glyphs: Vec<LayoutGlyph> = (0..3)
            .map(|i| LayoutGlyph {
                glyph_id: dot_glyph_id,
                x_px: i as f32 * 4.0,
                y_px: 0.0,
                x_advance_px: 4.0,
                x_offset_px: 0.0,
                y_offset_px: 0.0,
                cluster: wrong_cluster,
                subpixel_variant: 0,
                format: GlyphFormat::Alpha,
                fallback_char: None,
            })
            .collect();

        assert_eq!(bitmap_fallback_span(&glyphs), "...");
    }

    /// Wraps a real [`CompositeTextSystem`], delegating every call straight
    /// through except `layout`, where it corrupts the `glyph_id` of every
    /// glyph carrying a `fallback_char` (i.e. every ellipsis glyph
    /// `SfntProvider::ellipsize_range` produced) to an id outside `u16`'s
    /// range. That forces `extract_slug_glyph` to fail deterministically for
    /// exactly those glyphs, reproducing — on the bundled, embeddable Abel
    /// fixture — the same outline-extraction failure a review caught with a
    /// real font whose ellipsis/dot glyph is a composite outline
    /// `mikui-vector2d`'s SFNT-to-Slug bridge rejects (that font can't be
    /// bundled here).
    struct ForceEllipsisExtractionFailure {
        inner: CompositeTextSystem,
    }

    impl TextSystem for ForceEllipsisExtractionFailure {
        fn resolve_font(&self, query: &FontQuery) -> Option<FontId> {
            self.inner.resolve_font(query)
        }

        fn register_font_bytes(
            &self,
            bytes: std::sync::Arc<[u8]>,
            index: u32,
        ) -> Result<FontId, TextError> {
            self.inner.register_font_bytes(bytes, index)
        }

        fn layout(
            &self,
            text: &str,
            spec: &LayoutSpec,
            max_width_px: Option<f32>,
        ) -> Vec<LayoutRun> {
            let mut runs = self.inner.layout(text, spec, max_width_px);
            for run in &mut runs {
                for glyph in &mut run.glyphs {
                    if glyph.fallback_char.is_some() {
                        glyph.glyph_id = u16::MAX as u32 + 1;
                    }
                }
            }
            runs
        }

        fn rasterize(&self, key: GlyphCacheKey) -> Result<GlyphImage, TextError> {
            self.inner.rasterize(key)
        }

        fn sfnt_face(&self, font_id: FontId) -> Option<&SfntFace> {
            self.inner.sfnt_face(font_id)
        }

        fn families(&self) -> Vec<String> {
            self.inner.families()
        }
    }

    #[test]
    fn ellipsis_survives_a_forced_outline_extraction_failure_end_to_end() {
        // Regression for review round 3's extraction-failure variant of
        // ellipsis-glyph-identity-loss-through-bitmap-fallback, reproduced
        // with Arial Black ("MMMMMMMMMM", 16px, a 40px-wide single-line
        // box): the review's repro showed a bare glyph with no truncation
        // indicator at all, because the ellipsis glyph's own outline failed
        // to extract and `place_slug_run`'s extraction-failure fallback
        // looked the drawn character up by `cluster` — an out-of-range
        // sentinel for a synthesized glyph — and silently dropped it instead
        // of drawing a dot. Same numbers, substituting the bundled Abel
        // fixture for the proprietary font and `ForceEllipsisExtractionFailure`
        // for whatever made Arial Black's ellipsis/dot glyph unextractable.
        let mut inner = CompositeTextSystem::new();
        let font_id = inner
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let sys = ForceEllipsisExtractionFailure { inner };
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let (mut text, _) = text_primitive("MMMMMMMMMM", 16.0);
        text.rect.size.width = 40.0;
        let primitives = vec![Primitive::Text(text.clone())];

        let expanded = expand_slug_text(&primitives, Some(font_id), None, None, &sys, &mut cache);

        let bitmap_texts: Vec<&Text> = expanded
            .iter()
            .filter_map(|p| match p {
                Primitive::Text(t) => Some(t),
                _ => None,
            })
            .collect();
        let shows_truncation_indicator = bitmap_texts
            .iter()
            .any(|t| t.content.contains('.') || t.content.contains('…'));
        assert!(
            shows_truncation_indicator,
            "a truncated line must still show a visible truncation \
             indicator even when the ellipsis glyph's own outline fails to \
             extract; got bitmap-fallback primitives {bitmap_texts:?}"
        );
    }

    #[test]
    fn no_slug_font_registered_passes_the_primitive_through_unchanged() {
        // With every weight's font id `None`, `expand_text_primitive` bails
        // before even calling into `text_system` — the primitive must be
        // pushed through byte-for-byte, the #171 acceptance criterion that
        // the bitmap path stays the unconditional fallback when there's
        // nothing to route to Slug.
        let sys = CompositeTextSystem::new();
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let (text, primitives) = text_primitive("Mag", 16.0);

        let expanded = expand_slug_text(&primitives, None, None, None, &sys, &mut cache);
        assert_eq!(expanded, vec![Primitive::Text(text)]);
    }

    #[test]
    fn non_start_alignment_routes_through_slug() {
        // `SfntProvider::layout_local` has honored `spec.align` correctly
        // since #182; #233 removed `expand_text_primitive`'s own redundant
        // non-`Start` guard, so a fully-mapped, fully-fitting Center-aligned
        // primitive now draws entirely through Slug instead of bailing to
        // bitmap.
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let (mut text, _) = text_primitive("Mag", 16.0);
        text.style.align = TextAlign::Center;
        let primitives = vec![Primitive::Text(text.clone())];

        let expanded = expand_slug_text(&primitives, Some(font_id), None, None, &sys, &mut cache);
        let slug_count = expanded
            .iter()
            .filter(|p| matches!(p, Primitive::SlugGlyph(_)))
            .count();
        assert_eq!(slug_count, 3, "M, a, g are each one drawable Slug glyph");
        assert!(
            !expanded.iter().any(|p| matches!(p, Primitive::Text(_))),
            "a fully-mapped Center-aligned string needs no bitmap fallback"
        );
    }

    #[test]
    fn a_multiline_capable_box_routes_through_slug() {
        // `SfntProvider::layout_local` genuinely wraps multi-line content
        // since #182; #233 removed `expand_text_primitive`'s own
        // `max_lines > 1` guard, so a taller box now reaches the provider
        // instead of bailing to bitmap before ever calling it. Single-word
        // content still lays out on one line, but the box no longer forces
        // that through the `max_lines: Some(1)` path.
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let (mut text, _) = text_primitive("Mag", 16.0);
        text.rect.size.height *= 3.0;
        let primitives = vec![Primitive::Text(text.clone())];

        let expanded = expand_slug_text(&primitives, Some(font_id), None, None, &sys, &mut cache);
        let slug_count = expanded
            .iter()
            .filter(|p| matches!(p, Primitive::SlugGlyph(_)))
            .count();
        assert_eq!(slug_count, 3, "M, a, g are each one drawable Slug glyph");
        assert!(
            !expanded.iter().any(|p| matches!(p, Primitive::Text(_))),
            "a fully-mapped string in a multiline-capable box needs no bitmap fallback"
        );
    }

    #[test]
    fn content_with_a_hard_line_break_routes_through_slug_across_two_lines() {
        // `SfntProvider::layout_local` has honored a hard `'\n'` break
        // correctly since #182 (it splits on `'\n'` exactly like the bitmap
        // lane's `wrap_text_lines`); #233 removed `expand_text_primitive`'s
        // own `content.contains('\n')` guard, so a box tall enough for both
        // resulting lines now routes each line through Slug. The two glyphs
        // must land at distinct baselines, proving two separate lines were
        // actually laid out (not just one line with the break ignored).
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let (mut text, _) = text_primitive("M\nA", 16.0);
        text.rect.size.height *= 2.0;
        assert_eq!(
            ((text.rect.size.height / text.style.line_height_px.max(1.0)).floor() as usize).max(1),
            2,
            "the box must allow exactly two lines"
        );
        let primitives = vec![Primitive::Text(text.clone())];

        let expanded = expand_slug_text(&primitives, Some(font_id), None, None, &sys, &mut cache);
        let slug_glyphs: Vec<&PlacedSlugGlyph> = expanded
            .iter()
            .filter_map(|p| match p {
                Primitive::SlugGlyph(g) => Some(g),
                _ => None,
            })
            .collect();
        assert_eq!(
            slug_glyphs.len(),
            2,
            "M and A are each one drawable Slug glyph"
        );
        assert!(
            !expanded.iter().any(|p| matches!(p, Primitive::Text(_))),
            "a fully-mapped hard-break string needs no bitmap fallback"
        );
        assert_ne!(
            slug_glyphs[0].origin_px[1], slug_glyphs[1].origin_px[1],
            "M and A must land on two distinct baselines, proving the hard break split the lines"
        );
    }

    #[test]
    fn a_line_that_overflows_the_box_width_stays_on_the_bitmap_lane() {
        // `SfntProvider::layout_local` ellipsizes an overflowing single line
        // to fit `max_width_px` since #182 — but a box this narrow (1.0px)
        // is narrower than even the ellipsis glyph(s) alone, so the provider
        // can shrink the kept content to nothing and the line still doesn't
        // fit. The width-overflow guard remains the safety net for exactly
        // that residual case.
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let (mut text, _) = text_primitive("Mag", 16.0);
        text.rect.size.width = 1.0; // far narrower than "Mag" at 16px
        let primitives = vec![Primitive::Text(text.clone())];

        let expanded = expand_slug_text(&primitives, Some(font_id), None, None, &sys, &mut cache);
        assert_eq!(expanded, vec![Primitive::Text(text)]);
    }

    #[test]
    fn a_single_line_overflow_wide_enough_for_the_ellipsis_routes_through_slug() {
        // #182's routing-visible change: a box too narrow for the full
        // content but wide enough for the ellipsized tail now renders
        // through Slug (with a `…`/`...` tail) instead of bailing to bitmap
        // — the pre-#182 behavior for *any* overflow, regardless of how much
        // room the box actually had.
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let face = sys.sfnt_face(font_id).unwrap().clone();
        let scale = 16.0 / face.units_per_em() as f32;
        let advance = |ch: char| face.advance_width(face.glyph_index(ch).unwrap()) as f32 * scale;

        let ellipsis_width = match face.glyph_index('…') {
            Some(gid) => face.advance_width(gid) as f32 * scale,
            None => advance('.') * 3.0,
        };
        let mag_width: f32 = "Mag".chars().map(advance).sum();
        assert!(
            ellipsis_width < mag_width,
            "the ellipsis must be narrower than the full content for this test to be meaningful"
        );

        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let (mut text, _) = text_primitive("Mag", 16.0);
        text.rect.size.width = (ellipsis_width + mag_width) / 2.0;
        let primitives = vec![Primitive::Text(text.clone())];

        let expanded = expand_slug_text(&primitives, Some(font_id), None, None, &sys, &mut cache);
        assert!(
            expanded
                .iter()
                .any(|p| matches!(p, Primitive::SlugGlyph(_))),
            "an ellipsized line that fits must draw through Slug"
        );
        assert!(
            !expanded.iter().any(|p| matches!(p, Primitive::Text(_))),
            "no bitmap-fallback primitive should remain: Abel maps every glyph \
             in \"Mag\" and the ellipsis"
        );
    }

    #[test]
    fn bitmap_fallback_lands_at_the_same_baseline_as_a_pure_bitmap_render() {
        // Codex round 1 of this PR: the bitmap-fallback primitive's
        // `line_height_px` must be the bitmap glyph cell's own height, not
        // the original (larger) line height — otherwise `BitmapTextSystem`'s
        // internal vertical-centering re-offsets a position that was already
        // baseline-corrected, and the fallback glyph visibly floats away from
        // the rest of the line. Assert the *tessellated* fallback triangles'
        // vertical extent lands within one bitmap glyph cell of a pure-bitmap
        // render of the same character at the same nominal box.
        use crate::tessellation::tessellate_scene_with_text;
        use crate::types::Scene;

        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        // "M中": 中 is not in Abel's cmap, so it is the composite router's own
        // layout-time bitmap-fallback run — the same code path a per-glyph
        // extraction failure also flows through (both go through the same
        // `bitmap_text_primitive` helper with the same `bmp_height`).
        let (text, primitives) = text_primitive("M中", 16.0);

        let expanded = expand_slug_text(&primitives, Some(font_id), None, None, &sys, &mut cache);
        let fallback_text = expanded
            .iter()
            .find_map(|p| match p {
                Primitive::Text(t) => Some(t.clone()),
                _ => None,
            })
            .expect("the bitmap-fallback span must be a Primitive::Text");

        let mut fallback_scene = Scene::new(Size::new(800.0, 600.0));
        fallback_scene.push(Primitive::Text(fallback_text));
        let fallback_triangles = tessellate_scene_with_text(&fallback_scene, &sys);
        assert!(
            !fallback_triangles.is_empty(),
            "中 must still tessellate to visible triangles"
        );
        let fallback_min_y = fallback_triangles
            .iter()
            .flat_map(|t| t.points.iter().map(|p| p.y))
            .fold(f32::INFINITY, f32::min);

        // Reference: render "中" alone, at the box's own top, through the
        // plain (untouched) bitmap lane — this is what a correctly-aligned
        // fallback must match, within one glyph cell's height.
        let mut reference_scene = Scene::new(Size::new(800.0, 600.0));
        reference_scene.push(Primitive::Text(Text {
            rect: text.rect,
            content: "中".to_string(),
            style: text.style,
            selection: None,
        }));
        let reference_triangles = tessellate_scene_with_text(&reference_scene, &sys);
        let reference_min_y = reference_triangles
            .iter()
            .flat_map(|t| t.points.iter().map(|p| p.y))
            .fold(f32::INFINITY, f32::min);

        // A tight tolerance, not `bmp_height` itself: the pre-fix bug (using
        // the original `line_height_px` for the fallback's synthesized
        // style instead of the bitmap cell's own height) only over-offset by
        // `(line_height_px - bmp_height) / 2` — for this 16px/Abel case that
        // is 3px, comfortably inside `bmp_height` (14px) but well outside a
        // tight tolerance. 2px covers float/rounding slack without hiding
        // that regression.
        assert!(
            (fallback_min_y - reference_min_y).abs() <= 2.0,
            "fallback glyph top {fallback_min_y} does not match the plain-bitmap \
             reference {reference_min_y} within 2px"
        );
    }

    #[test]
    fn bitmap_fallback_origin_tracks_a_negative_half_leading_not_clamped_to_zero() {
        // #532 follow-up: `origin_y` here used to clamp to `.max(0.0)`
        // independently of the Slug lane's (correctly signed) baseline, so
        // at a tight `line_height` the two render classes' vertical
        // placement decoupled — the Slug glyph tracked the shared baseline
        // up past the box's nominal top (CSS's negative half-leading), but
        // the bitmap-fallback glyph stayed pinned to it. "M中": 'M' extracts
        // as Slug on Abel, '中' is not in Abel's cmap and falls back to
        // bitmap — the same mixed-run split `bitmap_fallback_lands_at_the_
        // same_baseline_as_a_pure_bitmap_render` above uses, but at a
        // `font_size_px == line_height_px` (`leading-none`) tight enough
        // that Abel's own ascent+descent exceed it.
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));

        let font_size_px = 15.0;
        let line_height_px = font_size_px;
        let text = Text {
            rect: Rect::new(Point::new(4.0, 8.0), Size::new(400.0, line_height_px)),
            content: "M中".to_string(),
            style: TextStyle {
                font: crate::types::FontFaceId(0),
                font_size_px,
                line_height_px,
                color: Color::rgb(1.0, 1.0, 1.0),
                align: TextAlign::Start,
                weight: crate::types::FontWeight::Regular,
            },
        };
        let primitives = vec![Primitive::Text(text.clone())];

        // The shared baseline production code actually computed — read the
        // same way `expand_slug_text` does internally, so this test tracks
        // the real baseline math instead of re-deriving it by hand.
        let spec = LayoutSpec {
            font_id,
            font_size_px,
            line_height_px,
            ..Default::default()
        };
        let runs = sys.layout(&text.content, &spec, Some(text.rect.size.width));
        let shared_baseline = runs[0].line_y_baseline_px;
        let bmp_height = mikui_text::GLYPH_CELL_HEIGHT_PX * mikui_text::bitmap_scale(font_size_px);
        assert!(
            shared_baseline < bmp_height,
            "fixture must produce a legitimately negative fallback origin — \
             shared_baseline={shared_baseline} bmp_height={bmp_height}; widen the \
             gap (smaller line_height_px or a face with a taller ascent+descent) \
             if this no longer holds"
        );

        let expanded = expand_slug_text(&primitives, Some(font_id), None, None, &sys, &mut cache);
        let fallback_text = expanded
            .iter()
            .find_map(|p| match p {
                Primitive::Text(t) => Some(t.clone()),
                _ => None,
            })
            .expect("中 must still produce a bitmap-fallback Text primitive");

        let expected_origin_y = text.rect.origin.y + (shared_baseline - bmp_height);
        assert!(
            expected_origin_y < text.rect.origin.y,
            "fixture sanity: the expected origin must actually be above the \
             box's own top, not just a smaller positive offset"
        );
        assert_eq!(
            fallback_text.rect.origin.y, expected_origin_y,
            "bitmap-fallback origin must track the Slug lane's signed \
             baseline exactly, not clamp to the box's own top"
        );
    }

    #[test]
    fn non_text_primitives_pass_through_unchanged() {
        let sys = CompositeTextSystem::new();
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let quad = Primitive::Quad(crate::types::Quad {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(1.0, 1.0)),
            fill: Color::rgb(1.0, 1.0, 1.0),
            corner_radii: crate::types::CornerRadii::all(0.0),
            stroke: None,
        });
        let primitives = vec![quad.clone()];
        let expanded = expand_slug_text(&primitives, None, None, None, &sys, &mut cache);
        assert_eq!(expanded, vec![quad]);
    }

    /// #504 follow-up review regression: the Slug lane's synthesized
    /// ellipsis glyph (`fallback_char: Some('…')`, `cluster` = the full
    /// source text's own char count — an out-of-range sentinel, see
    /// `Text::selection`'s own doc) must recolor exactly when `range`
    /// straddles the truncation boundary (`range.contains(&boundary)`,
    /// treating the ellipsis as an ordinary glyph sitting exactly at
    /// that position) — not "some glyph in this run is selected" (which
    /// excluded the ellipsis unconditionally pre-fix, regardless of
    /// `range`), not "the selection reaches the full source text's own
    /// length", and not merely "`range.end` reaches the boundary" either
    /// (a selection whose `start` is itself past the boundary clamps
    /// *both* of `components::text_field`'s own highlight-quad edges to
    /// the same max-x, giving a zero-width quad that covers nothing —
    /// `20..26` below; a selection whose `end` lands exactly on the
    /// boundary touches the ellipsis's own left edge with zero overlap,
    /// same as an ordinary glyph's `cluster == range.end` never matching
    /// `contains` — `0..9` below). Reproduced pre-fix: selecting the
    /// whole text (`abcdefghijklmnopqrstuvwxyz`, select-all) left the
    /// ellipsis in the plain foreground color while that highlight
    /// visually covered it.
    ///
    /// The 72px-wide fixture rect keeps exactly 9 real chars
    /// ("abcdefghi") before the ellipsis at 16px with Abel — empirically
    /// confirmed by a disposable probe that laid the same string out
    /// directly and printed every glyph's own `cluster`/`fallback_char`;
    /// re-derive this number the same way if the fixture ever changes
    /// rather than trusting this comment to stay in sync.
    #[test]
    fn selection_recolors_the_slug_lanes_own_synthesized_ellipsis_when_it_reaches_the_truncation_boundary(
    ) {
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let selected_color = Color::rgb(1.0, 0.0, 0.0);
        let plain_color = text_primitive("abcdefghijklmnopqrstuvwxyz", 16.0)
            .0
            .style
            .color;
        assert_ne!(
            plain_color, selected_color,
            "fixture must actually distinguish the two colors for this \
             test to mean anything"
        );

        let ellipsis_color = |range: std::ops::Range<u32>| -> [f32; 4] {
            let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
            let (mut text, _) = text_primitive("abcdefghijklmnopqrstuvwxyz", 16.0);
            text.rect = Rect::new(Point::new(10.0, 10.0), Size::new(72.0, 20.0));
            // Fourth follow-up review: `highlight_x` is deliberately the
            // full range here, isolating the boundary term
            // (`range.contains(&truncation_boundary)`) this test targets
            // from the separate full-advance pixel-containment term — see
            // `components::text_field`'s own
            // `text_field_editable_ellipsis_recolors_only_when_the_real_
            // quad_covers_its_full_advance` for that one.
            text.selection = Some(TextSelection {
                range,
                color: selected_color,
                highlight_x: f32::NEG_INFINITY..f32::INFINITY,
            });
            let primitives = vec![Primitive::Text(text)];
            let expanded =
                expand_slug_text(&primitives, Some(font_id), None, None, &sys, &mut cache);
            let mut glyphs: Vec<&PlacedSlugGlyph> = expanded
                .iter()
                .filter_map(|p| match p {
                    Primitive::SlugGlyph(g) => Some(g),
                    _ => None,
                })
                .collect();
            assert_eq!(
                glyphs.len(),
                10,
                "9 real chars + the ellipsis glyph, all placeable through Slug"
            );
            glyphs.sort_by(|a, b| a.origin_px[0].partial_cmp(&b.origin_px[0]).unwrap());
            // Rightmost by x-position — the ellipsis is always painted last.
            glyphs.last().unwrap().color
        };

        let rgba = |c: Color| [c.r, c.g, c.b, c.a];
        assert_eq!(
            ellipsis_color(0..26),
            rgba(selected_color),
            "select-all must recolor the ellipsis"
        );
        assert_eq!(
            ellipsis_color(5..26),
            rgba(selected_color),
            "a selection straddling the boundary, even starting short of \
             0, must recolor the ellipsis"
        );
        assert_eq!(
            ellipsis_color(20..26),
            rgba(plain_color),
            "a selection whose start is itself past the boundary clamps \
             both highlight-quad edges to the same max-x (zero width) \
             and must leave the ellipsis plain"
        );
        assert_eq!(
            ellipsis_color(0..9),
            rgba(plain_color),
            "a selection whose end lands exactly on the truncation \
             boundary touches the ellipsis's own left edge with zero \
             overlap and must leave it plain"
        );
        assert_eq!(
            ellipsis_color(0..10),
            rgba(selected_color),
            "a selection whose end lands one past the truncation \
             boundary must recolor the ellipsis"
        );
        assert_eq!(
            ellipsis_color(0..8),
            rgba(plain_color),
            "a selection one char short of the truncation boundary must \
             leave the ellipsis plain"
        );
        assert_eq!(
            ellipsis_color(0..5),
            rgba(plain_color),
            "a selection well short of the truncation boundary must \
             leave the ellipsis plain"
        );
    }

    /// #504 follow-up review, round 2 (caught in review): `run_truncation_
    /// boundary` must be computed across *every* run of a text together,
    /// not one run at a time — the layout-synthesized ellipsis can land
    /// in its own run, separate from the real glyphs it follows, whenever
    /// the last kept character before truncation is itself bitmap-class
    /// (Abel maps `…` but not CJK, so "ab中" truncating in a 40px box
    /// here produces a `Slug` run for "ab", a `Bitmap` run for "中", then
    /// a *separate* `Slug` run holding only the ellipsis — confirmed via
    /// a disposable probe printing every run's own class/glyphs).
    /// Computed per-run (the bug), that lone ellipsis run has no real
    /// glyph of its own, so `run_truncation_boundary` would default to
    /// `0` for it — wrongly recoloring the ellipsis for almost any
    /// selection, including a selection that covers none of the visible
    /// text at all (`0..1` below, which only reaches into "a").
    #[test]
    fn selection_recolors_the_ellipsis_using_the_whole_texts_boundary_even_when_the_ellipsis_lands_in_its_own_run(
    ) {
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let selected_color = Color::rgb(1.0, 0.0, 0.0);
        let plain_color = text_primitive("ab中中中中中中中中中中中中", 16.0)
            .0
            .style
            .color;
        assert_ne!(plain_color, selected_color);

        let ellipsis_color = |range: std::ops::Range<u32>| -> [f32; 4] {
            let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
            let (mut text, _) = text_primitive("ab中中中中中中中中中中中中", 16.0);
            text.rect = Rect::new(Point::new(10.0, 10.0), Size::new(40.0, 20.0));
            // Fourth follow-up review: isolates the boundary term from the
            // separate full-advance pixel-containment term — see
            // `components::text_field`'s own
            // `text_field_editable_ellipsis_recolors_only_when_the_real_
            // quad_covers_its_full_advance`.
            text.selection = Some(TextSelection {
                range,
                color: selected_color,
                highlight_x: f32::NEG_INFINITY..f32::INFINITY,
            });
            let primitives = vec![Primitive::Text(text)];
            let expanded =
                expand_slug_text(&primitives, Some(font_id), None, None, &sys, &mut cache);
            let mut glyphs: Vec<&PlacedSlugGlyph> = expanded
                .iter()
                .filter_map(|p| match p {
                    Primitive::SlugGlyph(g) => Some(g),
                    _ => None,
                })
                .collect();
            glyphs.sort_by(|a, b| a.origin_px[0].partial_cmp(&b.origin_px[0]).unwrap());
            glyphs.last().unwrap().color
        };

        let rgba = |c: Color| [c.r, c.g, c.b, c.a];
        assert_eq!(
            ellipsis_color(0..1),
            rgba(plain_color),
            "a selection that only reaches into \"a\" — nowhere near the \
             real truncation boundary (3, one past \"ab中\") — must leave \
             the ellipsis plain, even though its own run has no real \
             glyph to derive a (correct, nonzero) boundary from in \
             isolation"
        );
        assert_eq!(
            ellipsis_color(0..4),
            rgba(selected_color),
            "a selection straddling the real whole-text boundary (3) \
             must recolor the ellipsis"
        );
    }

    /// Third follow-up review: when truncation strips *every* real glyph
    /// (the field is too narrow even for the first kept character after
    /// the stripped leading whitespace — confirmed via a disposable probe
    /// that this 18px-wide box keeps nothing but the ellipsis, cluster 28,
    /// `fallback_char: Some('…')`, no real-cluster glyph in any run),
    /// `run_truncation_boundary` returns `None` — this test pins the
    /// correct non-`0` default `expand_text_primitive` must supply for
    /// that case: `leading_ws_chars` (2, for this fixture's two leading
    /// spaces), not `0`. `0` would wrongly recolor the ellipsis for a
    /// selection that covers only the stripped leading whitespace itself
    /// (`0..1` below) and wrongly leave it plain for a selection that
    /// starts right after it (`2..28` below) — the exact inverse of each
    /// case's correct answer.
    #[test]
    fn selection_recolors_the_ellipsis_using_leading_ws_chars_as_the_boundary_when_truncation_strips_every_real_glyph(
    ) {
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let selected_color = Color::rgb(1.0, 0.0, 0.0);
        let plain_color = text_primitive("  abcdefghijklmnopqrstuvwxyz", 16.0)
            .0
            .style
            .color;
        assert_ne!(plain_color, selected_color);

        let ellipsis_color = |range: std::ops::Range<u32>| -> [f32; 4] {
            let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
            let (mut text, _) = text_primitive("  abcdefghijklmnopqrstuvwxyz", 16.0);
            text.rect = Rect::new(Point::new(10.0, 10.0), Size::new(18.0, 20.0));
            // Fourth follow-up review: isolates the boundary term from the
            // separate full-advance pixel-containment term — see
            // `components::text_field`'s own
            // `text_field_editable_ellipsis_recolors_only_when_the_real_
            // quad_covers_its_full_advance`.
            text.selection = Some(TextSelection {
                range,
                color: selected_color,
                highlight_x: f32::NEG_INFINITY..f32::INFINITY,
            });
            let primitives = vec![Primitive::Text(text)];
            let expanded =
                expand_slug_text(&primitives, Some(font_id), None, None, &sys, &mut cache);
            let glyphs: Vec<&PlacedSlugGlyph> = expanded
                .iter()
                .filter_map(|p| match p {
                    Primitive::SlugGlyph(g) => Some(g),
                    _ => None,
                })
                .collect();
            assert_eq!(
                glyphs.len(),
                1,
                "this fixture must keep no real glyph at all, confirming \
                 the no-real-glyph code path this test targets"
            );
            glyphs[0].color
        };

        let rgba = |c: Color| [c.r, c.g, c.b, c.a];
        assert_eq!(
            ellipsis_color(0..1),
            rgba(plain_color),
            "selecting only the first stripped leading-whitespace \
             character must leave the ellipsis plain — the real \
             boundary (2, past both stripped spaces) sits outside this \
             selection"
        );
        assert_eq!(
            ellipsis_color(2..28),
            rgba(selected_color),
            "selecting from right after the stripped leading whitespace \
             through the rest of the (truncated-away) content must \
             recolor the ellipsis — the real boundary (2) sits inside \
             this selection"
        );
    }
}
