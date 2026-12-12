//! Screen-space placement for UI attached to host-projected world points.
//!
//! Pass the current projections each frame, in a consistent priority order.
//! Use the resulting rectangles to paint and hit-test the visible elements.

use crate::geometry::{Point, Rect, Size};
use crate::overlay::{place_on_side, Side};

/// The host's projection of a world point for the current frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProjectedAnchor {
    /// Logical pixels measured from the viewport's top-left. Coordinates
    /// outside the viewport still produce a placement at its edge.
    InFront(Point),
    /// The point is behind the camera or on its projection plane.
    BehindCamera,
}

/// A measured element and its preferred position relative to a projected point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldAnchor {
    pub projection: ProjectedAnchor,
    pub size: Size,
    pub side: Side,
    /// Distance from the point to the preferred edge, in logical pixels.
    pub gap: f32,
}

/// Place measured elements for a single frame in a viewport with origin `(0, 0)`.
///
/// The result has one entry per input, in the same order. Earlier elements
/// have priority and keep their positions when later elements overlap them.
/// A placement stays on its requested side until it reaches the screen edge,
/// where it clamps without flipping. When blocked, it first tries sliding
/// farther in its requested direction. If there is no room in that
/// direction, it moves to the nearest available position. Positions retain
/// fractional pixels and use the current frame's coordinates directly.
///
/// `None` means the anchor is behind the camera, the input geometry is
/// invalid, or the element cannot fit in the remaining space. Use
/// [`WorldAnchorLayout`] to stabilize near-tied displacements across frames.
pub fn place_world_anchors(viewport: Size, anchors: &[WorldAnchor]) -> Vec<Option<Rect>> {
    place_frame(viewport, anchors, &[])
}

/// Places moving world anchors with continuity between consecutive frames.
#[derive(Default)]
pub struct WorldAnchorLayout {
    placements: Vec<Option<Rect>>,
}

impl WorldAnchorLayout {
    /// Place the current frame with the same priority and geometry rules as
    /// [`place_world_anchors`]. When a fallback is needed, prefer continuity
    /// with the previous placement among positions within one logical pixel
    /// of the shortest displacement.
    ///
    /// Keep each element at the same input index across frames, including
    /// anchors behind the camera. Start a fresh layout when reusing slots for
    /// different elements.
    pub fn place(&mut self, viewport: Size, anchors: &[WorldAnchor]) -> &[Option<Rect>] {
        self.placements = place_frame(viewport, anchors, &self.placements);
        &self.placements
    }
}

fn place_frame(
    viewport: Size,
    anchors: &[WorldAnchor],
    previous: &[Option<Rect>],
) -> Vec<Option<Rect>> {
    let mut placed = Vec::with_capacity(anchors.len());
    for (index, &anchor) in anchors.iter().enumerate() {
        let previous_origin = previous
            .get(index)
            .copied()
            .flatten()
            .map(|rect| rect.origin);
        placed.push(place_one(viewport, anchor, &placed, previous_origin));
    }
    placed
}

