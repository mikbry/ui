#![forbid(unsafe_code)]
//! # mikui-vector2d-wgpu — native WGPU adapter for the Slug glyph lane
//!
//! This crate owns the **GPU half** of mikui's vector text lane (#66). It packs
//! the backend-neutral [`SlugGlyph`] blobs produced by `mikui-vector` (#65)
//! into WGPU storage buffers, owns the Slug WGSL coverage pipeline, and records
//! a Slug draw into a caller-supplied render pass.
//!
//! ## Ownership ADR (#64)
//!
//! ```text
//! mikui-vector        ->  mikui-text             (CPU paths; no GPU)
//! mikui-vector2d-wgpu   ->  mikui-vector + wgpu  (this crate; GPU packing)
//! mikui-graphics            ->  mikui-vector2d-wgpu    (consumes the adapter)
//! ```
//!
//! - This crate **never depends on `mikui-graphics`** — it is consumed by it, not
//!   the other way around.
//! - This crate **owns no window, surface, adapter selection, or frame
//!   lifecycle**. [`SlugAdapter::new`] is initialised from a borrowed
//!   `&wgpu::Device` plus the target color format; [`SlugAdapter::prepare`]
//!   borrows `&wgpu::Device` + `&wgpu::Queue`. Surface negotiation, the render
//!   pass, clear/load/store, and present all stay in `mikui-graphics`.
//! - Browser WebGPU is out of scope (#66) — native WGPU only.
//!
//! ## What it owns
//!
//! - [`SlugAdapter`] — the render pipeline, bind-group layout, WGSL, and
//!   bounded geometry cache.
//! - [`PlacedSlugGlyph`] — a pre-encoded glyph blob plus its on-screen placement
//!   (pen origin, pixels-per-font-unit scale, fill colour).
//! - [`PlacedVectorPath`] / [`PlacedStroke`] — an arbitrary `mikui-vector`
//!   [`VectorPath`] fill, or a [`Stroke`]d centreline, placed on screen and
//!   encoded to the *same* coverage records at [`SlugAdapter::prepare_paths`]
//!   time (Sprint 8 §3.1 Wave 1, #138).
//! - [`PreparedSlug`] — the per-frame GPU buffers + bind group, ready to draw.
//!
//! ## Pipeline
//!
//! One dilated quad is emitted per glyph. The fragment shader maps each pixel
//! back to font-unit space, selects the horizontal band, and accumulates a
//! single-horizontal-ray anti-aliased coverage over that band's curves (the
//! `mikui-vector` band membership/ordering is consumed verbatim, never
//! recomputed). Output is straight-alpha and composited with standard alpha
//! blending so a Slug draw is load/store compatible with the UI/bitmap lanes in
//! one render pass.
//!
//! ## VectorPath + Stroke reuse the glyph pipeline
//!
//! The WGSL shader is a *general* quadratic-curve coverage rasterizer, so
//! rendering an arbitrary [`VectorPath`] or a [`Stroke`] needs no new GPU
//! record kind — only extra CPU prepare-time work, plus (#304) one `u32`
//! read in `calc_coverage` for the fill rule. A fill is encoded with
//! `mikui-vector`'s `encode_vector_path` (cubics subdivided, the path's own
//! [`VectorPath::fill`] and [`VectorPath::transform`] both honoured); a
//! stroke is first lowered to a fillable outline with `stroke_to_fill`
//! (which carries the centreline's transform onto that outline, but always
//! emits a non-zero-wound outline regardless of the centreline's own fill
//! rule — see that function's docs for why) and then encoded the same way.
//! Both produce a [`SlugGlyph`] that flows through the identical
//! packing and draw code as a glyph blob. Each draw packs its own placements
//! and paint and shares resident curve, band, and index streams. `SlugGlyph::fill_rule`
//! carries the winding rule down into each packed `Glyph`'s `fill_rule`
//! field, which `slug.wgsl`'s `calc_coverage` reads to choose non-zero vs.
//! even-odd coverage — the only place either rule is actually rasterized;
//! everything upstream of the GPU (this crate's `pack`, `mikui-vector`'s
//! encoders) is rule-agnostic geometry.

use std::sync::{Arc, Mutex, OnceLock};

mod buffer_init;
mod quadratic_stroke;

use buffer_init::BufferInit as _;
use bytemuck::{Pod, Zeroable};

pub use mikui_vector::{
    BandRange, Bounds, DashPattern, FillRule, GlyphBounds, LineCap, LineJoin, PathCommand,
    SlugCurve, SlugGlyph, Stroke, Vec2, VectorPath,
};

use mikui_vector::{encode_vector_path, stroke_to_fill, SlugConfig};

mod draw_list;
mod geometry;
mod gradient;
pub use draw_list::{PreparedSlugList, SlugDrawList, SlugRun};
pub use geometry::GeometryCacheStats;
pub use gradient::{
    svg_path_paints, svg_path_paints_with_color, GradientUnits, PlacedGradientPath,
};

/// Half a *physical* pixel, expressed in font units via a glyph's own
/// placement scale and the frame's logical→physical pixel ratio (#157 Phase 2
/// step 4: bounded 2D dilation). Added to every edge of a glyph's *font-unit*
/// bounds, before pixel projection, so the anti-aliasing footprint at the ink
/// boundary is never clipped by the quad.
///
/// `scale_px_per_unit` and every other coordinate this crate packs
/// (`origin_px`, `viewport_px`) are in the caller's own pixel space, which in
/// mikui-graphics's real windowed renderer is *logical* pixels — the physical
/// surface can carry more device pixels per logical pixel on a HiDPI display
/// (`device_pixel_ratio > 1.0`). Dilating by a flat `0.5` in that logical
/// space would shrink to less than half a *physical* pixel at 1x and grow
/// past it at 2x/3x, exactly the asymmetry Codex's original Sprint 8 review
/// flagged (`app.rs`'s logical→physical gap). Dividing by `device_pixel_ratio`
/// too corrects for that: `0.5 / (device_pixel_ratio * scale)` font units,
/// scaled back by `scale` at projection time, is exactly half a *physical*
/// pixel regardless of the window's DPI. Callers with no logical/physical
/// split (an offscreen render whose `viewport_px` already equals the
/// physical target, e.g. this crate's own tests) pass `1.0`.
///
/// mikui's screen transform is otherwise a uniform-scale similarity —
/// translate, isotropic scale, and (#267) rotation, but never skew or
/// perspective. Dilation stays this simple closed form even once a glyph
/// carries a non-zero [`PlacedSlugGlyph::rotation`]: the margin is added to
/// the font-unit bounds *before* `pack`'s corner-rotation step (see that
/// function), so an isotropic half-pixel expansion in font units is still an
/// isotropic half-pixel expansion in screen pixels no matter which way the
/// box is subsequently rotated — only a *non-uniform* scale or an actual
/// skew would need the reference adapter's full render-Jacobian-derived
/// dilation (`slug_dilate`, "A Decade of Slug" § Dynamic Dilation); mikui
/// doesn't ship either.
fn half_pixel_dilation_units(scale_px_per_unit: f32, device_pixel_ratio: f32) -> f32 {
    0.5 / (device_pixel_ratio.max(f32::EPSILON) * scale_px_per_unit.max(f32::EPSILON))
}

/// Below this size, text gets its baseline snapped to the physical pixel grid
/// (#157). Browsers draw text of up to 256 px from glyph images, which they
/// place on whole pixel rows, so a title is snapped as a label is. Lives here
/// (alongside [`half_pixel_dilation_units`]) rather than in the text-layout
/// caller because, like dilation, the snap needs the frame's *fresh*
/// `device_pixel_ratio` — Codex round 1 of this phase's PR review correctly
/// rejected an earlier revision that baked a caller-supplied DPR into the
/// baseline at scene-construction time (`place_slug_run`), before the real
/// per-frame DPR is known and without re-snapping on `ScaleFactorChanged`.
/// Doing it in [`pack`] instead means every frame re-derives the snap from
/// [`PlacedSlugGlyph::origin_px`] (kept unsnapped by the caller) and the
/// frame's own `device_pixel_ratio`, so a DPI change self-corrects with no
/// separate invalidation path.
const SMALL_TEXT_CAP_HEIGHT_PX: f32 = 256.0;

/// Round `value_px` to the nearest physical pixel at `device_pixel_ratio`,
/// then convert back to logical pixels.
fn snap_to_physical_pixel(value_px: f32, device_pixel_ratio: f32) -> f32 {
    (value_px * device_pixel_ratio).round() / device_pixel_ratio.max(f32::EPSILON)
}

/// A Slug glyph blob placed on screen.
///
/// The placement is the minimal affine the GPU lane needs: a pen `origin_px`
/// (where the glyph's font-unit origin `(0, 0)` lands, in y-down screen pixels)
/// and a uniform `scale_px_per_unit` (font size ÷ units-per-em). The encoded
/// blob stays in font units, y-up — the adapter performs the y-flip and pixel
/// projection so the neutral crate never sees a screen coordinate.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedSlugGlyph {
    /// The size-independent outline blob from `mikui-vector`.
    pub blob: Arc<SlugGlyph>,
    /// Screen-pixel position (y-down) of the glyph's font-unit origin. Always
    /// the caller's *unsnapped* pen position — see `cap_height_px` below.
    pub origin_px: [f32; 2],
    /// Pixels per font unit (placement scale).
    pub scale_px_per_unit: f32,
    /// Straight-alpha RGBA fill colour in `[0, 1]`.
    pub color: [f32; 4],
    /// #157 Phase 3: the text-layout caller's cap-height proxy for this
    /// glyph (its run's nominal font size), used by `pack` to gate the
    /// below-`SMALL_TEXT_CAP_HEIGHT_PX` baseline snap. Producers with no
    /// natural cap-height concept (hand-authored fixtures, arbitrary
    /// [`PlacedVectorPath`]/[`PlacedStroke`] fills) pass `f32::INFINITY` to
    /// opt out unambiguously — never default to a small value, which would
    /// silently enable snapping and desync a fixture's expected geometry.
    pub cap_height_px: f32,
    /// #261 follow-up scope item 1: set by the Slug lane's own
    /// `place_slug_run` when this glyph's run requested
    /// `mikui_text::HintingMode::Full`. `Full` grid-fits x the same way
    /// every other non-`Light` mode grid-fits y, but that grid-fit is
    /// meaningless unless the *pen x position* it's relative to also lands
    /// on the physical pixel grid — exactly the same reasoning
    /// `cap_height_px`'s own `oy` snap above already applies to y. Every
    /// producer that isn't a `Full`-hinted glyph passes `false`.
    pub snap_pen_x: bool,
    /// #261 review follow-up (P2): set by `place_slug_run` whenever this
    /// glyph's run requested any hinting mode other than
    /// `mikui_text::HintingMode::None`. The `cap_height_px`-gated `oy` snap
    /// above exists for small *unhinted* UI text, and was never meant to be
    /// the only way a hinted run's baseline reaches the physical pixel
    /// grid — a hinted glyph's grid-fitted edges are only meaningful
    /// relative to a baseline that itself lands on a device pixel,
    /// regardless of the run's font size (grid-fitting a 16px-and-above
    /// stem against a fractional baseline defeats the hint exactly as much
    /// as leaving the stem itself unsnapped would). Every producer that
    /// isn't a hinted text glyph passes `false`.
    pub snap_baseline: bool,
    /// Clockwise-positive rotation, radians, about `origin_px` — applied by
    /// `pack`/`vs_slug` *on top of* the `scale_px_per_unit` placement (#267).
    /// Scene rotation is independent of any authored path transform.
    pub rotation: f32,
}

