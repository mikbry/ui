//! Translate native window input and focus into shared overlay transitions.

use super::WgpuApp;
use crate::types::{rect_contains_rounded, CornerRadii, Point, Rect, Size};
use mikui_core::components::overlay::{self, Bounds, Layer};
use mikui_runtime::{AppTree, NodeId};

fn contains_point(layer: &Layer, point: Point) -> bool {
    let bounds = layer.rect;
    rect_contains_rounded(
        Rect::new(
            Point::new(bounds.x, bounds.y),
            Size::new(bounds.width, bounds.height),
        ),
        CornerRadii::all(layer.radius),
        point,
    )
}

fn permits_point(layers: &[Layer], cursor: Point) -> bool {
    layers
        .iter()
        .rposition(|layer| layer.modal)
        .is_none_or(|modal| {
            layers[modal..]
                .iter()
                .any(|layer| contains_point(layer, cursor))
        })
}

impl WgpuApp {
    fn overlay_bounds(&self) -> Bounds {
        Bounds {
            x: 0.0,
            y: 0.0,
            width: self.scene.viewport.width,
            height: self.scene.viewport.height,
        }
    }

    pub(super) fn has_fixed_overlay(&self) -> bool {
        self.core.as_ref().is_some_and(|core| {
            !overlay::layers(core.borrow().tree(), self.overlay_bounds()).is_empty()
        })
    }

    pub(super) fn overlay_allows(&self, tree: &AppTree, target: NodeId) -> bool {
        overlay::modal_panel(tree).is_none_or(|panel| overlay::contains(tree, panel, target))
    }

    pub(super) fn activate_overlay(&mut self, control: NodeId) -> bool {
        let bounds = self.overlay_bounds();
        let focus = self
            .core
            .as_ref()
            .and_then(|core| overlay::activate(core.borrow_mut().tree_mut(), control, bounds));
        self.finish_overlay_transition(focus)
    }

    pub(super) fn dismiss_overlay(&mut self, outside: bool) -> bool {
        let focus = self
            .core
            .as_ref()
            .and_then(|core| overlay::dismiss(core.borrow_mut().tree_mut(), outside));
        self.finish_overlay_transition(focus)
    }

    fn finish_overlay_transition(&mut self, focus: Option<NodeId>) -> bool {
        let Some(focus) = focus else { return false };
        self.set_overlay_focus(Some(focus));
        // New panel descendants need real layout before scrolling can reveal
        // the selected item or first editor.
        self.rebuild_scene_from_tree();
        if self.focused_node == Some(focus) {
            self.scroll_into_view(focus);
        }
        true
    }

    fn set_overlay_focus(&mut self, focus: Option<NodeId>) {
        self.cancel_pending_gestures();
        let focus = focus.filter(|&target| {
            self.core.as_ref().is_some_and(|core| {
                let core = core.borrow();
                core.tree().get(target).is_some()
                    && !core
                        .tree()
                        .is_hidden_at_viewport(target, self.scene.viewport.width)
            })
        });
        self.set_focused_node(focus);
        self.handle_text_field_focus_click(focus);
        self.sync_native_text_field_ime();
        self.invalidate_focus_paint();
    }

    pub(super) fn reconcile_overlays(&mut self) {
        let bounds = self.overlay_bounds();
        let Some(core) = &self.core else { return };
        let changed = overlay::reconcile(core.borrow_mut().tree_mut(), bounds);
        if !changed {
            return;
        }
        let focus = {
            let core = core.borrow();
            let tree = core.tree();
            self.focused_node
                .filter(|&target| {
                    tree.get(target).is_some()
                        && !tree.is_hidden_at_viewport(target, bounds.width)
                        && self.overlay_allows(tree, target)
                })
                .or_else(|| {
                    overlay::layers(tree, bounds)
                        .last()
                        .map(|layer| layer.focus.unwrap_or(layer.panel))
                })
        };
        self.set_overlay_focus(focus);
    }

    pub(super) fn overlay_allows_scroll_at(&self, id: NodeId, cursor: Point) -> bool {
        let Some(core) = &self.core else { return true };
        let core = core.borrow();
        let tree = core.tree();
        if !self.overlay_allows(tree, id) {
            return false;
        }
        let layers = overlay::layers(tree, self.overlay_bounds());
        let visible = layers.iter().rfind(|layer| contains_point(layer, cursor));
        visible.is_none_or(|layer| overlay::contains(tree, layer.panel, id))
    }

    pub(super) fn overlay_allows_point(&self, cursor: Point) -> bool {
        let Some(core) = &self.core else { return true };
        let layers = overlay::layers(core.borrow().tree(), self.overlay_bounds());
        permits_point(&layers, cursor)
    }

    /// The backdrop press owns its release, including a non-dismissing modal.
    pub(super) fn overlay_outside_press(&mut self, cursor: Point) -> Option<bool> {
        let layers = overlay::layers(self.core.as_ref()?.borrow().tree(), self.overlay_bounds());
        let top = layers.last()?;
        if contains_point(top, cursor) {
            return None;
        }
        if top.dismiss_outside && self.dismiss_overlay(true) {
            return Some(true);
        }
        (!permits_point(&layers, cursor)).then(|| self.cancel_pending_gestures())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        platform::{KeyCode, PhysicalKey},
        WgpuRendererRegistry,
    };
    use mikui_core::components::{Button, Drawer, Mikui, TextField};
    use std::{cell::Cell, rc::Rc, time::Instant};