fn place_one(
    viewport: Size,
    anchor: WorldAnchor,
    placed: &[Option<Rect>],
    previous: Option<Point>,
) -> Option<Rect> {
    let ProjectedAnchor::InFront(point) = anchor.projection else {
        return None;
    };
    if !point.x.is_finite()
        || !point.y.is_finite()
        || !viewport.width.is_finite()
        || !viewport.height.is_finite()
        || !anchor.gap.is_finite()
        || !(anchor.size.width > 0.0 && anchor.size.width <= viewport.width)
        || !(anchor.size.height > 0.0 && anchor.size.height <= viewport.height)
    {
        return None;
    }

    let mut preferred = place_on_side(
        Rect::new(point, Size::ZERO),
        anchor.size,
        anchor.side,
        anchor.gap,
        viewport,
    );
    let max_x = before(viewport.width, anchor.size.width);
    let max_y = before(viewport.height, anchor.size.height);
    preferred.origin.x = preferred.origin.x.min(max_x);
    preferred.origin.y = preferred.origin.y.min(max_y);

    if is_clear(preferred, placed) {
        return Some(preferred);
    }

    // An obstacle excludes a rectangular region of possible origins. The
    // closest free origin uses either the preferred coordinate or an edge of
    // one of those regions on each axis. Try both axes so crowded corners can
    // still place elements diagonally between obstacles.
    let x = origins(preferred.origin.x, max_x, placed, |rect| {
        [before(rect.origin.x, anchor.size.width), rect.right()]
    });
    let y = origins(preferred.origin.y, max_y, placed, |rect| {
        [before(rect.origin.y, anchor.size.height), rect.bottom()]
    });

    let candidates = x.flat_map(|x| {
        y.clone()
            .map(move |y| Rect::new(Point::new(x, y), anchor.size))
    });
    let nearest = candidates
        .clone()
        .filter(|&rect| is_clear(rect, placed))
        .min_by(|&a, &b| {
            let (a_fallback, a_distance) = displacement(preferred, a, anchor.side);
            let (b_fallback, b_distance) = displacement(preferred, b, anchor.side);
            a_fallback
                .cmp(&b_fallback)
                .then_with(|| a_distance.total_cmp(&b_distance))
        })?;
    let (fallback, nearest_distance) = displacement(preferred, nearest, anchor.side);
    let Some(previous) = previous.filter(|_| fallback) else {
        return Some(nearest);
    };

    // Keep near-tied fallbacks stable while regenerating the candidates from
    // the current projections, viewport, and higher-priority placements.
    const FALLBACK_TOLERANCE: f64 = 1.0;
    let distance_limit = (nearest_distance.sqrt() + FALLBACK_TOLERANCE)
        .powi(2)
        .max(nearest_distance);
    candidates
        .filter(|rect| distance_squared(preferred.origin, rect.origin) <= distance_limit)
        .filter(|&rect| is_clear(rect, placed))
        .min_by(|a, b| {
            distance_squared(previous, a.origin).total_cmp(&distance_squared(previous, b.origin))
        })
}

fn origins<'a>(
    preferred: f32,
    max: f32,
    placed: &'a [Option<Rect>],
    edges: impl Fn(Rect) -> [f32; 2] + Clone + 'a,
) -> impl Iterator<Item = f32> + Clone + 'a {
    std::iter::once(preferred).chain(
        placed
            .iter()
            .flatten()
            .copied()
            .flat_map(edges)
            .filter(move |&edge| edge >= 0.0 && edge <= max),
    )
}

fn before(edge: f32, extent: f32) -> f32 {
    let origin = edge - extent;
    if origin + extent > edge {
        origin.next_down()
    } else {
        origin
    }
}

fn is_clear(rect: Rect, placed: &[Option<Rect>]) -> bool {
    placed.iter().flatten().all(|other| {
        rect.right() <= other.origin.x
            || other.right() <= rect.origin.x
            || rect.bottom() <= other.origin.y
            || other.bottom() <= rect.origin.y
    })
}

fn displacement(preferred: Rect, candidate: Rect, side: Side) -> (bool, f64) {
    let Point { x, y } = candidate.origin;
    let Point {
        x: preferred_x,
        y: preferred_y,
    } = preferred.origin;
    let slides_outward = match side {
        Side::Top => x == preferred_x && y < preferred_y,
        Side::Bottom => x == preferred_x && y > preferred_y,
        Side::Left => y == preferred_y && x < preferred_x,
        Side::Right => y == preferred_y && x > preferred_x,
    };
    (
        !slides_outward,
        distance_squared(preferred.origin, candidate.origin),
    )
}

