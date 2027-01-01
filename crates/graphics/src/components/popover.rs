//! `popover` — a minimal, anchored overlay surface built entirely from
//! #271's shared primitives (acceptance criterion #1): no bespoke
//! layering or dismissal code lives here.
//!
//! - **Where it goes**: [`popover_rect`] delegates to
//!   [`mikui_core::overlay::place_anchored`] — the exact same primitive
//!   [`crate::components::tooltip_rect`] now delegates to (#271) — so a
//!   popover and a tooltip place themselves identically, flip/clamp
//!   included.
//! - **Whether it's open**: [`mikui_core::overlay::PopoverState`] — a bare
//!   open/closed flag, the same minimal shape every other headless
//!   component's state takes.
//! - **When it closes**: entirely the caller's
//!   [`crate::input_router::InputRouter`]: push an
//!   [`mikui_core::overlay::OverlayEntry`] via
//!   [`crate::input_router::InputRouter::push_overlay`] when
//!   [`mikui_core::overlay::PopoverState::open`] is called, and let Escape /
//!   outside-press / focus-loss dismissal (#271's shared dismissal
//!   contract) pop it — see [`tests::opening_and_dismissing_a_popover_uses_no_bespoke_code`]
//!   for the end-to-end shape. This module paints only.

use mikui_core::overlay::{place_anchored, Anchor, Side};

use crate::scene::Scene;
use crate::theme::PanelStyle;
use crate::types::{Point, Rect, Size};

use super::panel;

fn to_core_point(point: Point) -> mikui_core::geometry::Point {
    mikui_core::geometry::Point::new(point.x, point.y)
}

fn to_core_size(size: Size) -> mikui_core::geometry::Size {
    mikui_core::geometry::Size::new(size.width, size.height)
}

fn to_core_rect(rect: Rect) -> mikui_core::geometry::Rect {
    mikui_core::geometry::Rect::new(to_core_point(rect.origin), to_core_size(rect.size))
}

fn from_core_rect(rect: mikui_core::geometry::Rect) -> Rect {
    Rect::new(
        Point::new(rect.origin.x, rect.origin.y),
        Size::new(rect.size.width, rect.size.height),
    )
}

/// Compute the popover's own rect for `content_size`, anchored to
/// `trigger`'s rect on the given `side`, offset by `gap` pixels, flipping
/// to the opposite side first if the preferred side would run off
/// `viewport`, then clamping into it. A host that anchors to a bare screen
/// point instead (e.g. a projected 3D position) calls
/// [`mikui_core::overlay::place_anchored`] directly with
/// [`mikui_core::overlay::Anchor::Point`] — the same primitive, the only
/// difference is the anchor shape (#271 acceptance criterion #3).
pub fn popover_rect(
    trigger: Rect,
    content_size: Size,
    side: Side,
    gap: f32,
    viewport: Size,
) -> Rect {
    from_core_rect(place_anchored(
        Anchor::Element(to_core_rect(trigger)),
        to_core_size(content_size),
        side,
        gap,
        to_core_size(viewport),
    ))
}

/// Paint the popover's panel chrome at `rect`. Returns the padded inner
/// content rect — same contract as [`panel`]/[`crate::components::dialog`].
/// The caller only calls this while its own
/// [`mikui_core::overlay::PopoverState::is_open`] is `true`.
pub fn popover(scene: &mut Scene, rect: Rect, style: PanelStyle) -> Rect {
    panel(scene, rect, style)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input_router::InputRouter;
    use crate::scene::Primitive;
    use crate::theme::WgpuTheme;
    use mikui_core::overlay::{DismissOn, PopoverState};
    use mikui_runtime::NodeId;

    fn viewport() -> Size {
        Size::new(400.0, 300.0)
    }

    #[test]
    fn popover_rect_matches_tooltip_rect_for_the_same_anchor() {
        // Both delegate to `mikui_core::overlay::place_anchored` — proving
        // the migration actually shares one placement primitive, not two
        // copies that happen to agree today.
        let trigger = Rect::new(Point::new(100.0, 100.0), Size::new(40.0, 20.0));
        let content = Size::new(60.0, 24.0);
        let via_popover = popover_rect(trigger, content, Side::Bottom, 6.0, viewport());
        let via_tooltip = super::super::tooltip_rect(
            trigger,
            content,
            super::super::TooltipPlacement::Bottom,
            6.0,
            viewport(),
        );
        assert_eq!(via_popover, via_tooltip);
    }

    #[test]
    fn popover_paints_panel_chrome_and_returns_padded_content_rect() {
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(viewport());
        let rect = Rect::new(Point::new(50.0, 50.0), Size::new(120.0, 80.0));
        let content = popover(&mut scene, rect, theme.panel_style());

        #[cfg(not(feature = "slug"))]
        assert!(scene
            .primitives
            .iter()
            .any(|p| matches!(p, Primitive::Quad(_))));
        #[cfg(feature = "slug")]
        assert!(matches!(
            &scene.primitives[1],
            Primitive::VectorPathWithBorder { fill, border_color, .. }
                if fill.origin_px == [rect.origin.x, rect.origin.y]
                    && fill.fill_color == Some(theme.panel_style().fill)
                    && *border_color == theme.panel_style().stroke.color
        ));
        assert_eq!(content, rect.inset(theme.panel_style().padding));
    }

    #[test]
    fn popover_state_starts_closed_and_opens_on_demand() {
        let mut state = PopoverState::new();
        assert!(!state.is_open());
        state.open();
        assert!(state.is_open());
    }

    /// End-to-end shape acceptance criterion #1 asks for: opening the
    /// popover pushes it onto the host's `InputRouter` overlay stack with
    /// no popover-specific layering/dismissal code — `InputRouter`'s own
    /// stacking tests (`input_router::tests`) drive the real Escape /
    /// outside-press / focus-loss paths that resolve to the same
    /// `pop_overlay` this test calls directly.
    #[test]
    fn opening_and_dismissing_a_popover_uses_no_bespoke_code() {
        let mut state = PopoverState::new();
        let mut router = InputRouter::new();
        let node = NodeId::from_raw(1, 0);
        let rect = popover_rect(
            Rect::new(Point::new(100.0, 100.0), Size::new(40.0, 20.0)),
            Size::new(60.0, 24.0),
            Side::Bottom,
            6.0,
            viewport(),
        );

        state.open();
        router.push_overlay(node, rect, vec![], DismissOn::popover());
        assert_eq!(router.top_modal(), Some(node));

        assert_eq!(router.pop_overlay(), Some(node));
        assert!(router.top_modal().is_none());
        state.close();
        assert!(!state.is_open());
    }
}
