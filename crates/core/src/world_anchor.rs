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

/// Place measured elements in a viewport with origin `(0, 0)`.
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
/// invalid, or the element cannot fit in the remaining space. Keep the input
/// order consistent across frames to preserve priority as points move.
pub fn place_world_anchors(viewport: Size, anchors: &[WorldAnchor]) -> Vec<Option<Rect>> {
    let mut placed = Vec::with_capacity(anchors.len());
    for anchor in anchors {
        placed.push(place_one(viewport, *anchor, &placed));
    }
    placed
}

fn place_one(viewport: Size, anchor: WorldAnchor, placed: &[Option<Rect>]) -> Option<Rect> {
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

    x.flat_map(|x| {
        y.clone()
            .map(move |y| Rect::new(Point::new(x, y), anchor.size))
    })
    .filter(|&rect| is_clear(rect, placed))
    .min_by(|&a, &b| {
        let (a_fallback, a_distance) = displacement(preferred, a, anchor.side);
        let (b_fallback, b_distance) = displacement(preferred, b, anchor.side);
        a_fallback
            .cmp(&b_fallback)
            .then_with(|| a_distance.total_cmp(&b_distance))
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
    let x = f64::from(candidate.origin.x) - f64::from(preferred.origin.x);
    let y = f64::from(candidate.origin.y) - f64::from(preferred.origin.y);
    let slides_outward = match side {
        Side::Top => x == 0.0 && y < 0.0,
        Side::Bottom => x == 0.0 && y > 0.0,
        Side::Left => y == 0.0 && x < 0.0,
        Side::Right => y == 0.0 && x > 0.0,
    };
    (!slides_outward, x * x + y * y)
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