fn distance_squared(a: Point, b: Point) -> f64 {
    let x = f64::from(a.x) - f64::from(b.x);
    let y = f64::from(a.y) - f64::from(b.y);
    x * x + y * y
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor(x: f32, y: f32) -> WorldAnchor {
        WorldAnchor {
            projection: ProjectedAnchor::InFront(Point::new(x, y)),
            size: Size::new(32.0, 12.0),
            side: Side::Top,
            gap: 4.0,
        }
    }

    #[test]
    fn clamps_to_each_viewport_edge_without_flipping_the_preferred_side() {
        let viewport = Size::new(100.0, 80.0);
        for (x, y, expected) in [
            (-20.0, -20.0, Point::ZERO),
            (110.0, -20.0, Point::new(68.0, 0.0)),
            (-20.0, 110.0, Point::new(0.0, 68.0)),
            (110.0, 110.0, Point::new(68.0, 68.0)),
            (50.0, 15.75, Point::new(34.0, 0.0)),
            (50.0, 16.25, Point::new(34.0, 0.25)),
        ] {
            let placed = place_world_anchors(viewport, &[anchor(x, y)])[0].unwrap();
            assert_eq!(placed.origin, expected);
        }
    }

    #[test]
    fn moving_anchors_retain_priority_and_fractional_positions_as_points_cross() {
        let viewport = Size::new(200.0, 120.0);
        for frame in 0..60 {
            let delta = frame as f32 * 0.125;
            let anchors = [
                anchor(96.0 + delta, 62.0),
                anchor(104.0 - delta, 66.0 - delta),
                anchor(102.0 + delta, 65.0),
            ];
            let result = place_world_anchors(viewport, &anchors);
            let first = result[0].unwrap();
            let second = result[1].unwrap();
            let third = result[2].unwrap();
            assert_eq!(first.origin, Point::new(80.0 + delta, 46.0));
            assert_eq!(second.origin, Point::new(88.0 - delta, 34.0));
            assert_eq!(third.origin, Point::new(86.0 + delta, 22.0));
        }
    }

    #[test]
    fn displaces_sideways_at_the_viewport_edge_and_hides_when_full() {
        let viewport = Size::new(66.0, 12.0);
        let result = place_world_anchors(viewport, &[anchor(16.0, 4.0); 3]);
        assert_eq!(result[0].unwrap().origin, Point::ZERO);
        assert_eq!(result[1].unwrap().origin, Point::new(32.0, 0.0));
        assert_eq!(result[2], None);
    }

    #[test]
    fn near_tied_fallback_stays_on_its_side_during_subpixel_motion() {
        let viewport = Size::new(200.0, 120.0);
        let label = |x, y| WorldAnchor {
            size: Size::new(32.0, 32.0),
            ..anchor(x, y)
        };
        for (fixed_y, moving_y) in [(20.0, 20.0), (36.0, 35.875), (36.125, 36.125)] {
            for (first_x, expected_x, switch_x, switched_x) in
                [(99.875, 52.0, 104.0, 116.0), (100.125, 116.0, 96.0, 52.0)]
            {
                let mut layout = WorldAnchorLayout::default();
                let fixed = label(100.0, fixed_y);
                for frame in 0..60 {
                    let moving_x = if frame % 2 == 0 {
                        first_x
                    } else {
                        200.0 - first_x
                    };
                    let moving_y = moving_y + (frame % 3) as f32 * 0.125;
                    let placed = layout.place(viewport, &[fixed, label(moving_x, moving_y)]);
                    let first = placed[0].unwrap();
                    let second = placed[1].unwrap();
                    assert_eq!(first.origin, Point::new(84.0, (fixed_y - 36.0).max(0.0)));
                    assert_eq!(
                        second.origin,
                        Point::new(expected_x, (moving_y - 36.0).max(0.0)),
                        "frame {frame}"
                    );
                }

                let switched = layout.place(viewport, &[fixed, label(switch_x, moving_y)]);
                assert_eq!(switched[1].unwrap().origin.x, switched_x);

                let stacked = layout.place(viewport, &[label(100.0, 72.0), label(100.125, 72.0)]);
                assert_eq!(stacked[1].unwrap().origin, Point::new(84.125, 4.0));

                let clear = layout.place(viewport, &[fixed, label(145.125, moving_y)]);
                assert_eq!(clear[1].unwrap().origin.x, 129.125);
            }
        }
    }

    #[test]
    fn hidden_anchors_leave_a_slot_and_do_not_displace_visible_elements() {
        let viewport = Size::new(200.0, 120.0);
        let visible = anchor(100.0, 60.0);
        let hidden = WorldAnchor {
            projection: ProjectedAnchor::BehindCamera,
            ..visible
        };
        let invalid = anchor(f32::NAN, 60.0);
        let result = place_world_anchors(viewport, &[hidden, invalid, visible]);
        assert_eq!(result[..2], [None, None]);
        assert_eq!(result[2], place_world_anchors(viewport, &[visible])[0]);
    }

    #[test]
    fn overlapping_anchors_stack_in_the_requested_direction() {
        let viewport = Size::new(200.0, 120.0);
        let result = place_world_anchors(viewport, &[anchor(100.0, 60.0); 2]);
        assert_eq!(result[1].unwrap().bottom(), result[0].unwrap().origin.y);
    }
}
