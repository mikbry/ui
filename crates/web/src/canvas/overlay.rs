//! Browser input for the core overlay stack. Panel geometry and transitions
//! come from core. This adapter keeps DOM pointer ownership and focus.

use super::{sync_text_field_focus_for_tab, CanvasApp};
use mikui_core::components::overlay::{self, Bounds, Layer};
use mikui_graphics::types::{rect_contains_rounded, CornerRadii};
use mikui_graphics::{hit_test, Point, Rect, Size};
use mikui_runtime::{AppTree, NodeId};
use wasm_bindgen::{closure::Closure, JsCast};

#[derive(Default)]
pub(super) struct Input {
    layers: Vec<Layer>,
    viewport: Option<Rect>,
    gesture: Option<Gesture>,
    escape_held: bool,
    touch_action: Option<(String, String)>,
}

struct Gesture {
    pointer: i32,
    press: Press,
}

enum Press {
    Backdrop,
    Swipe { root: NodeId, start: Point },
}

fn bounds(rect: Rect) -> Bounds {
    Bounds {
        x: rect.origin.x,
        y: rect.origin.y,
        width: rect.size.width,
        height: rect.size.height,
    }
}

fn rect(layer: Layer) -> Rect {
    Rect::new(
        Point::new(layer.rect.x, layer.rect.y),
        Size::new(layer.rect.width, layer.rect.height),
    )
}

fn contains_point(layer: Layer, point: Point) -> bool {
    rect_contains_rounded(rect(layer), CornerRadii::all(layer.radius), point)
}

impl Input {
    pub(super) fn top(&self) -> Option<Layer> {
        self.layers.last().copied()
    }

    fn modal_index(&self) -> Option<usize> {
        self.layers.iter().rposition(|layer| layer.modal)
    }

    pub(super) fn modal(&self) -> Option<Layer> {
        self.modal_index().map(|index| self.layers[index])
    }

    fn owner(&self, tree: &AppTree, id: NodeId) -> Option<usize> {
        self.layers
            .iter()
            .rposition(|layer| overlay::contains(tree, layer.panel, id))
    }

    fn at(&self, point: Point) -> Option<usize> {
        self.layers
            .iter()
            .rposition(|&layer| contains_point(layer, point))
            .filter(|&index| self.modal_index().is_none_or(|modal| index >= modal))
    }

    fn permits_node(&self, tree: &AppTree, id: NodeId) -> bool {
        self.modal_index()
            .is_none_or(|modal| self.owner(tree, id).is_some_and(|index| index >= modal))
    }

    pub(super) fn permits_position(&self, point: Point) -> bool {
        self.modal().is_none() || self.at(point).is_some()
    }

    fn permits_hit(&self, tree: &AppTree, id: NodeId, point: Point) -> bool {
        self.permits_position(point) && self.owner(tree, id) == self.at(point)
    }

    pub(super) fn allows_anchor(&self, tree: &AppTree, id: NodeId, bounds: Rect) -> bool {
        let start = self.owner(tree, id).map_or(0, |index| index + 1);
        self.layers[start..].iter().all(|&layer| {
            let other = rect(layer);
            bounds.width_end() <= other.origin.x
                || other.width_end() <= bounds.origin.x
                || bounds.height_end() <= other.origin.y
                || other.height_end() <= bounds.origin.y
        })
    }

    pub(super) fn owns(&self, pointer: i32) -> bool {
        self.gesture.as_ref().is_some_and(|g| g.pointer == pointer)
    }

    pub(super) fn accepts_press(&self, pointer: i32) -> bool {
        self.gesture.as_ref().is_none_or(|g| g.pointer == pointer)
    }

    pub(super) fn cancel(&mut self, pointer: i32) -> bool {
        if self.owns(pointer) {
            self.gesture.take();
            return true;
        }
        false
    }

    pub(super) fn reset(&mut self) -> Option<i32> {
        self.escape_held = false;
        self.gesture.take().map(|gesture| gesture.pointer)
    }

    pub(super) fn release_escape(&mut self) -> bool {
        std::mem::take(&mut self.escape_held)
    }

    pub(super) fn release_backdrop(&mut self, pointer: i32) -> bool {
        self.owns(pointer)
            && matches!(
                self.gesture.as_ref().map(|g| &g.press),
                Some(Press::Backdrop)
            )
            && self.cancel(pointer)
    }
}

impl CanvasApp {
    /// Share the visible CSS-pixel viewport, including its canvas-local
    /// offset, between core input and Graphics layout.
    pub(super) fn refresh_overlay_layers(&mut self) -> Option<Rect> {
        let full = Rect::new(
            Point::new(0.0, 0.0),
            Size::new(self.logical_size.0, self.logical_size.1),
        );
        let mut layers = overlay::layers(self.core.tree(), bounds(full));
        let visible = (!layers.is_empty()).then(|| self.visible_viewport());
        if let Some(viewport) = visible.filter(|&viewport| viewport != full) {
            layers = overlay::layers(self.core.tree(), bounds(viewport));
        }
        self.overlay.layers = layers;
        self.overlay.viewport = visible;
        self.project_overlay_touch_action();
        visible
    }

