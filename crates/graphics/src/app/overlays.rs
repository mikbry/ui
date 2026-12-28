//! Translate native window input and focus into shared overlay transitions.

use super::{previews, KeyCode, PhysicalKey, WgpuApp};
use crate::types::{rect_contains_rounded, CornerRadii, Point, Rect, Size};
use mikui_core::components::overlay::{self, Bounds, Input, Layer};
use mikui_core::overlay::OverlayStack;
use mikui_runtime::{AppTree, NodeId};

pub(super) fn contains_point(layer: &Layer, point: Point) -> bool {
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

struct OutsidePress {
    dismiss: bool,
    block: bool,
    continue_after_dismiss: bool,
}

impl WgpuApp {
    pub(super) fn overlay_bounds(&self) -> Bounds {
        Bounds {
            x: 0.0,
            y: 0.0,
            width: self.scene.viewport.width,
            height: self.scene.viewport.height,
        }
    }

    pub(super) fn overlay_layers(&self, tree: &AppTree) -> Vec<Layer> {
        let mut layers = overlay::layers(tree, self.overlay_bounds());
        let width = self.overlay_bounds().width;
        layers.retain_mut(|layer| {
            if !overlay::anchored(tree, layer.panel)
                && !overlay::is_content_sized(tree, layer.panel, width)
            {
                return true;
            }
            let Some(frame) = self.layouts.iter().find(|frame| frame.node == layer.panel) else {
                return false;
            };
            let rect = frame.rect;
            layer.rect = Bounds {
                x: rect.origin.x,
                y: rect.origin.y,
                width: rect.size.width,
                height: rect.size.height,
            };
            true
        });
        layers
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
        if self
            .core
            .as_ref()
            .is_some_and(|core| overlay::routed(core.borrow().tree(), control))
        {
            return self.route_anchored_input(control, Input::Activate);
        }
        let bounds = self.overlay_bounds();
        let focus = self
            .core
            .as_ref()
            .and_then(|core| overlay::activate(core.borrow_mut().tree_mut(), control, bounds));
        self.finish_overlay_transition(focus)
    }

    pub(super) fn route_anchored_key(
        &mut self,
        code: PhysicalKey,
        text: Option<&str>,
        repeat: bool,
    ) -> bool {
        if self.alt_held || self.ctrl_held || self.cmd_held {
            return false;
        }
        let Some(target) = self.interaction.focused_node else {
            return false;
        };
        if let Some(handled) = self.list_key(target, code, text, repeat) {
            return handled;
        }
        let key = match code {
            PhysicalKey::Code(KeyCode::ArrowRight) => "ArrowRight",
            PhysicalKey::Code(KeyCode::ArrowLeft) => "ArrowLeft",
            PhysicalKey::Code(KeyCode::ArrowDown) => "ArrowDown",
            PhysicalKey::Code(KeyCode::ArrowUp) => "ArrowUp",
            PhysicalKey::Code(KeyCode::Home) => "Home",
            PhysicalKey::Code(KeyCode::End) => "End",
            // The common Tab handler dismisses the chain and then traverses
            // from its trigger in the pressed direction.
            PhysicalKey::Code(KeyCode::Tab) => return false,
            PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space) if repeat => {
                return false;
            }
            PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter) => "Enter",
            PhysicalKey::Code(KeyCode::Space) => " ",
            _ => {
                let Some(text) =
                    text.filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
                else {
                    return false;
                };
                text
            }
        };
        self.route_anchored_input(target, Input::Key(key))
    }

    pub(super) fn dismiss_anchored_on_tab(&mut self) -> bool {
        // A passive preview closes on its own once the focus has left it.
        let anchored = self.core.as_ref().is_some_and(|core| {
            let core = core.borrow();
            let tree = core.tree();
            overlay::layers(tree, self.overlay_bounds())
                .iter()
                .rfind(|layer| !overlay::passive_preview(tree, layer.trigger))
                .is_some_and(|layer| overlay::anchored(tree, layer.panel))
        });
        if anchored {
            self.close_passive_previews();
        }
        anchored && self.dismiss_overlay(true)
    }

    pub(super) fn route_anchored_hover(&mut self, previous: Option<NodeId>) -> bool {
        if self.scroll_drag.is_some() {
            return false;
        }
        self.interaction.hovered_node.is_some_and(|target| {
            Some(target) != previous && self.route_anchored_input(target, Input::Hover)
        })
    }

    pub(super) fn route_anchored_input(&mut self, target: NodeId, event: Input<'_>) -> bool {
        if !self.layouts.iter().any(|frame| frame.node == target) {
            return false;
        }
        let bounds = self.overlay_bounds();
        let before = self.tree_identity();
        let mut actions = Vec::new();
        let focus = self.core.as_ref().and_then(|core| {
            overlay::route_deferred(
                core.borrow_mut().tree_mut(),
                target,
                event,
                bounds,
                &mut actions,
            )
        });
        let handled = focus.is_some() || !actions.is_empty();
        for action in actions {
            if !self.same_tree(&before) {
                break;
            }
            self.fire_action_id(action);
        }
        if self.same_tree(&before) {
            self.finish_overlay_transition(focus);
        }
        handled
    }

    pub(super) fn dismiss_overlay(&mut self, outside: bool) -> bool {
        let focus = self
            .core
            .as_ref()
            .and_then(|core| overlay::dismiss(core.borrow_mut().tree_mut(), outside));
        self.finish_overlay_transition(focus)
    }

    pub(super) fn finish_overlay_transition(&mut self, focus: Option<NodeId>) -> bool {
        let Some(focus) = focus else { return false };
        self.cancel_pending_gestures();
        self.set_overlay_focus(Some(focus));
        // New panel descendants need real layout before scrolling can reveal
        // the selected item or first editor.
        self.rebuild_scene_from_tree();
        if self.interaction.focused_node == Some(focus)
            && (self.list_reveal(focus) || self.scroll_into_view(focus))
        {
            self.rebuild_scene_from_tree();
        }
        true
    }

    fn set_overlay_focus(&mut self, focus: Option<NodeId>) {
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

    /// The stack entries that are passive previews. A preview is remembered
    /// while it can be seen: once its trigger is gone, nothing says what it
    /// was.
    fn remember_previews(&mut self) -> Vec<NodeId> {
        let bounds = self.overlay_bounds();
        let Some(core) = &self.core else {
            return Vec::new();
        };
        let core = core.borrow();
        let tree = core.tree();
        let roots = &mut self.previews.roots;
        for layer in overlay::layers(tree, bounds) {
            roots.retain(|&root| root != layer.root);
            if overlay::passive_preview(tree, layer.trigger) {
                roots.push(layer.root);
            }
        }
        let stack = tree.binding::<OverlayStack>(tree.root());
        roots.retain(|&root| stack.is_some_and(|stack| stack.get(root).is_some()));
        roots.clone()
    }

    /// Whether every node that has the focus or a held gesture can still be
    /// seen.
    fn gestures_stay(&self, width: f32) -> bool {
        let Some(core) = &self.core else { return true };
        let core = core.borrow();
        let tree = core.tree();
        [
            self.interaction.focused_node,
            self.pointer.armed(),
            self.key_pressed_button.as_ref().map(|press| press.0),
        ]
        .into_iter()
        .flatten()
        .all(|id| tree.get(id).is_some() && !tree.is_hidden_at_viewport(id, width))
    }

    pub(super) fn reconcile_overlays(&mut self) -> bool {
        let bounds = self.overlay_bounds();
        let previews = self.remember_previews();
        let Some(core) = &self.core else {
            return false;
        };
        let entries = |tree: &AppTree| {
            let stack = tree.binding::<OverlayStack>(tree.root());
            stack.map_or(0, OverlayStack::len)
        };
        let before = entries(core.borrow().tree());
        let changed = overlay::reconcile(core.borrow_mut().tree_mut(), bounds);
        if !changed {
            return false;
        }
        // Only previews went: no gesture or focus of the page was theirs.
        let only_previews = {
            let core = core.borrow();
            let tree = core.tree();
            let stack = tree.binding::<OverlayStack>(tree.root());
            let gone = previews
                .iter()
                .filter(|&&root| stack.is_none_or(|stack| stack.get(root).is_none()))
                .count();
            gone == before - entries(tree)
        };
        if only_previews && self.gestures_stay(bounds.width) {
            return true;
        }
        let focus = {
            let core = core.borrow();
            let tree = core.tree();
            self.interaction
                .focused_node
                .filter(|&target| {
                    tree.get(target).is_some()
                        && !tree.is_hidden_at_viewport(target, bounds.width)
                        && self.overlay_allows(tree, target)
                })
                .or_else(|| {
                    overlay::layers(tree, bounds)
                        .iter()
                        .rfind(|layer| !overlay::passive_preview(tree, layer.trigger))
                        .map(|layer| layer.focus.unwrap_or(layer.panel))
                })
        };
        self.cancel_pending_gestures();
        self.set_overlay_focus(focus);
        true
    }

    /// Keep the height each content-sized panel was painted with. The walk
    /// measured it itself, so this must run before the frame clears the dirty
    /// flag: recorded later, it would call for a frame that changes nothing.
    pub(super) fn record_overlay_extents(&self, layouts: &[crate::walker::NodeLayout]) {
        let Some(core) = &self.core else { return };
        let bounds = self.overlay_bounds();
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        for layer in overlay::layers(tree, bounds) {
            if !overlay::is_content_sized(tree, layer.panel, bounds.width) {
                continue;
            }
            if let Some(frame) = layouts.iter().find(|frame| frame.node == layer.panel) {
                overlay::record_extent(tree, layer.panel, frame.rect.size.height);
            }
        }
    }

    /// Reconcile spatial visibility once the walker has applied every scroll
    /// offset. Do not scroll the page back to a newly clipped trigger.
    pub(super) fn reconcile_anchored_layout(&mut self) -> bool {
        let Some(core) = &self.core else { return false };
        let bounds = self.overlay_bounds();
        let laid_out = |id| self.layouts.iter().any(|frame| frame.node == id);
        let visible = |id| {
            self.hit_tests.iter().any(|hit| {
                hit.node == id && !hit.disabled && hit.visible_anchor(self.scene.viewport).is_some()
            })
        };
        let focus = {
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            let layers = overlay::layers(tree, bounds);
            let clipped = layers.iter().rev().find(|layer| {
                overlay::anchored(tree, layer.panel)
                    && !laid_out(layer.panel)
                    && !overlay::passive_preview(tree, layer.trigger)
            });
            // Only previews are clipped: close them and leave the focus.
            let Some(clipped) = clipped else {
                return overlay::reconcile_anchors(tree, laid_out);
            };
            if !overlay::reconcile_anchors(tree, laid_out) {
                return false;
            }
            let still_visible = |target| {
                laid_out(target)
                    && visible(target)
                    && !tree.is_hidden_at_viewport(target, bounds.width)
                    && self.overlay_allows(tree, target)
            };
            let surviving = overlay::layers(tree, bounds);
            self.interaction
                .focused_node
                .filter(|&target| still_visible(target))
                .or_else(|| Some(clipped.trigger).filter(|&trigger| still_visible(trigger)))
                .or_else(|| {
                    let parent = surviving.iter().rfind(|layer| {
                        overlay::anchored(tree, layer.panel)
                            && overlay::contains(tree, layer.panel, clipped.trigger)
                    })?;
                    self.layouts.iter().map(|frame| frame.node).find(|&id| {
                        still_visible(id)
                            && overlay::routed(tree, id)
                            && overlay::contains(tree, parent.panel, id)
                    })
                })
                .or_else(|| {
                    surviving
                        .iter()
                        .rev()
                        .find_map(|layer| layer.focus.filter(|&target| still_visible(target)))
                })
        };
        let focus = focus.or_else(|| self.focus_order().into_iter().find(|&id| visible(id)));
        // The layout pass has already retired drags whose scroll area is
        // gone. Keep the surviving drag that caused the focus change.
        self.cancel_gestures_except_scroll_drag();
        self.set_overlay_focus(focus);
        true
    }

    pub(super) fn overlay_allows_scroll_at(&self, id: NodeId, cursor: Point) -> bool {
        let Some(core) = &self.core else { return true };
        let core = core.borrow();
        let tree = core.tree();
        if !self.overlay_allows(tree, id) {
            return false;
        }
        // The page does not scroll under an open list.
        if crate::select_host::open_list(tree, &self.layouts)
            .is_some_and(|(_, panel)| !overlay::contains(tree, panel, id))
        {
            return false;
        }
        let layers = self.overlay_layers(tree);
        let visible = layers.iter().rfind(|layer| contains_point(layer, cursor));
        visible.is_none_or(|layer| overlay::contains(tree, layer.panel, id))
    }

    pub(super) fn overlay_allows_point(&self, cursor: Point) -> bool {
        self.overlay_allows_point_beside(cursor, self.has_open_alert_dialog())
    }

    /// The same, for a caller that knows whether an alert dialog is open.
    pub(super) fn overlay_allows_point_beside(&self, cursor: Point, alert_dialog: bool) -> bool {
        // The legacy modal's own pointer gate already restricted this gesture.
        if alert_dialog {
            return true;
        }
        let Some(core) = &self.core else { return true };
        let core = core.borrow();
        let tree = core.tree();
        let layers = self.overlay_layers(tree);
        permits_point(&layers, cursor)
            || crate::pointer::hit_entry(&self.hit_tests, cursor)
                .is_some_and(|hit| self.overlay_allows(tree, hit.node))
    }

    /// Block a backdrop press, or dismiss an anchored child before forwarding
    /// the same press to an enclosing non-anchored surface.
    pub(super) fn overlay_outside_press(
        &mut self,
        cursor: Point,
    ) -> std::ops::ControlFlow<bool, bool> {
        use std::ops::ControlFlow::{Break, Continue};
        if self.has_open_alert_dialog() {
            return Continue(false);
        }
        if self.press_outside_previews(cursor) {
            // As on the canvas, a modal behind the preview keeps the press.
            if !self.overlay_allows_point(cursor) {
                self.cancel_pending_gestures();
                return Break(true);
            }
            return match self.overlay_outside_press(cursor) {
                Continue(_) => Continue(true),
                pressed => pressed,
            };
        }
        let decision = {
            let Some(core) = &self.core else {
                return Continue(false);
            };
            let core = core.borrow();
            let tree = core.tree();
            let layers = self.overlay_layers(tree);
            let Some(top) = layers
                .last()
                .copied()
                .or_else(|| overlay::layers(tree, self.overlay_bounds()).pop())
            else {
                return Continue(false);
            };
            // A press on the trigger of a passive preview is the button's.
            if previews::is_passive(tree, &top)
                && crate::pointer::hit_test(&self.hit_tests, cursor)
                    .is_some_and(|hit| overlay::contains(tree, top.trigger, hit.node))
            {
                return Continue(false);
            }
            let mut press = OutsidePress {
                dismiss: top.dismiss_outside,
                block: !permits_point(&layers, cursor),
                continue_after_dismiss: false,
            };
            if overlay::anchored(tree, top.panel) {
                let hit = crate::pointer::hit_test(&self.hit_tests, cursor);
                let modal = layers
                    .iter()
                    .rposition(|layer| layer.modal)
                    .unwrap_or_default();
                if let Some(at) = layers[modal..]
                    .iter()
                    .rfind(|layer| contains_point(layer, cursor))
                {
                    if !overlay::anchored(tree, at.panel) {
                        // A press beside an open list only closes it.
                        press.continue_after_dismiss =
                            !mikui_core::components::select::is_list_panel(tree, top.panel);
                    } else if hit.is_some_and(|hit| overlay::contains(tree, at.panel, hit.node)) {
                        return Continue(false);
                    } else {
                        // Padding, separators and disabled rows own the press.
                        press.dismiss = false;
                        press.block = true;
                    }
                } else if hit.is_some_and(|hit| {
                    // An open list takes a press on another trigger to close.
                    (hit.node == top.trigger
                        || !mikui_core::components::select::is_list_panel(tree, top.panel))
                        && overlay::routed(tree, hit.node)
                        && overlay::is_trigger(tree, hit.node)
                }) {
                    return Continue(false);
                }
            } else if contains_point(&top, cursor)
                || crate::pointer::hit_entry(&self.hit_tests, cursor)
                    .is_some_and(|hit| overlay::contains(tree, top.panel, hit.node))
            {
                return Continue(false);
            }
            press
        };
        if decision.dismiss && self.dismiss_overlay(true) {
            return if decision.continue_after_dismiss {
                Continue(true)
            } else {
                Break(true)
            };
        }
        if decision.block {
            if self.begin_scroll_thumb_drag(cursor) {
                return Break(false);
            }
            return Break(self.cancel_pending_gestures());
        }
        Continue(false)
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

    fn scroll_thumb_center(app: &WgpuApp, area: NodeId) -> Point {
        let frame = app.scroll_viewports[&area];
        crate::components::scroll_area_regions(
            frame.rect,
            crate::walker::SCROLLBAR_TRACK_WIDTH_PX,
            frame.corner_radius,
            &crate::scroll::ScrollState::new(
                app.scroll_content_lens[&area],
                frame.rect.size.height,
            ),
            app.theme.scrollbar().min_thumb_len,
        )
        .thumb_rect
        .center()
    }

    #[test]
    fn native_anchored_layers_drop_clipped_menus_before_key_activation() {
        use mikui_core::components::{DropdownMenu, MenuEntry, ScrollArea, View};

        let calls = Rc::new(Cell::new(0));
        let clicked = calls.clone();
        let core = Mikui::new().child(
            ScrollArea::new()
                .class("w-64 h-40 p-2 flex flex-col")
                .child(DropdownMenu::new(Button::new("Open")).entries([
                    MenuEntry::new("Apply").on_select(move || clicked.set(clicked.get() + 1)),
                ]))
                .child(View::new().class("h-96")),
        );
        let area = core.tree().get(core.tree().root()).unwrap().children[0];
        let menu = core.tree().get(area).unwrap().children[0];
        let (trigger, panel) = overlay::parts(core.tree(), menu).unwrap();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        assert!(app.activate_overlay(trigger));
        assert!(app.scroll_area_by(area, 160.0));
        assert!(!app.has_fixed_overlay());
        assert!(!app.route_anchored_key(PhysicalKey::Code(KeyCode::Enter), None, false));
        assert_eq!(calls.get(), 0);
        assert!(app.layouts.iter().all(|frame| frame.node != panel));
        assert_eq!(app.focused_node(), None);
        assert_eq!(app.scroll_offsets[&area], 160.0);
    }

    #[test]
    fn native_anchored_layers_pass_drawer_close_press_after_dismissing_child() {
        use mikui_core::components::{DropdownMenu, MenuEntry};

        let calls = Rc::new(Cell::new(0));
        let closed = calls.clone();
        let core = Mikui::new().child(
            Drawer::new(Button::new("Open Drawer"), "Details")
                .child(
                    DropdownMenu::new(Button::new("Open Menu")).entries([MenuEntry::new("Apply")]),
                )
                // Room below the menu, which would cover the button.
                .child(mikui_core::components::View::new().class("h-32"))
                .close(Button::new("Close Drawer").on_press(move || closed.set(closed.get() + 1))),
        );
        let find = |label| {
            core.tree().nodes().find(|node| {
                matches!(&node.kind, mikui_runtime::NodeKind::Button(props) if props.label == label)
            }).unwrap().id
        };
        let trigger = find("Open Drawer");
        let nested = find("Open Menu");
        let close = find("Close Drawer");
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        assert!(app.activate_overlay(trigger));
        assert!(app.activate_overlay(nested));

        let point = app
            .layouts
            .iter()
            .find(|frame| frame.node == close)
            .unwrap()
            .rect
            .center();
        app.handle_mouse_press(point, Instant::now());
        assert!(app.handle_mouse_release(point));
        assert!(!app.has_fixed_overlay());
        assert_eq!(app.focused_node(), Some(trigger));
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn native_anchored_layers_tab_traverses_and_held_activation_never_selects() {
        use mikui_core::components::{DropdownMenu, MenuEntry};

        let calls = Rc::new(Cell::new(0));
        let changed = calls.clone();
        let core = Mikui::new()
            .child(Button::new("Before").on_press(|| {}))
            .child(
                DropdownMenu::new(Button::new("Open")).entries([MenuEntry::new("Show")
                    .checkbox(false)
                    .on_checked_change(move |_| changed.set(changed.get() + 1))]),
            )
            .child(Button::new("After").on_press(|| {}));
        let roots = &core.tree().get(core.tree().root()).unwrap().children;
        let (before, root, after) = (roots[0], roots[1], roots[2]);
        let (trigger, _) = overlay::parts(core.tree(), root).unwrap();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        for (reverse, expected) in [(false, after), (true, before)] {
            assert!(app.activate_overlay(trigger));
            assert!(!app.route_anchored_key(PhysicalKey::Code(KeyCode::Space), Some(" "), true));
            assert!(!app.route_anchored_key(PhysicalKey::Code(KeyCode::Enter), Some("x"), true));
            assert_eq!(calls.get(), 0);
            assert!(app.apply_tab_press(reverse));
            assert_eq!(app.focused_node(), Some(expected));
            assert!(!app.has_fixed_overlay());
        }
    }

    #[test]
    fn native_tab_dismisses_menu_with_only_disabled_entries() {
        use mikui_core::components::{DropdownMenu, MenuEntry};

        let core = Mikui::new()
            .child(Button::new("Before").on_press(|| {}))
            .child(
                DropdownMenu::new(Button::new("Open"))
                    .entries([MenuEntry::new("Unavailable").disabled(true)]),
            )
            .child(Button::new("After").on_press(|| {}));
        let roots = &core.tree().get(core.tree().root()).unwrap().children;
        let (before, root, after) = (roots[0], roots[1], roots[2]);
        let (trigger, panel) = overlay::parts(core.tree(), root).unwrap();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        for (reverse, expected) in [(false, after), (true, before)] {
            assert!(app.activate_overlay(trigger));
            assert_eq!(app.focused_node(), Some(panel));
            assert!(app.apply_tab_press(reverse));
            assert!(!app.has_fixed_overlay());
            assert_eq!(app.focused_node(), Some(expected));
        }
    }

    #[test]
    fn native_anchored_layers_reveal_offscreen_keyboard_targets_inside_tall_panels() {
        use mikui_core::components::{DropdownMenu, MenuEntry};

        let core = Mikui::new().child(
            DropdownMenu::new(Button::new("Open"))
                .entries((1..=15).map(|row| MenuEntry::new(format!("Item {row}")))),
        );
        let root = core.tree().get(core.tree().root()).unwrap().children[0];
        let (trigger, panel) = overlay::parts(core.tree(), root).unwrap();
        let viewport = core.tree().get(panel).unwrap().children[0];
        let last = *core.tree().get(viewport).unwrap().children.last().unwrap();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.resize_scene_viewport(Size::new(320.0, 180.0));
        assert!(app.activate_overlay(trigger));
        let frame = app.scroll_viewports[&viewport];
        assert_eq!(app.scroll_area_at(frame.rect.center()).unwrap().0, viewport);
        let thumb = scroll_thumb_center(&app, viewport);
        app.handle_mouse_press(thumb, Instant::now());
        assert_eq!(app.scroll_drag.as_ref().map(|(id, _)| *id), Some(viewport));
        assert!(app.update_scroll_thumb_drag(Point::new(thumb.x, thumb.y + 20.0)));
        assert!(app.scroll_offsets[&viewport] > 0.0);
        app.handle_mouse_release(Point::new(thumb.x, thumb.y + 20.0));

        assert!(app.route_anchored_key(PhysicalKey::Code(KeyCode::End), None, false));
        assert_eq!(app.focused_node(), Some(last));
        assert!(app.scroll_offsets[&viewport] > 0.0);
        assert!(app
            .hit_tests
            .iter()
            .any(|entry| entry.node == last && entry.visible_anchor(app.scene.viewport).is_some()));
    }

    #[test]
    fn native_parent_thumb_drag_continues_when_its_submenu_is_clipped() {
        use mikui_core::components::{DropdownMenu, MenuEntry};

        let rows = std::iter::once(MenuEntry::new("More").submenu([MenuEntry::new("Nested")]))
            .chain((1..=15).map(|row| MenuEntry::new(format!("Item {row}"))));
        let core = Mikui::new().child(DropdownMenu::new(Button::new("Open")).entries(rows));
        let root = core.tree().get(core.tree().root()).unwrap().children[0];
        let (trigger, panel) = overlay::parts(core.tree(), root).unwrap();
        let viewport = core.tree().get(panel).unwrap().children[0];
        let rows = &core.tree().get(viewport).unwrap().children;
        let (_, nested_panel) = overlay::parts(core.tree(), rows[0]).unwrap();
        let last = *rows.last().unwrap();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.resize_scene_viewport(Size::new(360.0, 220.0));
        assert!(app.activate_overlay(trigger));
        assert!(app.route_anchored_key(PhysicalKey::Code(KeyCode::ArrowRight), None, false));
        assert!(app.layouts.iter().any(|frame| frame.node == nested_panel));
        let thumb = scroll_thumb_center(&app, viewport);
        app.handle_mouse_press(thumb, Instant::now());
        assert_eq!(app.scroll_drag.as_ref().map(|(id, _)| *id), Some(viewport));

        assert!(app.update_scroll_thumb_drag(Point::new(thumb.x, thumb.y + 24.0)));
        app.rebuild_scene_from_tree();
        assert!(app.layouts.iter().all(|frame| frame.node != nested_panel));
        assert!(app.has_fixed_overlay());
        let clipped_offset = app.scroll_offsets[&viewport];

        // A drag still owns the pointer when the cursor crosses a row.
        let visible_row = app.focused_node().unwrap();
        let row_point = app
            .hit_tests
            .iter()
            .find(|hit| hit.node == visible_row)
            .unwrap()
            .visible_anchor(app.scene.viewport)
            .unwrap()
            .center();
        app.pointer
            .update_cursor_raw(row_point.x as f64, row_point.y as f64);
        app.update_hovered_node();
        assert_eq!(app.hovered_node, Some(visible_row));
        assert!(!app.route_anchored_hover(None));

        let farther = Point::new(thumb.x, thumb.y + 44.0);
        assert!(app.update_scroll_thumb_drag(farther));
        assert!(app.scroll_offsets[&viewport] > clipped_offset);
        app.handle_mouse_release(farther);
        assert!(app.scroll_drag.is_none());

        assert!(app.route_anchored_key(PhysicalKey::Code(KeyCode::End), None, false));
        assert_eq!(app.focused_node(), Some(last));
    }

    #[test]
    fn native_menu_action_can_mutate_its_own_tree_after_selection() {
        use mikui_core::components::{DropdownMenu, MenuEntry, Text};
        use std::{cell::RefCell, rc::Weak};

        let mount = Rc::new(RefCell::new(None::<(Weak<RefCell<Mikui>>, NodeId)>));
        let update = mount.clone();
        let core = Mikui::new().child(Text::new("Before")).child(
            DropdownMenu::new(Button::new("Open")).entries([MenuEntry::new("Apply").on_select(
                move || {
                    let update = update.borrow();
                    let (core, text) = update.as_ref().unwrap();
                    let core = core.upgrade().unwrap();
                    assert!(core.borrow_mut().tree_mut().set_text(*text, "After"));
                },
            )]),
        );
        let children = &core.tree().get(core.tree().root()).unwrap().children;
        let text = children[0];
        let (trigger, _) = overlay::parts(core.tree(), children[1]).unwrap();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        mount.replace(Some((Rc::downgrade(app.core().unwrap()), text)));
        assert!(app.update_frame());
        assert!(app.activate_overlay(trigger));
        assert!(app.route_anchored_key(PhysicalKey::Code(KeyCode::Enter), None, false));
        assert_eq!(app.focused_node(), Some(trigger));
        let core = app.core().unwrap().borrow();
        assert!(matches!(
            &core.tree().get(text).unwrap().kind,
            mikui_runtime::NodeKind::Text(props) if props.content == "After"
        ));
    }

    #[test]
    fn a_frame_that_changes_a_drawers_height_leaves_the_tree_clean() {
        let core = Mikui::new().child(
            Drawer::new(Button::new("Open"), "Details")
                .child(mikui_core::components::View::new().class("h-64")),
        );
        let root = core.tree().get(core.tree().root()).unwrap().children[0];
        let (trigger, panel) = overlay::parts(core.tree(), root).unwrap();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.set_surface_size(600, 300, 1.0);
        assert!(app.update_frame());
        assert!(app.activate_overlay(trigger));
        app.update_frame();
        let height = |app: &WgpuApp| {
            let frame = app.layouts.iter().find(|frame| frame.node == panel);
            frame.unwrap().rect.size.height
        };
        let before = height(&app);
        app.set_surface_size(600, 500, 1.0);
        assert!(app.update_frame());
        let painted = height(&app);
        assert!(painted > before, "{painted} > {before}");
        {
            let core = app.core().unwrap().borrow();
            assert!(!core.tree().is_dirty());
            let layers = overlay::layers(core.tree(), app.overlay_bounds());
            assert_eq!(layers[0].rect.height, painted);
        }
        assert!(!app.update_frame());
    }

    #[test]
    fn navigation_controls_receive_geometry_inside_a_fixed_layer() {
        use crate::components::WgpuNavigationMenu;
        use mikui_core::headless::{NavigationItem, NavigationLink, NavigationMenu};

        let core = Mikui::new().child(Drawer::new(Button::new("Open"), "Navigation"));
        let root = core.tree().get(core.tree().root()).unwrap().children[0];
        let (trigger, panel) = overlay::parts(core.tree(), root).unwrap();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        let menu = app
            .mount_navigation_menu(
                panel,
                "Help",
                "",
                WgpuNavigationMenu::new(
                    NavigationMenu::new(vec![NavigationItem::Link(NavigationLink::new(
                        "Docs", "/docs",
                    ))]),
                    false,
                ),
                |_, _, _| {},
            )
            .unwrap();
        let item = app
            .core()
            .unwrap()
            .borrow()
            .tree()
            .get(menu)
            .unwrap()
            .children[0];
        assert!(app.update_frame());
        assert!(app.activate_overlay(trigger));
        assert!(app
            .layouts
            .iter()
            .any(|frame| frame.node == item && frame.rect.size.width > 0.0));
        assert!(app.hit_tests.iter().any(|entry| entry.node == item));
    }

    #[test]
    fn native_anchored_layers_route_trigger_hover_keys_and_row_click_once() {
        use mikui_core::components::{icon::fixture, DropdownMenu, MenuEntry};
        let opens = Rc::new(Cell::new(0));
        let selected = Rc::new(Cell::new(0));
        let on_trigger = opens.clone();
        let on_select = selected.clone();
        let core = Mikui::new().child(
            DropdownMenu::new(Button::new("Open").on_press(move || {
                on_trigger.set(on_trigger.get() + 1);
            }))
            .entries([
                MenuEntry::new("Apply")
                    .icon(fixture::check_document())
                    .on_select(move || {
                        on_select.set(on_select.get() + 1);
                    }),
                MenuEntry::new("More").submenu([MenuEntry::new("Details")]),
            ]),
        );
        let root = core.tree().get(core.tree().root()).unwrap().children[0];
        let (trigger, panel) = overlay::parts(core.tree(), root).unwrap();
        let viewport = core.tree().get(panel).unwrap().children[0];
        let rows = &core.tree().get(viewport).unwrap().children;
        let item = rows[0];
        let (branch, nested_panel) = overlay::parts(core.tree(), rows[1]).unwrap();
        let icon = core.tree().get(item).unwrap().children[0];
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());

        let center = |app: &WgpuApp, id| {
            app.layouts
                .iter()
                .find(|frame| frame.node == id)
                .unwrap()
                .rect
                .center()
        };
        let click = |app: &mut WgpuApp, id| {
            let point = center(app, id);
            app.handle_mouse_press(point, Instant::now());
            assert!(app.handle_mouse_release(point));
        };
        click(&mut app, trigger);
        assert_eq!(opens.get(), 1);
        assert_eq!(app.focused_node(), Some(item));

        let point = center(&app, branch);
        app.pointer
            .update_cursor_raw(point.x as f64, point.y as f64);
        let previous = app.hovered_node;
        assert!(app.update_hovered_node());
        assert_eq!(app.hovered_node, Some(branch));
        assert!(app.route_anchored_hover(previous));
        assert!(app.layouts.iter().any(|frame| frame.node == nested_panel));
        assert!(!app.route_anchored_hover(Some(branch)));

        assert!(app.route_anchored_key(PhysicalKey::Code(KeyCode::ArrowLeft), None, false));
        assert_eq!(app.focused_node(), Some(branch));
        assert!(!app.layouts.iter().any(|frame| frame.node == nested_panel));
        assert!(app.route_anchored_key(PhysicalKey::Code(KeyCode::KeyA), Some("a"), false));
        assert_eq!(app.focused_node(), Some(item));
        assert!(app.route_anchored_key(PhysicalKey::Code(KeyCode::ArrowDown), None, false));
        assert_eq!(app.focused_node(), Some(branch));
        assert!(app.route_anchored_key(PhysicalKey::Code(KeyCode::ArrowRight), None, false));
        assert!(app.layouts.iter().any(|frame| frame.node == nested_panel));
        // A press on a row in the parent panel still works with a child open.
        click(&mut app, icon);
        assert_eq!(selected.get(), 1);
        assert_eq!(app.focused_node(), Some(trigger));
        assert!(!app.has_fixed_overlay());
        click(&mut app, trigger);
        click(&mut app, trigger);
        assert_eq!(opens.get(), 3);
        assert!(!app.has_fixed_overlay());
    }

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

    #[test]
    fn native_alert_dialog_above_drawer_owns_tab_and_pointer() {
        use mikui_core::components::{alert_dialog, drawer::Edge, AlertDialog, AlertDialogSize};

        let core = Mikui::new().child(
            Drawer::new(Button::new("Open"), "Edit")
                .side(Edge::Right)
                .child(
                    AlertDialog::new("Delete")
                        .size(AlertDialogSize::Default)
                        .title("Confirm"),
                )
                .close(Button::new("Close drawer")),
        );
        let tree = core.tree();
        let root = tree.get(tree.root()).unwrap().children[0];
        let (drawer, _) = overlay::parts(tree, root).unwrap();
        let trigger = tree.nodes().find(|node| {
            matches!(&node.kind, mikui_runtime::NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger")
        }).unwrap().id;
        let cancel = alert_dialog::cancel_button_id(tree, trigger).unwrap();
        let action = alert_dialog::action_button_id(tree, trigger).unwrap();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        assert!(app.activate_overlay(drawer));
        let click = |app: &mut WgpuApp, id| {
            let at = app
                .hit_tests
                .iter()
                .find(|hit| hit.node == id)
                .unwrap()
                .rect
                .center();
            app.handle_mouse_press(at, Instant::now());
            assert!(app.handle_mouse_release(at));
        };

        click(&mut app, trigger);
        app.rebuild_scene_from_tree();
        assert_eq!(app.focus_order(), [cancel, action]);
        assert_eq!(app.focused_node(), Some(cancel));
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node(), Some(action));

        click(&mut app, cancel);
        assert!(app.has_fixed_overlay());
        assert!(!app.has_open_alert_dialog());
        assert_eq!(app.focused_node(), Some(trigger));
    }

    #[test]
    fn native_drawer_supplies_anchors_for_popovers_and_tooltips() {
        use crate::types::Primitive;
        use mikui_core::components::{drawer::Edge, Popover, Tooltip};

        let mut recipe = mikui_style::drawer::drawer();
        recipe.geometry.side_width = 184.0;
        let core = Mikui::new().child(
            Drawer::new(Button::new("Drawer"), "Edit")
                .side(Edge::Right)
                .recipe(recipe)
                .child(Tooltip::new("Save a draft").trigger(Button::new("Save").on_press(|| {})))
                .child(Popover::new("Inspect", "Advanced settings").child(TextField::new("Name")))
                .close(Button::new("Close drawer")),
        );
        let tree = core.tree();
        let root = tree.get(tree.root()).unwrap().children[0];
        let (drawer, drawer_panel) = overlay::parts(tree, root).unwrap();
        let find = |name| {
            tree.nodes().find(|node| {
            matches!(&node.kind, mikui_runtime::NodeKind::Button(props) if props.label == name)
        }).unwrap().id
        };
        let save = find("Save");
        let inspect = find("Inspect");
        let parts = mikui_core::components::popover::Parts::for_trigger(tree, inspect).unwrap();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        assert!(app.activate_overlay(drawer));
        if app.focused_node() != Some(save) {
            assert!(app.focus_node(save));
        }
        app.rebuild_scene_from_tree();
        assert!(app.scene().primitives.iter().any(|primitive| {
            matches!(primitive, Primitive::Text(text) if text.content == "Save a draft")
        }));

        assert!(app.activate_popover(inspect));
        app.rebuild_scene_from_tree();
        assert!(app.hit_tests.iter().any(|hit| hit.node == parts.body));
        assert!(app.scene().primitives.iter().any(|primitive| {
            matches!(primitive, Primitive::Text(text) if text.content == "Advanced settings")
        }));
        let editor = app.focused_node().unwrap();
        let field = app
            .hit_tests
            .iter()
            .find(|hit| hit.node == editor)
            .unwrap()
            .rect;
        let drawer = app
            .layouts
            .iter()
            .find(|layout| layout.node == drawer_panel)
            .unwrap()
            .rect;
        let at = Point::new(field.origin.x + 8.0, field.center().y);
        assert!(
            at.x < drawer.origin.x,
            "fixture hits the floating content outside the drawer"
        );
        app.handle_mouse_press(at, Instant::now());
        app.handle_mouse_release(at);
        assert!(app.has_fixed_overlay());
        assert_eq!(app.focused_node(), Some(editor));
        assert_eq!(app.popovers.top(), Some(parts));
    }

    #[test]
    fn native_dialog_content_stays_fixed_when_its_ancestor_scrolls() {
        use mikui_core::components::{Dialog, ScrollArea, View};

        let core = Mikui::new().child(
            ScrollArea::new().class("h-32").child(
                View::new()
                    .child(Dialog::new("Edit", "Edit profile").child(TextField::new("Name")))
                    .child(View::new().class("h-72")),
            ),
        );
        let tree = core.tree();
        let area = tree.get(tree.root()).unwrap().children[0];
        let trigger = tree
            .nodes()
            .find(|node| mikui_core::components::dialog::is_dialog(tree, node.id))
            .unwrap()
            .id;
        let field = tree
            .nodes()
            .find(|node| matches!(node.kind, mikui_runtime::NodeKind::TextField(_)))
            .unwrap()
            .id;
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let normal_extent = app.scroll_content_lens[&area];
        assert!(app.open_alert_dialog_if_trigger(trigger));
        app.rebuild_scene_from_tree();
        let field_bounds = app
            .hit_tests
            .iter()
            .find(|hit| hit.node == field)
            .unwrap()
            .rect;

        app.scroll_offsets.insert(area, 60.0);
        app.rebuild_scene_from_tree();
        assert_eq!(app.scroll_offsets[&area], 60.0);
        assert_eq!(app.scroll_content_lens[&area], normal_extent);
        assert_eq!(
            app.hit_tests
                .iter()
                .find(|hit| hit.node == field)
                .unwrap()
                .rect,
            field_bounds
        );
    }

    #[test]
    fn native_radio_fields_click_selects_b() {
        use mikui_core::components::{RadioGroup, RadioItem};
        let calls = Rc::new(Cell::new(0));
        let clicked = calls.clone();
        let core = Mikui::new().child(
            RadioGroup::fields("Days")
                .item(RadioItem::new("a", "A"))
                .item(RadioItem::new("b", "B"))
                .default_value("a")
                .on_change(move |v| {
                    assert_eq!(v, "b");
                    clicked.set(clicked.get() + 1);
                }),
        );
        let root = core.tree().get(core.tree().root()).unwrap().children[0];
        let b = core.tree().get(root).unwrap().children[1];
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let rect = app.layouts.iter().find(|f| f.node == b).unwrap().rect;
        let point = Point::new(rect.origin.x + 8.0, rect.center().y);
        app.handle_mouse_press(point, Instant::now());
        assert_eq!(calls.get(), 0, "selection waits for a matching release");
        app.handle_mouse_release(point);
        assert_eq!(app.focused_node(), Some(b));
        assert_eq!(
            calls.get(),
            1,
            "Clicked B at {point:?} in {rect:?}, hits: {}",
            app.hit_tests.len()
        );
    }

    #[test]
    fn native_view_input_respects_disabled_targets_and_scroll_clips() {
        use mikui_core::components::{RadioGroup, RadioItem, ScrollArea};

        let changes = Rc::new(std::cell::RefCell::new(Vec::new()));
        let received = changes.clone();
        let core = Mikui::new().child(
            ScrollArea::new().class("h-16").child(
                RadioGroup::fields("Days")
                    .simple_labels(true)
                    .item(RadioItem::new("a", "A"))
                    .item(RadioItem::new("b", "B"))
                    .item(RadioItem::new("c", "C").disabled(true))
                    .item(RadioItem::new("d", "D"))
                    .default_value("a")
                    .on_change(move |value| received.borrow_mut().push(value.to_owned())),
            ),
        );
        let scroll = core.tree().get(core.tree().root()).unwrap().children[0];
        let group = core.tree().get(scroll).unwrap().children[0];
        let [_, b, c, d] = core.tree().get(group).unwrap().children[..] else {
            panic!("expected four choices");
        };
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());

        let position = |app: &WgpuApp, id| {
            app.layouts
                .iter()
                .find(|frame| frame.node == id)
                .unwrap()
                .rect
                .center()
        };
        let click = |app: &mut WgpuApp, id| {
            let at = position(app, id);
            app.handle_mouse_press(at, Instant::now());
            app.handle_mouse_release(at);
        };

        // A release over another choice must not select it.
        app.handle_mouse_press(position(&app, b), Instant::now());
        app.handle_mouse_release(position(&app, d));
        assert!(changes.borrow().is_empty());

        click(&mut app, b);
        assert_eq!(app.focused_node(), Some(b));
        let blocked = crate::pointer::hit_entry(&app.hit_tests, position(&app, c)).unwrap();
        assert_eq!(blocked.node, c);
        assert!(blocked.disabled);
        click(&mut app, c);
        assert_eq!(app.focused_node(), Some(b));
        assert_eq!(changes.borrow().as_slice(), ["b"]);

        assert!(crate::pointer::hit_test(&app.hit_tests, position(&app, d)).is_none());
        click(&mut app, d);
        assert_eq!(changes.borrow().as_slice(), ["b"]);

        app.scroll_offsets.insert(scroll, 80.0);
        app.rebuild_scene_from_tree();
        click(&mut app, d);
        assert_eq!(app.focused_node(), Some(d));
        assert_eq!(changes.borrow().as_slice(), ["b", "d"]);
    }
}