/// An arbitrary [`VectorPath`] fill placed on screen.
///
/// Unlike [`PlacedSlugGlyph`], the geometry is carried un-encoded: the path is
/// lowered to the shared coverage records at [`SlugAdapter::prepare_paths`] time
/// (cubics subdivided; the path's own [`VectorPath::fill`] and
/// [`VectorPath::transform`] are both honoured, #304). The placement applies
/// on top of `path.transform`, not instead of it: authored point →
/// `path.transform` → this struct's `origin_px`/`scale_px_per_unit` — so a
/// path-local transform and the placement scale compose, and a path scales
/// with zoom exactly like a glyph either way. The path stays in its own
/// units, y-up; the adapter performs the y-flip.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedVectorPath {
    /// The backend-neutral fill geometry — `path.fill` and `path.transform`
    /// are both applied by the encoder, see the struct docs.
    pub path: VectorPath,
    /// Screen-pixel position (y-down) of the path's origin `(0, 0)`.
    pub origin_px: [f32; 2],
    /// Pixels per path unit (placement scale).
    pub scale_px_per_unit: f32,
    /// Straight-alpha RGBA fill colour in `[0, 1]`.
    pub color: [f32; 4],
}

/// A [`Stroke`]d centreline [`VectorPath`] placed on screen.
///
/// The baseline expands the stroke to a fillable outline on the CPU (`stroke_to_fill`:
/// caps, joins, dashing — all in the centreline's own local space) and then
/// encoded like any other fill, always as a non-zero outline regardless of
/// the centreline's own `path.fill` (see `stroke_to_fill`'s docs). The
/// centreline's `path.transform` is carried onto that outline and applied by
/// the encoder before this struct's placement, same as [`PlacedVectorPath`]
/// — so a transform scales the stroke width together with the geometry.
/// [`Stroke::width_px`] and the dash lengths are consumed in the path's own
/// (pre-transform) coordinate units and scaled to screen pixels by
/// `scale_px_per_unit` alongside the geometry, so a stroke's width tracks
/// zoom like its fill.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedStroke {
    /// The centreline geometry to stroke.
    pub path: VectorPath,
    /// How to paint the centreline (width, caps, joins, dash).
    pub stroke: Stroke,
    /// Screen-pixel position (y-down) of the path's origin `(0, 0)`.
    pub origin_px: [f32; 2],
    /// Pixels per path unit (placement scale).
    pub scale_px_per_unit: f32,
    /// Straight-alpha RGBA stroke colour in `[0, 1]`.
    pub color: [f32; 4],
}

/// One solid or gradient fill or stroke for [`SlugAdapter::prepare_path_paints`],
/// carried as an owned item so callers can retain scene order.
#[derive(Debug, Clone, PartialEq)]
pub enum PathPaint {
    Fill(PlacedVectorPath),
    Stroke(PlacedStroke),
    Gradient(PlacedGradientPath),
    /// Blend an inset border over its enclosing fill, then apply opacity.
    BorderedFill {
        fill: PlacedVectorPath,
        /// Filled border annulus in the fill's local coordinate space.
        border: VectorPath,
        border_color: [f32; 4],
        opacity: f32,
    },
}

/// Band counts for encoding arbitrary paths/strokes. Glyphs carry a caller-tuned
/// [`SlugConfig`]; a general path has no such context, so the adapter fixes a
/// balanced default (finer than the 2×2 glyph golden, coarse enough to keep the
/// band tables small). Band count never changes coverage correctness — only the
/// per-pixel curve-list length — so a fixed default is safe (a caller-supplied
/// config is a future refinement, not a Sprint 8 requirement).
fn default_path_config() -> SlugConfig {
    SlugConfig::new(8, 8, 1)
}

fn encode_path(path: &VectorPath, stroke: Option<&Stroke>) -> Option<Arc<SlugGlyph>> {
    let outline = stroke.map(|stroke| stroke_to_fill(path, stroke));
    encode_vector_path(outline.as_ref().unwrap_or(path), &default_path_config())
        .ok()
        .map(Arc::new)
}

#[cfg(test)]
fn encode_fill(fill: &PlacedVectorPath) -> Option<PlacedSlugGlyph> {
    geometry::PathCache::default()
        .place([geometry::PathPlacement::from(fill)])
        .pop()
        .map(|(glyph, _)| glyph)
}

#[cfg(test)]
fn encode_stroke(stroke: &PlacedStroke) -> Option<PlacedSlugGlyph> {
    geometry::PathCache::default()
        .place([geometry::PathPlacement::from(stroke)])
        .pop()
        .map(|(glyph, _)| glyph)
}

#[cfg(test)]
fn pack_path_paints(paints: &[PathPaint], dpr: f32) -> geometry::Batch {
    let placed = geometry::PathCache::default().place(
        paints
            .iter()
            .filter_map(geometry::PathPlacement::from_paint),
    );
    geometry::Batch::pack(
        placed.iter().map(|(glyph, paint)| (glyph, paint.as_ref())),
        dpr,
        false,
        None,
    )
}

/// GPU curve record matching the WGSL `Curve` struct (std430): three `vec2`s,
/// 24 bytes.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable, PartialEq)]
pub(crate) struct GpuCurve {
    p0: [f32; 2],
    p1: [f32; 2],
    p2: [f32; 2],
}

/// GPU band record matching the WGSL `Band` struct (std430): two `f32` + two
/// `u32`, 16 bytes.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable, PartialEq)]
pub(crate) struct GpuBand {
    lower: f32,
    upper: f32,
    first_curve: u32,
    curve_count: u32,
}

/// GPU per-glyph instance matching the WGSL `Glyph` struct (std430), 112 bytes.
/// Field order is chosen so the `vec4` colour leads and every member is
/// naturally aligned. The trailing pad rounds the stride up to 16 bytes.
/// The trailing vertical-band trio + font-unit bounds (#157 Phase 1) let the
/// fragment shader select both the horizontal (row) and vertical (column)
/// band for a sample the same way the reference adapter's `band_transform`
/// does: a clamped index derived from the glyph's own font-unit bounds, not a
/// containment scan — so AA coverage stays correct in the dilation margin
/// just outside the exact glyph bounds. `fill_rule` (#304, formerly the spare
/// `_pad` field) is `0` for non-zero or `1`
/// for even-odd; `slug.wgsl`'s `calc_coverage` branches on it. `params.y`
/// (#267, formerly an always-`0.0` pad) carries [`PlacedSlugGlyph::rotation`]
/// through unchanged — `slug.wgsl`'s `vs_slug` is the only reader.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable, PartialEq)]
pub(crate) struct GpuGlyph {
    color: [f32; 4],
    quad_min: [f32; 2],
    quad_max: [f32; 2],
    origin_px: [f32; 2],
    params: [f32; 2],
    curve_base: u32,
    band_base: u32,
    band_count: u32,
    index_base: u32,
    bounds_min: [f32; 2],
    bounds_max: [f32; 2],
    vband_base: u32,
    vband_count: u32,
    vindex_base: u32,
    fill_rule: u32,
    gradient_base: u32,
    paint_in_indices: u32,
    border_glyph: u32,
    opacity: f32,
}

/// Bit of `GpuGlyph::fill_rule` (and `slug.wgsl`'s `TEXT_COVERAGE_FLAG`) that
/// marks a text glyph. Bit 0 stays the winding rule. Only the `fs_slug_text*`
/// fragment entry points read it: they reshape the coverage of a marked glyph
/// for a target that blends in linear light. Glyphs prepared by
/// [`SlugAdapter::prepare`] and `SlugDrawList::glyphs` carry it; vector paths
/// and strokes never do.
pub(crate) const TEXT_COVERAGE_FLAG: u32 = 2;

/// Map a [`FillRule`] to the `u32` code `slug.wgsl`'s `Glyph.fill_rule` and
/// `calc_coverage` expect: `0` for non-zero, `1` for even-odd. `FillRule` is
/// `#[non_exhaustive]`; a rule this crate doesn't yet know how to rasterize
/// falls back to non-zero's `0` rather than failing this infallible, pure
/// pack step.
fn fill_rule_code(rule: FillRule) -> u32 {
    match rule {
        FillRule::EvenOdd => 1,
        _ => 0,
    }
}

/// GPU viewport uniform matching the WGSL `Viewport` struct, 16 bytes.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable, PartialEq)]
pub(crate) struct GpuViewport {
    size: [f32; 2],
    glyph_start: u32,
    _pad: u32,
}

#[cfg(test)]
fn pack(glyphs: &[PlacedSlugGlyph], dpr: f32) -> geometry::Batch {
    geometry::Batch::pack(glyphs.iter().map(|glyph| (glyph, None)), dpr, true, None)
}

impl GpuGlyph {
    fn new(
        placed: &PlacedSlugGlyph,
        device_pixel_ratio: f32,
        start: geometry::GeometrySize,
    ) -> Self {
        let blob = placed.blob.as_ref();
        let scale = placed.scale_px_per_unit.max(f32::EPSILON);
        let GlyphQuad {
            origin,
            min: quad_min,
            max: quad_max,
        } = placed.quad(device_pixel_ratio);

        Self {
            color: placed.color,
            quad_min,
            quad_max,
            origin_px: origin,
            params: [scale, placed.rotation],
            curve_base: start.curves as u32,
            band_base: start.bands as u32,
            band_count: blob.horizontal_bands.len() as u32,
            index_base: start.indices as u32,
            bounds_min: [blob.bounds.x_min, blob.bounds.y_min],
            bounds_max: [blob.bounds.x_max, blob.bounds.y_max],
            vband_base: (start.bands + blob.horizontal_bands.len()) as u32,
            vband_count: blob.vertical_bands.len() as u32,
            vindex_base: (start.indices + blob.horizontal_curve_indices.len()) as u32,
            fill_rule: fill_rule_code(blob.fill_rule),
            gradient_base: 0,
            paint_in_indices: 0,
            border_glyph: 0,
            opacity: 1.0,
        }
    }
}

/// The quad one glyph is drawn as, in the pixels of its
/// [`PlacedSlugGlyph`]: nothing of the glyph is drawn outside it.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub struct GlyphQuad {
    /// The pen, after any snap to the physical pixels.
    pub origin: [f32; 2],
    pub min: [f32; 2],
    pub max: [f32; 2],
}

