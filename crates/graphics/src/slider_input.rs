//! Pointer geometry of the element Slider, shared by the canvas and native
//! hosts.

use crate::{
    pointer::hit_entry,
    types::{Affine2, Point, Rect},
    HitTestEntry,
};
use mikui_core::components::{overlay, slider, view_input::ViewInput};
use mikui_runtime::{AppTree, NodeId};
use mikui_style::measured::shadcn_nova::slider::{HIT_AREA_INSET, THUMB_BORDER_WIDTH};

/// What takes hold of a thumb: the reference's `::after`, whose inset is from
/// the thumb's padding box.
pub fn thumb_hit_rect(thumb: Rect) -> Rect {
    thumb.expand(-HIT_AREA_INSET.left - THUMB_BORDER_WIDTH)
}

pub fn is_thumb(tree: &AppTree, id: NodeId) -> bool {
    slider::part(tree, id) == Some(slider::SliderPart::Thumb)
}

/// The disabled thumb at `point`. No press is taken there, but a disabled
/// thumb still shows its ring on hover.
pub fn disabled_thumb_at(tree: &AppTree, hits: &[HitTestEntry], point: Point) -> Option<NodeId> {
    hit_entry(hits, point)
        .filter(|entry| entry.disabled && is_thumb(tree, entry.node))
        .map(|entry| entry.node)
}

/// The owner and the surface of the drag that a press on `hit` starts.
pub fn drag_of(tree: &AppTree, hit: NodeId) -> Option<(NodeId, NodeId)> {
    let root = ViewInput::owner(tree, hit, false)?;
    let surface = tree.binding::<ViewInput>(root)?.drag_surface?;
    overlay::contains(tree, surface, hit).then_some((root, surface))
}

/// Where `point` is along a drag surface, for [`ViewEvent::Drag`]: the fraction
/// of its length, not clamped, and the length. `rect` is the surface before
/// `transform`, and `point` is in the window.
///
/// [`ViewEvent::Drag`]: mikui_core::components::view_input::ViewEvent::Drag
pub fn drag_position(
    rect: Rect,
    transform: Option<Affine2>,
    point: Point,
    vertical: bool,
    rtl: bool,
) -> Option<(f32, f32)> {
    let point = match transform {
        Some(transform) => transform.inverse()?.apply(point),
        None => point,
    };
    let (length, distance) = if vertical {
        (rect.size.height, rect.height_end() - point.y)
    } else if rtl {
        (rect.size.width, rect.width_end() - point.x)
    } else {
        (rect.size.width, point.x - rect.origin.x)
    };
    (length > 0.).then_some((distance / length, length))
}

/// The `"slider"` custom node that a host or a view pushes by hand, for the
/// tests of its own paint and input. `over` replaces the defaults.
#[cfg(test)]
pub(crate) fn push_custom_slider(
    core: &mut mikui_core::components::Mikui,
    parent: Option<NodeId>,
    over: serde_json::Value,
    class: &str,
) -> NodeId {
    let mut props = serde_json::json!({
        "min": 0.0, "max": 1.0, "step": 0.1, "value": 0.0, "disabled": false,
    });
    for (key, value) in over.as_object().expect("props") {
        props[key] = value.clone();
    }
    let tree = core.tree_mut();
    let parent = parent.unwrap_or(tree.root());
    tree.push_custom(parent, "slider", props, class)
        .expect("slider node")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Size;

    #[test]
    fn a_position_runs_from_the_start_of_the_scale_and_is_not_clamped() {
        let rect = Rect::new(Point::new(10., 20.), Size::new(100., 200.));
        let at = |x, y, vertical, rtl| {
            drag_position(rect, None, Point::new(x, y), vertical, rtl).unwrap()
        };
        assert_eq!(at(35., 0., false, false), (0.25, 100.));
        assert_eq!(at(35., 0., false, true), (0.75, 100.));
        assert_eq!(at(0., 0., false, false), (-0.1, 100.));
        assert_eq!(at(0., 70., true, false), (0.75, 200.));
        assert_eq!(at(0., 250., true, true), (-0.15, 200.));
    }
}