    #[test]
    fn native_overlay_reconciles_hidden_triggers_and_keeps_protected_backdrops_open() {
        use mikui_core::components::View;

        let core = Mikui::new()
            .child(
                View::new().class("md:hidden").child(
                    Drawer::new(Button::new("Open"), "Edit")
                        .dismiss_outside(false)
                        .close(Button::new("Close")),
                ),
            )
            .child(Button::new("Outside").on_press(|| {}));
        let children = &core.tree().get(core.tree().root()).unwrap().children;
        let outside = children[1];
        let root = core.tree().get(children[0]).unwrap().children[0];
        let (trigger, _) = overlay::parts(core.tree(), root).unwrap();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.resize_scene_viewport(Size::new(700.0, 420.0));
        assert!(app.activate_overlay(trigger));
        let focus = app.focused_node();

        let outside_point = Point::new(1.0, 1.0);
        app.handle_mouse_press(outside_point, Instant::now());
        app.handle_mouse_release(outside_point);
        assert!(app.has_fixed_overlay());
        assert_eq!(app.focused_node(), focus);

        app.resize_scene_viewport(Size::new(900.0, 420.0));
        assert!(!app.has_fixed_overlay());
        assert_eq!(app.focus_order(), [outside]);
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node(), Some(outside));
        app.resize_scene_viewport(Size::new(700.0, 420.0));
        assert!(!app.has_fixed_overlay());
    }

    #[test]
    fn native_overlay_keyboard_focus_follows_interactive_view_selection() {
        use mikui_core::components::{view_input::ViewInput, RadioCards};

        let core = Mikui::new().child(
            Drawer::new(Button::new("Open"), "Delivery")
                .child(
                    RadioCards::new("Service")
                        .option("Standard", "Two days")
                        .option("Express", "Tomorrow"),
                )
                .close(Button::new("Close")),
        );
        let root = core.tree().get(core.tree().root()).unwrap().children[0];
        let (trigger, _) = overlay::parts(core.tree(), root).unwrap();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        assert!(app.activate_overlay(trigger));
        let first = app.focused_node().unwrap();
        assert!(app.apply_focused_view_input_key(PhysicalKey::Code(KeyCode::ArrowRight), false));
        let second = app.focused_node().unwrap();
        assert_ne!(first, second);
        assert!(app.apply_tab_press(false));
        assert!(app.apply_tab_press(true));
        assert_eq!(app.focused_node(), Some(second));
        let core = app.core.as_ref().unwrap().borrow();
        assert_eq!(ViewInput::focus_target(core.tree(), second), Some(second));
    }

    #[test]
    fn native_overlay_button_transitions_preserve_callbacks_and_return_focus() {
        let opens = Rc::new(Cell::new(0));
        let closes = Rc::new(Cell::new(0));
        let on_open = opens.clone();
        let on_close = closes.clone();
        let core = Mikui::new()
            .child(Button::new("Outside").on_press(|| {}))
            .child(
                Drawer::new(
                    Button::new("Open").on_press(move || on_open.set(on_open.get() + 1)),
                    "Edit",
                )
                .child(TextField::new("Name"))
                .close(Button::new("Close").on_press(move || on_close.set(on_close.get() + 1))),
            );
        let root = core.tree().get(core.tree().root()).unwrap().children[1];
        let (trigger, panel) = overlay::parts(core.tree(), root).unwrap();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());

        let enter = PhysicalKey::Code(KeyCode::Enter);
        let activate = |app: &mut WgpuApp| {
            assert!(app.handle_activation_key(enter, "Enter", true, false));
            assert!(app.handle_activation_key(enter, "Enter", false, false));
        };
        assert!(app.focus_node(trigger));
        activate(&mut app);
        assert_eq!(opens.get(), 1);
        let first = app.focused_node().unwrap();
        {
            let core = app.core.as_ref().unwrap().borrow();
            assert_eq!(overlay::modal_panel(core.tree()), Some(panel));
            assert!(overlay::contains(core.tree(), panel, first));
            assert_eq!(core.tree().focused_text_field(), Some(first));
            assert!(app
                .focus_order()
                .iter()
                .all(|&id| overlay::contains(core.tree(), panel, id)));
        }
        assert!(app.apply_tab_press(false));
        activate(&mut app);
        assert_eq!(closes.get(), 1);
        assert_eq!(app.focused_node(), Some(trigger));
        assert!(!app.has_fixed_overlay());

        let trigger_center = app
            .layouts
            .iter()
            .find(|frame| frame.node == trigger)
            .unwrap()
            .rect
            .center();
        app.handle_mouse_press(trigger_center, Instant::now());
        assert!(app.handle_mouse_release(trigger_center));
        assert_eq!(opens.get(), 2);
        assert!(app.has_fixed_overlay());
        assert!(app.apply_escape_press());
        assert_eq!(app.focused_node(), Some(trigger));
        assert!(!app.has_fixed_overlay());

        activate(&mut app);
        let point = Point::new(1.0, 1.0);
        assert!(app.handle_mouse_press(point, Instant::now()));
        app.handle_mouse_release(point);
        assert!(!app.has_fixed_overlay());
        assert_eq!(app.focused_node(), Some(trigger));
        assert_eq!(closes.get(), 1);
    }
}
