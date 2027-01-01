//! Vector content placed on screen: plain data that a scene hands to a GPU
//! lane. Nothing here needs a GPU.
//!
//! [`PlacedVectorPath`] is one fill with its placement, as a GPU lane takes
//! it. The scene primitive of the same name in `mikui-graphics` is another
//! type: a path with its fill, border and stroke as a scene orders them.

use std::sync::Arc;

use crate::{Gradient, SlugGlyph, Stroke, VectorPath};

/// Half a *physical* pixel, expressed in font units via a glyph's own
/// placement scale and the frame's logical→physical pixel ratio (#157 Phase 2
/// step 4: bounded 2D dilation). Added to every edge of a glyph's *font-unit*
/// bounds, before pixel projection, so the anti-aliasing footprint at the ink
/// boundary is never clipped by the quad.
///
/// `scale_px_per_unit` and every other coordinate the GPU lane packs
/// (`origin_px`, `viewport_px`) are in the caller's own pixel space, which in
/// mikui-graphics's real windowed renderer is *logical* pixels — the physical
/// surface can carry more device pixels per logical pixel on a HiDPI display
/// (`device_pixel_ratio > 1.0`). Dilating by a flat `0.5` in that logical
/// space would shrink to less than half a *physical* pixel at 1x and grow
/// past it at 2x/3x, exactly the asymmetry the original Sprint 8 review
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
#[doc(hidden)]
pub fn half_pixel_dilation_units(scale_px_per_unit: f32, device_pixel_ratio: f32) -> f32 {
    0.5 / (device_pixel_ratio.max(f32::EPSILON) * scale_px_per_unit.max(f32::EPSILON))
}

/// Below this size, text gets its baseline snapped to the physical pixel grid
/// (#157). Browsers draw text of up to 256 px from glyph images, which they
/// place on whole pixel rows, so a title is snapped as a label is. Lives here
/// (alongside [`half_pixel_dilation_units`]) rather than in the text-layout
/// caller because, like dilation, the snap needs the frame's *fresh*
/// `device_pixel_ratio` — round 1 of this phase's PR review correctly
/// rejected an earlier revision that baked a caller-supplied DPR into the
/// baseline at scene-construction time (`place_slug_run`), before the real
/// per-frame DPR is known and without re-snapping on `ScaleFactorChanged`.
/// Doing it in `pack` (in `mikui-wgpu`) instead means every frame re-derives the snap from
/// [`PlacedSlugGlyph::origin_px`] (kept unsnapped by the caller) and the
/// frame's own `device_pixel_ratio`, so a DPI change self-corrects with no
/// separate invalidation path.
#[doc(hidden)]
pub const SMALL_TEXT_CAP_HEIGHT_PX: f32 = 256.0;

/// Round `value_px` to the nearest physical pixel at `device_pixel_ratio`,
/// then convert back to logical pixels.
#[doc(hidden)]
pub fn snap_to_physical_pixel(value_px: f32, device_pixel_ratio: f32) -> f32 {
    (value_px * device_pixel_ratio).round() / device_pixel_ratio.max(f32::EPSILON)
}

/// A Slug glyph blob placed on screen.
///
/// The placement is the minimal affine the GPU lane needs: a pen `origin_px`
/// (where the glyph's font-unit origin `(0, 0)` lands, in y-down screen pixels)
/// and a uniform `scale_px_per_unit` (font size ÷ units-per-em). The encoded
/// blob stays in font units, y-up — [`PlacedSlugGlyph::quad`] performs the
/// y-flip and the pixel projection, so the blob itself never holds a screen
/// coordinate.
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
/// lowered to the shared coverage records at `SlugAdapter::prepare_paths` (in `mikui-wgpu`) time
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

/// One solid or gradient fill or stroke for `SlugAdapter::prepare_path_paints` (in `mikui-wgpu`),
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

/// Coordinate system used to resolve the gradient into local path units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradientUnits {
    /// Coordinates were resolved against the original path bounds.
    ObjectBoundingBox,
    /// Coordinates were resolved in the path's local user space.
    UserSpaceOnUse,
}

/// A path fill or stroke shaded with a resolved SVG gradient.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedGradientPath {
    /// Fill geometry or the original stroke centerline, in y-up units.
    pub path: VectorPath,
    /// Stroke parameters, or `None` to fill the path.
    pub stroke: Option<Stroke>,
    /// Screen position of the path origin, in y-down pixels.
    pub origin_px: [f32; 2],
    /// Pixels per path unit, applied after the path's own transform.
    pub scale_px_per_unit: f32,
    /// Units used before resolving the coordinates in `gradient`.
    pub units: GradientUnits,
    /// Resolved geometry in pre-transform path units. Stops carry
    /// straight-alpha sRGB and must have nondecreasing offsets in [0, 1].
    pub gradient: Gradient,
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
    /// The quad that `SlugAdapter::prepare` (in `mikui-wgpu`) uploads for this glyph, so that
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
