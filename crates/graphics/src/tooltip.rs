//! Compatibility path for shared tooltip visibility.
//!
//! Keep one caller-owned state per anchor across frames. Advance elapsed time
//! before feeding pointer/focus changes, then paint with
//! [`crate::components::tooltip`] when visible. Hover can come from
//! [`crate::input_router::InputRouter::hovered_node`]; focus comes from the
//! host's resolved keyboard/controller target. Hosts using trapped navigation
//! can read [`crate::input_router::InputRouter::trapped_focus_node`].

pub use mikui_core::headless::TooltipState;

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    const SHOW: Duration = Duration::from_millis(300);
    const HIDE: Duration = Duration::from_millis(100);

    #[test]
    fn tooltip_follows_focus_resolved_by_the_overlay_router() {
        use crate::input_router::{InputRouter, RouterKey};
        use crate::types::{CornerRadii, Point, Rect, Size};
        use crate::walker::HitTestEntry;
        use mikui_runtime::NodeId;

        let panel = Rect::new(Point::new(0.0, 0.0), Size::new(200.0, 100.0));
        let anchor = NodeId::from_raw(2, 0);
        let next = NodeId::from_raw(3, 0);
        let entries = [anchor, next].map(|node| HitTestEntry {
            disabled: false,
            rect: panel,
            node,
            action: None,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        });
        let mut router = InputRouter::new();
        router.push_modal(NodeId::from_raw(1, 0), panel, vec![anchor, next]);
        let mut tooltip = TooltipState::with_delays(SHOW, HIDE);

        // A host can route a controller's next-control intent as Tab.
        let result = router.route_keyboard(RouterKey::Tab, true, false, &entries);
        assert!(result.routed.is_consumed());
        tooltip.set_focused(router.trapped_focus_node() == Some(anchor));
        assert!(tooltip.is_visible());

        router.route_keyboard(RouterKey::Tab, false, false, &entries);
        router.route_keyboard(RouterKey::Tab, true, false, &entries);
        assert_eq!(router.trapped_focus_node(), Some(next));
        tooltip.set_focused(router.trapped_focus_node() == Some(anchor));
        assert!(!tooltip.is_visible());
    }
}