impl PlacedSlugGlyph {
    /// The quad that [`SlugAdapter::prepare`] uploads for this glyph, so that
    /// a caller can tell what it covers before any buffer is made.
    #[doc(hidden)]
    pub fn quad(&self, device_pixel_ratio: f32) -> GlyphQuad {
        let placed = self;
        let blob = placed.blob.as_ref();
        let scale = placed.scale_px_per_unit.max(f32::EPSILON);
        // Dilated screen quad: expand the font-unit bounds by half a
        // *physical* pixel's worth of font units *before* projecting to
        // pixels (see `half_pixel_dilation_units`). Font units are y-up;
        // screen is y-down, so the glyph's y_max maps to the smaller (top)
        // screen y.
        let [ox, oy] = placed.origin_px;
        // #157 Phase 3: below the small-text cap-height threshold, snap the
        // baseline to the frame's *current* physical pixel grid — computed
        // fresh here (not cached from scene-construction time) so a DPI
        // change is reflected on the very next frame with no separate
        // invalidation path. `placed.origin_px` itself is never mutated.
        // #261 review follow-up (P2): a hinted run snaps unconditionally
        // too, via its own `snap_baseline` — not gated on size at all, since
        // hinting applies at every size now — see
        // `PlacedSlugGlyph::snap_baseline`'s own doc.
        //
        // #267: skipped under rotation either way — snapping only one axis
        // (`oy`) of a baseline that is no longer screen-axis-aligned would
        // visibly jitter the glyph off the line the rest of its (unsnapped)
        // rotated run sits on, which is worse than the sub-pixel blur the
        // snap exists to avoid.
        let oy = if placed.rotation == 0.0
            && (placed.cap_height_px < SMALL_TEXT_CAP_HEIGHT_PX || placed.snap_baseline)
        {
            snap_to_physical_pixel(oy, device_pixel_ratio)
        } else {
            oy
        };
        // #261 follow-up scope item 1: `HintingMode::Full`'s own x-axis
        // grid-fit (`place_slug_run` sets `snap_pen_x` exactly when the
        // run requested `Full`) is only meaningful relative to a pen x
        // that itself lands on the physical pixel grid — unlike `oy`'s own
        // snap above, this isn't gated on `cap_height_px`/small text at
        // all: `Full` is already opt-in per run, and every stem it
        // grid-fits in x matters at the same sizes `Normal`'s own y-axis
        // grid-fit already matters at, not only below
        // `SMALL_TEXT_CAP_HEIGHT_PX`.
        //
        // #267: skipped under rotation too, for the same reason as `oy`
        // above — a rotated run's pen x is no longer the screen x axis, so
        // snapping it alone would jitter the glyph off its own rotated line.
        let ox = if placed.rotation == 0.0 && placed.snap_pen_x {
            snap_to_physical_pixel(ox, device_pixel_ratio)
        } else {
            ox
        };
        let dilation = half_pixel_dilation_units(scale, device_pixel_ratio);
        // Dilated font-unit corners, *before* rotation — matches the
        // pre-#267 axis-aligned box exactly when `rotation == 0.0` (see
        // below).
        let min_x = blob.bounds.x_min - dilation;
        let max_x = blob.bounds.x_max + dilation;
        let min_y = blob.bounds.y_min - dilation;
        let max_y = blob.bounds.y_max + dilation;

        // Forward-project each dilated corner through the same
        // rotate-then-place map `vs_slug` inverts: `screen = origin_px +
        // scale * R(rotation) * flip_y(local)`, `R` clockwise-positive in
        // screen space (matching `mikui_graphics::types::Affine2`'s own
        // convention) — then take the resulting quad's own axis-aligned
        // bounding box, the same "GPU scissor/quad can't itself rotate, so
        // use the tightest covering box" fallback `mikui-graphics`'s
        // `Affine2::transform_rect_bounds` already applies to clip rects.
        // `vs_slug`'s fragment coverage re-derives the exact (rotated,
        // unclamped) font-unit position per pixel from this same formula, so
        // a wider-than-necessary quad only ever costs a few discarded
        // fragments at its corners — it never widens the *visible* ink.
        //
        // At `rotation == 0.0` (`cos = 1.0`, `sin = 0.0`) this reduces
        // algebraically to exactly the pre-#267 `left`/`right`/`top`/`bottom`
        // formula — byte-identical output for every caller that never sets
        // a non-zero rotation.
        let (sin, cos) = placed.rotation.sin_cos();
        let mut left = f32::INFINITY;
        let mut right = f32::NEG_INFINITY;
        let mut top = f32::INFINITY;
        let mut bottom = f32::NEG_INFINITY;
        for (local_x, local_y) in [
            (min_x, min_y),
            (max_x, min_y),
            (min_x, max_y),
            (max_x, max_y),
        ] {
            let flipped_y = -local_y;
            let sx = ox + scale * (cos * local_x - sin * flipped_y);
            let sy = oy + scale * (sin * local_x + cos * flipped_y);
            left = left.min(sx);
            right = right.max(sx);
            top = top.min(sy);
            bottom = bottom.max(sy);
        }

        GlyphQuad {
            origin: [ox, oy],
            min: [left, top],
            max: [right, bottom],
        }
    }
}

/// Resident geometry that several [`SlugAdapter`]s can share, so that each
/// shape is encoded and uploaded once. All of them must use the same device.
#[derive(Debug, Clone, Default)]
pub struct SlugGeometry(Arc<Mutex<geometry::GeometryCache>>);

/// Native WGPU adapter that renders `mikui-vector` Slug glyph blobs.
///
/// Owns the pipeline and resident geometry cache. The caller supplies the
/// device and queue at preparation time and records each [`PreparedSlug`]
/// in its own render pass.
///
/// [`prepare`]: SlugAdapter::prepare
/// [`draw`]: SlugAdapter::draw
#[derive(Debug)]
pub struct SlugAdapter {
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    geometry: Arc<Mutex<geometry::GeometryCache>>,
    quadratic: OnceLock<quadratic_stroke::Pipeline>,
    quadratic_config: Option<quadratic_stroke::Config>,
    /// The #511 (`mikui-graphics`) rounded-clip-mask-aware pipeline, present
    /// only when this adapter was built via
    /// [`Self::with_fragment_entry_point_clip_masked`] — `None` for every
    /// adapter built via [`Self::new`]/[`Self::with_fragment_entry_point`]
    /// (every standalone GPU acceptance test in `mikui-graphics`, none of
    /// which exercise `ScrollArea` clipping). [`Self::draw_clipped`]
    /// panics if called on one of those; real dispatch
    /// (`mikui_graphics::render::Renderer` /
    /// `mikui_graphics::render::embedded::EmbeddedRenderer`) always builds
    /// via the clip-masked constructor, so it never hits that panic.
    clip_masked_pipeline: Option<wgpu::RenderPipeline>,
}

