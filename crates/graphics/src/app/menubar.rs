use std::collections::HashMap;

use crate::platform::ElementState;
use crate::platform::{KeyCode, PhysicalKey};
use mikui_core::components::menubar;
use mikui_core::headless::{Menubar, MenubarFocus, MenubarKeyResult, MenubarSelection};
use mikui_core::input::Key;
use mikui_core::overlay::{DismissOn, OverlayEntry, OverlayStack};
use mikui_runtime::{AppTree, NodeId, RuntimeCtx};
use serde_json::Value;
#[cfg(winit_shell)]
use winit::event::WindowEvent;

use super::WgpuApp;
use crate::pointer::hit_entry;
use crate::types::{rect_contains, Point, Rect, Scene};
use crate::walker::{menubar as paint, trigger_visible, HitTestEntry};

/// One roving focus per retained bar. Popup geometry belongs to the last
/// completed frame and is never stored in the portable tree.
struct Mount {
    props: Value,
    model: Menubar,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Trigger(usize),
    Item(MenubarSelection),
    Surface,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Hit {
    node: NodeId,
    target: Target,
}

enum Press {
    Armed(Hit),
    Cancelled,
}

#[derive(Default)]
pub(crate) struct Menubars {
    mounts: HashMap<NodeId, Mount>,
    overlays: OverlayStack,
    pub(super) popup: Option<paint::Popup>,
    press: Option<Press>,
    pub(super) escape_held: bool,
}

impl Menubars {
    fn model(&mut self, tree: &AppTree, id: NodeId) -> Option<&mut Menubar> {
        let props = paint::props(tree, id)?;
        let mount = self.mounts.entry(id).or_insert_with(|| Mount {
            props: props.clone(),
            model: menubar::model(props),
        });
        if mount.props != *props {
            self.press = self.press.take().map(|_| Press::Cancelled);
            mount.props = props.clone();
            mount.model = menubar::model(props);
        }
        Some(&mut mount.model)
    }

    pub(super) fn reconcile(
        &mut self,
        tree: &AppTree,
        viewport_width: f32,
        focused: Option<NodeId>,
    ) {
        self.mounts.retain(|&id, mount| {
            paint::props(tree, id) == Some(&mount.props)
                && !tree.is_hidden_at_viewport(id, viewport_width)
        });
        if let Some(Press::Armed(hit)) = self.press {
            if !self.mounts.contains_key(&hit.node) {
                self.cancel_press();
            }
        }
        if (self.is_open(focused) || matches!(self.press, Some(Press::Armed(_))))
            && !mikui_core::components::alert_dialog::open_trigger_ids(tree).is_empty()
        {
            self.close(focused);
        }
        if let Some(owner) = self.overlays.top_node() {
            if self.overlays.focus_loss_dismisses(focused) || !self.is_open(Some(owner)) {
                self.close(Some(owner));
            }
        }
    }

    pub(super) fn lost_focus_target(&self, tree: &AppTree, id: NodeId) -> bool {
        let Some(mount) = self.mounts.get(&id) else {
            return false;
        };
        match paint::props(tree, id) {
            None => true,
            Some(props) => *props != mount.props && menubar::model(props).active_menu().is_none(),
        }
    }

    pub(crate) fn focus(&self, id: Option<NodeId>) -> Option<MenubarFocus> {
        self.mounts.get(&id?)?.model.focus_target()
    }

    pub(super) fn is_open(&self, id: Option<NodeId>) -> bool {
        matches!(
            self.focus(id),
            Some(MenubarFocus::Popup(_) | MenubarFocus::Item(_))
        )
    }

    pub(super) fn covers(&self, point: Point) -> bool {
        self.popup
            .as_ref()
            .is_some_and(|popup| popup.contains(point))
    }

    /// Even a full popup or one at its scroll limit owns the wheel.
    pub(super) fn wheel(&mut self, point: Point, delta: crate::scroll::WheelDelta) -> Option<bool> {
        let popup = self.popup.as_mut().filter(|popup| popup.contains(point))?;
        let visible = popup.wheel(delta);
        if visible.start == popup.first {
            return Some(false);
        }
        // Move focus to the nearest enabled row if the old one scrolled out.
        // A disabled-only range is still a valid pointer viewport.
        let Some(mount) = self.mounts.get_mut(&popup.node) else {
            return Some(false);
        };
        let model = &mut mount.model;
        if let Some(MenubarFocus::Item(selection)) = model.focus_target() {
            if !visible.contains(&selection.item) {
                let menu = popup.menu;
                let items = model.menus()[menu].items();
                if let Some(item) = visible
                    .filter(|&item| !items[item].is_disabled())
                    .min_by_key(|item| item.abs_diff(selection.item))
                {
                    model.focus_item(MenubarSelection { menu, item });
                }
            }
        }
        self.cancel_press();
        Some(true)
    }

