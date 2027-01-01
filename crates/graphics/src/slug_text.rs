//! Renderer-side glue (#67, extended #171 Part B.2): turn an outline
//! (`TextRenderClass::Slug`) [`LayoutRun`] into placed GPU glyphs for the #66
//! Slug lane, and expand a component's [`Primitive::Text`] into Slug + bitmap
//! primitives when a Slug-registered face is selected.
//!
//! This is the seam between the text system and the GPU: `mikui-text` produces
//! resolved outlines (font units, y-up) and `mikui-vector` encodes them into
//! size-independent Slug blobs; [`place_slug_run`] places each glyph at its
//! screen-pixel pen position and hands the renderer a [`PlacedSlugGlyph`] it
//! can push into a [`Scene`](crate::Scene) as a
//! [`Primitive::SlugGlyph`]. The font-unit→pixel
//! scale and the y-up→y-down flip are applied downstream by
//! `mikui-vector2d-wgpu`'s packing — this function only computes the pen origin
//! and the per-unit scale.
//!
//! [`expand_slug_text`] is #171 Part B.2's component call site: it is the
//! function a wgpu render pass drives to route `mikui-core`/`mikui-graphics`
//! component text (every widget that renders text lowers to a
//! [`Primitive::Text`] — there is exactly one text-bearing primitive kind in
//! this renderer, so this one seam covers Button/Card/Label/Heading/whatever
//! the widget set exposes without touching how any of them are authored)
//! through the Slug lane instead of the bitmap lane.
//!
//! `mikui-text` never names a WGPU type (it emits outlines, not primitives); the
//! conversion lives here, in the renderer crate, under the `slug` feature.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use mikui_style::element::{DecorationLength, Underline};
use mikui_text::{
    bitmap::is_fallback_glyph, bitmap_glyph, hint_outline, normalize_bitmap_char, outset_outline,
    Affine2Fixed, BitmapTextSystem, FontId, GlyphFormat, HintingMode, LayoutGlyph, LayoutRun,
    LayoutSpec, OutlineKey, SfntFace, TextRenderClass, TextSystem, VariationSettings,
};
use mikui_vector::{
    extract_slug_glyph, glyph_outline_to_path, SlugBlobCache, SlugEncodeError, SlugGlyph,
    SlugGlyphKey,
};
use mikui_vector2d_wgpu::PlacedSlugGlyph;

use crate::tessellation::map_align;
use crate::text_smoothing::{self, Weighing};
use crate::types::{
    Affine2, Color, CornerRadii, ImageSource, PlacedImage, Point, Primitive, Rect, Size, Text,
    TextAlign, TextStyle,
};
use crate::TextSmoothing;

/// One glyph within a Slug-class run whose extraction into a
/// [`PlacedSlugGlyph`] failed — the SFNT-to-Slug bridge
/// (`mikui_vector::TextExtractionError`) named a composite glyph, a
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
    pub pen_x_px: f32,
}

/// Output of [`place_slug_run`]: successfully placed Slug glyphs, plus any
/// glyph that failed extraction and must fall back to the bitmap lane.
/// Empty on a non-Slug run (see [`place_slug_run`]).
#[derive(Debug, Clone, Default)]
pub struct SlugRunResult {
    pub glyphs: Vec<PlacedSlugGlyph>,
    pub bitmap_fallback: Vec<BitmapFallbackGlyph>,
    /// The pictures of color glyphs of the system's fonts.
    pub pictures: Vec<PlacedImage>,
}

impl SlugRunResult {
    /// One box for a cluster of a system face, however many of its glyphs
    /// cannot be drawn.
    fn push_box(&mut self, cluster: u32, pen_x_px: f32) {
        if self.bitmap_fallback.last().map(|last| last.cluster) != Some(cluster) {
            self.bitmap_fallback.push(BitmapFallbackGlyph {
                cluster,
                fallback_char: Some(MISSING_GLYPH),
                pen_x_px,
            });
        }
    }
}

/// Stands for a glyph of a system face that cannot be drawn: the bitmap face
/// has only its box for it.
const MISSING_GLYPH: char = '\u{fffd}';

/// The sizes, in pixels per em, that pictures of glyphs are made at. A text
/// takes the first that is not smaller than it, else the last.
const PICTURE_SIZES: [u32; 10] = [24, 32, 40, 64, 96, 128, 160, 256, 512, 1024];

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
/// concrete [`SfntFace`] for `run.font_id` via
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
/// — #157 Phase 3's small-text baseline snap, and (#261 review follow-up)
/// any hinted run's own unconditional baseline snap via `snap_baseline` —
/// see that field's own doc — are both applied downstream in
/// `mikui-vector2d-wgpu`'s `pack`, where the frame's fresh `device_pixel_ratio`
/// is available every render (Codex round 1 of the Phase 3 PR review
/// correctly rejected an earlier revision that baked a caller-supplied DPR in
/// here, at scene-construction time, before the real per-frame DPR is known
/// and with no re-snap on a DPI change).
///
/// `device_pixel_ratio` (#261 follow-up scope item 4) does **not** revisit
/// that decision — it never touches `origin_px` here. It only reaches
/// [`SlugGlyphKey::from_run`], which folds it into the *hint key's* own
/// physical pixel size (grid-fitting is meaningless against anything but
/// the actual device pixel grid), computed fresh every call from the
/// caller's own per-frame value, same as every other per-frame DPR use in
/// this renderer.
///
/// `node_scale` (#267 review follow-up) joins `device_pixel_ratio` at that
/// same seam, for the same reason: a glyph nested in an active
/// [`Primitive::PushTransform`] scope is rendered at
/// `scale_px_per_unit * node_scale`
/// (`render::scene_slug_glyphs` applies that multiply, every frame, from
/// the transform active when the glyph is drawn) — grid-fitting it at the
/// *pre*-`node_scale` size and relying on that render-time multiply to
/// reach the real on-screen size stretches an already-hinted outline
/// instead of ever hinting at the size it is actually shown at: an 'H' in
/// either bundled font, `Normal`-hinted at 13px then scaled `1.5x` at
/// render time, measures its cap-height's top edge half a physical pixel
/// off from hinting the same 'H' directly at the composed 19.5px — grid
/// decisions made at 13px (snapped to *that* grid) don't scale back up to
/// the decisions hinting would have made at 19.5px (its own, finer grid).
/// Folding it into the hint key here — exactly where
/// `device_pixel_ratio` already does — means a text run under a scaled
/// ancestor transform gets grid-fit at its true final size, while
/// `scale_px_per_unit`/`origin_px` below stay logical and untouched, same
/// as `device_pixel_ratio`: `render::scene_slug_glyphs` still owns
/// applying `node_scale` to the *placement*, every frame, from the
/// transform active at render time, not from whatever was active when
/// this glyph's text was expanded. The caller with no such scope active
/// (the overwhelming common case) passes `1.0`, under which this is a
/// complete no-op — identical to every call site before this parameter
/// existed.
pub fn place_slug_run(
    text_system: &dyn TextSystem,
    cache: &mut SlugBlobCache,
    run: &LayoutRun,
    device_pixel_ratio: f32,
    node_scale: f32,
    box_origin_px: [f32; 2],
    color: Color,
) -> SlugRunResult {
    place_slug_run_in(
        text_system,
        cache,
        run,
        device_pixel_ratio,
        node_scale,
        box_origin_px,
        color,
        false,
    )
}

/// Access to a blob cache for one operation at a time, so that a shared cache
/// is never locked while the caller's [`TextSystem`] runs.
pub(crate) trait GlyphBlobs {
    fn with<R>(&mut self, operation: impl FnOnce(&mut SlugBlobCache) -> R) -> R;
}

impl GlyphBlobs for SlugBlobCache {
    fn with<R>(&mut self, operation: impl FnOnce(&mut SlugBlobCache) -> R) -> R {
        operation(self)
    }
}