impl SlugAdapter {
    /// Build the Slug pipeline for `target_format` at `sample_count`. The
    /// device is borrowed — the adapter takes no ownership of GPU lifecycle.
    /// `sample_count` must match the render pass the pipeline is later bound
    /// into (mikui-graphics#156): a pipeline built at one sample count cannot draw
    /// into an attachment multisampled at another. Draws through
    /// `slug.wgsl`'s pass-through `"fs_slug"` entry point; see
    /// [`Self::with_fragment_entry_point`] for the one caller that needs a
    /// different one.
    pub fn new(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> Self {
        Self::with_fragment_entry_point(device, target_format, "fs_slug", sample_count)
    }

    /// Build the Slug pipeline for `target_format` at `sample_count`, drawing
    /// through `fragment_entry_point` instead of the default pass-through
    /// `"fs_slug"`. Exists for `mikui_graphics::render::embedded::EmbeddedRenderer`
    /// (#234), which must pick `"fs_slug_encode_srgb"` when the host's draw
    /// target has no automatic sRGB encode on write — see `slug.wgsl` for
    /// both entry points and `mikui-graphics`'s `EmbeddedColorSpace` for the
    /// color-space contract this mirrors (`ui_triangles.wgsl`'s
    /// `fs_ui_triangles` / `fs_ui_triangles_encode_srgb` pair). Every other
    /// caller keeps using [`Self::new`].
    pub fn with_fragment_entry_point(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        fragment_entry_point: &str,
        sample_count: u32,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mikui-vector2d-wgpu Slug Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("slug.wgsl").into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mikui-vector2d-wgpu Slug Bind Group Layout"),
            entries: &[
                uniform_entry(0),
                storage_entry(1),
                storage_entry(2),
                storage_entry(3),
                storage_entry(4),
            ],
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mikui-vector2d-wgpu Slug Pipeline Layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let targets = [Some(wgpu::ColorTargetState {
            format: target_format,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        })];

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mikui-vector2d-wgpu Slug Pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_slug"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: sample_count,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(fragment_entry_point),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &targets,
            }),
            multiview_mask: None,
            cache: None,
        });

        Self {
            pipeline,
            bind_group_layout,
            clip_masked_pipeline: None,
            geometry: Arc::default(),
            quadratic: OnceLock::new(),
            quadratic_config: match fragment_entry_point {
                "fs_slug" | "fs_slug_text" | "fs_slug_encode_srgb" => {
                    Some(quadratic_stroke::Config {
                        format: target_format,
                        sample_count,
                        encode_srgb: fragment_entry_point == "fs_slug_encode_srgb",
                    })
                }
                _ => None,
            },
        }
    }

    /// The #511 (`mikui-graphics`) clip-masked counterpart to
    /// [`Self::with_fragment_entry_point`] — builds the *same* base
    /// pipeline that function does, plus a second one through
    /// `clip_masked_fragment_entry_point` (`"fs_slug_clip_masked"` or
    /// `"fs_slug_encode_srgb_clip_masked"` — see `slug.wgsl`) whose
    /// pipeline layout adds `clip_mask_layout`'s bind group at
    /// `@group(1)`. [`Self::draw_clipped`] uses the second pipeline;
    /// [`Self::draw`] keeps using the first, unaffected by this
    /// constructor's extra work. A separate function, not an added
    /// parameter on `with_fragment_entry_point` — see
    /// `mikui_graphics::render::build_ui_pipeline_clip_masked`'s own doc for
    /// why: every existing caller of `new`/`with_fragment_entry_point`
    /// (every standalone GPU acceptance test in `mikui-graphics`) keeps
    /// building the exact adapter it always has.
    pub fn with_fragment_entry_point_clip_masked(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        fragment_entry_point: &str,
        clip_masked_fragment_entry_point: &str,
        sample_count: u32,
        clip_mask_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let base = Self::with_fragment_entry_point(
            device,
            target_format,
            fragment_entry_point,
            sample_count,
        );

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mikui-vector2d-wgpu Slug Clip-Masked Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("slug.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mikui-vector2d-wgpu Slug Clip-Masked Pipeline Layout"),
            bind_group_layouts: &[Some(&base.bind_group_layout), Some(clip_mask_layout)],
            immediate_size: 0,
        });
        let targets = [Some(wgpu::ColorTargetState {
            format: target_format,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let clip_masked_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mikui-vector2d-wgpu Slug Clip-Masked Pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_slug"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: sample_count,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(clip_masked_fragment_entry_point),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &targets,
            }),
            multiview_mask: None,
            cache: None,
        });

        Self {
            clip_masked_pipeline: Some(clip_masked_pipeline),
            ..base
        }
    }

    /// Use `geometry` instead of this adapter's own cache. Call it before the
    /// first preparation.
    pub fn with_geometry(mut self, geometry: &SlugGeometry) -> Self {
        self.geometry = Arc::clone(&geometry.0);
        self
    }

    /// Pack `glyphs` and upload them as a [`PreparedSlug`] for `viewport_px`
    /// (the logical-pixel viewport the quads are projected against).
    /// `device_pixel_ratio` is the frame's physical-pixels-per-logical-pixel
    /// ratio (`1.0` for a caller with no logical/physical split, e.g. an
    /// offscreen render whose `viewport_px` already is the physical target) —
    /// see `half_pixel_dilation_units`. Returns `None` when there is
    /// nothing drawable (no glyph carried any curves) so the caller can skip
    /// the draw entirely. Borrows device + queue only.
    pub fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        viewport_px: [f32; 2],
        device_pixel_ratio: f32,
        glyphs: &[PlacedSlugGlyph],
    ) -> Option<PreparedSlug> {
        let batch = self.geometry.lock().unwrap().prepare(
            device,
            queue,
            device_pixel_ratio,
            true,
            glyphs.iter().map(|g| (g, None)),
        );
        self.prepare_batch(device, viewport_px, batch)
    }

    /// Encode and prepare arbitrary [`VectorPath`] fills and [`PlacedStroke`]s
    /// for `viewport_px`, reusing the exact glyph coverage pipeline. Each fill is
    /// lowered via `encode_vector_path` and each stroke via `stroke_to_fill` +
    /// `encode_vector_path` into the shared [`SlugGlyph`] records, then packed and
    /// uploaded identically to a glyph frame. `device_pixel_ratio` is as in
    /// [`Self::prepare`]. Items that paint nothing (empty, non-finite, or a
    /// non-positive stroke width) are skipped; returns `None` when nothing is
    /// drawable. Borrows device + queue only.
    ///
    /// **Ordering note:** this draws every fill, then every stroke — `fills`
    /// and `strokes` are each packed as one contiguous instanced batch, in
    /// their own list order, not interleaved by caller-supplied order across
    /// the two lists. That is fine when every fill and every stroke is
    /// mutually non-overlapping (the common case: Wave 2's button/card/dot
    /// draw ONE path per primitive). A caller that needs strict scene-order
    /// compositing of interleaved fills and strokes across *several*
    /// primitives in one draw (e.g. #139's `RenderCommand::VectorPath` lane
    /// run, where primitive A's stroke must not paint over primitive B's fill
    /// when B comes later in the scene) must use
    /// [`Self::prepare_path_paints`] instead.
    pub fn prepare_paths(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        viewport_px: [f32; 2],
        device_pixel_ratio: f32,
        fills: &[PlacedVectorPath],
        strokes: &[PlacedStroke],
    ) -> Option<PreparedSlug> {
        let mut cache = self.geometry.lock().unwrap();
        let placed = cache.paths.place(
            fills
                .iter()
                .map(geometry::PathPlacement::from)
                .chain(strokes.iter().map(geometry::PathPlacement::from)),
        );
        let batch = cache.prepare(
            device,
            queue,
            device_pixel_ratio,
            false,
            placed.iter().map(|(glyph, paint)| (glyph, paint.as_ref())),
        );
        self.prepare_batch(device, viewport_px, batch)
    }

    /// Encode and prepare an ordered mix of solid and gradient fills and
    /// strokes, preserving `paints`' exact order — unlike
    /// [`Self::prepare_paths`], which groups all fills before all strokes.
    /// Each item uses the same [`SlugGlyph`] coverage records as
    /// [`Self::prepare_paths`]. The shader evaluates gradient paint at the
    /// covered sample. Gradients with zero stops and object-bounding-box
    /// gradients on zero-width or zero-height local geometry paint nothing.
    pub fn prepare_path_paints(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        viewport_px: [f32; 2],
        device_pixel_ratio: f32,
        paints: &[PathPaint],
    ) -> Option<PreparedSlug> {
        self.prepare_rotated_path_paints(
            device,
            queue,
            viewport_px,
            device_pixel_ratio,
            paints,
            0.0,
        )
    }

    /// Prepare ordered paints with a clockwise-positive rotation in radians
    /// around each paint's origin, after the authored path transform.
    pub fn prepare_rotated_path_paints(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        viewport_px: [f32; 2],
        device_pixel_ratio: f32,
        paints: &[PathPaint],
        rotation: f32,
    ) -> Option<PreparedSlug> {
        let batch = self.pack_path_paints(device, queue, device_pixel_ratio, paints, rotation);
        self.prepare_batch(device, viewport_px, batch)
    }

    fn pack_path_paints(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        device_pixel_ratio: f32,
        paints: &[PathPaint],
        rotation: f32,
    ) -> Option<geometry::UploadedBatch> {
        if !rotation.is_finite() {
            return None;
        }
        let mut cache = self.geometry.lock().unwrap();
        let placed = cache.paths.place(paints.iter().filter_map(|paint| {
            let mut placed = geometry::PathPlacement::from_paint(paint)?;
            placed.rotation = rotation;
            Some(placed)
        }));
        cache.prepare(
            device,
            queue,
            device_pixel_ratio,
            false,
            placed.iter().map(|(glyph, paint)| (glyph, paint.as_ref())),
        )
    }

    /// Prepare paints in scene order, using analytic coverage for eligible
    /// solid-color quadratic strokes. Consecutive baseline paints share a
    /// Slug batch. Use [`Self::prepare_rotated_path_paints`] when a rounded
    /// clip mask is active. Rectangular scissoring works with both lanes.
    ///
    /// The analytic lane accepts straight and quadratic segments, butt or
    /// round caps, and round joins. It supports solid closed contours and
    /// open dashes with positive, even-length interval arrays. Gradients,
    /// affine transforms that deform the circular pen, and geometry outside
    /// the lane's numerical and work limits use the baseline.
    pub fn prepare_vector_paints(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        viewport_px: [f32; 2],
        device_pixel_ratio: f32,
        paints: &[PathPaint],
        rotation: f32,
    ) -> Vec<PreparedSlug> {
        let fallback = |paints: &[PathPaint]| {
            if paints.is_empty() {
                return None;
            }
            self.prepare_rotated_path_paints(
                device,
                queue,
                viewport_px,
                device_pixel_ratio,
                paints,
                rotation,
            )
        };
        let Some(config) = self.quadratic_config else {
            return fallback(paints).into_iter().collect();
        };
        if !rotation.is_finite() {
            return Vec::new();
        }
        let mut draws = Vec::new();
        let mut baseline_start = 0;
        for (index, paint) in paints.iter().enumerate() {
            let PathPaint::Stroke(stroke) = paint else {
                continue;
            };
            let Some(draw) = quadratic_stroke::prepare(
                device,
                config,
                &self.quadratic,
                viewport_px,
                device_pixel_ratio,
                stroke,
                rotation,
            ) else {
                continue;
            };
            draws.extend(fallback(&paints[baseline_start..index]));
            baseline_start = index + 1;
            if let Some(draw) = draw {
                draws.push(PreparedSlug {
                    instance_count: 1,
                    memory_bytes: draw.bytes,
                    geometry_uploaded_bytes: draw.geometry_bytes,
                    arena: None,
                    resources: PreparedResources::Quadratic(draw),
                });
            }
        }
        draws.extend(fallback(&paints[baseline_start..]));
        draws
    }

    /// Retained path and GPU arena usage, excluding transient draw buffers
    /// and older arenas still owned by callers or in flight.
    pub fn geometry_cache_stats(&self) -> GeometryCacheStats {
        self.geometry.lock().unwrap().stats()
    }

    fn prepare_batch(
        &self,
        device: &wgpu::Device,
        viewport_px: [f32; 2],
        batch: Option<geometry::UploadedBatch>,
    ) -> Option<PreparedSlug> {
        let geometry::UploadedBatch {
            geometry,
            mut glyphs,
            instance_count,
            paint,
            uploaded_bytes,
            binding_limit,
            arena,
        } = batch?;
        let layout = geometry::FrameLayout::new(&mut glyphs, &paint, binding_limit);
        // Both bindings start at zero, avoiding device-specific offset padding.
        let viewport = GpuViewport {
            size: viewport_px,
            glyph_start: u32::from(layout.glyphs.start != 0),
            _pad: 0,
        };
        let separate_viewport = (layout.glyphs.start == 0).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("mikui-vector2d-wgpu Slug Viewport"),
                contents: bytemuck::bytes_of(&viewport),
                usage: wgpu::BufferUsages::UNIFORM,
            })
        });

        // Written straight into the new allocation, without concatenating
        // glyphs and gradient words into a second CPU vector.
        let header: &[u8] = match separate_viewport {
            None => bytemuck::bytes_of(&viewport),
            Some(_) => &[],
        };
        let glyph_buffer = buffer_init::create_buffer_with(
            device,
            "Slug Instances and Paint",
            layout.bytes,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::UNIFORM,
            &[
                (0, header),
                (layout.glyphs.start, bytemuck::cast_slice(&glyphs)),
                (layout.paint.start, bytemuck::cast_slice(&paint)),
            ],
        );
        let [curves, bands, indices] = geometry;

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mikui-vector2d-wgpu Slug Bind Group"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: separate_viewport.as_ref().unwrap_or(&glyph_buffer),
                        offset: 0,
                        size: wgpu::BufferSize::new(size_of::<GpuViewport>() as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: curves.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: bands.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: indices.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: glyph_buffer.as_entire_binding(),
                },
            ],
        });

        Some(PreparedSlug {
            instance_count,
            memory_bytes: separate_viewport.as_ref().map_or(0, wgpu::Buffer::size)
                + glyph_buffer.size()
                + if arena.is_some() {
                    0
                } else {
                    curves.size() + bands.size() + indices.size()
                },
            geometry_uploaded_bytes: uploaded_bytes,
            arena,
            resources: PreparedResources::Slug {
                bind_group,
                _viewport: separate_viewport,
                _buffers: [curves, bands, indices, glyph_buffer],
            },
        })
    }

    /// Record the Slug draw into `pass`. Six vertices per glyph instance (one
    /// dilated quad). The caller owns the render pass, its clear/load/store, and
    /// submission — this only binds the pipeline and issues the draw.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, prepared: &PreparedSlug) {
        let PreparedResources::Slug { bind_group, .. } = &prepared.resources else {
            self.draw_quadratic(pass, prepared);
            return;
        };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.draw(0..6, 0..prepared.instance_count);
        self.geometry
            .lock()
            .unwrap()
            .track_draw(pass, prepared.arena.as_ref());
    }

    /// The #511 (`mikui-graphics`) clip-masked counterpart to [`Self::draw`]:
    /// binds `clip_mask_bind_group` at `@group(1)` in addition to
    /// `prepared`'s own curve data at `@group(0)`. Panics if this adapter
    /// was not built via [`Self::with_fragment_entry_point_clip_masked`]
    /// — see that constructor's own doc for which callers that is.
    /// For analytic strokes prepared by [`Self::prepare_vector_paints`],
    /// the supplied mask must be the renderer's no-op mask.
    pub fn draw_clipped(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        prepared: &PreparedSlug,
        clip_mask_bind_group: &wgpu::BindGroup,
    ) {
        self.draw_clipped_instances(
            pass,
            prepared,
            clip_mask_bind_group,
            0..prepared.instance_count,
        );
    }

    fn draw_clipped_instances(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        prepared: &PreparedSlug,
        clip_mask_bind_group: &wgpu::BindGroup,
        instances: std::ops::Range<u32>,
    ) {
        let PreparedResources::Slug { bind_group, .. } = &prepared.resources else {
            self.draw_quadratic(pass, prepared);
            return;
        };
        let pipeline = self.clip_masked_pipeline.as_ref().expect(
            "draw_clipped requires an adapter built via with_fragment_entry_point_clip_masked",
        );
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.set_bind_group(1, clip_mask_bind_group, &[]);
        pass.draw(0..6, instances);
        self.geometry
            .lock()
            .unwrap()
            .track_draw(pass, prepared.arena.as_ref());
    }

    fn draw_quadratic(&self, pass: &mut wgpu::RenderPass<'_>, prepared: &PreparedSlug) {
        if let PreparedResources::Quadratic(draw) = &prepared.resources {
            self.quadratic
                .get()
                .expect("prepared quadratic pipeline")
                .draw(pass, draw);
        }
    }
}

