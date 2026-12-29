//! Renderer-neutral glyph-outline request/data contract.
//!
//! These types let a [`TextSystem`](crate::TextSystem) hand a fully-resolved
//! vector outline to an encoder (#65) or rasterizer (#67) without leaking any
//! renderer resource into `mikui-text`. They are text/font domain types and do
//! **not** depend on `mikui-vector`.
//!
//! A [`GlyphOutline`] returned for an [`OutlineKey`] is **fully resolved**: the
//! provider applies the key's variation coordinate, synthesis flags, and
//! outline-local affine transform exactly once, and the returned
//! [`ink_bounds`](GlyphOutline::ink_bounds) match the returned points.

use crate::canonical::{Affine2Fixed, VariationSettings};
use crate::font_id::FontId;

/// Cache/request key uniquely identifying one resolved glyph outline.
///
/// Every field that can change the resolved outline appears here, in canonical
/// form, so two distinct outlines can never alias onto one key:
/// - `font_id` / `font_generation` — which face, at which mutation generation.
/// - `glyph_id` — the glyph within that face.
/// - `variations` — canonical, tag-sorted variation coordinate.
/// - `synthesis_flags` — synthetic bold/italic and similar.
/// - `transform` — the outline-local affine transform (translation included).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OutlineKey {
    pub font_id: FontId,
    pub font_generation: u32,
    pub glyph_id: u32,
    pub variations: VariationSettings,
    pub synthesis_flags: u32,
    pub transform: Affine2Fixed,
}

/// One contour-drawing command, in font-space units, **y-up**.
///
/// Coordinates are in the design grid described by
/// [`GlyphOutline::units_per_em`]. `#[non_exhaustive]` so a future cubic
/// command can be added without breaking the contract.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum OutlineCommand {
    /// Begin a new contour at `(x, y)`.
    MoveTo { x: f32, y: f32 },
    /// Straight line from the current point to `(x, y)`.
    LineTo { x: f32, y: f32 },
    /// Quadratic Bézier through control `(cx, cy)` to `(x, y)`.
    QuadTo { cx: f32, cy: f32, x: f32, y: f32 },
    /// Close the current contour back to its start point.
    Close,
}

/// Axis-aligned ink bounds of a resolved outline, in font-space units, y-up.
///
/// These bounds reflect the outline **after** variation, synthesis, and the
/// outline-local affine transform have been applied — they always match the
/// emitted [`commands`](GlyphOutline::commands).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct OutlineBounds {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

impl OutlineBounds {
    /// The box around every point of `commands`, control points too.
    pub fn of(commands: &[OutlineCommand]) -> Self {
        crate::sfnt::bounds_of(commands)
    }
}

/// A fully-resolved glyph outline.
///
/// The contour commands are expressed in a documented font-space, y-up
/// convention (positive y points up, away from the baseline). The provider has
/// already applied the [`OutlineKey`]'s variation, synthesis, and
/// outline-local affine transform exactly once; consumers do not re-resolve
/// them.
#[derive(Debug, Clone, PartialEq)]
pub struct GlyphOutline {
    /// Font design units per em (the grid the coordinates live in).
    pub units_per_em: u16,
    /// Ink bounds of the resolved outline — matches `commands`.
    pub ink_bounds: OutlineBounds,
    /// Contour commands in font-space, y-up order.
    pub commands: Vec<OutlineCommand>,
}

/// Deepest cubic subdivision. Each level halves the parameter range and cuts
/// the error bound by 8, so real outlines settle within a handful of levels;
/// this only stops hostile ones. A curve emits at most `2^depth` quadratics.
pub(crate) const MAX_SUBDIVISION_DEPTH: u32 = 12;

/// Replace the cubic Bézier `[start, control, control, end]` by quadratics
/// that stay within `tolerance` of it. `emit` gets the control point and the
/// end of each, in order. The points must be finite.
pub fn cubic_to_quadratics(
    points: [[f64; 2]; 4],
    tolerance: f64,
    emit: &mut dyn FnMut([f64; 2], [f64; 2]),
) {
    subdivide(points, tolerance, 0, emit);
}

fn subdivide(
    points: [[f64; 2]; 4],
    tolerance: f64,
    depth: u32,
    emit: &mut dyn FnMut([f64; 2], [f64; 2]),
) {
    let [start, first, second, end] = points;
    // Match the endpoints and midpoint. Degree-elevating the quadratic
    // gives inner control deltas of ±(P0 - 3P1 + 3P2 - P3) / 6.
    // The convex hull of these deltas bounds the error at every t.
    let delta: [f64; 2] =
        std::array::from_fn(|i| (start[i] - 3.0 * first[i] + 3.0 * second[i] - end[i]) / 6.0);
    if depth >= MAX_SUBDIVISION_DEPTH || delta[0].hypot(delta[1]) <= tolerance {
        let control =
            std::array::from_fn(|i| (3.0 * (first[i] + second[i]) - start[i] - end[i]) / 4.0);
        emit(control, end);
        return;
    }

    // De Casteljau subdivision reduces each half's error bound by 1/8.
    let midpoint = |a: [f64; 2], b: [f64; 2]| [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
    let a = midpoint(start, first);
    let b = midpoint(first, second);
    let c = midpoint(second, end);
    let left = midpoint(a, b);
    let right = midpoint(b, c);
    let middle = midpoint(left, right);
    subdivide([start, a, left, middle], tolerance, depth + 1, emit);
    subdivide([middle, right, c, end], tolerance, depth + 1, emit);
}