impl GlyphBlobs for &Mutex<SlugBlobCache> {
    fn with<R>(&mut self, operation: impl FnOnce(&mut SlugBlobCache) -> R) -> R {
        operation(&mut self.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[allow(clippy::too_many_arguments)]
fn place_slug_run_in(
    text_system: &dyn TextSystem,
    cache: &mut impl GlyphBlobs,
    run: &LayoutRun,
    device_pixel_ratio: f32,
    node_scale: f32,
    box_origin_px: [f32; 2],
    color: Color,
    weigh: bool,
) -> SlugRunResult {
    if run.render_class != TextRenderClass::Slug {
        return SlugRunResult::default();
    }
    let rgba = [color.r, color.g, color.b, color.a];
    let mut result = SlugRunResult::default();
    let sfnt_face = text_system.sfnt_face(run.font_id);
    let outset = if weigh {
        text_smoothing::outset(color, run.font_size_px * device_pixel_ratio * node_scale)
    } else {
        0
    };

    for glyph in &run.glyphs {
        let blob_key = SlugGlyphKey::from_run(
            run,
            glyph.glyph_id,
            Affine2Fixed::IDENTITY,
            device_pixel_ratio * node_scale,
        )
        .with_outset(outset);
        // Pen origin in screen space: the glyph's font-unit (0, 0) maps to the
        // baseline point at the glyph's advance position. The adapter applies
        // `bounds * scale` and the y-flip from here.
        let pen_x = box_origin_px[0] + run.origin_x_px + glyph.x_px + glyph.x_offset_px;
        let baseline_y = box_origin_px[1] + run.line_y_baseline_px - glyph.y_offset_px;

        // A color glyph has a picture and no outline.
        if sfnt_face.is_none() && glyph.format == GlyphFormat::ColorBitmap {
            let scale = device_pixel_ratio * node_scale;
            match place_picture(text_system, run, glyph, scale, [pen_x, baseline_y], color.a) {
                Some(picture) => result.pictures.push(picture),
                None if glyph.x_advance_px > 0.0 => result.push_box(glyph.cluster, pen_x),
                None => {}
            }
            continue;
        }

        let extracted = match sfnt_face {
            Some(face) => cache
                .with(|cache| extract_slug_glyph(cache, blob_key, face))
                .ok()
                .map(|blob| (blob, face.units_per_em() as f32)),
            None => match outline_blob(text_system, cache, run, blob_key, glyph.glyph_id) {
                Stored::Blob(blob, units_per_em) => Some((blob, units_per_em)),
                Stored::Blank => continue,
                Stored::Failed => None,
            },
        };

        match extracted {
            Some((blob, units_per_em)) => {
                result.glyphs.push(PlacedSlugGlyph {
                    blob,
                    origin_px: [pen_x, baseline_y],
                    scale_px_per_unit: run.font_size_px / units_per_em,
                    color: rgba,
                    cap_height_px: run.font_size_px,
                    // #261 follow-up scope item 1: `Full`'s own x-axis
                    // grid-fit needs `pack`'s pen-x snap to actually land
                    // on a device pixel — see `PlacedSlugGlyph::snap_pen_x`'s
                    // own doc.
                    snap_pen_x: run.hinting == HintingMode::Full,
                    // #261 review follow-up (P2): every hinted mode, not
                    // just `Full`, needs its baseline on the device-pixel
                    // grid regardless of this run's font size — see
                    // `PlacedSlugGlyph::snap_baseline`'s own doc.
                    snap_baseline: run.hinting != HintingMode::None,
                    // #267: unlike `node_scale` above (now folded into the
                    // hint key, see this function's own doc), rotation has
                    // no meaning for a grid-fit outline computed here — it
                    // only ever applies to on-screen *placement*, which
                    // `render::scene_slug_glyphs` already owns at render
                    // time; this field exists so that seam has somewhere to
                    // write the frame-fresh value, same as `rotation: 0.0`
                    // meant before `node_scale` existed.
                    rotation: 0.0,
                });
            }
            // A later character of a ligature has no outline, and the bitmap
            // lane would draw the character itself.
            None if !glyph.fallback_char.is_some_and(char::is_whitespace)
                && sfnt_face.is_some_and(|face| is_blank(face, glyph.glyph_id)) => {}
            // Extraction failed: degrade this one glyph to the bitmap lane
            // (#171 acceptance: fallible per-glyph fallback) instead of
            // dropping it.
            None if sfnt_face.is_some() => {
                result.bitmap_fallback.push(BitmapFallbackGlyph {
                    cluster: glyph.cluster,
                    fallback_char: glyph.fallback_char,
                    pen_x_px: pen_x,
                });
            }
            // A face of the system gives one box for the cluster: its glyphs
            // are not characters.
            None => result.push_box(glyph.cluster, pen_x),
        }
    }
    result
}

fn is_blank(face: &mikui_text::SfntFace, glyph_id: u32) -> bool {
    u16::try_from(glyph_id)
        .ok()
        .and_then(|id| face.glyph_outline(id).ok())
        .is_some_and(|outline| outline.commands.is_empty())
}

/// What there is to draw for a glyph of a face without an SFNT file.
enum Stored {
    Blob(std::sync::Arc<SlugGlyph>, f32),
    Blank,
    Failed,
}

/// The stored glyph of `key`, else its outline, asked for once.
fn outline_blob(
    text_system: &dyn TextSystem,
    cache: &mut impl GlyphBlobs,
    run: &LayoutRun,
    blob_key: SlugGlyphKey,
    glyph_id: u32,
) -> Stored {
    let stored = cache.with(|cache| {
        if let Some((blob, units_per_em)) = cache.get_with_units_per_em(&blob_key) {
            return Some(Stored::Blob(blob, units_per_em));
        }
        cache.without_blob(&blob_key).map(|failed| {
            if failed {
                Stored::Failed
            } else {
                Stored::Blank
            }
        })
    });
    if let Some(stored) = stored {
        return stored;
    }
    let key = OutlineKey {
        font_id: run.font_id,
        font_generation: run.font_generation,
        glyph_id,
        variations: run.variations.clone(),
        synthesis_flags: run.synthesis_flags,
        transform: Affine2Fixed::IDENTITY,
    };
    let Ok(outline) = text_system.glyph_outline(&key) else {
        cache.with(|cache| cache.remember_without_blob(blob_key, true));
        return Stored::Failed;
    };
    let units_per_em = outline.units_per_em.max(1) as f32;
    // #261: the generic (no concrete `SfntFace`) path has no
    // `extract_slug_glyph` to apply hinting inside — grid-fit here instead,
    // using the same `blob_key.hint` the cache key already carries, so an
    // unhinted run (`hint: None`) takes the exact pre-#261 path. Calling the
    // real `hint_outline` (not `hint_outline_with_zones`) means
    // `HintingMode::Autohint` degrades to plain `Normal` here specifically —
    // this path has no `SfntFace` to read a cmap-backed reference-glyph set
    // from, so there is no `BlueZones` to pass; `extract_slug_glyph`'s own
    // `SfntFace`-backed path is the only one blue zones actually reach (#261
    // follow-up scope item 3).
    let hinted = blob_key.hint.map(|spec| {
        let scale = spec.scale_px_per_unit(units_per_em);
        hint_outline(&outline, scale, spec.mode)
    });
    let shaped = hinted.as_ref().unwrap_or(&outline);
    // The weight goes on the hinted outline, as for an SFNT face.
    let path = match blob_key.outset {
        0 => glyph_outline_to_path(shaped),
        outset => glyph_outline_to_path(&outset_outline(shaped, outset)),
    };
    cache.with(|cache| {
        match cache.encode_with_units_per_em(blob_key.clone(), &path, units_per_em) {
            Ok(blob) => Stored::Blob(blob, units_per_em),
            Err(error) => {
                // A space has no curves.
                let failed = error != SlugEncodeError::EmptyOutline;
                cache.remember_without_blob(blob_key, failed);
                if failed {
                    Stored::Failed
                } else {
                    Stored::Blank
                }
            }
        }
    })
}

fn picture_size(px_per_em: f32) -> u32 {
    let wanted = px_per_em.ceil();
    let large = PICTURE_SIZES[PICTURE_SIZES.len() - 1];
    let mut sizes = PICTURE_SIZES.into_iter();
    sizes.find(|&size| size as f32 >= wanted).unwrap_or(large)
}

/// The picture of a color glyph at its place, `scale` pixels to the logical
/// one. `None` when there is nothing to draw.
fn place_picture(
    text_system: &dyn TextSystem,
    run: &LayoutRun,
    glyph: &LayoutGlyph,
    scale: f32,
    [pen_x, baseline_y]: [f32; 2],
    opacity: f32,
) -> Option<PlacedImage> {
    let size = picture_size(run.font_size_px * scale);
    let picture = text_system.system_picture(run.font_id, glyph.glyph_id, size)?;
    let em = run.font_size_px;
    Some(PlacedImage {
        rect: Rect::new(
            Point::new(pen_x + picture.left * em, baseline_y - picture.top * em),
            Size::new(picture.em_width * em, picture.em_height * em),
        ),
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        corner_radii: CornerRadii::all(0.0),
        source: ImageSource::Pixels {
            width: picture.width,
            height: picture.height,
            rgba: picture.rgba,
            cache_key: (run.font_id, glyph.glyph_id, size),
            opacity,
        },
    })
}

/// Rewrite `primitives`, expanding any [`Primitive::Text`] that resolves (laid
/// out under `slug_font_id`) into at least one [`TextRenderClass::Slug`] run
/// into [`Primitive::SlugGlyph`]s — #171 Part B.2's component call site: every
/// `mikui-core`/`mikui-graphics` widget that renders text lowers to a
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
///
/// `hinting` (#261) is forwarded onto every expanded run's `LayoutSpec`
/// unchanged — `HintingMode::None` (every caller before #261) takes the
/// exact pre-#261 path; a caller that opts into a non-`None` mode gets
/// grid-fit glyphs without this function needing its own hinting logic
/// (`place_slug_run` + `mikui_text::hint_outline` own that).
///
/// `device_pixel_ratio` (#261 follow-up scope item 4) reaches
/// [`place_slug_run`] unchanged — see that function's own doc for exactly
/// where it's used (the hint key only, never glyph placement). A caller
/// with no real DPR concept (an offscreen render, or a test) passes `1.0`,
/// matching every pre-#261-follow-up hinted key's own implicit assumption.
///
/// `primitives` is the *same* flat, ordered stream
/// `crate::render::apply_transform_primitive` walks at render time —
/// [`Primitive::PushTransform`]/[`Primitive::PopTransform`] markers included
/// — so this rewrite tracks its own
/// [`ActiveTransform`](crate::types::ActiveTransform) stack over that same
/// stream (reusing that exact function, rather than re-deriving the
/// composition order) to learn, for each [`Primitive::Text`] it expands,
/// the uniform scale any ancestor scope will apply to it at render time.
/// That scale reaches [`place_slug_run`]'s own `node_scale` — see its doc
/// for why a glyph under a scaled ancestor must be grid-fit at that
/// composed size, not just have it multiplied on afterward (#267 review
/// follow-up). The markers themselves are still pushed through to `out`
/// completely unchanged; only this function's own bookkeeping reads them.
#[allow(clippy::too_many_arguments)] // #261 follow-up scope item 4 added `device_pixel_ratio`; every argument is load-bearing expansion state, same escape hatch as `walker::render_view`/`components::button`.
pub fn expand_slug_text(
    primitives: &[Primitive],
    slug_font_id: Option<FontId>,
    slug_font_id_bold: Option<FontId>,
    slug_font_id_medium: Option<FontId>,
    hinting: HintingMode,
    device_pixel_ratio: f32,
    text_system: &dyn TextSystem,
    cache: &mut SlugBlobCache,
) -> Vec<Primitive> {
    expand_slug_text_in(
        primitives,
        slug_font_id,
        slug_font_id_bold,
        slug_font_id_medium,
        hinting,
        device_pixel_ratio,
        text_system,
        cache,
        &mut (),
        Weighing::here(TextSmoothing::Antialiased),
    )
}

/// Lets a renderer leave a text unexpanded when its clip hides what it would
/// draw. `()` expands everything.
pub(crate) trait HiddenText {
    /// Every primitive, in order, under the transform then active.
    fn see(&mut self, _primitive: &Primitive, _transform: Option<&crate::types::ActiveTransform>) {}
    /// Asked of each text that no transform moves.
    fn hides(&mut self, _text: &Text) -> bool {
        false
    }
    /// What such a text expanded to, when not hidden.
    fn drawn(&mut self, _text: &Text, _expanded: &[Primitive]) {}
}

impl HiddenText for () {}

/// [`expand_slug_text`] over any [`GlyphBlobs`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn expand_slug_text_in(
    primitives: &[Primitive],
    slug_font_id: Option<FontId>,
    slug_font_id_bold: Option<FontId>,
    slug_font_id_medium: Option<FontId>,
    hinting: HintingMode,
    device_pixel_ratio: f32,
    text_system: &dyn TextSystem,
    cache: &mut impl GlyphBlobs,
    hidden: &mut dyn HiddenText,
    weighing: Weighing,
) -> Vec<Primitive> {
    let mut out = Vec::with_capacity(primitives.len());
    let mut transform_stack: Vec<crate::types::ActiveTransform> = Vec::new();
    let mut parts: Vec<TextSmoothing> = Vec::new();
    // Selectable, rich and prepared text comes laid out, a run at a time.
    let positioned = primitives.iter().filter_map(|primitive| match primitive {
        Primitive::PositionedText { run, origin, .. } => Some((&**run, *origin)),
        _ => None,
    });
    let baselines = Baselines::read(
        positioned,
        &[slug_font_id, slug_font_id_bold, slug_font_id_medium],
        text_system,
        device_pixel_ratio,
    );
    for primitive in primitives {
        hidden.see(primitive, transform_stack.last());
        let weigh = weighing.weighs(parts.last().copied());
        match primitive {
            Primitive::PushTransform(_) | Primitive::PopTransform => {
                crate::render::apply_transform_primitive(primitive, &mut transform_stack);
                out.push(primitive.clone());
            }
            Primitive::PushTextSmoothing(part) => parts.push(*part),
            Primitive::PopTextSmoothing => {
                parts.pop();
            }
            Primitive::Text(text) => {
                let still = transform_stack.is_empty();
                if still && hidden.hides(text) {
                    continue;
                }
                let expanded = expand_text_primitive(
                    text,
                    slug_font_id,
                    slug_font_id_bold,
                    slug_font_id_medium,
                    hinting,
                    device_pixel_ratio,
                    active_node_scale(&transform_stack),
                    transform_stack
                        .last()
                        .is_none_or(|t| t.affine == Affine2::IDENTITY),
                    text_system,
                    cache,
                    weigh,
                );
                if still {
                    hidden.drawn(text, &expanded);
                }
                out.extend(expanded);
            }
            Primitive::PositionedText { run, origin, color }
                if run.render_class == TextRenderClass::Slug =>
            {
                let mut run = (**run).clone();
                // One stored outline serves every size of a system face.
                if !text_system.is_system_face(run.font_id) {
                    run.hinting = hinting;
                }
                let upright = transform_stack
                    .last()
                    .is_none_or(|t| t.affine == Affine2::IDENTITY);
                let painted = baselines.of(*origin, &run).filter(|_| upright);
                run.line_y_baseline_px = painted.unwrap_or(run.line_y_baseline_px);
                let mut result = place_slug_run_in(
                    text_system,
                    cache,
                    &run,
                    device_pixel_ratio,
                    active_node_scale(&transform_stack),
                    [origin.x, origin.y],
                    *color,
                    weigh,
                );
                for glyph in &mut result.glyphs {
                    glyph.snap_baseline |= painted.is_some();
                }
                out.extend(result.glyphs.into_iter().map(Primitive::SlugGlyph));
                out.extend(result.pictures.into_iter().map(Primitive::Image));
                for fallback in result.bitmap_fallback {
                    if let Some(ch) = fallback.fallback_char {
                        out.extend(bitmap_box(
                            ch,
                            run.font_size_px,
                            Point::new(fallback.pen_x_px, origin.y + run.line_y_baseline_px),
                            *color,
                        ));
                    }
                }
            }
            // Bitmap glyphs move with their line.
            Primitive::PositionedText { run, origin, color } => {
                let upright = transform_stack
                    .last()
                    .is_none_or(|t| t.affine == Affine2::IDENTITY);
                let mut run = std::sync::Arc::clone(run);
                if let Some(painted) = baselines.of(*origin, &run).filter(|_| upright) {
                    stand_on(std::sync::Arc::make_mut(&mut run), painted);
                }
                out.push(Primitive::PositionedText {
                    run,
                    origin: *origin,
                    color: *color,
                });
            }
            other => out.push(other.clone()),
        }
    }
    out
}

pub(crate) fn has_positioned_slug_text(primitives: &[Primitive]) -> bool {
    primitives.iter().any(|primitive| {
        matches!(primitive, Primitive::PositionedText { run, .. }
            if run.render_class == TextRenderClass::Slug)
    })
}

fn active_node_scale(transform_stack: &[crate::types::ActiveTransform]) -> f32 {
    let raw_node_scale = transform_stack
        .last()
        .map_or(1.0, |t| t.affine.a.hypot(t.affine.b));
    // `render::scene_slug_glyphs` skips drawing this glyph
    // outright once the active transform's own scale collapses
    // below `MIN_VISIBLE_SCALE_PX_PER_UNIT` (#267 review
    // follow-up — `set_scale(node, 0.0)` must make it actually
    // disappear). Folding a literal collapsed scale into the
    // hint key here anyway would still grid-fit (and cache) a
    // real outline for a glyph that is never drawn, wasting a
    // distinct `SlugBlobCache` slot on it. Since the glyph is
    // invisible either way below this threshold, which scale
    // gets hinted at doesn't change what renders — `1.0` keeps
    // the resulting blob identical to this same glyph
    // un-transformed, maximizing the chance of a cache hit
    // against an unrelated un-transformed instance.
    if raw_node_scale.abs() < crate::render::MIN_VISIBLE_SCALE_PX_PER_UNIT {
        1.0
    } else {
        raw_node_scale
    }
}

/// The font's ascent and descent, each rounded to whole device pixels, and the
/// floored half-leading of a line `line` pixels high. A browser's numbers, in
/// device pixels.
fn browser_line(face: &SfntFace, font_size_px: f32, line: f32, dpr: f32) -> (f32, f32, f32) {
    let metrics = face.metrics();
    let scale = font_size_px / f32::from(face.units_per_em()) * dpr;
    let up = (f32::from(metrics.ascender) * scale).round();
    let down = (-f32::from(metrics.descender) * scale).round();
    (up, down, ((line * dpr - up - down) / 2.0).floor())
}

/// A browser lays out in 64ths of a pixel; this also drops float noise.
fn layout_unit(px: f32) -> f32 {
    (px * 64.0).round() / 64.0
}

/// How far below `center` the top of a line must be to stand as the value of a
/// browser's `<input>` does: the font's ascent and descent are centred, whatever
/// the line height.
pub(crate) fn input_line_top(face: &SfntFace, font_size_px: f32, line: f32, dpr: f32) -> f32 {
    let (up, down, half_leading) = browser_line(face, font_size_px, layout_unit(line), dpr);
    -((up + down) / 2.0 + half_leading) / dpr
}

/// Where a browser paints a line's baseline: see [`browser_line`]. The renderer
/// then rounds this, with the text's origin, to a pixel.
///
/// `run` is a run of the line in `face`, the text's own face: its line top and
/// baseline give the line height.
fn browser_baseline(run: &LayoutRun, face: &SfntFace, device_pixel_ratio: f32) -> f32 {
    let metrics = face.metrics();
    let scale = run.font_size_px / f32::from(face.units_per_em());
    let ascent = f32::from(metrics.ascender) * scale;
    let descent = -f32::from(metrics.descender) * scale;
    let top = layout_unit(run.origin_y_px);
    let line = layout_unit(2.0 * (run.line_y_baseline_px - run.origin_y_px) - ascent + descent);

    let dpr = device_pixel_ratio;
    let (up, _, half_leading) = browser_line(face, run.font_size_px, line, dpr);
    top + (half_leading + up) / dpr
}

/// Move `run` to the painted baseline of its line. A bitmap run is drawn from
/// the top of its cell, which goes along; an outline run keeps its line top.
fn stand_on(run: &mut LayoutRun, baseline: f32) {
    if run.render_class == TextRenderClass::Bitmap {
        run.origin_y_px += baseline - run.line_y_baseline_px;
    }
    run.line_y_baseline_px = baseline;
}

/// The text's own face whose lines a run stands on.
type PrimaryOf<'a> = &'a dyn Fn(&LayoutRun) -> Option<FontId>;

/// Each line of a text by its origin and the layout's baseline, with the
/// baseline to paint it on. All runs of a line move together.
pub(crate) struct Baselines {
    lines: HashMap<[u32; 3], f32>,
    device_pixel_ratio: f32,
}

impl Baselines {
    fn key(origin: Point, run: &LayoutRun) -> [u32; 3] {
        [origin.x, origin.y, run.line_y_baseline_px].map(f32::to_bits)
    }

    /// Read the lines of `runs` from their outline runs. `faces` are the
    /// text's own: a line all in their fallbacks stands as one in them would.
    pub(crate) fn read<'a>(
        runs: impl Iterator<Item = (&'a LayoutRun, Point)> + Clone,
        faces: &[Option<FontId>],
        text_system: &dyn TextSystem,
        device_pixel_ratio: f32,
    ) -> Self {
        let mut lines = HashMap::new();
        let outlines = runs.filter(|(run, _)| run.render_class == TextRenderClass::Slug);
        let own = |run: &LayoutRun| faces.contains(&Some(run.font_id)).then_some(run.font_id);
        let fallen_back = |run: &LayoutRun| {
            faces
                .iter()
                .flatten()
                .copied()
                .find(|&face| text_system.is_fallback_of(run.font_id, face))
        };
        // A run in an own face says more than a fallback beside it.
        let primary: [PrimaryOf<'_>; 2] = [&own, &fallen_back];
        for primary in primary {
            for (run, origin) in outlines.clone() {
                if let Some(face) = primary(run).and_then(|id| text_system.sfnt_face(id)) {
                    lines
                        .entry(Self::key(origin, run))
                        .or_insert_with(|| browser_baseline(run, face, device_pixel_ratio));
                }
            }
        }
        Self {
            lines,
            device_pixel_ratio,
        }
    }

    fn of(&self, origin: Point, run: &LayoutRun) -> Option<f32> {
        self.lines.get(&Self::key(origin, run)).copied()
    }

    /// The top of the underline of `run`'s line: the offset below the pixel
    /// row the glyphs stand on, as a browser has it. `None` when the glyphs
    /// keep the layout's baseline.
    pub(crate) fn underline_top(
        &self,
        origin: Point,
        run: &LayoutRun,
        underline: Underline,
    ) -> Option<f32> {
        let baseline = self.of(origin, run)?;
        let dpr = self.device_pixel_ratio;
        // A browser works out an automatic offset in device pixels.
        let offset = match underline.offset {
            DecorationLength::Px(px) => px * dpr,
            DecorationLength::Auto => underline.resolve(run.font_size_px * dpr).0,
        };
        Some((((origin.y + baseline) * dpr).round() + offset).round() / dpr)
    }
}

/// The face a text takes and its lines, or `None` when no face is there for it.
pub(crate) fn layout_text(
    text: &Text,
    [regular, bold, medium]: [Option<FontId>; 3],
    hinting: HintingMode,
    text_system: &dyn TextSystem,
) -> Option<(FontId, Vec<LayoutRun>)> {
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
    let font_id = crate::rich_text::TextFaces {
        regular,
        bold,
        medium,
    }
    .for_weight(text.style.weight);
    let font_id = match font_id {
        Some(font_id) => font_id,
        // The bitmap face takes fonts of the system for what it lacks.
        None if text_system.has_system_fonts() => FontId::BITMAP,
        None => return None,
    };

    let line_height = text.style.line_height_px.max(1.0);
    let max_lines = crate::tessellation::line_budget(text.rect.size.height, line_height);

    let spec = LayoutSpec {
        base_direction: text.style.base_direction,
        font_id,
        font_generation: 0,
        font_size_px: text.style.font_size_px,
        line_height_px: line_height,
        align: map_align(text.style.align),
        max_lines: Some(max_lines),
        hinting,
        variations: VariationSettings::empty(),
        synthesis_flags: 0,
    };
    let runs = text_system.layout(&text.content, &spec, Some(text.rect.size.width));
    Some((font_id, runs))
}

#[allow(clippy::too_many_arguments)] // see `expand_slug_text`'s matching allow, just above.
fn expand_text_primitive(
    text: &Text,
    slug_font_id: Option<FontId>,
    slug_font_id_bold: Option<FontId>,
    slug_font_id_medium: Option<FontId>,
    hinting: HintingMode,
    device_pixel_ratio: f32,
    node_scale: f32,
    upright: bool,
    text_system: &dyn TextSystem,
    cache: &mut impl GlyphBlobs,
    weigh: bool,
) -> Vec<Primitive> {
    if text.content.is_empty() {
        return vec![Primitive::Text(text.clone())];
    }

    let faces = [slug_font_id, slug_font_id_bold, slug_font_id_medium];
    let Some((font_id, mut runs)) = layout_text(text, faces, hinting, text_system) else {
        return vec![Primitive::Text(text.clone())];
    };

    if !draws_outlines(&runs, text.rect.size.width, text_system) {
        return vec![Primitive::Text(text.clone())];
    }

    // A transform moves the text, so its baseline keeps the layout's fraction.
    let baselines = Baselines::read(
        runs.iter()
            .filter(|_| upright)
            .map(|run| (run, text.rect.origin)),
        &[Some(font_id)],
        text_system,
        device_pixel_ratio,
    );
    let painted: Vec<Option<f32>> = runs
        .iter()
        .map(|run| baselines.of(text.rect.origin, run))
        .collect();
    for (run, painted) in runs.iter_mut().zip(&painted) {
        if let Some(painted) = *painted {
            stand_on(run, painted);
        }
    }

    // The bitmap glyph cell's natural height at this font size — every
    // synthesized bitmap-fallback primitive below uses this as its
    // `line_height_px` so `BitmapTextSystem`'s own vertical centering
    // (`(line_height - glyph_height) / 2`, see `bitmap.rs::wrap`) collapses to
    // zero. Using the *original* `text.style.line_height_px` here instead
    // would double-apply a vertical offset on top of the baseline placement
    // below.
    let bmp_height = bitmap_cell_height(text.style.font_size_px);

    let chars: Vec<char> = text.content.chars().collect();
    let mut out = Vec::new();
    for (run, painted) in runs.iter().zip(painted) {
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
            let result = place_slug_run_in(
                text_system,
                cache,
                run,
                device_pixel_ratio,
                node_scale,
                [text.rect.origin.x, text.rect.origin.y],
                text.style.color,
                weigh,
            );
            out.extend(result.glyphs.into_iter().map(|mut glyph| {
                // Large text too: a browser paints every baseline on a pixel.
                glyph.snap_baseline |= painted.is_some();
                Primitive::SlugGlyph(glyph)
            }));
            out.extend(result.pictures.into_iter().map(Primitive::Image));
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
                    if text_system.has_system_fonts() {
                        let baseline = text.rect.origin.y + run.line_y_baseline_px;
                        out.extend(bitmap_box(
                            ch,
                            text.style.font_size_px,
                            Point::new(fallback.pen_x_px, baseline),
                            text.style.color,
                        ));
                        continue;
                    }
                    out.push(bitmap_text_primitive(
                        text,
                        fallback.pen_x_px,
                        origin_y,
                        bmp_height,
                        ch.to_string(),
                    ));
                }
            }
        } else if font_id == FontId::BITMAP || is_system_box(run) {
            // Drawn from its own glyphs: laid out again, a box would go to
            // the system.
            if !run.glyphs.is_empty() {
                out.push(Primitive::PositionedText {
                    run: std::sync::Arc::new(run.clone()),
                    origin: text.rect.origin,
                    color: text.style.color,
                });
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
            let span = bitmap_fallback_span(&run.glyphs);
            if !span.is_empty() {
                out.push(bitmap_text_primitive(
                    text,
                    text.rect.origin.x + run.origin_x_px,
                    origin_y,
                    bmp_height,
                    span,
                ));
            }
        }
    }
    out
}

/// Whether a plain text whose layout is `runs`, in a box `width` wide, is drawn
/// from those runs. Without an outline run, or when a line does not fit, the
/// render pass draws it with the bitmap face instead.
pub(crate) fn draws_outlines(runs: &[LayoutRun], width: f32, system: &dyn TextSystem) -> bool {
    // The bitmap pass cannot draw what system layout made, however narrow
    // the box.
    let made_by_system = |run: &LayoutRun| system.is_system_face(run.font_id) || is_system_box(run);
    if runs.iter().any(made_by_system) {
        return true;
    }
    if !runs
        .iter()
        .any(|run| run.render_class == TextRenderClass::Slug)
    {
        return false;
    }
    // Given `max_lines: Some(1)`, the provider ellipsizes an overflowing line
    // to fit, so most single-line overflow renders through Slug with a
    // `…`/`...` tail. This check covers a box the provider cannot shrink
    // into: one narrower than the ellipsis glyph(s) alone.
    let total_width = runs
        .iter()
        .filter_map(|run| {
            run.glyphs
                .last()
                .map(|g| run.origin_x_px + g.x_px + g.x_advance_px)
        })
        .fold(0.0_f32, f32::max);
    // Alignment can round the final pen fractionally past the stored width.
    // In particular, RTL lines aligned at the right edge must not switch to
    // bitmap because the renderer sums the last advance in a different order.
    let width_tolerance = 2.0 * f32::EPSILON * width.max(1.0);
    total_width <= width + width_tolerance
}

/// A run of the box that system layout puts for what no font has.
pub(crate) fn is_system_box(run: &LayoutRun) -> bool {
    let lacks = |c| is_fallback_glyph(&bitmap_glyph(normalize_bitmap_char(c)));
    run.render_class == TextRenderClass::Bitmap
        && run
            .glyphs
            .iter()
            .any(|glyph| glyph.fallback_char.is_some_and(lacks))
}

/// `ch` as the bitmap face draws it, its cell standing on `foot`. A ready-made
/// run, since laying it out again would ask the fonts of the system.
fn bitmap_box(
    ch: char,
    font_size_px: f32,
    foot: Point,
    color: Color,
) -> impl Iterator<Item = Primitive> {
    let height = bitmap_cell_height(font_size_px);
    let spec = LayoutSpec {
        font_size_px,
        line_height_px: height,
        ..LayoutSpec::default()
    };
    let origin = Point::new(foot.x, foot.y - height);
    BitmapTextSystem::new()
        .layout(ch.encode_utf8(&mut [0; 4]), &spec, None)
        .into_iter()
        .map(move |run| Primitive::PositionedText {
            run: std::sync::Arc::new(run),
            origin,
            color,
        })
}

fn bitmap_cell_height(font_size_px: f32) -> f32 {
    mikui_text::GLYPH_CELL_HEIGHT_PX * mikui_text::bitmap_scale(font_size_px)
}

/// The positioned form of a bitmap run among outline runs: the glyphs the
/// render pass draws for it in a plain text, keeping the source clusters.
pub(crate) fn bitmap_runs(run: &LayoutRun, width: f32, system: &dyn TextSystem) -> Vec<LayoutRun> {
    if is_system_box(run) {
        return vec![run.clone()];
    }
    let height = bitmap_cell_height(run.font_size_px).max(1.0);
    let span = bitmap_fallback_span(&run.glyphs);
    let spec = LayoutSpec {
        font_id: FontId::BITMAP,
        font_size_px: run.font_size_px,
        line_height_px: height,
        max_lines: Some(1),
        ..LayoutSpec::default()
    };
    let room = (width - run.origin_x_px).max(1.0);
    let mut placed = system.layout(&span, &spec, Some(room));
    for part in &mut placed {
        part.origin_x_px += run.origin_x_px;
        part.origin_y_px += run.line_y_baseline_px - height;
        part.line_y_baseline_px = run.line_y_baseline_px;
        for glyph in &mut part.glyphs {
            if let Some(source) = run.glyphs.get(glyph.cluster as usize) {
                glyph.cluster = source.cluster;
            }
        }
    }
    placed
}

/// Reconstruct the literal text a Bitmap-class run's glyphs represent from
/// each glyph's own identity, not from `cluster`/the source text. A
/// synthesized glyph (an ellipsis) names its character directly via
/// `fallback_char`; an ordinary glyph has none, so its character is instead
/// recovered from `glyph_id`, which `SfntProvider::classify` always sets to
/// `normalize_bitmap_char` of the character it stands for — exact for a
/// genuine per-character fallback, where it matches the source text 1:1.
fn bitmap_fallback_span(glyphs: &[mikui_text::LayoutGlyph]) -> String {
    glyphs
        .iter()
        .filter_map(|g| g.fallback_char.or_else(|| char::from_u32(g.glyph_id)))
        .collect()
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
            ..text.style
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_text::{
        normalize_bitmap_char, CompositeTextSystem, FontQuery, GlyphCacheKey, GlyphFormat,
        GlyphImage, LayoutGlyph, LayoutSpec, SfntFace, TextError,
    };
    use mikui_vector::SlugConfig;

    const ABEL: &[u8] = include_bytes!("../../text/tests/fixtures/abel/Abel-Regular.ttf");
    /// The repo's *other* bundled font — alongside [`ABEL`], used wherever a
    /// test's own doc claims "both bundled fonts" rather than one.
    const LATO: &[u8] = include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf");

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
            1.0,
            1.0,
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
        // `mikui-vector`'s own `sfnt_bridge` test suite) rather than relying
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
            1.0,
            1.0,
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
            1.0,
            1.0,
            [0.0, 0.0],
            Color::rgb(1.0, 1.0, 1.0),
        );
        assert!(result.glyphs.is_empty());
        assert!(result.bitmap_fallback.is_empty());
    }

    /// A browser's painted baseline in an `<input>` of a set height, from its
    /// top, in Lato. Padding and border do not change it.
    #[test]
    fn a_fields_value_stands_where_a_browser_puts_it() {
        const HEIGHTS: [f32; 5] = [27.0, 28.0, 32.0, 36.0, 40.0];
        // (screen scale, font size, line height, baseline at each height)
        const CHROME: [(f32, f32, f32, [f32; 5]); 6] = [
            (1.0, 12.0, 16.0, [18.0, 19.0, 21.0, 23.0, 25.0]),
            (1.0, 14.0, 20.0, [19.0, 20.0, 22.0, 24.0, 26.0]),
            (1.0, 16.0, 24.0, [20.0, 21.0, 23.0, 25.0, 27.0]),
            (2.0, 12.0, 16.0, [18.5, 19.0, 21.0, 23.0, 25.0]),
            (2.0, 14.0, 20.0, [19.0, 19.5, 21.5, 23.5, 25.5]),
            (2.0, 16.0, 24.0, [20.0, 20.5, 22.5, 24.5, 26.5]),
        ];
        let mut sys = CompositeTextSystem::new();
        let font = sys
            .register_sfnt_face(std::sync::Arc::from(LATO.to_vec().into_boxed_slice()), 0)
            .expect("Lato registers");
        let mut wrong = Vec::new();
        for (dpr, size, line, baselines) in CHROME {
            for (height, expected) in HEIGHTS.into_iter().zip(baselines) {
                for padding in [0.0, 4.0] {
                    let mut style = crate::theme::WgpuTheme::default().input(true);
                    style.text_style.font_size_px = size;
                    style.text_style.line_height_px = line;
                    style.padding = crate::types::Insets::all(padding);
                    let rect = Rect::new(Point::new(0.0, 10.0), Size::new(150.0, height));
                    let state = crate::text_edit::TextEditState::from_parts("HHHH", 0, Some(4));
                    let mut scene = crate::types::Scene::new(Size::new(200.0, 80.0));
                    let (text_rect, caret) = crate::components::text_field_with_edges(
                        &mut scene,
                        rect,
                        &state,
                        style,
                        &sys,
                        font,
                        true,
                        (rect, crate::types::CornerRadii::all(0.0)),
                        Some((0, 4)),
                        None,
                        Some(dpr),
                    );
                    let text = scene
                        .primitives
                        .iter()
                        .find_map(|p| match p {
                            Primitive::Text(text) => Some(text.clone()),
                            _ => None,
                        })
                        .expect("the value is painted");
                    // The caret goes with the text.
                    assert_eq!(caret.origin.y, text.rect.origin.y);
                    assert_eq!(text_rect.origin.y, text.rect.origin.y);
                    // And all are as high as the line, whatever the padding.
                    assert_eq!(caret.size.height, line);
                    let underline = scene.primitives.iter().any(|p| {
                        matches!(p, Primitive::Quad(quad) if quad.rect.size.height == 1.0
                            && quad.rect.origin.y == text.rect.origin.y + line - 1.0)
                    });
                    assert!(underline, "{size} {height} {padding}");
                    let (_, runs) =
                        layout_text(&text, [Some(font), None, None], HintingMode::None, &sys)
                            .expect("Lato lays out");
                    let origin = text.rect.origin;
                    let lines = Baselines::read(
                        runs.iter().map(|run| (run, origin)),
                        &[Some(font)],
                        &sys,
                        dpr,
                    );
                    let baseline = lines.of(origin, &runs[0]).expect("an outline line");
                    let painted = ((origin.y + baseline) * dpr).round() / dpr - rect.origin.y;
                    if painted != expected {
                        wrong.push((dpr, size, height, padding, painted, expected));
                    }
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "(scale, size, height, padding, painted, browser): {wrong:?}"
        );
    }

    /// Register Lato (not [`ABEL`] — Lato is the real app's Slug font, and
    /// the font whose `:`/`;` are composite glyphs) and lay out `text` at
    /// `font_size_px`.
    fn registered_lato_run(text: &str, font_size_px: f32) -> (CompositeTextSystem, LayoutRun) {
        let mut sys = CompositeTextSystem::new();
        let id = sys
            .register_sfnt_face(std::sync::Arc::from(LATO.to_vec().into_boxed_slice()), 0)
            .expect("Lato registers");
        let spec = LayoutSpec {
            font_id: id,
            font_size_px,
            ..Default::default()
        };
        let runs = sys.layout(text, &spec, None);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].render_class, TextRenderClass::Slug);
        (sys, runs.into_iter().next().unwrap())
    }

    /// #660: before composite-glyph decoding, Lato's `:` and `;` (each two
    /// `period`-component references) decoded `Err(CompositeGlyph)` from
    /// `SfntFace::glyph_outline`, so every one of them degraded to the
    /// bitmap-fallback lane — a 5×7 nearest-neighbor glyph with no hinting,
    /// at a visibly different weight/position than the surrounding Slug
    /// text. `http://localhost:8000/` is the exact string the user saw this
    /// in. This is the render-level regression test: not just that the new
    /// decoder resolves the outline (`sfnt_oracle.rs`'s
    /// `composite_glyph_outline_parity_for_lato_colon_and_semicolon` already
    /// proves that against `ttf-parser`), but that none of these characters
    /// still falls back to the bitmap lane once wired through the real
    /// `place_slug_run` extraction path, at a spread of sizes a URL/label
    /// might actually render at.
    #[test]
    fn colon_semicolon_and_equals_extract_as_slug_in_lato_not_bitmap_fallback() {
        for font_size_px in [10.0f32, 13.0, 16.0, 24.0, 48.0] {
            let (sys, run) = registered_lato_run("http://localhost:8000/;=", font_size_px);
            let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
            let result = place_slug_run(
                &sys,
                &mut cache,
                &run,
                1.0,
                1.0,
                [0.0, 0.0],
                Color::rgb(1.0, 1.0, 1.0),
            );
            assert!(
                result.bitmap_fallback.is_empty(),
                "font_size_px {font_size_px}: every character of \
                 \"http://localhost:8000/;=\" must extract as a Slug glyph \
                 in Lato, got bitmap fallback for cluster(s) {:?}",
                result
                    .bitmap_fallback
                    .iter()
                    .map(|g| g.cluster)
                    .collect::<Vec<_>>()
            );
            // The second `t` of the `tt` ligature has no ink of its own.
            assert_eq!(result.glyphs.len(), run.glyphs.len() - 1);
        }
    }

    /// Lay out a single-glyph "M" run with a given `hinting` mode, through
    /// the concrete-`SfntFace` fast path `place_slug_run` takes in
    /// production (the `sfnt_face.is_some()` branch) — the same path
    /// `registered_run` above exercises, just with `hinting` threaded
    /// through `LayoutSpec` instead of defaulted to `None`.
    fn registered_run_with_hinting(
        font_size_px: f32,
        hinting: HintingMode,
    ) -> (CompositeTextSystem, LayoutRun) {
        registered_run_with_hinting_and_text("M", font_size_px, hinting)
    }

    /// [`registered_run_with_hinting`], with the laid-out text as a
    /// parameter instead of hard-coded to `"M"` — lets a test exercise a
    /// specific glyph (e.g. `'o'`, for a blue-zone fixture) through the
    /// exact same production path.
    fn registered_run_with_hinting_and_text(
        text: &str,
        font_size_px: f32,
        hinting: HintingMode,
    ) -> (CompositeTextSystem, LayoutRun) {
        let mut sys = CompositeTextSystem::new();
        let id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .expect("Abel registers");
        let spec = LayoutSpec {
            font_id: id,
            font_size_px,
            hinting,
            ..Default::default()
        };
        let runs = sys.layout(text, &spec, None);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].render_class, TextRenderClass::Slug);
        assert_eq!(
            runs[0].hinting, hinting,
            "LayoutRun must carry the LayoutSpec's hinting mode through unchanged"
        );
        (sys, runs.into_iter().next().unwrap())
    }

    /// #261 acceptance, exercised at the renderer-glue boundary: a run laid
    /// out with `HintingMode::Light` places a measurably different Slug blob
    /// than the same run at `HintingMode::None`, through the exact
    /// `place_slug_run` call site every component's text goes through.
    #[test]
    fn hinting_mode_changes_the_placed_blob_through_the_real_layout_to_render_path() {
        let (sys_none, run_none) = registered_run_with_hinting(13.0, HintingMode::None);
        let (sys_light, run_light) = registered_run_with_hinting(13.0, HintingMode::Light);

        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let unhinted = place(&sys_none, &mut cache, &run_none, 0.0);
        let hinted = place(&sys_light, &mut cache, &run_light, 0.0);

        assert_ne!(
            unhinted.blob.curves, hinted.blob.curves,
            "HintingMode::Light must grid-fit at least one curve point \
             differently from HintingMode::None at the same size"
        );
    }

    /// #261 follow-up scope item 4, exercised at the same renderer-glue
    /// boundary as the test just above: `place_slug_run`'s own
    /// `device_pixel_ratio` parameter must reach the hint key (so the same
    /// logical size grid-fits differently at a different DPR, producing a
    /// distinct cached blob) while leaving `PlacedSlugGlyph::scale_px_per_unit`
    /// — the render-time placement scale `mikui-vector2d-wgpu::pack` uses —
    /// untouched. Catches the exact silent-no-op failure mode where DPR
    /// changes the cache key but the hinting pass itself still reads a
    /// logical scale.
    #[test]
    fn device_pixel_ratio_changes_the_hinted_blob_but_not_the_placement_scale() {
        let (sys, run) = registered_run_with_hinting(13.0, HintingMode::Light);
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));

        let at_dpr_1 = place_slug_run(
            &sys,
            &mut cache,
            &run,
            1.0,
            1.0,
            [0.0, 0.0],
            Color::rgb(1.0, 1.0, 1.0),
        );
        let at_dpr_2 = place_slug_run(
            &sys,
            &mut cache,
            &run,
            2.0,
            1.0,
            [0.0, 0.0],
            Color::rgb(1.0, 1.0, 1.0),
        );
        assert_eq!(at_dpr_1.glyphs.len(), 1);
        assert_eq!(at_dpr_2.glyphs.len(), 1);

        assert_ne!(
            at_dpr_1.glyphs[0].blob.curves, at_dpr_2.glyphs[0].blob.curves,
            "a device_pixel_ratio change must reach the hint key and grid-fit \
             a physically-larger outline, not silently hint at the same \
             logical scale regardless of DPR"
        );
        assert_eq!(
            at_dpr_1.glyphs[0].scale_px_per_unit, at_dpr_2.glyphs[0].scale_px_per_unit,
            "placement scale stays logical — only the hint key's own grid-fit \
             scale is physical (see SlugHintSpec::scale_px_per_unit's doc)"
        );
    }

    /// The `node_scale` counterpart of
    /// `device_pixel_ratio_changes_the_hinted_blob_but_not_the_placement_scale`
    /// just above (#267 review follow-up): an ancestor
    /// `Primitive::PushTransform` scope's own uniform scale must reach the
    /// hint key exactly the same way `device_pixel_ratio` does — grid-fit a
    /// physically-larger outline, while leaving `scale_px_per_unit` (the
    /// *logical* placement scale `render::scene_slug_glyphs` itself
    /// multiplies by this same `node_scale`, every frame, from whatever
    /// transform is active at render time) untouched. Catches the exact bug
    /// this parameter was added for: scaling an already-hinted outline
    /// after the fact instead of hinting at the real final size.
    #[test]
    fn node_scale_changes_the_hinted_blob_but_not_the_placement_scale() {
        let (sys, run) = registered_run_with_hinting(13.0, HintingMode::Normal);
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));

        let at_scale_1 = place_slug_run(
            &sys,
            &mut cache,
            &run,
            1.0,
            1.0,
            [0.0, 0.0],
            Color::rgb(1.0, 1.0, 1.0),
        );
        let at_scale_1_5 = place_slug_run(
            &sys,
            &mut cache,
            &run,
            1.0,
            1.5,
            [0.0, 0.0],
            Color::rgb(1.0, 1.0, 1.0),
        );
        assert_eq!(at_scale_1.glyphs.len(), 1);
        assert_eq!(at_scale_1_5.glyphs.len(), 1);

        assert_ne!(
            at_scale_1.glyphs[0].blob.curves, at_scale_1_5.glyphs[0].blob.curves,
            "a node_scale change must reach the hint key and grid-fit a \
             physically-larger outline, not silently hint at the \
             pre-transform logical scale regardless of any active \
             PushTransform scope"
        );
        assert_eq!(
            at_scale_1.glyphs[0].scale_px_per_unit, at_scale_1_5.glyphs[0].scale_px_per_unit,
            "placement scale stays logical here too — render::scene_slug_glyphs \
             applies node_scale to placement itself, every frame, so this \
             function must not apply it a second time"
        );

        // The reviewer's own named repro: a 13px run under node_scale 1.5 is
        // hinted at a *physically different* size than the same 13px run
        // hinted directly at the composed 19.5px — grid-fitting at 13px and
        // scaling the result by 1.5 is not the same operation as hinting at
        // 19.5px to begin with. Grid decisions made at 13px's own grid don't
        // scale back up to the decisions hinting would have made at 19.5px's
        // (finer) grid — measured directly against an 'H' in both bundled
        // fonts, this is a half-physical-pixel difference in where the
        // cap-height's top edge lands, matching the reviewer's own 13.5px
        // vs. 14px numbers.
        let (sys_full, run_full) = registered_run_with_hinting(19.5, HintingMode::Normal);
        let mut cache_full = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let at_the_real_size = place_slug_run(
            &sys_full,
            &mut cache_full,
            &run_full,
            1.0,
            1.0,
            [0.0, 0.0],
            Color::rgb(1.0, 1.0, 1.0),
        );
        assert_eq!(at_the_real_size.glyphs.len(), 1);
        assert_eq!(
            at_scale_1_5.glyphs[0].blob.curves, at_the_real_size.glyphs[0].blob.curves,
            "hinting a 13px run under an active node_scale of 1.5 must grid-fit \
             the exact same curves as hinting the same text directly at the \
             composed 19.5px size — scaling an already-hinted 13px outline \
             by 1.5 afterward is a different (and wrong) operation"
        );
    }

    /// #261 follow-up scope item 3, exercised at the same renderer-glue
    /// boundary as the two tests above: `Autohint`'s blue-zone pass must
    /// actually be reachable through the real production path
    /// (`place_slug_run`'s `sfnt_face.is_some()` branch, which calls
    /// `extract_slug_glyph` with `face.blue_zones()`) and not just through
    /// `hint_outline_with_zones` called directly in `mikui-text`'s own
    /// tests — catches the same silent-no-op risk the DPR test above
    /// catches for `device_pixel_ratio`. `'o'` at 73.3px is the exact
    /// fixture `mikui-text`'s own
    /// `autohint_restores_an_overshoot_normal_independently_collapses`
    /// uses, where `Normal`'s independent rounding collapses `'o'`'s true
    /// overshoot and `Autohint`'s zone restores it.
    #[test]
    fn autohint_blue_zones_change_the_placed_blob_through_the_real_layout_to_render_path() {
        let (sys_normal, run_normal) =
            registered_run_with_hinting_and_text("o", 73.3, HintingMode::Normal);
        let (sys_autohint, run_autohint) =
            registered_run_with_hinting_and_text("o", 73.3, HintingMode::Autohint);

        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let normal = place(&sys_normal, &mut cache, &run_normal, 0.0);
        let autohint = place(&sys_autohint, &mut cache, &run_autohint, 0.0);

        assert_ne!(
            normal.blob.curves, autohint.blob.curves,
            "Autohint's blue-zone pass must reach the real production path and \
             restore 'o'’s overshoot that Normal's independent rounding collapses \
             at 73.3px, not silently fall back to Normal's own output"
        );
    }

    /// #261 follow-up scope item 1: `place_slug_run` must set
    /// `PlacedSlugGlyph::snap_pen_x` exactly for `HintingMode::Full`, and
    /// leave it `false` for every other mode — a regression here would
    /// pass every other test (`pack`'s own tests cover the flag once set;
    /// the hinting tests above cover the x-axis grid-fit itself) while
    /// `Full`'s pen-x snap silently stops reaching production.
    #[test]
    fn place_slug_run_sets_snap_pen_x_only_for_full() {
        for (hinting, expected) in [
            (HintingMode::None, false),
            (HintingMode::Light, false),
            (HintingMode::Normal, false),
            (HintingMode::Full, true),
            (HintingMode::Autohint, false),
        ] {
            let (sys, run) = registered_run_with_hinting(13.0, hinting);
            let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
            let placed = place(&sys, &mut cache, &run, 0.0);
            assert_eq!(
                placed.snap_pen_x, expected,
                "{hinting:?} must set snap_pen_x = {expected}"
            );
        }
    }

    /// #261 review follow-up (P2): `place_slug_run` must set
    /// `PlacedSlugGlyph::snap_baseline` for every hinted mode, not just
    /// `Full` the way `snap_pen_x` does — a hinted run's grid-fitted y
    /// edges need the baseline they're relative to on the device-pixel
    /// grid regardless of which hinting mode produced them.
    #[test]
    fn place_slug_run_sets_snap_baseline_for_every_hinted_mode() {
        for (hinting, expected) in [
            (HintingMode::None, false),
            (HintingMode::Light, true),
            (HintingMode::Normal, true),
            (HintingMode::Full, true),
            (HintingMode::Autohint, true),
        ] {
            let (sys, run) = registered_run_with_hinting(13.0, hinting);
            let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
            let placed = place(&sys, &mut cache, &run, 0.0);
            assert_eq!(
                placed.snap_baseline, expected,
                "{hinting:?} must set snap_baseline = {expected}"
            );
        }
    }

    /// `HintingMode::None` is the default on every `LayoutSpec`, so a caller
    /// that never mentions hinting at all (every call site before #261) must
    /// place byte-identical glyphs to one that explicitly asks for `None`.
    #[test]
    fn default_hinting_mode_is_none_and_unchanged() {
        assert_eq!(LayoutSpec::default().hinting, HintingMode::None);
        let (sys_default, run_default) = registered_run(13.0);
        let (sys_explicit, run_explicit) = registered_run_with_hinting(13.0, HintingMode::None);

        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let a = place(&sys_default, &mut cache, &run_default, 0.0);
        let b = place(&sys_explicit, &mut cache, &run_explicit, 0.0);
        assert_eq!(a.blob.curves, b.blob.curves);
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
                base_direction: Default::default(),
                font: crate::types::FontFaceId(0),
                font_size_px,
                line_height_px,
                color: Color::rgb(1.0, 1.0, 1.0),
                align: TextAlign::Start,
                weight: crate::types::FontWeight::Regular,
            },
        };
        let primitives = vec![Primitive::Text(text.clone())];
        (text, primitives)
    }

    /// A browser rounds the font's ascent and descent to whole device pixels,
    /// floors the half-leading, then paints the baseline on a whole pixel.
    #[test]
    fn a_baseline_is_where_a_browser_paints_it() {
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(LATO.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let painted = |top: f32, size: f32, line: f32, dpr: f32, scale: Option<f32>| {
            let (mut text, _) = text_primitive("H", size);
            text.rect.origin.y = top;
            text.rect.size.height = line;
            text.style.line_height_px = line;
            let mut primitives = Vec::new();
            primitives.extend(scale.map(|scale| {
                Primitive::PushTransform(crate::types::NodeTransform {
                    pivot: Point::new(0.0, 0.0),
                    rotation: 0.0,
                    scale,
                    opacity: 1.0,
                })
            }));
            primitives.push(Primitive::Text(text));
            let glyph = expand_slug_text(
                &primitives,
                Some(font_id),
                None,
                None,
                HintingMode::None,
                dpr,
                &sys,
                &mut SlugBlobCache::new(SlugConfig::new(16, 16, 1)),
            )
            .into_iter()
            .find_map(|p| match p {
                Primitive::SlugGlyph(glyph) => Some(glyph),
                _ => None,
            })
            .expect("a Slug glyph");
            (glyph.origin_px[1], glyph.snap_baseline)
        };
        // Lato: ascent 0.987 em, descent 0.213 em.
        // (top, size, line height, scale, baseline in device pixels)
        for (top, size, line, dpr, expected) in [
            (30.0, 14.0, 20.0, 1.0, 45.0),
            (51.25, 14.0, 20.0, 1.0, 66.0),
            (77.0, 12.8, 19.2, 1.0, 91.0),
            (111.1875, 14.0, 14.0, 1.0, 123.0),
            (51.25, 14.0, 20.0, 2.0, 134.0),
            (30.0, 14.0, 20.0, 2.0, 91.0),
            (10.25, 24.0, 32.0, 1.0, 35.0),
        ] {
            let (y, snaps) = painted(top, size, line, dpr, None);
            assert!(snaps, "{size}px lands on a whole pixel");
            assert_eq!(
                (y * dpr).round(),
                expected,
                "top {top} size {size} at {dpr}x"
            );
        }
        // Inside a transform the layout's own fraction stays.
        let (y, snaps) = painted(30.0, 24.0, 32.0, 1.0, Some(2.0));
        assert!(!snaps);
        assert!((y - 55.29).abs() < 0.02, "{y}");
    }

    /// A line whose glyphs all come from fallback faces stands where the
    /// text's own face puts it.
    #[test]
    fn a_line_of_fallback_glyphs_stands_on_the_primary_baseline() {
        let mut sys = CompositeTextSystem::new();
        let mut face = |bytes: &[u8]| {
            sys.register_sfnt_face(std::sync::Arc::from(bytes.to_vec().into_boxed_slice()), 0)
                .unwrap()
        };
        let (primary, fallback) = (face(ABEL), face(LATO));
        sys.set_fallback_chain(primary, &[fallback]).unwrap();
        let (mut text, _) = text_primitive("H", 14.0);
        text.rect.origin.y = 51.25;
        text.rect.size.height = 20.0;
        text.style.line_height_px = 20.0;
        let spec = LayoutSpec {
            font_id: primary,
            font_size_px: 14.0,
            line_height_px: 20.0,
            ..LayoutSpec::default()
        };
        // Glyph baselines, then the feet of the bitmap boxes.
        let painted = |sys: &dyn TextSystem, content: &str, positioned: bool, dpr: f32| {
            let primitives = if positioned {
                sys.layout(content, &spec, None)
                    .into_iter()
                    .map(|run| Primitive::PositionedText {
                        run: std::sync::Arc::new(run),
                        origin: text.rect.origin,
                        color: text.style.color,
                    })
                    .collect()
            } else {
                vec![Primitive::Text(Text {
                    content: content.to_string(),
                    ..text.clone()
                })]
            };
            let (mut glyphs, mut boxes) = (Vec::new(), Vec::new());
            for primitive in expand_slug_text(
                &primitives,
                Some(primary),
                None,
                None,
                HintingMode::None,
                dpr,
                sys,
                &mut SlugBlobCache::new(SlugConfig::new(16, 16, 1)),
            ) {
                match primitive {
                    Primitive::SlugGlyph(g) => glyphs.push((g.origin_px[1], g.snap_baseline)),
                    Primitive::PositionedText { run, origin, .. } => {
                        // A bitmap cell is drawn from its top.
                        boxes.push(origin.y + run.origin_y_px + run.line_ascent_px)
                    }
                    Primitive::Text(t) => boxes.push(t.rect.height_end()),
                    _ => {}
                }
            }
            (glyphs, boxes)
        };
        // 'Ω' is only in the fallback face.
        assert_eq!(sys.layout("Ω", &spec, None)[0].font_id, fallback);
        for (positioned, dpr) in [(false, 1.0), (false, 2.0), (true, 1.0), (true, 2.0)] {
            let own = painted(&sys, "H", positioned, dpr).0[0];
            assert!(own.1);
            let (glyphs, _) = painted(&sys, "Ω", positioned, dpr);
            assert_eq!(glyphs, [own], "positioned {positioned} at {dpr}x");
            // A bitmap box stays with its line.
            let (glyphs, boxes) = painted(&sys, "Ω🦀", positioned, dpr);
            assert_eq!(glyphs, [own], "positioned {positioned} at {dpr}x");
            assert_eq!(boxes.len(), 1);
            assert!((boxes[0] - own.0).abs() < 0.001, "{boxes:?} {own:?}");
        }
        // The box of system layout is drawn from its own glyphs.
        let boxed = SystemBoxes(sys);
        for positioned in [false, true] {
            let (glyphs, boxes) = painted(&boxed, "Ω🦀", positioned, 1.0);
            assert_eq!(boxes.len(), 1);
            assert!(
                (boxes[0] - glyphs[0].0).abs() < 0.001,
                "positioned {positioned}: {boxes:?} {glyphs:?}"
            );
        }
    }

    /// Lays out the crab as system layout does what no font has.
    struct SystemBoxes(CompositeTextSystem);

    impl TextSystem for SystemBoxes {
        fn resolve_font(&self, query: &FontQuery) -> Option<FontId> {
            self.0.resolve_font(query)
        }

        fn register_font_bytes(
            &self,
            bytes: std::sync::Arc<[u8]>,
            index: u32,
        ) -> Result<FontId, TextError> {
            self.0.register_font_bytes(bytes, index)
        }

        fn layout(
            &self,
            text: &str,
            spec: &LayoutSpec,
            max_width_px: Option<f32>,
        ) -> Vec<LayoutRun> {
            let mut runs = self.0.layout(text, spec, max_width_px);
            for run in &mut runs {
                if run.render_class == TextRenderClass::Bitmap {
                    for glyph in &mut run.glyphs {
                        glyph.fallback_char = Some('🦀');
                    }
                }
            }
            runs
        }

        fn rasterize(&self, key: GlyphCacheKey) -> Result<GlyphImage, TextError> {
            self.0.rasterize(key)
        }

        fn sfnt_face(&self, font_id: FontId) -> Option<&SfntFace> {
            self.0.sfnt_face(font_id)
        }

        fn families(&self) -> Vec<String> {
            self.0.families()
        }

        fn is_fallback_of(&self, face: FontId, primary: FontId) -> bool {
            self.0.is_fallback_of(face, primary)
        }
    }

    #[test]
    fn a_fully_mapped_string_expands_entirely_to_slug_glyphs() {
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let (_, primitives) = text_primitive("Mag", 16.0);

        let expanded = expand_slug_text(
            &primitives,
            Some(font_id),
            None,
            None,
            HintingMode::None,
            1.0,
            &sys,
            &mut cache,
        );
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

    /// #261 acceptance, at `expand_slug_text`'s own public boundary (the
    /// component call site every widget's text goes through): the
    /// `hinting` parameter reaches the placed `PlacedSlugGlyph`s, not just
    /// the lower-level `LayoutSpec`/`place_slug_run` plumbing already
    /// covered above.
    #[test]
    fn expand_slug_text_hinting_parameter_reaches_the_placed_glyphs() {
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();
        let (_, primitives) = text_primitive("Mag", 13.0);

        let mut cache_none = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let unhinted = expand_slug_text(
            &primitives,
            Some(font_id),
            None,
            None,
            HintingMode::None,
            1.0,
            &sys,
            &mut cache_none,
        );
        let mut cache_light = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let hinted = expand_slug_text(
            &primitives,
            Some(font_id),
            None,
            None,
            HintingMode::Light,
            1.0,
            &sys,
            &mut cache_light,
        );

        let blobs_of = |primitives: &[Primitive]| -> Vec<_> {
            primitives
                .iter()
                .filter_map(|p| match p {
                    Primitive::SlugGlyph(g) => Some(g.blob.curves.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_ne!(
            blobs_of(&unhinted),
            blobs_of(&hinted),
            "HintingMode::Light must change at least one placed glyph's blob"
        );
    }

    /// #267 review follow-up, at `expand_slug_text`'s own public boundary:
    /// a `Text` primitive nested inside a real `Primitive::PushTransform`
    /// scope (not just `place_slug_run`'s own `node_scale` parameter in
    /// isolation — see
    /// `node_scale_changes_the_hinted_blob_but_not_the_placement_scale` for
    /// that) must have its ancestor scope's own scale actually discovered
    /// from the primitive stream and reach the hint key. A 13px 'H' under
    /// `scale: 1.5` must grid-fit identically to the same 'H' laid out
    /// directly at the composed 19.5px, with no transform scope at all —
    /// the reviewer's own named repro (measured in both bundled fonts; see
    /// `node_scale_changes_the_hinted_blob_but_not_the_placement_scale`'s own
    /// doc for the actual half-pixel numbers), end to end through the real
    /// component call site this time, not the lower-level plumbing.
    #[test]
    fn expand_slug_text_folds_an_ancestor_push_transform_s_scale_into_the_hint_key() {
        for font_bytes in [ABEL, LATO] {
            let mut sys = CompositeTextSystem::new();
            let font_id = sys
                .register_sfnt_face(
                    std::sync::Arc::from(font_bytes.to_vec().into_boxed_slice()),
                    0,
                )
                .unwrap();

            let (_, text_primitives) = text_primitive("H", 13.0);
            let mut scaled_primitives =
                vec![Primitive::PushTransform(crate::types::NodeTransform {
                    pivot: Point::new(0.0, 0.0),
                    rotation: 0.0,
                    scale: 1.5,
                    opacity: 1.0,
                })];
            scaled_primitives.extend(text_primitives);
            scaled_primitives.push(Primitive::PopTransform);

            let mut cache_scaled = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
            let scaled = expand_slug_text(
                &scaled_primitives,
                Some(font_id),
                None,
                None,
                HintingMode::Normal,
                1.0,
                &sys,
                &mut cache_scaled,
            );

            let (_, direct_primitives) = text_primitive("H", 19.5);
            let mut cache_direct = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
            let direct = expand_slug_text(
                &direct_primitives,
                Some(font_id),
                None,
                None,
                HintingMode::Normal,
                1.0,
                &sys,
                &mut cache_direct,
            );

            let blobs_of = |primitives: &[Primitive]| -> Vec<_> {
                primitives
                    .iter()
                    .filter_map(|p| match p {
                        Primitive::SlugGlyph(g) => Some(g.blob.curves.clone()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                blobs_of(&scaled),
                blobs_of(&direct),
                "a 13px 'H' under an ancestor PushTransform scale of 1.5 must grid-fit \
                 the same curves as the same 'H' laid out directly at the composed \
                 19.5px size — the PushTransform markers must still be present, and \
                 still carry every other primitive through unchanged"
            );
            assert_eq!(
                scaled
                    .iter()
                    .filter(|p| matches!(p, Primitive::PushTransform(_)))
                    .count(),
                1,
                "expand_slug_text must still pass PushTransform through to the output \
                 unchanged, not consume it while tracking its own scale"
            );
            assert_eq!(
                scaled
                    .iter()
                    .filter(|p| matches!(p, Primitive::PopTransform))
                    .count(),
                1,
                "expand_slug_text must still pass PopTransform through to the output \
                 unchanged"
            );
        }
    }

    /// #267 review follow-up: an ancestor `PushTransform` scale collapsed to
    /// (or near) zero — `set_scale(node, 0.0)` is an explicit, supported
    /// case `render::scene_slug_glyphs` skips drawing outright, below
    /// `render::MIN_VISIBLE_SCALE_PX_PER_UNIT`. Below that same threshold,
    /// this function clamps `node_scale` to `1.0` before it reaches the hint
    /// key — not because a literal `0.0` would otherwise be unsafe (a
    /// `scale_px_per_unit` of exactly `0.0` hints identically to the raw,
    /// un-grid-fit outline, with every coordinate finite — see this test's
    /// own `0.0`/`1e-5` cases, and the un-clamped `3e-4` case just past the
    /// threshold, which never reaches blob equality with the clamped cases
    /// because hinting *does* run there, with `size_px_q26_6` rounding to
    /// `0` purely by coincidence of the numbers involved) — but so a glyph
    /// that is never drawn shares the same cached blob as the same glyph
    /// un-transformed, rather than wasting a distinct `SlugBlobCache` slot
    /// on a blob nothing ever shows.
    #[test]
    fn expand_slug_text_handles_an_ancestor_scale_collapsed_to_zero() {
        let mut sys = CompositeTextSystem::new();
        let font_id = sys
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .unwrap();

        let (_, baseline_primitives) = text_primitive("Mag", 13.0);
        let mut baseline_cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let baseline = expand_slug_text(
            &baseline_primitives,
            Some(font_id),
            None,
            None,
            HintingMode::Normal,
            1.0,
            &sys,
            &mut baseline_cache,
        );
        let baseline_blobs: Vec<_> = baseline
            .iter()
            .filter_map(|p| match p {
                Primitive::SlugGlyph(g) => Some(g.blob.curves.clone()),
                _ => None,
            })
            .collect();

        // `3e-4` sits *above* `render::MIN_VISIBLE_SCALE_PX_PER_UNIT` (1e-4)
        // — this function's own clamp leaves it alone, and
        // `render::scene_slug_glyphs` actually draws it — yet
        // `size_px_q26_6 = round(13.0 * 3e-4 * 64.0) = round(0.2496) = 0`
        // still rounds to zero, purely because of how small the composed
        // size is at this particular font size. A real `scale_px_per_unit`
        // of `0.0` reaches `hint_outline` here un-clamped, same as the
        // clamped cases below reach it post-clamp — just arrived at
        // differently, so it gets the weaker (no-panic, finite-coordinates)
        // assertions only, not blob equality against the unscaled baseline.
        for (collapsed_scale, expect_blob_equals_baseline) in
            [(0.0f32, true), (1e-5, true), (3e-4, false)]
        {
            let (_, text_primitives) = text_primitive("Mag", 13.0);
            let mut primitives = vec![Primitive::PushTransform(crate::types::NodeTransform {
                pivot: Point::new(0.0, 0.0),
                rotation: 0.0,
                scale: collapsed_scale,
                opacity: 1.0,
            })];
            primitives.extend(text_primitives);
            primitives.push(Primitive::PopTransform);

            let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
            let expanded = expand_slug_text(
                &primitives,
                Some(font_id),
                None,
                None,
                HintingMode::Normal,
                1.0,
                &sys,
                &mut cache,
            );

            let text_fallbacks = expanded
                .iter()
                .filter(|p| matches!(p, Primitive::Text(_)))
                .count();
            assert_eq!(
                text_fallbacks, 0,
                "collapsed_scale {collapsed_scale}: every glyph must still extract \
                 cleanly through Slug, not degrade to a bitmap-fallback Text \
                 primitive"
            );

            let glyphs: Vec<_> = expanded
                .iter()
                .filter_map(|p| match p {
                    Primitive::SlugGlyph(g) => Some(g),
                    _ => None,
                })
                .collect();
            assert_eq!(
                glyphs.len(),
                3,
                "collapsed_scale {collapsed_scale}: 'M', 'a', 'g' are each one \
                 drawable Slug glyph"
            );
            for glyph in &glyphs {
                for curve in &glyph.blob.curves {
                    for p in [curve.p0, curve.p1, curve.p2] {
                        assert!(
                            p.x.is_finite() && p.y.is_finite(),
                            "collapsed_scale {collapsed_scale}: every hinted curve \
                             coordinate must stay finite, got {p:?}"
                        );
                    }
                }
            }
            if expect_blob_equals_baseline {
                let collapsed_blobs: Vec<_> =
                    glyphs.iter().map(|g| g.blob.curves.clone()).collect();
                assert_eq!(
                    collapsed_blobs, baseline_blobs,
                    "collapsed_scale {collapsed_scale}: a glyph never drawn at this \
                     scale (render::scene_slug_glyphs skips it) must grid-fit \
                     identically to the same text un-transformed, not some other \
                     degenerate geometry — otherwise a collapsed instance silently \
                     wastes a distinct SlugBlobCache slot for a blob nothing ever \
                     shows"
                );
            }
        }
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
                base_direction: Default::default(),
                font: crate::types::FontFaceId(0),
                font_size_px,
                line_height_px,
                color: Color::rgb(1.0, 1.0, 1.0),
                align: TextAlign::Start,
                weight: crate::types::FontWeight::Bold,
            },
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

        let expanded = expand_slug_text(
            &primitives,
            Some(font_id),
            None,
            None,
            HintingMode::None,
            1.0,
            &sys,
            &mut cache,
        );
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
            HintingMode::None,
            1.0,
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
            HintingMode::None,
            1.0,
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

        let expanded = expand_slug_text(
            &primitives,
            Some(font_id),
            None,
            None,
            HintingMode::None,
            1.0,
            &sys,
            &mut cache,
        );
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
    /// real font whose ellipsis/dot glyph was, at the time, a composite
    /// outline `mikui-vector`'s SFNT-to-Slug bridge rejected outright
    /// (that font can't be bundled here; #660 later added composite-glyph
    /// decoding for the common explicit-offset shape, so this specific
    /// failure mode is now narrower than "any composite outline" — but
    /// the bridge can still fail to extract an outline for other reasons,
    /// which is what this synthesizes instead).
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

        let expanded = expand_slug_text(
            &primitives,
            Some(font_id),
            None,
            None,
            HintingMode::None,
            1.0,
            &sys,
            &mut cache,
        );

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

        let expanded = expand_slug_text(
            &primitives,
            None,
            None,
            None,
            HintingMode::None,
            1.0,
            &sys,
            &mut cache,
        );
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

        let expanded = expand_slug_text(
            &primitives,
            Some(font_id),
            None,
            None,
            HintingMode::None,
            1.0,
            &sys,
            &mut cache,
        );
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

        let expanded = expand_slug_text(
            &primitives,
            Some(font_id),
            None,
            None,
            HintingMode::None,
            1.0,
            &sys,
            &mut cache,
        );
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

        let expanded = expand_slug_text(
            &primitives,
            Some(font_id),
            None,
            None,
            HintingMode::None,
            1.0,
            &sys,
            &mut cache,
        );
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

        let expanded = expand_slug_text(
            &primitives,
            Some(font_id),
            None,
            None,
            HintingMode::None,
            1.0,
            &sys,
            &mut cache,
        );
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

        let expanded = expand_slug_text(
            &primitives,
            Some(font_id),
            None,
            None,
            HintingMode::None,
            1.0,
            &sys,
            &mut cache,
        );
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

        let expanded = expand_slug_text(
            &primitives,
            Some(font_id),
            None,
            None,
            HintingMode::None,
            1.0,
            &sys,
            &mut cache,
        );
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
                base_direction: Default::default(),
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

        let expanded = expand_slug_text(
            &primitives,
            Some(font_id),
            None,
            None,
            HintingMode::None,
            1.0,
            &sys,
            &mut cache,
        );
        let fallback_text = expanded
            .iter()
            .find_map(|p| match p {
                Primitive::Text(t) => Some(t.clone()),
                _ => None,
            })
            .expect("中 must still produce a bitmap-fallback Text primitive");
        // Where 'M' of the same line stands, on the browser's pixel.
        let painted_baseline = expanded
            .iter()
            .find_map(|p| match p {
                Primitive::SlugGlyph(glyph) => Some(glyph.origin_px[1]),
                _ => None,
            })
            .expect("M draws through Slug");

        let expected_origin_y = painted_baseline - bmp_height;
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
        let expanded = expand_slug_text(
            &primitives,
            None,
            None,
            None,
            HintingMode::None,
            1.0,
            &sys,
            &mut cache,
        );
        assert_eq!(expanded, vec![quad]);
    }
}