/// Per-frame Slug GPU resources, ready to [`SlugAdapter::draw`]. Holds its
/// buffers alive for the lifetime of the draw.
#[derive(Debug)]
pub struct PreparedSlug {
    instance_count: u32,
    memory_bytes: u64,
    geometry_uploaded_bytes: u64,
    arena: Option<geometry::ArenaAllocation>,
    resources: PreparedResources,
}

#[derive(Debug)]
enum PreparedResources {
    Slug {
        bind_group: wgpu::BindGroup,
        _viewport: Option<wgpu::Buffer>,
        _buffers: [wgpu::Buffer; 4],
    },
    Quadratic(quadratic_stroke::Draw),
}

impl PreparedSlug {
    /// Whether this draw uses analytic quadratic stroke coverage.
    pub fn is_quadratic_stroke(&self) -> bool {
        matches!(self.resources, PreparedResources::Quadratic(_))
    }

    /// Number of glyph instances (quads) this frame draws.
    pub fn instance_count(&self) -> u32 {
        self.instance_count
    }

    /// Transient GPU buffer bytes allocated for this draw, including fallback
    /// geometry. Add each referenced arena's allocation once across draws.
    pub fn memory_bytes(&self) -> u64 {
        self.memory_bytes
    }

    /// Adapter-local generation and allocated bytes of the referenced arena.
    /// Draws using transient geometry return `None`.
    pub fn resident_geometry_arena(&self) -> Option<(u64, u64)> {
        self.arena
            .as_ref()
            .map(|arena| (arena.generation, arena.bytes))
    }

    /// Actual geometry payload written by this preparation. Excludes instance,
    /// paint and viewport data, allocation capacity, and storage padding.
    pub fn geometry_uploaded_bytes(&self) -> u64 {
        self.geometry_uploaded_bytes
    }
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn storage_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn storage_buffer<T: Pod>(device: &wgpu::Device, label: &str, data: &[T]) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytemuck::cast_slice(data),
        usage: wgpu::BufferUsages::STORAGE,
    })
}