    pub(super) fn cancel_press(&mut self) {
        if self.press.is_some() {
            self.press = Some(Press::Cancelled);
        }
    }

    pub(super) fn lose_window_focus(&mut self, focused: Option<NodeId>) -> bool {
        self.escape_held = false;
        self.close(focused)
    }

    pub(super) fn close(&mut self, id: Option<NodeId>) -> bool {
        self.cancel_press();
        let Some(id) = id else { return false };
        if self.overlays.top_node() == Some(id) {
            self.overlays.pop();
            self.popup = None;
        }
        let Some(mount) = self.mounts.get_mut(&id) else {
            return false;
        };
        let open = mount.model.open_menu().is_some();
        if open {
            mount.model.close();
        }
        open
    }

    /// Recompute the popup from this frame's clipped trigger hit. A popup
    /// floats over the completed scene, outside its anchor's scroll clips.
    pub(super) fn paint_popup(
        &mut self,
        scene: &mut Scene,
        hits: &mut Vec<HitTestEntry>,
        metrics: &paint::Metrics<'_>,
        focused: Option<NodeId>,
        backdrop: crate::types::Color,
        tree: &mikui_runtime::AppTree,
    ) -> bool {
        let Some(id) = focused else { return false };
        let Some(mount) = self.mounts.get_mut(&id) else {
            return false;
        };
        let model = &mut mount.model;
        let Some(menu) = model.open_menu() else {
            return false;
        };
        let viewport = Rect::new(Point::new(0.0, 0.0), scene.viewport);
        let anchor = hits.iter().find(|hit| hit.node == id).and_then(|hit| {
            let trigger = metrics.triggers(model, hit.rect).nth(menu)?;
            let visible = trigger
                .intersect(hit.clip_rect.unwrap_or(viewport))
                .intersect(viewport);
            trigger_visible(hit, visible).then_some(trigger)
        });
        let Some(popup) = anchor.and_then(|anchor| {
            paint::render_popup(
                scene,
                metrics,
                id,
                model,
                anchor,
                self.popup.as_ref(),
                backdrop,
                tree.get(id),
            )
        }) else {
            self.close(Some(id));
            return true;
        };
        // The trigger strip and all rows share the Custom node's single tab stop.
        let rect = crate::input_router::to_core_rect(popup.rect);
        if self.overlays.top_node() == Some(id) {
            self.overlays.set_top_rect(rect);
        } else {
            self.overlays.push(OverlayEntry {
                node: id,
                rect,
                owned: vec![id],
                dismiss: DismissOn::popover(),
                modal: false,
                trigger: Some(id),
            });
        }
        hits.push(popup.blocker());
        self.popup = Some(popup);
        false
    }
}

#[cfg(test)]
impl Menubars {
    pub(super) fn measure_popup(&self) -> Vec<(String, crate::Rect)> {
        self.popup
            .as_ref()
            .map(paint::Popup::measure)
            .unwrap_or_default()
    }
}

impl WgpuApp {
    // A type-specific renderer takes responsibility for its own interaction.
    pub(super) fn owns_menubars(&self) -> bool {
        self.registry()
            .is_some_and(|registry| !registry.has_renderer_for(menubar::TYPE_NAME))
    }

    pub(super) fn over_menubar(&self, point: Point) -> bool {
        self.menubar_hit(point).is_some()
    }

    fn menubar_hit(&self, point: Point) -> Option<Hit> {
        if !self.owns_menubars() {
            return None;
        }
        let entry = hit_entry(&self.hit_tests, point)?;
        let id = entry.node;
        if let Some(popup) = self
            .menubars
            .popup
            .as_ref()
            .filter(|p| p.node == id && p.contains(point))
        {
            return Some(Hit {
                node: id,
                target: popup.item_at(point).map_or(Target::Surface, Target::Item),
            });
        }
        let core = self.core.as_ref()?.borrow();
        let props = paint::props(core.tree(), id)?;
        let model = menubar::model(props);
        let metrics = paint::Metrics {
            theme: &self.theme,
            text_system: self.text_system.as_ref(),
            font: self.text_field_font_id(),
        };
        let target = metrics
            .triggers(&model, entry.rect)
            .position(|rect| rect_contains(rect, point))
            .map_or(Target::Surface, Target::Trigger);
        Some(Hit { node: id, target })
    }

    pub(super) fn dismiss_menubar_outside(&mut self, point: Point) -> bool {
        let overlays = &self.menubars.overlays;
        !overlays.is_empty()
            && overlays.outside_press_dismisses(
                mikui_core::geometry::Point::new(point.x, point.y),
                hit_entry(&self.hit_tests, point).map(|hit| hit.node),
            )
            && self.menubars.close(self.interaction.focused_node)
    }