    fn project_overlay_touch_action(&mut self) {
        let swipe = self
            .overlay
            .top()
            .is_some_and(|layer| layer.swipe.is_some());
        if swipe == self.overlay.touch_action.is_some() {
            return;
        }
        let style = self.canvas.style();
        if swipe {
            let value = style.get_property_value("touch-action").unwrap_or_default();
            let priority = style.get_property_priority("touch-action");
            if style.set_property("touch-action", "none").is_ok() {
                self.overlay.touch_action = Some((value, priority));
            }
        } else if let Some((value, priority)) = self.overlay.touch_action.take() {
            let _ = style.set_property_with_priority("touch-action", &value, &priority);
        }
    }

    pub(super) fn overlay_modal_open(&self) -> bool {
        self.overlay.modal().is_some()
    }

    pub(super) fn overlay_node_allowed(&self, id: NodeId) -> bool {
        self.overlay.permits_node(self.core.tree(), id)
    }

    pub(super) fn overlay_hit_allowed(&self, id: NodeId, point: Point) -> bool {
        self.overlay.permits_hit(self.core.tree(), id, point)
    }

    /// The ScrollArea ancestors above an out-of-flow panel do not move
    /// its controls and should never scroll to reveal one.
    pub(super) fn overlay_scroll_parent(&self, target: NodeId, parent: NodeId) -> bool {
        self.overlay
            .owner(self.core.tree(), target)
            .is_none_or(|index| {
                overlay::contains(self.core.tree(), self.overlay.layers[index].panel, parent)
            })
    }

    pub(super) fn focus_overlay_target(&mut self, target: NodeId) {
        self.set_focused_node(Some(target));
        let changed = sync_text_field_focus_for_tab(self.core.tree_mut(), target);
        self.restart_caret_blink_if_newly_focused(changed);
        self.sync_focus_ring_fade_anchor(changed);
        // Link proxies do not exist until the new scene and its hit boxes
        // have been installed. Focus after the enclosing borrow is dropped.
        let owner = self.self_weak.clone();
        let callback = Closure::once_into_js(move || {
            let Some(owner) = owner.upgrade() else { return };
            let focus = Self::update(&owner, |app| {
                if app.focused_node != Some(target) {
                    return None;
                }
                if app.scroll_into_view(target) {
                    app.rebuild_and_render();
                }
                Some((app.links.anchor(target).cloned(), app.canvas.clone()))
            });
            let Some((anchor, canvas)) = focus else {
                return;
            };
            if let Some(anchor) = anchor {
                if !anchor.matches(":focus").unwrap_or(false) {
                    let _ = anchor.focus();
                }
            } else if !canvas.matches(":focus").unwrap_or(false) {
                let _ = canvas.focus();
            }
        });
        if let Some(window) = self
            .canvas
            .owner_document()
            .and_then(|doc| doc.default_view())
        {
            let _ = window.request_animation_frame(callback.unchecked_ref());
        }
    }

    pub(super) fn reconcile_overlay_focus(&mut self) {
        if !self.overlay_modal_open()
            || self
                .focused_node
                .is_some_and(|id| self.overlay_node_allowed(id))
        {
            return;
        }
        if let Some(layer) = self.overlay.top() {
            let focus = layer
                .focus
                .filter(|&id| {
                    !self
                        .core
                        .tree()
                        .is_hidden_at_viewport(id, self.logical_size.0)
                })
                .unwrap_or(layer.panel);
            self.focus_overlay_target(focus);
        }
    }

    pub(super) fn activate_overlay(&mut self, control: NodeId) -> bool {
        if !self.overlay_node_allowed(control)
            || (self.overlay.top().is_none() && !overlay::is_trigger(self.core.tree(), control))
        {
            return false;
        }
        let viewport = bounds(
            self.overlay
                .viewport
                .unwrap_or_else(|| self.visible_viewport()),
        );
        let Some(focus) = overlay::activate(self.core.tree_mut(), control, viewport) else {
            return false;
        };
        self.focus_overlay_target(focus);
        true
    }

    /// A modal blocks the entire outside gesture. A non-modal layer may
    /// close on the same press that begins an allowed background action.
    pub(super) fn overlay_outside_press(&mut self, point: Point, pointer: i32) -> bool {
        let Some(layer) = self.overlay.top() else {
            return false;
        };
        let blocked = !self.overlay.permits_position(point);
        let hit = hit_test(&self.hit_tests, point).map(|hit| hit.node);
        let outside = !contains_point(layer, point) && hit != Some(layer.trigger);
        if outside && layer.dismiss_outside {
            if let Some(focus) = overlay::dismiss(self.core.tree_mut(), true) {
                self.focus_overlay_target(focus);
                self.rebuild_and_render();
            }
        }
        if blocked {
            self.overlay.gesture = Some(Gesture {
                pointer,
                press: Press::Backdrop,
            });
            self.pointer.cancel();
            self.armed_pointer_id = Some(pointer);
            self.pointer_press_active = true;
            self.key_pressed_button = None;
            let _ = self.canvas.set_pointer_capture(pointer);
        }
        blocked
    }

