//! Sheet binding for native/WebGPU hosts using the public Dialog router.
//! Route input through the host's InputRouter, then call `sync_after_route`
//! before another event. Paint after background content. This module owns no
//! OS window, canvas listener, hit registry or accessibility tree.
use mikui_core::{geometry, headless::Sheet};
use mikui_runtime::NodeId;

use crate::{
    components::{dialog, label},
    input_router::{InputRouter, RouteDismissal},
    Point, Rect, Scene, Size, TextVariant, WgpuTheme,
};

pub struct WgpuSheet {
    node: NodeId,
    model: Sheet,
    panel: Option<Rect>,
}

impl WgpuSheet {
    /// `node` must be a unique identity in the host router.
    pub fn new(node: NodeId, mut model: Sheet) -> Self {
        model.close();
        Self {
            node,
            model,
            panel: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.model.is_open()
    }
    pub fn set_trigger_disabled(&mut self, disabled: bool) {
        self.model.set_trigger_disabled(disabled);
    }
    pub fn trigger_disabled(&self) -> bool {
        self.model.trigger_disabled()
    }
    pub fn panel_rect(&self) -> Option<Rect> {
        self.panel.filter(|_| self.is_open())
    }

    /// User activation; a disabled trigger cannot open the panel.
    pub fn activate_trigger(
        &mut self,
        router: &mut InputRouter,
        viewport: Rect,
        trigger: NodeId,
        owned: Vec<NodeId>,
    ) -> bool {
        !self.trigger_disabled() && self.open(router, viewport, Some(trigger), owned)
    }

    /// Open or refresh in place, preserving retained focus. `owned` contains
    /// this panel's mounted controls only. Host opening also works when the
    /// trigger is disabled or absent. For user activation check
    /// `trigger_disabled()` first. Validate a returned trigger before refocus.
    /// Invalid bounds unmount the entry and return false.
    pub fn open(
        &mut self,
        router: &mut InputRouter,
        viewport: Rect,
        trigger: Option<NodeId>,
        owned: Vec<NodeId>,
    ) -> bool {
        let Some(panel) = self.model.panel_rect(geometry::Rect::new(
            geometry::Point::new(viewport.origin.x, viewport.origin.y),
            geometry::Size::new(viewport.size.width, viewport.size.height),
        )) else {
            self.close(router);
            return false;
        };
        let panel = Rect::new(
            Point::new(panel.origin.x, panel.origin.y),
            Size::new(panel.size.width, panel.size.height),
        );
        let initial = (!self.is_open()).then(|| owned.first().copied()).flatten();
        router.push_modal_with_trigger(self.node, panel, owned, trigger);
        if let Some(initial) = initial {
            router.notify_focus_moved(Some(initial));
        }
        self.panel = Some(panel);
        self.model.open();
        true
    }

    /// Close or unmount by identity, including a covered Sheet. Preserves the
    /// router's held-key/pointer release ownership. Call before dropping this
    /// binding; it cannot borrow the host router from Drop.
    pub fn close(&mut self, router: &mut InputRouter) -> Option<RouteDismissal> {
        let refocus = router.remove_overlay_with_trigger(self.node);
        self.model.close();
        self.panel = None;
        refocus.map(|refocus| RouteDismissal { refocus })
    }

    pub fn sync_after_route(&mut self, router: &mut InputRouter) -> Option<RouteDismissal> {
        let refocus = router.take_dismissed_for(self.node)?;
        self.model.close();
        self.panel = None;
        Some(RouteDismissal { refocus })
    }

    /// Dialog scrim + square panel and title. Returns a nonnegative, clipped
    /// content bound; the host must clip descendant paint AND hit regions to
    /// it, and supply enabled descendant IDs to `open`. Uses Dialog tokens.
    pub fn paint(&self, scene: &mut Scene, title: &str, theme: &WgpuTheme) -> Option<Rect> {
        let panel = self.panel_rect()?;
        Some(paint_edge_panel(scene, panel, title, theme))
    }
}

pub(crate) fn paint_edge_panel(
    scene: &mut Scene,
    panel: Rect,
    title: &str,
    theme: &WgpuTheme,
) -> Rect {
    let mut style = theme.dialog();
    style.panel.corner_radius = 0.0;
    let from = scene.primitives.len();
    dialog(scene, panel, style);
    // #1240: no blend space in scope; the native default.
    crate::theme::resolve_border_tokens_native(scene, from, theme);
    let content = edge_panel_title_bounds(panel, theme);
    scene.push_clip(panel);
    label(
        scene,
        content,
        title,
        theme.text_style(TextVariant::Heading),
    );
    scene.pop_clip();
    below_title(content)
}

pub(crate) fn edge_panel_body_bounds(panel: Rect, theme: &WgpuTheme) -> Rect {
    below_title(edge_panel_title_bounds(panel, theme))
}

fn edge_panel_title_bounds(panel: Rect, theme: &WgpuTheme) -> Rect {
    let inset = theme.dialog().panel.padding;
    Rect::new(
        Point::new(
            panel.origin.x + inset.left.min(panel.size.width),
            panel.origin.y + inset.top.min(panel.size.height),
        ),
        Size::new(
            (panel.size.width - inset.left - inset.right).max(0.0),
            (panel.size.height - inset.top - inset.bottom).max(0.0),
        ),
    )
}

fn below_title(content: Rect) -> Rect {
    let title_height = 40.0_f32.min(content.size.height);
    Rect::new(
        Point::new(content.origin.x, content.origin.y + title_height),
        Size::new(content.size.width, content.size.height - title_height),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{input_router::RouterKey, walker::HitTestEntry, CornerRadii};
    use mikui_core::overlay::Side;

    fn node(index: u32) -> NodeId {
        NodeId::from_raw(index, 0)
    }
    fn viewport() -> Rect {
        Rect::new(Point::new(0.0, 0.0), Size::new(800.0, 600.0))
    }
    fn hit(index: u32, x: f32) -> HitTestEntry {
        HitTestEntry {
            node: node(index),
            rect: Rect::new(Point::new(x, 40.0), Size::new(60.0, 30.0)),
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }
    }

    #[test]
    fn dialog_router_traps_retained_focus_and_returns_optional_trigger() {
        let mut router = InputRouter::new();
        let mut sheet = WgpuSheet::new(node(1), Sheet::new());
        let hits = [hit(2, 500.0), hit(3, 600.0), hit(9, 500.0)];
        for trigger in [Some(node(8)), None] {
            assert!(sheet.open(&mut router, viewport(), trigger, vec![node(2), node(3)]));
            for expected in [3, 2, 3] {
                assert!(router
                    .route_keyboard(RouterKey::Tab, true, false, &hits)
                    .routed
                    .is_consumed());
                router.route_keyboard(RouterKey::Tab, false, false, &hits);
                assert_eq!(router.trapped_focus_node(), Some(node(expected)));
                // Refresh geometry through the same retained entry.
                sheet.open(&mut router, viewport(), trigger, vec![node(2), node(3)]);
                assert_eq!(router.trapped_focus_node(), Some(node(expected)));
            }
            router.route_modifiers_changed(true);
            router.route_keyboard(RouterKey::Tab, true, false, &hits);
            assert_eq!(router.trapped_focus_node(), Some(node(2)));
            router.route_keyboard(RouterKey::Tab, false, false, &hits);
            router.route_modifiers_changed(false);
            assert!(router
                .route_keyboard(RouterKey::Escape, true, false, &hits)
                .routed
                .is_consumed());
            assert_eq!(
                sheet.sync_after_route(&mut router).unwrap().refocus,
                trigger
            );
            assert!(!sheet.is_open());
            assert!(router
                .route_keyboard(RouterKey::Escape, false, false, &hits)
                .routed
                .is_consumed());
        }
    }

    #[test]
    fn outside_press_cannot_fire_host_and_cleanup_cancels_armed_content() {
        let mut router = InputRouter::new();
        let mut sheet = WgpuSheet::new(node(1), Sheet::new());
        let hits = [hit(2, 500.0), hit(9, 20.0)];
        sheet.open(&mut router, viewport(), Some(node(9)), vec![node(2)]);
        router.route_cursor_moved(30.0, 50.0);
        assert!(router
            .route_pointer_input(true, &hits, 1.0)
            .routed
            .is_consumed());
        assert_eq!(
            sheet.sync_after_route(&mut router).unwrap().refocus,
            Some(node(9))
        );
        let release = router.route_pointer_input(false, &hits, 1.0);
        assert!(release.routed.is_consumed());
        assert!(release.click.is_none());
        sheet.open(&mut router, viewport(), None, vec![node(2)]);
        router.route_cursor_moved(510.0, 50.0);
        router.route_pointer_input(true, &hits, 1.0);
        assert_eq!(sheet.close(&mut router).unwrap().refocus, None);
        assert!(router
            .route_pointer_input(false, &hits, 1.0)
            .click
            .is_none());
        assert!(router.top_modal().is_none());
        assert!(!router.gesture_owned());
    }

    #[test]
    fn all_edges_use_dialog_paint_and_closed_sheet_emits_nothing() {
        for side in [Side::Top, Side::Bottom, Side::Left, Side::Right] {
            let mut router = InputRouter::new();
            let mut sheet = WgpuSheet::new(node(1), Sheet::new().side(side).extent(200.0));
            let mut scene = Scene::new(viewport().size);
            assert!(sheet
                .paint(&mut scene, "Settings", &WgpuTheme::default())
                .is_none());
            assert!(scene.primitives.is_empty());
            sheet.open(&mut router, viewport(), None, vec![]);
            let body = sheet
                .paint(&mut scene, "Settings", &WgpuTheme::default())
                .unwrap();
            assert!(body.size.width >= 0.0 && body.size.height >= 0.0);
            assert!(!scene.primitives.is_empty());
            sheet.close(&mut router);
        }
    }

    #[test]
    fn disabled_trigger_does_not_block_host_open_or_escape() {
        let mut router = InputRouter::new();
        let mut sheet = WgpuSheet::new(node(1), Sheet::new());
        sheet.set_trigger_disabled(true);
        assert!(!sheet.activate_trigger(&mut router, viewport(), node(9), vec![]));
        assert!(router.top_modal().is_none());
        assert!(sheet.open(&mut router, viewport(), None, vec![]));
        router.route_keyboard(RouterKey::Escape, true, false, &[]);
        assert_eq!(sheet.sync_after_route(&mut router).unwrap().refocus, None);
        sheet.open(&mut router, viewport(), None, vec![node(2)]);
        assert!(!sheet.open(
            &mut router,
            Rect::new(Point::new(0.0, 0.0), Size::new(0.0, 0.0)),
            None,
            vec![]
        ));
        assert!(!sheet.is_open());
        assert!(router.top_modal().is_none());
    }
}