    pub(super) fn route_menubar_press(&mut self, point: Point) -> Option<bool> {
        self.menubars.press = None;
        let hit = self.menubar_hit(point)?;
        let core = self.core.as_ref()?.borrow();
        self.menubars.model(core.tree(), hit.node)?;
        drop(core);
        self.pointer.cancel();
        self.last_press = None;
        self.menubars.press = Some(Press::Armed(hit));
        Some(self.update_armed_node())
    }

    pub(super) fn route_menubar_release(&mut self, point: Point) -> Option<bool> {
        let hit = self.menubar_hit(point);
        let press = self.menubars.press.take();
        if press.is_none() && hit.is_none() {
            return None;
        }
        self.pointer.cancel();
        let armed_changed = self.update_armed_node();
        let (Some(Press::Armed(armed)), Some(hit)) = (press, hit) else {
            return Some(armed_changed);
        };
        if armed != hit {
            return Some(armed_changed);
        }
        let core = self.core.as_ref()?.borrow();
        let Some(mount) = self.menubars.mounts.get_mut(&hit.node).filter(|mount| {
            paint::props(core.tree(), hit.node) == Some(&mount.props)
                && !core
                    .tree()
                    .is_hidden_at_viewport(hit.node, self.scene.viewport.width)
        }) else {
            return Some(armed_changed);
        };
        let model = &mut mount.model;
        let (changed, selected) = match hit.target {
            Target::Trigger(menu) => (model.press_trigger(menu), None),
            Target::Item(selection) => {
                let selected = model.press_item(selection);
                (selected.is_some(), selected)
            }
            Target::Surface => (false, None),
        };
        drop(core);
        if changed {
            self.close_open_context_menus_elsewhere(Some(hit.node));
            self.set_focused_node(Some(hit.node));
            self.handle_text_field_focus_click(None);
            if let Some(selection) = selected {
                self.fire_menubar_selection(hit.node, selection);
            }
        }
        Some(changed || armed_changed)
    }

    pub(super) fn hover_menubar(&mut self, point: Point) -> bool {
        let Some(id) = self.menubars.popup.as_ref().map(|popup| popup.node) else {
            return false;
        };
        if self.over_toast() {
            return false;
        }
        let Some(hit) = self.menubar_hit(point).filter(|hit| hit.node == id) else {
            return false;
        };
        let Some(core) = &self.core else { return false };
        let core = core.borrow();
        let Some(model) = self.menubars.model(core.tree(), id) else {
            return false;
        };
        let before = model.focus_target();
        let switched = match hit.target {
            Target::Trigger(menu) => model.hover_trigger(menu),
            Target::Item(selection) => {
                model.focus_item(selection);
                false
            }
            Target::Surface => false,
        };
        let changed = before != model.focus_target();
        if switched {
            self.menubars.cancel_press();
        }
        changed
    }

    #[cfg(winit_shell)]
    /// Handle popup keys and Escape before ordinary window shortcuts.
    /// Focus loss also has to reach the other retained input owners.
    pub(super) fn route_menubar_event(&mut self, event: &WindowEvent) -> bool {
        let (consumed, changed) = match event {
            WindowEvent::Focused(false) => (
                false,
                self.menubars
                    .lose_window_focus(self.interaction.focused_node)
                    | self.dismiss_context_popup(),
            ),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                let Some(changed) = self.route_overlay_key(
                    event.physical_key,
                    event.state == ElementState::Pressed,
                    event.repeat,
                    *is_synthetic,
                ) else {
                    return false;
                };
                (true, changed)
            }
            _ => return false,
        };
        if changed {
            self.rebuild_scene_from_tree();
            self.request_redraw();
        }
        consumed
    }

    /// Keep popup and window dismissal in one routing decision. A consumed
    /// key can leave the scene unchanged and still block the next owner.
    pub(super) fn route_overlay_key(
        &mut self,
        code: PhysicalKey,
        pressed: bool,
        repeat: bool,
        synthetic: bool,
    ) -> Option<bool> {
        if code != PhysicalKey::Code(KeyCode::Escape) {
            if pressed
                && !synthetic
                && code == PhysicalKey::Code(KeyCode::Tab)
                && self.tab_from_rich_menu()
            {
                // The ordinary Tab route moves the focus; the menu is gone.
                self.rebuild_scene_from_tree();
                return None;
            }
            if pressed && !synthetic && self.context_popup.is_some() {
                return Some(self.apply_focused_context_menu_key(code, repeat));
            }
            return self.route_menubar_key(code, pressed, repeat, synthetic);
        }
        // Keep ownership through key-up even if focus or modifiers change.
        // One press can cancel a Toast gesture, close a popup or dismiss
        // the drawer, but must never reach the next layer on repeat.
        if !pressed {
            return std::mem::take(&mut self.menubars.escape_held).then_some(false);
        }
        if self.menubars.escape_held || repeat || synthetic {
            return Some(false);
        }
        self.menubars.escape_held = true;
        if self.cancel_toast_on_escape() {
            return Some(true);
        }
        let changed = self
            .route_menubar_key(code, pressed, repeat, synthetic)
            .unwrap_or_else(|| self.apply_escape_press());
        Some(changed)
    }