    pub(super) fn begin_overlay_swipe(&mut self, point: Point, pointer: i32) {
        let Some(layer) = self
            .overlay
            .top()
            .filter(|&layer| layer.swipe.is_some() && contains_point(layer, point))
        else {
            return;
        };
        self.overlay.gesture = Some(Gesture {
            pointer,
            press: Press::Swipe {
                root: layer.root,
                start: point,
            },
        });
        let _ = self.canvas.set_pointer_capture(pointer);
    }

    pub(super) fn end_overlay_swipe(&mut self, point: Point, pointer: i32) -> bool {
        if !self.overlay.owns(pointer) {
            return false;
        }
        let Some(Gesture {
            press: Press::Swipe { root, start },
            ..
        }) = self.overlay.gesture.take()
        else {
            return false;
        };
        let Some(layer) = self.overlay.top().filter(|layer| layer.root == root) else {
            return false;
        };
        let viewport = bounds(self.visible_viewport());
        let Some(focus) = overlay::swipe(
            self.core.tree_mut(),
            point.x - start.x,
            point.y - start.y,
            viewport,
        ) else {
            return false;
        };
        self.pointer.cancel();
        if focus == layer.trigger
            || self
                .focused_node
                .is_none_or(|id| !overlay::contains(self.core.tree(), layer.panel, id))
        {
            self.focus_overlay_target(focus);
        }
        true
    }

    pub(super) fn escape_overlay(&mut self, repeat: bool) -> bool {
        if repeat {
            return self.overlay.escape_held || self.overlay.top().is_some();
        }
        let Some(focus) = overlay::dismiss(self.core.tree_mut(), false) else {
            return false;
        };
        self.overlay.escape_held = true;
        if let Some(gesture) = &mut self.overlay.gesture {
            gesture.press = Press::Backdrop;
        }
        self.focus_overlay_target(focus);
        self.rebuild_and_render();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    fn view(tree: &mut AppTree, parent: NodeId) -> NodeId {
        tree.push_view(parent, "").unwrap()
    }

    fn layer(panel: NodeId, trigger: NodeId, x: f32, modal: bool) -> Layer {
        Layer {
            root: panel,
            trigger,
            panel,
            modal,
            dismiss_outside: true,
            rect: Bounds {
                x,
                y: 120.0,
                width: 120.0,
                height: 100.0,
            },
            backdrop_alpha: 0.4,
            radius: 0.0,
            swipe: Some(overlay::Edge::Bottom),
            focus: None,
        }
    }

    #[wasm_bindgen_test]
    fn overlay_scope_filters_background_hits_and_keeps_nonmodal_outside_interactive() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let page = view(&mut tree, root);
        let trigger = view(&mut tree, root);
        let panel = view(&mut tree, root);
        let child = view(&mut tree, panel);
        let in_panel = Point::new(56.0, 130.0);
        let outside = Point::new(56.0, 80.0);

        let mut input = Input {
            layers: vec![layer(panel, trigger, 40.0, false)],
            ..Input::default()
        };
        assert!(input.permits_node(&tree, page));
        assert!(input.permits_hit(&tree, page, outside));
        assert!(input.permits_hit(&tree, child, in_panel));
        assert!(!input.permits_hit(&tree, page, in_panel));
        assert!(!input.allows_anchor(&tree, page, rect(input.layers[0])));

        input.layers[0].modal = true;
        assert!(!input.permits_node(&tree, page));
        assert!(!input.permits_position(outside));
        assert!(input.permits_hit(&tree, child, in_panel));
    }

    #[wasm_bindgen_test]
    fn front_modal_suspends_parent_scope_and_backdrop_release_stays_owned() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let outer = view(&mut tree, root);
        let nested_trigger = view(&mut tree, outer);
        let nested = view(&mut tree, outer);
        let child = view(&mut tree, nested);
        let mut input = Input {
            layers: vec![
                layer(outer, root, 40.0, true),
                layer(nested, nested_trigger, 60.0, true),
            ],
            gesture: Some(Gesture {
                pointer: 7,
                press: Press::Backdrop,
            }),
            ..Input::default()
        };
        assert!(!input.permits_node(&tree, nested_trigger));
        assert!(input.permits_node(&tree, child));
        assert!(!input.permits_position(Point::new(45.0, 130.0)));
        input.layers.pop();
        assert!(input.permits_node(&tree, nested_trigger));
        assert!(!input.release_backdrop(9));
        assert!(input.release_backdrop(7));
        assert!(!input.release_backdrop(7));
    }
}