/// Return `data`, or a single zeroed element when empty, so a storage binding
/// never sees a zero-length buffer (which wgpu rejects).
fn pad_one<T: Pod + Zeroable>(mut data: Vec<T>) -> Vec<T> {
    if data.is_empty() {
        data.push(T::zeroed());
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_vector::{
        encode_slug_glyph, Bounds, FillRule, PathCommand, SlugConfig, Vec2, VectorPath,
    };

    /// A closed triangle with one quadratic — the same shape mikui-vector's
    /// golden test uses, so the packed records are easy to reason about.
    fn triangle_blob() -> Arc<SlugGlyph> {
        let path = VectorPath::new(
            vec![
                PathCommand::MoveTo(Vec2::new(0.0, 0.0)),
                PathCommand::LineTo(Vec2::new(100.0, 0.0)),
                PathCommand::QuadTo {
                    control: Vec2::new(100.0, 50.0),
                    to: Vec2::new(0.0, 100.0),
                },
                PathCommand::Close,
            ],
            FillRule::NonZero,
            Bounds::new(Vec2::new(0.0, 0.0), Vec2::new(100.0, 100.0)),
        );
        Arc::new(encode_slug_glyph(&path, &SlugConfig::new(2, 2, 1)).unwrap())
    }

    fn placed(blob: Arc<SlugGlyph>) -> PlacedSlugGlyph {
        PlacedSlugGlyph {
            blob,
            origin_px: [10.0, 200.0],
            scale_px_per_unit: 0.5,
            color: [1.0, 1.0, 1.0, 1.0],
            // Opts out of the Phase 3 small-text snap — these pre-Phase-3
            // tests assert exact, unsnapped geometry.
            cap_height_px: f32::INFINITY,
            snap_pen_x: false,
            snap_baseline: false,
            rotation: 0.0,
        }
    }

    #[test]
    fn pack_emits_one_instance_per_drawable_glyph() {
        let packed = pack(&[placed(triangle_blob()), placed(triangle_blob())], 1.0);
        assert_eq!(packed.glyphs.len(), 2, "one instance per glyph");
        // Two glyphs, each with three curves → six curve records, and the
        // second glyph's offsets must follow the first.
        assert_eq!(packed.streams.curves.len(), 6);
        assert_eq!(packed.glyphs[0].curve_base, 0);
        assert_eq!(packed.glyphs[1].curve_base, 3);
    }

    #[test]
    fn pack_shares_geometry_for_repeated_placements() {
        let blob = triangle_blob();
        let single = pack(&[placed(blob.clone())], 1.0);
        let mut moved = placed(blob.clone());
        moved.origin_px = [10.0, 20.0];
        let double = pack(&[placed(blob), moved], 1.0);

        assert_eq!(double.glyphs.len(), 2);
        assert_eq!(double.glyphs[1].curve_base, double.glyphs[0].curve_base);
        assert_eq!(double.glyphs[1].band_base, double.glyphs[0].band_base);
        assert_eq!(double.glyphs[1].index_base, double.glyphs[0].index_base);
        assert_ne!(double.glyphs[1].origin_px, double.glyphs[0].origin_px);
        assert_eq!(double.streams.curves, single.streams.curves);
        assert_eq!(double.streams.bands, single.streams.bands);
        assert_eq!(double.streams.indices, single.streams.indices);
    }

    #[test]
    fn pack_records_match_the_neutral_blob_verbatim() {
        let blob = triangle_blob();
        let packed = pack(&[placed(blob.clone())], 1.0);
        // Curve records are copied 1:1 from the neutral blob (no reinterpretation).
        for (gpu, src) in packed.streams.curves.iter().zip(blob.curves.iter()) {
            assert_eq!(gpu.p0, [src.p0.x, src.p0.y]);
            assert_eq!(gpu.p1, [src.p1.x, src.p1.y]);
            assert_eq!(gpu.p2, [src.p2.x, src.p2.y]);
        }
        // Horizontal bands/indices land first, vertical immediately after —
        // both streams copied 1:1 from the neutral blob (#157 Phase 1).
        let h_index_count = blob.horizontal_curve_indices.len();
        assert_eq!(
            packed.streams.indices[..h_index_count],
            blob.horizontal_curve_indices
        );
        assert_eq!(
            packed.streams.indices[h_index_count..],
            blob.vertical_curve_indices
        );
        assert_eq!(
            packed.streams.bands.len(),
            blob.horizontal_bands.len() + blob.vertical_bands.len()
        );
        assert_eq!(
            packed.glyphs[0].band_count,
            blob.horizontal_bands.len() as u32
        );
        assert_eq!(
            packed.glyphs[0].vband_base,
            blob.horizontal_bands.len() as u32
        );
        assert_eq!(
            packed.glyphs[0].vband_count,
            blob.vertical_bands.len() as u32
        );
        assert_eq!(packed.glyphs[0].vindex_base, h_index_count as u32);
    }

    #[test]
    fn dilated_quad_brackets_the_scaled_glyph_bounds() {
        let p = placed(triangle_blob());
        let packed = pack(std::slice::from_ref(&p), 1.0);
        let g = packed.glyphs[0];
        let scale = p.scale_px_per_unit;
        // Half a physical pixel at this scale (#157 Phase 2).
        let dilation_px = half_pixel_dilation_units(scale, 1.0) * scale;
        assert!(
            (dilation_px - 0.5).abs() < 1e-4,
            "half-pixel dilation must be ~0.5 physical px regardless of scale, got {dilation_px}"
        );
        // x: origin + bounds*scale, dilated outward by half a physical pixel.
        assert_eq!(g.quad_min[0], p.origin_px[0] + 0.0 * scale - dilation_px);
        assert_eq!(g.quad_max[0], p.origin_px[0] + 100.0 * scale + dilation_px);
        // y is flipped: font y_max → top (smaller screen y) → quad_min.y.
        assert_eq!(g.quad_min[1], p.origin_px[1] - 100.0 * scale - dilation_px);
        assert_eq!(g.quad_max[1], p.origin_px[1] - 0.0 * scale + dilation_px);
        assert!(
            g.quad_min[1] < g.quad_max[1],
            "top must be above bottom in y-down screen space"
        );
    }

    #[test]
    fn dilation_stays_half_a_physical_pixel_across_device_pixel_ratios() {
        // Codex R1 review of #161: dilating by a flat amount in the caller's
        // *logical*-pixel space (mikui-graphics's real windowed renderer projects
        // Slug quads against the logical viewport, #97) would shrink to less
        // than half a physical pixel at 1x and grow past it at 2x/3x. The
        // dilation in *logical* px must shrink as `device_pixel_ratio` grows
        // so the *physical* dilation stays exactly 0.5 at every ratio.
        let scale = 37.0; // an arbitrary, non-round placement scale.
        for device_pixel_ratio in [1.0_f32, 1.5, 2.0, 3.0] {
            let logical_dilation_px = half_pixel_dilation_units(scale, device_pixel_ratio) * scale;
            let physical_dilation_px = logical_dilation_px * device_pixel_ratio;
            assert!(
                (physical_dilation_px - 0.5).abs() < 1e-4,
                "device_pixel_ratio={device_pixel_ratio}: physical dilation must stay \
                 ~0.5px, got {physical_dilation_px} (logical {logical_dilation_px})"
            );
        }
    }

    // ---- Phase 3: small-text baseline snap (#157 step 6) -------------------

    // dame-rubric.md § Phase 3 (N): the snap function itself, tested in
    // isolation with exact control over the sub-pixel sweep — this is the
    // literal claim ("100 sub-pixel offsets across one physical-pixel period
    // group into exactly 2 piecewise-constant cells, split at the period's
    // midpoint").
    #[test]
    fn snap_to_physical_pixel_is_piecewise_constant_over_one_period() {
        let base = 10.0f32;
        let mut values = Vec::with_capacity(100);
        for i in 0..100 {
            let t = i as f32 / 100.0;
            values.push(snap_to_physical_pixel(base + t, 1.0));
        }
        let mut distinct = values.clone();
        distinct.dedup();
        assert_eq!(
            distinct,
            vec![10.0, 11.0],
            "expected exactly 2 cells (nearest-pixel snap), got {distinct:?}"
        );
        for (i, &v) in values.iter().enumerate() {
            let t = i as f32 / 100.0;
            let expected = if t < 0.5 { 10.0 } else { 11.0 };
            assert_eq!(
                v, expected,
                "offset {t} landed in the wrong cell (value {v})"
            );
        }
    }

    #[test]
    fn snap_to_physical_pixel_scales_grid_with_device_pixel_ratio() {
        for dpr in [1.0f32, 1.5, 2.0, 3.0] {
            let base = 10.0f32;
            let mut values = Vec::with_capacity(100);
            for i in 0..100 {
                // Sweep one physical-pixel period, expressed in logical px.
                let t = (i as f32 / 100.0) / dpr;
                values.push(snap_to_physical_pixel(base + t, dpr));
            }
            let mut distinct = values.clone();
            distinct.dedup();
            assert_eq!(
                distinct.len(),
                2,
                "device_pixel_ratio {dpr}: expected 2 cells, got {distinct:?}"
            );
            let delta = distinct[1] - distinct[0];
            assert!(
                (delta - 1.0 / dpr).abs() < 1e-4,
                "device_pixel_ratio {dpr}: cell delta {delta} should be one physical \
                 pixel (1/{dpr} logical px)"
            );
        }
    }

    fn placed_with_cap_height(
        blob: Arc<SlugGlyph>,
        origin_px: [f32; 2],
        cap_height_px: f32,
    ) -> PlacedSlugGlyph {
        PlacedSlugGlyph {
            blob,
            origin_px,
            scale_px_per_unit: 0.5,
            color: [1.0, 1.0, 1.0, 1.0],
            cap_height_px,
            snap_pen_x: false,
            snap_baseline: false,
            rotation: 0.0,
        }
    }

    #[test]
    fn pack_snaps_small_text_baseline_and_leaves_origin_px_untouched() {
        let blob = triangle_blob();
        // font_size_px 12 < SMALL_TEXT_CAP_HEIGHT_PX — must snap.
        let p = placed_with_cap_height(blob, [10.0, 200.3], 12.0);
        let packed = pack(std::slice::from_ref(&p), 1.0);
        // quad_max.y is origin.y - bounds.y_min*scale + dilation; back out the
        // effective baseline by comparing against the unsnapped-baseline
        // dilation math at the *snapped* value (200.3 -> 200.0 at 1x DPR).
        let scale = p.scale_px_per_unit;
        let dilation_px = half_pixel_dilation_units(scale, 1.0) * scale;
        let g = packed.glyphs[0];
        assert_eq!(
            g.quad_max[1],
            200.0 - 0.0 * scale + dilation_px,
            "baseline 200.3 must snap to 200.0 at 1x DPR for small text"
        );
        // `pack` takes `&[PlacedSlugGlyph]` by reference — the caller's own
        // struct must stay unsnapped so re-packing at a different DPR next
        // frame re-derives the snap fresh rather than compounding.
        assert_eq!(
            p.origin_px[1], 200.3,
            "pack() must not mutate the caller's PlacedSlugGlyph"
        );
    }

    /// A dialog's 16 px title at a fractional place stood 0.44 px above the
    /// reference's, while its 14 px description fitted (#1367).
    #[test]
    fn pack_snaps_the_baseline_of_titles_and_headings() {
        for (size, dpr) in [(16.0, 1.0), (18.0, 1.0), (30.0, 1.0), (16.0, 2.0)] {
            let p = placed_with_cap_height(triangle_blob(), [10.0, 200.3], size);
            let g = pack(std::slice::from_ref(&p), dpr).glyphs[0];
            let scale = p.scale_px_per_unit;
            let baseline = (g.quad_max[1] - half_pixel_dilation_units(scale, dpr) * scale) * dpr;
            assert!(
                (baseline - (200.3f32 * dpr).round()).abs() < 1e-3,
                "{size} px at {dpr}x: baseline on row {baseline}"
            );
        }
    }

    #[test]
    fn pack_does_not_snap_text_at_or_above_cap_height_threshold() {
        let blob = triangle_blob();
        // Exactly at SMALL_TEXT_CAP_HEIGHT_PX — must NOT snap (`<`, not `<=`).
        let p = placed_with_cap_height(blob, [10.0, 200.3], SMALL_TEXT_CAP_HEIGHT_PX);
        let packed = pack(std::slice::from_ref(&p), 1.0);
        let scale = p.scale_px_per_unit;
        let dilation_px = half_pixel_dilation_units(scale, 1.0) * scale;
        let g = packed.glyphs[0];
        assert_eq!(
            g.quad_max[1],
            200.3 - 0.0 * scale + dilation_px,
            "text at the threshold must pass through unsnapped"
        );
    }

    /// #261 follow-up scope item 1: `HintingMode::Full`'s own x-axis
    /// grid-fit is only meaningful if the pen x it's relative to also lands
    /// on the *physical* pixel grid — `snap_pen_x` is the flag
    /// `place_slug_run` sets exactly when a run requested `Full`, and
    /// `pack` must honor it the same way it already honors `cap_height_px`
    /// for `oy`, at any `device_pixel_ratio`, not just at 1x.
    #[test]
    fn pack_snaps_pen_x_when_snap_pen_x_is_set() {
        let blob = triangle_blob();
        let p = PlacedSlugGlyph {
            blob,
            origin_px: [10.3, 200.0],
            scale_px_per_unit: 0.5,
            color: [1.0, 1.0, 1.0, 1.0],
            cap_height_px: f32::INFINITY,
            snap_pen_x: true,
            snap_baseline: false,
            rotation: 0.0,
        };
        let packed = pack(std::slice::from_ref(&p), 2.0);
        let scale = p.scale_px_per_unit;
        let dilation_px = half_pixel_dilation_units(scale, 2.0) * scale;
        let g = packed.glyphs[0];
        // bounds.x_min is 0.0 (triangle_blob's own fixture bounds), so
        // quad_min[0] = snapped_ox + (0.0 - dilation)*scale.
        let snapped_ox = g.quad_min[0] + dilation_px;
        assert_ne!(
            snapped_ox, 10.3,
            "snap_pen_x must actually move the fractional pen x"
        );
        let physical = snapped_ox * 2.0;
        assert!(
            (physical - physical.round()).abs() < 1e-4,
            "snap_pen_x must land exactly on the 2x physical pixel grid, got {physical}"
        );
    }

    /// The mirror of the test above: `snap_pen_x: false` (every non-`Full`
    /// run) must leave the fractional pen x completely untouched, at any
    /// `device_pixel_ratio` — `Full` opting in must never affect any other
    /// mode's own placement.
    #[test]
    fn pack_leaves_pen_x_untouched_when_snap_pen_x_is_unset() {
        let blob = triangle_blob();
        let p = PlacedSlugGlyph {
            blob,
            origin_px: [10.3, 200.0],
            scale_px_per_unit: 0.5,
            color: [1.0, 1.0, 1.0, 1.0],
            cap_height_px: f32::INFINITY,
            snap_pen_x: false,
            snap_baseline: false,
            rotation: 0.0,
        };
        let packed = pack(std::slice::from_ref(&p), 2.0);
        let scale = p.scale_px_per_unit;
        let dilation_px = half_pixel_dilation_units(scale, 2.0) * scale;
        let g = packed.glyphs[0];
        let ox = g.quad_min[0] + dilation_px;
        assert_eq!(ox, 10.3, "snap_pen_x: false must leave pen x unsnapped");
    }

    /// #261 review follow-up (P2): `snap_baseline` must snap the baseline
    /// at a cap height *at or above* `SMALL_TEXT_CAP_HEIGHT_PX` too — the
    /// whole point of the flag is that a hinted run's own baseline snap no
    /// longer depends on `cap_height_px`/text size at all, mirroring
    /// `snap_pen_x` never depending on it either. Also exercised at 2x DPR,
    /// the same way `pack_snaps_pen_x_when_snap_pen_x_is_set` is, so the
    /// fresh-every-call derivation this whole mechanism relies on is
    /// checked for `oy` too, not just `ox`.
    #[test]
    fn pack_snaps_baseline_at_or_above_cap_height_threshold_when_snap_baseline_is_set() {
        let blob = triangle_blob();
        let p = PlacedSlugGlyph {
            blob,
            origin_px: [10.0, 200.3],
            scale_px_per_unit: 0.5,
            color: [1.0, 1.0, 1.0, 1.0],
            cap_height_px: SMALL_TEXT_CAP_HEIGHT_PX,
            snap_pen_x: false,
            snap_baseline: true,
            rotation: 0.0,
        };
        for dpr in [1.0, 2.0] {
            let packed = pack(std::slice::from_ref(&p), dpr);
            let scale = p.scale_px_per_unit;
            let dilation_px = half_pixel_dilation_units(scale, dpr) * scale;
            let g = packed.glyphs[0];
            let snapped_oy = g.quad_max[1] - dilation_px;
            let physical = snapped_oy * dpr;
            assert!(
                (physical - physical.round()).abs() < 1e-4,
                "snap_baseline must land exactly on the {dpr}x physical pixel \
                 grid even at SMALL_TEXT_CAP_HEIGHT_PX, \
                 got {physical}"
            );
        }
    }

    #[test]
    fn pack_re_derives_the_snap_fresh_at_a_new_device_pixel_ratio_each_call() {
        // Codex round 1 of the Phase 3 PR review: an earlier revision baked
        // the snap into the baseline at scene-construction time using a
        // caller-supplied DPR that could go stale (e.g. a window moved to a
        // different-DPI monitor). Packing the *same* unsnapped
        // `PlacedSlugGlyph` at two different device_pixel_ratios must
        // produce two independently-correct snaps, not a compounded one.
        let blob = triangle_blob();
        let p = placed_with_cap_height(blob, [10.0, 200.3], 12.0);
        let scale = p.scale_px_per_unit;

        let packed_1x = pack(std::slice::from_ref(&p), 1.0);
        let dilation_1x = half_pixel_dilation_units(scale, 1.0) * scale;
        assert_eq!(
            packed_1x.glyphs[0].quad_max[1],
            200.0 - 0.0 * scale + dilation_1x,
            "1x DPR: 200.3 snaps to 200.0"
        );

        let packed_2x = pack(std::slice::from_ref(&p), 2.0);
        let dilation_2x = half_pixel_dilation_units(scale, 2.0) * scale;
        // 200.3 at 2x physical grid: 200.3*2=400.6 -> round 401 -> /2 = 200.5.
        assert_eq!(
            packed_2x.glyphs[0].quad_max[1],
            200.5 - 0.0 * scale + dilation_2x,
            "2x DPR: 200.3 snaps to 200.5 (independently, from the same \
             unsnapped input — no compounding from the 1x call above)"
        );
    }

    #[test]
    fn pack_rotation_zero_matches_the_pre_267_axis_aligned_formula_exactly() {
        // #267 review follow-up: every existing caller leaves `rotation` at
        // its default `0.0` — `pack`'s rotated corner-projection must reduce
        // to byte-identical output for them, not just an approximately
        // equal one.
        let blob = triangle_blob();
        let mut p = placed(blob.clone());
        p.origin_px = [10.0, 200.0];
        let unrotated = pack(std::slice::from_ref(&p), 1.0);

        let scale = p.scale_px_per_unit;
        let dilation = half_pixel_dilation_units(scale, 1.0);
        let expected_left = p.origin_px[0] + (blob.bounds.x_min - dilation) * scale;
        let expected_right = p.origin_px[0] + (blob.bounds.x_max + dilation) * scale;
        let expected_top = p.origin_px[1] - (blob.bounds.y_max + dilation) * scale;
        let expected_bottom = p.origin_px[1] - (blob.bounds.y_min - dilation) * scale;

        let g = unrotated.glyphs[0];
        assert_eq!(g.quad_min, [expected_left, expected_top]);
        assert_eq!(g.quad_max, [expected_right, expected_bottom]);
        assert_eq!(
            g.params[1], 0.0,
            "rotation 0.0 must round-trip into params.y verbatim"
        );
    }

    /// A non-square blob, twice as wide as tall — `triangle_blob`'s own
    /// bounds are a perfect `100x100` square, which would make a
    /// rotation-swaps-the-aspect test pass vacuously (an unrotated and a
    /// 90-degree-rotated square have the same-sized AABB either way).
    fn wide_blob() -> Arc<SlugGlyph> {
        let path = VectorPath::new(
            vec![
                PathCommand::MoveTo(Vec2::new(0.0, 0.0)),
                PathCommand::LineTo(Vec2::new(200.0, 0.0)),
                PathCommand::LineTo(Vec2::new(200.0, 100.0)),
                PathCommand::LineTo(Vec2::new(0.0, 100.0)),
                PathCommand::Close,
            ],
            FillRule::NonZero,
            Bounds::new(Vec2::new(0.0, 0.0), Vec2::new(200.0, 100.0)),
        );
        Arc::new(encode_slug_glyph(&path, &SlugConfig::new(2, 2, 1)).unwrap())
    }

    #[test]
    fn pack_rotation_90_degrees_swaps_the_quads_aspect_to_match_the_rotated_footprint() {
        // A 90-degree rotation about `origin_px` turns a wide-short
        // unrotated footprint into a narrow-tall one — the packed AABB
        // must reflect that, not stay axis-aligned to the *unrotated*
        // shape.
        let blob = wide_blob();
        let mut unrotated = placed(blob.clone());
        unrotated.origin_px = [100.0, 100.0];
        let mut rotated = unrotated.clone();
        rotated.rotation = std::f32::consts::FRAC_PI_2;

        let packed_unrotated = pack(std::slice::from_ref(&unrotated), 1.0);
        let packed_rotated = pack(std::slice::from_ref(&rotated), 1.0);
        let gu = packed_unrotated.glyphs[0];
        let gr = packed_rotated.glyphs[0];

        let unrotated_width = gu.quad_max[0] - gu.quad_min[0];
        let unrotated_height = gu.quad_max[1] - gu.quad_min[1];
        let rotated_width = gr.quad_max[0] - gr.quad_min[0];
        let rotated_height = gr.quad_max[1] - gr.quad_min[1];
        assert!(
            (rotated_width - unrotated_height).abs() < 1e-4,
            "rotated quad width ({rotated_width}) should match the unrotated quad's \
             height ({unrotated_height})"
        );
        assert!(
            (rotated_height - unrotated_width).abs() < 1e-4,
            "rotated quad height ({rotated_height}) should match the unrotated quad's \
             width ({unrotated_width})"
        );
        assert_eq!(gr.params[1], std::f32::consts::FRAC_PI_2);
    }

    /// Inverts `vs_slug`'s own forward map (see that shader function's doc
    /// in `slug.wgsl`) in plain Rust, so this CPU-only test can check the
    /// *direction* `pack` rotates in agrees with what the shader expects —
    /// the aspect-swap test above can't: a rect rotated +90 or -90 degrees
    /// about its own center has the identical bounding box either way, so
    /// it can only catch "rotation ignored", not "rotation backwards".
    fn vs_slug_inverse(px: [f32; 2], origin_px: [f32; 2], scale: f32, rotation: f32) -> [f32; 2] {
        let (st, ct) = rotation.sin_cos();
        let rel = [px[0] - origin_px[0], px[1] - origin_px[1]];
        [
            (ct * rel[0] + st * rel[1]) / scale,
            (st * rel[0] - ct * rel[1]) / scale,
        ]
    }

    #[test]
    fn pack_rotation_90_degrees_matches_vs_slugs_own_inverse_in_the_correct_direction() {
        // `wide_blob`'s font-unit bounds are `[0,0]..[200,100]` — a +90
        // degree rotation about `origin_px` must place the packed AABB at
        // `x in [ox, ox+100*scale]`, `y in [oy, oy+200*scale]` (ignoring
        // dilation): a -90 degree rotation (the wrong direction) would
        // instead place it at `y in [oy-200*scale, oy]` — a different,
        // easily-distinguished range, so this pins the sign, not just the
        // magnitude.
        let blob = wide_blob();
        let mut p = placed(blob.clone());
        p.origin_px = [100.0, 100.0];
        p.rotation = std::f32::consts::FRAC_PI_2;
        let packed = pack(std::slice::from_ref(&p), 1.0);
        let g = packed.glyphs[0];

        let scale = p.scale_px_per_unit;
        let d = half_pixel_dilation_units(scale, 1.0);
        assert!(
            (g.quad_min[0] - (p.origin_px[0] - scale * d)).abs() < 1e-3
                && (g.quad_max[0] - (p.origin_px[0] + scale * (100.0 + d))).abs() < 1e-3,
            "quad x range {:?}..{:?} must be [{}, {}]",
            g.quad_min[0],
            g.quad_max[0],
            p.origin_px[0] - scale * d,
            p.origin_px[0] + scale * (100.0 + d)
        );
        assert!(
            (g.quad_min[1] - (p.origin_px[1] - scale * d)).abs() < 1e-3
                && (g.quad_max[1] - (p.origin_px[1] + scale * (200.0 + d))).abs() < 1e-3,
            "quad y range {:?}..{:?} must be [{}, {}], not the -90-degree \
             direction's [{}, {}]",
            g.quad_min[1],
            g.quad_max[1],
            p.origin_px[1] - scale * d,
            p.origin_px[1] + scale * (200.0 + d),
            p.origin_px[1] - scale * (200.0 + d),
            p.origin_px[1]
        );

        // Round-trip every AABB corner back through `vs_slug`'s own
        // inverse and check each lands on one of the 4 dilated font-unit
        // corners (exact at a 90-degree multiple, where the AABB corners
        // coincide with the actually-rotated corners) — proof `pack` and
        // the shader agree on direction, not just that `pack` alone looks
        // right.
        let expected_corners = [
            [-d, -d],
            [200.0 + d, -d],
            [-d, 100.0 + d],
            [200.0 + d, 100.0 + d],
        ];
        for corner in [
            g.quad_min,
            [g.quad_max[0], g.quad_min[1]],
            [g.quad_min[0], g.quad_max[1]],
            g.quad_max,
        ] {
            let font_pt = vs_slug_inverse(corner, p.origin_px, scale, g.params[1]);
            let matches_some_corner = expected_corners
                .iter()
                .any(|e| (font_pt[0] - e[0]).abs() < 1e-2 && (font_pt[1] - e[1]).abs() < 1e-2);
            assert!(
                matches_some_corner,
                "screen corner {corner:?} inverted to font-unit {font_pt:?}, \
                 not one of the expected dilated corners {expected_corners:?}"
            );
        }
    }

    #[test]
    fn pack_skips_the_small_text_baseline_snap_when_rotated() {
        // #267 review follow-up: snapping only `origin_px.y` of a baseline
        // that is no longer screen-axis-aligned would visibly jitter a
        // rotated glyph off the line the rest of its (unsnapped) run sits
        // on — worse than the sub-pixel blur the snap exists to avoid.
        let blob = triangle_blob();
        let mut p = placed_with_cap_height(blob, [10.0, 200.3], 12.0);
        p.rotation = std::f32::consts::FRAC_PI_4;
        let packed = pack(std::slice::from_ref(&p), 1.0);
        // `origin_px` itself is exposed verbatim on the `GpuGlyph` record;
        // a snap would have rounded 200.3 down to 200.0 here.
        assert_eq!(
            packed.glyphs[0].origin_px[1], 200.3,
            "a rotated glyph's baseline must not be snapped"
        );
    }

    #[test]
    fn empty_curve_glyph_is_skipped() {
        let empty = Arc::new(SlugGlyph {
            revision: 1,
            fill_rule: FillRule::NonZero,
            bounds: GlyphBounds {
                x_min: 0.0,
                y_min: 0.0,
                x_max: 0.0,
                y_max: 0.0,
            },
            curves: Vec::new(),
            horizontal_bands: Vec::new(),
            horizontal_curve_indices: Vec::new(),
            vertical_bands: Vec::new(),
            vertical_curve_indices: Vec::new(),
        });
        let packed = pack(&[placed(empty)], 1.0);
        assert!(packed.glyphs.is_empty(), "a curve-less glyph emits no quad");
    }

    fn triangle_blob_with_fill(fill: FillRule) -> Arc<SlugGlyph> {
        let path = VectorPath::new(
            vec![
                PathCommand::MoveTo(Vec2::new(0.0, 0.0)),
                PathCommand::LineTo(Vec2::new(100.0, 0.0)),
                PathCommand::LineTo(Vec2::new(0.0, 100.0)),
                PathCommand::Close,
            ],
            fill,
            Bounds::new(Vec2::new(0.0, 0.0), Vec2::new(100.0, 100.0)),
        );
        Arc::new(encode_vector_path(&path, &SlugConfig::new(2, 2, 1)).unwrap())
    }

    #[test]
    fn pack_encodes_the_blob_fill_rule_into_the_gpu_glyph() {
        let nz = pack(&[placed(triangle_blob_with_fill(FillRule::NonZero))], 1.0);
        assert_eq!(nz.glyphs[0].fill_rule & !TEXT_COVERAGE_FLAG, 0);
        let eo = pack(&[placed(triangle_blob_with_fill(FillRule::EvenOdd))], 1.0);
        assert_eq!(eo.glyphs[0].fill_rule & !TEXT_COVERAGE_FLAG, 1);
    }

    #[test]
    fn text_glyphs_carry_the_text_flag_and_paths_do_not() {
        let glyph = placed(triangle_blob_with_fill(FillRule::NonZero));
        let text = pack(std::slice::from_ref(&glyph), 1.0);
        assert_eq!(
            text.glyphs[0].fill_rule & TEXT_COVERAGE_FLAG,
            TEXT_COVERAGE_FLAG
        );

        let raw = geometry::Batch::pack([(&glyph, None)].into_iter(), 1.0, false, None);
        assert_eq!(raw.glyphs[0].fill_rule & TEXT_COVERAGE_FLAG, 0);

        // The flag is the only difference: placement, dilated quad and every
        // other field are identical, so the curve moves no glyph and widens
        // no outline.
        let mut flagless = text.glyphs[0];
        flagless.fill_rule &= !TEXT_COVERAGE_FLAG;
        assert_eq!(flagless, raw.glyphs[0]);

        let paths = pack_path_paints(&[PathPaint::Fill(fill_triangle())], 1.0);
        assert_eq!(paths.glyphs.len(), 1);
        assert_eq!(paths.glyphs[0].fill_rule & TEXT_COVERAGE_FLAG, 0);
    }

    #[test]
    fn gpu_structs_have_the_std430_byte_sizes() {
        // Lock the layout the WGSL std430 structs assume.
        assert_eq!(std::mem::size_of::<GpuCurve>(), 24);
        assert_eq!(std::mem::size_of::<GpuBand>(), 16);
        assert_eq!(std::mem::size_of::<GpuGlyph>(), 112);
        assert_eq!(std::mem::size_of::<GpuViewport>(), 16);
    }

    #[test]
    fn pad_one_replaces_empty_but_preserves_nonempty() {
        assert_eq!(pad_one(Vec::<u32>::new()), vec![0u32]);
        assert_eq!(pad_one(vec![7u32, 9u32]), vec![7u32, 9u32]);
    }

    #[test]
    fn slug_wgsl_parses_and_validates() {
        // Static naga validation catches WGSL errors without a GPU, so a
        // shader typo fails in the default `test` job rather than only on the
        // Lavapipe GPU runner.
        use wgpu::naga;
        let module =
            naga::front::wgsl::parse_str(include_str!("slug.wgsl")).expect("Slug WGSL must parse");
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        validator
            .validate(&module)
            .expect("Slug WGSL must pass naga validation");

        let (_, glyph) = module
            .types
            .iter()
            .find(|(_, ty)| ty.name.as_deref() == Some("Glyph"))
            .expect("Glyph storage record");
        let naga::TypeInner::Struct { members, span } = &glyph.inner else {
            panic!("Glyph must be a struct");
        };
        assert_eq!(*span as usize, std::mem::size_of::<GpuGlyph>());
        let paint_offset = members
            .iter()
            .find(|member| member.name.as_deref() == Some("gradient_base"))
            .expect("gradient offset field")
            .offset;
        assert_eq!(
            paint_offset as usize,
            std::mem::offset_of!(GpuGlyph, gradient_base)
        );
    }

    // ---- VectorPath + Stroke lanes (#138) -----------------------------------

    use mikui_vector::Stroke;

    fn fill_triangle() -> PlacedVectorPath {
        PlacedVectorPath {
            path: VectorPath::new(
                vec![
                    PathCommand::MoveTo(Vec2::new(0.0, 0.0)),
                    PathCommand::LineTo(Vec2::new(100.0, 0.0)),
                    PathCommand::LineTo(Vec2::new(0.0, 100.0)),
                    PathCommand::Close,
                ],
                FillRule::NonZero,
                Bounds::new(Vec2::ZERO, Vec2::ZERO),
            ),
            origin_px: [10.0, 200.0],
            scale_px_per_unit: 0.5,
            color: [1.0, 0.0, 0.0, 1.0],
        }
    }

    #[test]
    fn fill_encodes_and_packs_like_a_glyph() {
        let placed = encode_fill(&fill_triangle()).expect("triangle fill encodes");
        let packed = pack(&[placed], 1.0);
        assert_eq!(packed.glyphs.len(), 1, "one instance for one fill");
        // A triangle flattens to three straight edges (all line sentinels).
        assert_eq!(packed.streams.curves.len(), 3);
        for c in &packed.streams.curves {
            assert_eq!(
                c.p1, c.p2,
                "a straight edge uses the duplicated-endpoint sentinel"
            );
        }
    }

    #[test]
    fn cubic_fill_is_accepted_where_the_glyph_lane_would_reject_it() {
        // The glyph encoder rejects cubics; the VectorPath lane subdivides them.
        let cubic = PlacedVectorPath {
            path: VectorPath::new(
                vec![
                    PathCommand::MoveTo(Vec2::new(0.0, 0.0)),
                    PathCommand::CubicTo {
                        control1: Vec2::new(0.0, 100.0),
                        control2: Vec2::new(100.0, 100.0),
                        to: Vec2::new(100.0, 0.0),
                    },
                    PathCommand::Close,
                ],
                FillRule::NonZero,
                Bounds::new(Vec2::ZERO, Vec2::ZERO),
            ),
            ..fill_triangle()
        };
        let placed = encode_fill(&cubic).expect("cubic fill encodes via subdivision");
        assert!(!placed.blob.curves.is_empty());
    }

    #[test]
    fn empty_and_non_finite_fills_are_skipped() {
        let empty = PlacedVectorPath {
            path: VectorPath::new(
                vec![PathCommand::MoveTo(Vec2::ZERO), PathCommand::Close],
                FillRule::NonZero,
                Bounds::new(Vec2::ZERO, Vec2::ZERO),
            ),
            ..fill_triangle()
        };
        assert!(encode_fill(&empty).is_none(), "an empty path draws nothing");

        let nan = PlacedVectorPath {
            path: VectorPath::new(
                vec![
                    PathCommand::MoveTo(Vec2::ZERO),
                    PathCommand::LineTo(Vec2::new(f32::NAN, 1.0)),
                ],
                FillRule::NonZero,
                Bounds::new(Vec2::ZERO, Vec2::ZERO),
            ),
            ..fill_triangle()
        };
        assert!(encode_fill(&nan).is_none(), "a non-finite path is rejected");
    }

    #[test]
    fn stroke_lane_encodes_a_line_into_coverage_records() {
        let stroke = PlacedStroke {
            path: VectorPath::new(
                vec![
                    PathCommand::MoveTo(Vec2::new(0.0, 0.0)),
                    PathCommand::LineTo(Vec2::new(50.0, 0.0)),
                ],
                FillRule::NonZero,
                Bounds::new(Vec2::ZERO, Vec2::ZERO),
            ),
            stroke: Stroke::new(4.0),
            origin_px: [0.0, 0.0],
            scale_px_per_unit: 1.0,
            color: [0.0, 0.0, 1.0, 1.0],
        };
        let placed = encode_stroke(&stroke).expect("stroked line encodes");
        let packed = pack(&[placed], 1.0);
        assert_eq!(packed.glyphs.len(), 1);
        // A butt-capped line strokes to a rectangle → four straight edges.
        assert!(!packed.streams.curves.is_empty());
        assert!(!packed.streams.bands.is_empty());
    }

    #[test]
    fn zero_width_stroke_is_skipped() {
        let stroke = PlacedStroke {
            path: VectorPath::new(
                vec![
                    PathCommand::MoveTo(Vec2::new(0.0, 0.0)),
                    PathCommand::LineTo(Vec2::new(50.0, 0.0)),
                ],
                FillRule::NonZero,
                Bounds::new(Vec2::ZERO, Vec2::ZERO),
            ),
            stroke: Stroke::new(0.0),
            origin_px: [0.0, 0.0],
            scale_px_per_unit: 1.0,
            color: [0.0, 0.0, 1.0, 1.0],
        };
        assert!(
            encode_stroke(&stroke).is_none(),
            "a zero-width stroke paints nothing"
        );
    }

    // ---- Ordered fill/stroke paints (#139) ----------------------------------

    #[test]
    fn pack_path_paints_preserves_caller_order_across_fill_and_stroke() {
        // A, B's fill, A's stroke, B — interleaved on purpose so a naive
        // "all fills then all strokes" grouping (as `prepare_paths` does)
        // would reorder this. `pack_path_paints` must not.
        let a_fill = PlacedVectorPath {
            color: [1.0, 0.0, 0.0, 1.0],
            ..fill_triangle()
        };
        let b_fill = PlacedVectorPath {
            color: [0.0, 1.0, 0.0, 1.0],
            ..fill_triangle()
        };
        let a_stroke = PlacedStroke {
            path: fill_triangle().path,
            stroke: Stroke::new(2.0),
            origin_px: [0.0, 0.0],
            scale_px_per_unit: 1.0,
            color: [0.0, 0.0, 1.0, 1.0],
        };

        let paints = vec![
            PathPaint::Fill(a_fill.clone()),
            PathPaint::Fill(b_fill.clone()),
            PathPaint::Stroke(a_stroke.clone()),
        ];
        let glyphs = pack_path_paints(&paints, 1.0).glyphs;
        let colors: Vec<[f32; 4]> = glyphs.iter().map(|g| g.color).collect();
        assert_eq!(
            colors,
            vec![a_fill.color, b_fill.color, a_stroke.color],
            "encoded glyph order must match the caller's paint order"
        );
    }

    #[test]
    fn pack_path_paints_skips_undrawable_items_without_reordering() {
        let drawable = PlacedVectorPath {
            color: [1.0, 1.0, 1.0, 1.0],
            ..fill_triangle()
        };
        let empty = PlacedVectorPath {
            path: VectorPath::new(
                vec![PathCommand::MoveTo(Vec2::ZERO), PathCommand::Close],
                FillRule::NonZero,
                Bounds::new(Vec2::ZERO, Vec2::ZERO),
            ),
            ..fill_triangle()
        };
        let paints = vec![PathPaint::Fill(empty), PathPaint::Fill(drawable.clone())];
        let glyphs = pack_path_paints(&paints, 1.0).glyphs;
        assert_eq!(glyphs.len(), 1, "the undrawable empty fill is skipped");
        assert_eq!(glyphs[0].color, drawable.color);
    }

    #[test]
    fn fill_and_stroke_placements_carry_their_screen_transform() {
        // Encoding preserves the placement verbatim (origin/scale/colour) so a
        // path lane projects through the same GPU quad math as a glyph.
        let f = fill_triangle();
        let placed = encode_fill(&f).unwrap();
        assert_eq!(placed.origin_px, f.origin_px);
        assert_eq!(placed.scale_px_per_unit, f.scale_px_per_unit);
        assert_eq!(placed.color, f.color);
    }
}