    /// A focused bar owns one host tab stop. Its shared model supplies the
    /// roving focus inside that stop and returns Tab to normal traversal.
    fn route_menubar_key(
        &mut self,
        code: PhysicalKey,
        pressed: bool,
        repeat: bool,
        synthetic: bool,
    ) -> Option<bool> {
        if !pressed || synthetic || !self.owns_menubars() {
            return None;
        }
        let key = match code {
            PhysicalKey::Code(KeyCode::ArrowLeft) => Key::Left,
            PhysicalKey::Code(KeyCode::ArrowRight) => Key::Right,
            PhysicalKey::Code(KeyCode::ArrowUp) => Key::Up,
            PhysicalKey::Code(KeyCode::ArrowDown) => Key::Down,
            PhysicalKey::Code(KeyCode::Home) => Key::Home,
            PhysicalKey::Code(KeyCode::End) => Key::End,
            PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter) => Key::Enter,
            PhysicalKey::Code(KeyCode::Space) => Key::Space,
            PhysicalKey::Code(KeyCode::Escape) => Key::Escape,
            PhysicalKey::Code(KeyCode::Tab) => Key::Tab,
            _ => return None,
        };
        let id = self.interaction.focused_node?;
        if key == Key::Escape && self.menubars.overlays.escape_target() != Some(id) {
            return None;
        }
        if self.ctrl_held || self.cmd_held || self.alt_held {
            // The popup consumes modified Escape without changing focus.
            // Returning None here would dismiss the drawer underneath it.
            return (key == Key::Escape).then_some(false);
        }
        let core = self.core.as_ref()?.borrow();
        let before = self.menubars.model(core.tree(), id)?.focus_target()?;
        if core
            .tree()
            .is_hidden_at_viewport(id, self.scene.viewport.width)
            || !mikui_core::components::alert_dialog::open_trigger_ids(core.tree()).is_empty()
        {
            return None;
        }
        if repeat && key.is_activation() {
            return Some(false);
        }
        // An activation after scrolling onto disabled rows can reveal the
        // previous focus, but must never dispatch a command hidden from view.
        let mut popup = self
            .menubars
            .popup
            .as_mut()
            .filter(|popup| popup.node == id);
        if key.is_activation() && popup.as_mut().is_some_and(|popup| popup.reveal(before)) {
            self.menubars.cancel_press();
            return Some(true);
        }
        let model = &mut self.menubars.mounts.get_mut(&id)?.model;
        let result = model.key_down(&key);
        let after = model.focus_target();
        let revealed = popup
            .zip(after)
            .is_some_and(|(popup, focus)| popup.reveal(focus));
        let changed = revealed || after != Some(before);
        drop(core);
        if result == MenubarKeyResult::Ignored {
            return None;
        }
        if changed {
            self.menubars.cancel_press();
        }
        match result {
            MenubarKeyResult::Tab => Some(self.apply_tab_press(self.shift_held) || changed),
            MenubarKeyResult::Selected(selection) => {
                self.fire_menubar_selection(id, selection);
                Some(true)
            }
            _ => Some(changed),
        }
    }

    fn fire_menubar_selection(&mut self, id: NodeId, selection: MenubarSelection) {
        let Some(core) = &self.core else { return };
        let (action, local) = {
            let core = core.borrow();
            let tree = core.tree();
            let Some(action) = menubar::action(tree, id, selection) else {
                return;
            };
            (action, tree.actions().get(action).cloned())
        };
        // Local callbacks may edit or remove the bar. Only a remote hook
        // needs the mutable tree supplied by AppTree::fire_action.
        let ctx = if let Some(local) = local {
            let Ok(mut handler) = local.try_borrow_mut() else {
                return;
            };
            let mut ctx = RuntimeCtx::default();
            handler(&mut ctx);
            ctx
        } else {
            core.borrow_mut().tree_mut().fire_action(action)
        };
        self.finish_local_action(ctx);
    }
}

#[cfg(any(
    all(target_os = "macos", feature = "appkit-host"),
    all(target_os = "windows", feature = "windows-accessibility"),
    all(target_os = "linux", feature = "linux-accessibility"),
    all(test, not(target_arch = "wasm32"))
))]
pub(super) mod accessibility;

#[cfg(test)]
#[cfg(winit_shell)]
mod tests;
