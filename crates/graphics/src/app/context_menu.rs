//! Context menus in a native window. The one with `items` keeps its state in
//! the tree. The one with `entries` is the canvas's own menu, run by the
//! shared [`Dropdowns`]; `context_popup` says that either is open.

use super::{LeftPress, WgpuApp};
use crate::platform::{KeyCode, PhysicalKey};
use crate::{
    dropdowns::Dropdowns,
    pointer::hit_test,
    scroll::WheelDelta,
    types::{CornerRadii, Point, Rect, Scene},
    walker::{menubar as panel, text_smoothing, trigger_visible, HitTestEntry, NodeLayout},
};
use mikui_core::components::context_menu as menu;
use mikui_runtime::{AppTree, Node, NodeId, NodeKind};

/// The mouse, for the menu's press owner. A window has one.
const MOUSE: i32 = 0;

/// Whether this is a trigger of a menu with `entries`.
pub(super) fn is_rich(tree: &AppTree, id: NodeId) -> bool {
    matches!(
        tree.get(id).map(|node| &node.kind),
        Some(NodeKind::Custom { type_name, .. }) if type_name == menu::RICH_CONTEXT_TRIGGER
    )
}

/// The node of the panel of a menu with `items`: the one after its trigger.
fn panel_node(tree: &AppTree, trigger: NodeId) -> Option<&Node> {
    let wrapper = tree.get(tree.get(trigger)?.parent?)?;
    tree.get(*wrapper.children.get(1)?)
}

/// Whether a menu with `entries` can open on this trigger.
pub(super) fn rich_enabled(tree: &AppTree, id: NodeId) -> bool {
    is_rich(tree, id)
        && !tree.inherits_disabled(id)
        && tree.get(id).is_some_and(|node| {
            !node.resolved.hidden
                && matches!(&node.kind, NodeKind::Custom { props, .. } if props["disabled"] != true)
        })
}

/// Only the anchor and last painted geometry are host state. The tree
/// remains the sole owner of the list, selection and actions.
pub(super) struct Popup {
    pub(super) trigger: NodeId,
    pointer: Option<Point>,
    pub(super) panel: Option<panel::Popup>,
    armed: Option<NodeId>,
}

#[cfg(test)]
impl Popup {
    pub(super) fn measure(&self) -> Vec<(String, Rect)> {
        self.panel
            .as_ref()
            .map(panel::Popup::measure)
            .unwrap_or_default()
    }
}

#[allow(clippy::too_many_arguments)] // One pass's shared state.
pub(super) fn paint(
    popup: &mut Option<Popup>,
    rich: &mut Dropdowns,
    tree: &mut AppTree,
    scene: &mut Scene,
    hits: &mut Vec<HitTestEntry>,
    layouts: &[NodeLayout],
    metrics: &panel::Metrics<'_>,
    focus: Option<NodeId>,
    backdrop: crate::types::Color,
) {
    let Some(state) = popup else { return };
    let id = state.trigger;
    let viewport = Rect::new(Point::new(0., 0.), scene.viewport);
    let anchor = hits
        .iter()
        .find(|h| h.node == id && !h.disabled)
        .and_then(|hit| {
            let visible = hit
                .rect
                .intersect(hit.clip_rect.unwrap_or(viewport))
                .intersect(viewport);
            trigger_visible(hit, visible).then_some(
                state
                    .pointer
                    .unwrap_or_else(|| Point::new(visible.origin.x, visible.height_end())),
            )
        });
    if rich.is_open_on(id) {
        let shown = anchor.is_some()
            && focus == Some(id)
            && rich_enabled(tree, id)
            && mikui_core::components::alert_dialog::open_trigger_ids(tree).is_empty();
        let from = scene.primitives.len();
        if shown {
            rich.sync_contexts(tree);
            let part = text_smoothing::open(scene, tree.get(id));
            rich.paint(scene, metrics.theme, layouts, hits);
            text_smoothing::close(scene, part);
        }
        let Some(open) = rich.open_context_menu(id).filter(|_| shown) else {
            rich.close();
            *popup = None;
            return;
        };
        crate::theme::resolve_border_tokens_native(scene, from, metrics.theme, backdrop);
        // What the panels cover takes no hover and no press.
        let child = open.child.map(|(_, _, panel)| panel);
        for panel in [Some(open.root), child].into_iter().flatten() {
            hits.push(HitTestEntry {
                node: id,
                rect: panel.rect,
                action: None,
                disabled: true,
                corner_radii: CornerRadii::all(metrics.theme.tokens.spacing.radius_card),
                clip_rect: None,
                rounded_clip: None,
                value_rect: None,
                transform: None,
            });
        }
        return;
    }
    let painted = anchor
        .filter(|_| {
            focus == Some(id)
                && menu::is_context_menu_open(tree, id)
                && mikui_core::components::alert_dialog::open_trigger_ids(tree).is_empty()
        })
        .and_then(|point| {
            let model = menu::model(tree, id)?;
            panel::render_commands(
                scene,
                metrics,
                id,
                panel::Commands::Context(&model, point),
                state.panel.as_ref(),
                backdrop,
                panel_node(tree, id),
            )
        });
    if let Some(panel) = painted {
        hits.push(panel.blocker());
        state.panel = Some(panel);
    } else {
        menu::close_context_menu(tree, id);
        *popup = None;
    }
}

impl WgpuApp {
    pub(super) fn cancel_context_press(&mut self) {
        self.rich_menus.cancel_press(MOUSE);
        if let Some(state) = &mut self.context_popup {
            state.armed = None;
        }
    }

    pub(super) fn dismiss_context_popup(&mut self) -> bool {
        let Some(popup) = self.context_popup.take() else {
            return false;
        };
        self.rich_menus.cancel_press(MOUSE);
        if self.rich_menus.close() {
            self.tree_repaint = true;
        }
        if let Some(core) = &self.core {
            menu::close_context_menu(core.borrow_mut().tree_mut(), popup.trigger);
        }
        true
    }

    pub(super) fn context_available(&self) -> bool {
        self.left_press == LeftPress::Idle
            && self.resizable_input.press.is_none()
            && self.pointer.armed().is_none()
            && !self.toasts.holding_mouse()
            && !self.has_open_alert_dialog()
    }

    pub(super) fn handle_secondary_press(&mut self, cursor: Point) -> bool {
        // The retained Combobox paints after the page hit list is built.
        if !self.context_available()
            || self.context_panel_at(cursor).is_some()
            || self.rich_menus.contains(cursor)
            || self.comboboxes.overlay.top_rect().is_some_and(|rect| {
                rect.contains(mikui_core::geometry::Point::new(cursor.x, cursor.y))
            })
        {
            return false;
        }
        let mut closed = self.dismiss_context_popup();
        if let Some(member) = self.member_at(cursor) {
            self.note_focus_input(Some(Some(member)));
            self.secondary_press_member(member);
            closed = true;
        }
        let Some(hit) = hit_test(&self.hit_tests, cursor) else {
            return closed;
        };
        self.invoke_context_popup(hit.node, Some(cursor)) || closed
    }

    /// Open the menu with `entries` of this trigger at `point`, or by `key`.
    fn open_rich_menu(&mut self, id: NodeId, point: Option<Point>, key: &str) -> bool {
        if self.context_popup.is_some() || !self.context_available() {
            return false;
        }
        let Some(core) = self.core.clone() else {
            return false;
        };
        {
            let core = core.borrow();
            let tree = core.tree();
            if !self.sidebar_allows(tree, id)
                || !self.overlay_allows(tree, id)
                || tree.is_hidden_at_viewport(id, self.scene.viewport.width)
                || !rich_enabled(tree, id)
            {
                return false;
            }
        }
        self.close_all_open_context_menus();
        // The focus first: moving it closes an open menu.
        self.handle_text_field_focus_click(None);
        self.sync_focused_node_on_click(Some(id));
        self.rich_menus.sync_contexts(core.borrow().tree());
        match point {
            Some(point) => self.rich_menus.open_context(id, point),
            None => self.rich_menus.key(Some(id), key, false),
        };
        if !self.rich_menus.is_open_on(id) {
            return false;
        }
        self.context_popup = Some(Popup {
            trigger: id,
            pointer: point,
            panel: None,
            armed: None,
        });
        self.tree_repaint = true;
        true
    }

    /// The trigger of the open menu with `entries`.
    pub(super) fn open_rich_trigger(&self) -> Option<NodeId> {
        let id = self.context_popup.as_ref()?.trigger;
        self.rich_menus.is_open_on(id).then_some(id)
    }

    /// After input to the menu with `entries`: repaint it or let it go, then
    /// run the command it chose. A command may remove the menu itself.
    fn settle_rich_menu(&mut self, id: NodeId) {
        self.tree_repaint = true;
        let command = self.rich_menus.take_context_command();
        if !self.rich_menus.is_open_on(id) {
            self.dismiss_context_popup();
        }
        let action = command.and_then(|(id, index)| {
            menu::rich_action(self.core.as_ref()?.borrow().tree(), id, index)
        });
        if let Some(action) = action {
            self.fire_action_id(action);
        }
    }

    /// Before input to the open menu with `entries`: a view may have changed
    /// them since the last frame. Returns whether it had.
    fn sync_rich_menu(&mut self) -> bool {
        let changed = self
            .core
            .as_ref()
            .is_some_and(|core| self.rich_menus.sync_open(core.borrow().tree()));
        self.tree_repaint |= changed;
        changed
    }

    /// A key on a focused trigger of a menu with `entries`, open or not.
    pub(super) fn rich_menu_key(&mut self, id: NodeId, code: PhysicalKey, repeat: bool) -> bool {
        let PhysicalKey::Code(code) = code else {
            return false;
        };
        let key = match code {
            KeyCode::ContextMenu if !self.shift_held => "ContextMenu",
            KeyCode::F10 if self.shift_held => "ContextMenu",
            KeyCode::Enter | KeyCode::NumpadEnter => "Enter",
            KeyCode::Space => " ",
            KeyCode::ArrowUp => "ArrowUp",
            KeyCode::ArrowDown => "ArrowDown",
            KeyCode::ArrowLeft => "ArrowLeft",
            KeyCode::ArrowRight => "ArrowRight",
            KeyCode::Home => "Home",
            KeyCode::End => "End",
            _ => return false,
        };
        self.sync_rich_menu();
        if self.open_rich_trigger() != Some(id) {
            let opens = matches!(key, "ContextMenu" | "Enter" | " " | "ArrowUp" | "ArrowDown");
            return opens && !repeat && self.open_rich_menu(id, None, key);
        }
        if self.left_press == LeftPress::Active || self.has_open_alert_dialog() {
            return false;
        }
        let handled = self.rich_menus.key(Some(id), key, repeat);
        if handled {
            self.settle_rich_menu(id);
        }
        handled
    }

    /// Escape in an open submenu closes only that.
    pub(super) fn escape_rich_submenu(&mut self) -> bool {
        self.sync_rich_menu();
        let Some(id) = self.open_rich_trigger() else {
            return false;
        };
        if !self.rich_menus.submenu_open() {
            return false;
        }
        self.rich_menus.cancel_press(MOUSE);
        self.rich_menus.key(Some(id), "Escape", false);
        self.settle_rich_menu(id);
        true
    }

    /// Tab closes the menu with `entries` and moves on, as on the canvas.
    pub(super) fn tab_from_rich_menu(&mut self) -> bool {
        self.open_rich_trigger().is_some() && self.dismiss_context_popup()
    }

    /// Highlight a row of the open menu with `entries`, or of its submenu
    /// `owner`; with `press`, choose it.
    #[allow(dead_code)] // Called where an accessibility host is compiled.
    pub(super) fn choose_rich_row(
        &mut self,
        id: NodeId,
        owner: Option<usize>,
        index: usize,
        press: bool,
    ) -> bool {
        // A row that was named before the entries changed is not chosen.
        if self.sync_rich_menu()
            || self.open_rich_trigger() != Some(id)
            || !self.rich_menus.choose(owner, index, press)
        {
            return false;
        }
        self.settle_rich_menu(id);
        true
    }

    pub(super) fn invoke_context_popup(&mut self, id: NodeId, point: Option<Point>) -> bool {
        let rich = self
            .core
            .as_ref()
            .is_some_and(|core| is_rich(core.borrow().tree(), id));
        if rich {
            return self.open_rich_menu(id, point, "ContextMenu");
        }
        if self.context_popup.is_some() || !self.context_available() {
            return false;
        }
        let Some(core) = self.core.clone() else {
            return false;
        };
        {
            let core = core.borrow();
            let tree = core.tree();
            if !self.sidebar_allows(tree, id)
                || tree.is_hidden_at_viewport(id, self.scene.viewport.width)
                || !menu::enabled(tree, id)
            {
                return false;
            }
        }
        self.close_all_open_context_menus();
        if !menu::open_floating(core.borrow_mut().tree_mut(), id, point.is_some()) {
            return false;
        }
        self.handle_text_field_focus_click(None);
        self.sync_focused_node_on_click(Some(id));
        self.context_popup = Some(Popup {
            trigger: id,
            pointer: point,
            panel: None,
            armed: None,
        });
        true
    }

    pub(super) fn context_panel_at(&self, point: Point) -> Option<&panel::Popup> {
        self.context_popup
            .as_ref()?
            .panel
            .as_ref()
            .filter(|panel| panel.contains(point))
    }

    fn context_row(&self, point: Point) -> Option<NodeId> {
        let panel = self.context_panel_at(point)?;
        let core = self.core.as_ref()?.borrow();
        let tree = core.tree();
        let item = *menu::item_ids(tree, panel.node).get(panel.item_at(point)?.item)?;
        menu::can_select(tree, panel.node, item).then_some(item)
    }

    pub(super) fn hover_context_row(&mut self, point: Point) -> bool {
        if self.over_toast() {
            return false;
        }
        if self.open_rich_trigger().is_some() {
            let changed = self.rich_menus.pointer_move(point);
            self.tree_repaint |= changed;
            return changed;
        }
        let Some(item) = self.context_row(point) else {
            return false;
        };
        let trigger = self.context_popup.as_ref().unwrap().trigger;
        menu::set_highlighted(
            self.core.as_ref().unwrap().borrow_mut().tree_mut(),
            trigger,
            item,
        )
    }

    pub(super) fn press_context_row(&mut self, point: Point) -> Option<bool> {
        self.sync_rich_menu();
        if self.open_rich_trigger().is_some() && self.rich_menus.contains(point) {
            self.rich_menus.pointer_down(point, MOUSE, None);
            self.tree_repaint = true;
            return Some(true);
        }
        self.context_panel_at(point)?;
        let row = self.context_row(point);
        self.context_popup.as_mut()?.armed = row;
        Some(self.hover_context_row(point))
    }

    pub(super) fn release_context_row(&mut self, point: Point) -> Option<bool> {
        self.sync_rich_menu();
        if let Some(id) = self.open_rich_trigger() {
            let pressed = self.rich_menus.pointer_up(point, MOUSE);
            if pressed {
                self.settle_rich_menu(id);
            }
            return Some(pressed);
        }
        let state = self.context_popup.as_mut()?;
        let id = state.trigger;
        let Some(item) = state.armed.take() else {
            return Some(false);
        };
        if self.context_row(point) != Some(item) {
            return Some(false);
        }
        menu::set_highlighted(self.core.as_ref()?.borrow_mut().tree_mut(), id, item);
        Some(self.confirm_context_row(id))
    }

    pub(super) fn confirm_context_row(&mut self, id: NodeId) -> bool {
        let Some(core) = self.core.clone() else {
            return false;
        };
        let action = {
            let core = core.borrow();
            let tree = core.tree();
            if self.interaction.focused_node != Some(id)
                || tree.is_hidden_at_viewport(id, self.scene.viewport.width)
                || !self.sidebar_allows(tree, id)
                || menu::highlighted_item_id(tree, id).is_none()
            {
                return false;
            }
            menu::confirm_highlighted(tree, id).flatten()
        };
        self.dismiss_context_popup();
        if let Some(action) = action {
            self.fire_action_id(action);
        }
        true
    }

    pub(super) fn context_popup_key(&mut self, code: PhysicalKey, repeat: bool) -> bool {
        if self.left_press == LeftPress::Active || self.has_open_alert_dialog() {
            return false;
        }
        let Some(state) = &mut self.context_popup else {
            return false;
        };
        let id = state.trigger;
        let Some(core) = self.core.clone() else {
            return false;
        };
        match code {
            PhysicalKey::Code(KeyCode::ArrowDown | KeyCode::ArrowUp) => {
                let delta = if code == PhysicalKey::Code(KeyCode::ArrowDown) {
                    1
                } else {
                    -1
                };
                state.armed = None;
                let changed = menu::move_highlight(core.borrow_mut().tree_mut(), id, delta);
                if changed {
                    // Recompute the visible range around the new selection.
                    state.panel = None;
                }
                changed
            }
            PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space)
                if !repeat =>
            {
                self.confirm_context_row(id)
            }
            _ => false,
        }
    }

    pub(super) fn context_wheel(&mut self, point: Point, delta: WheelDelta) -> Option<bool> {
        // The page under the menu does not scroll.
        if self.open_rich_trigger().is_some() && self.rich_menus.contains(point) {
            return Some(false);
        }
        let state = self.context_popup.as_mut()?;
        let popup = state.panel.as_mut().filter(|panel| panel.contains(point))?;
        let visible = popup.wheel(delta);
        if visible.start == popup.first {
            return Some(false);
        }
        state.armed = None;
        let mut core = self.core.as_ref()?.borrow_mut();
        let tree = core.tree_mut();
        let model = menu::model(tree, state.trigger)?;
        if let Some(index) = model.selected_index().filter(|i| !visible.contains(i)) {
            if let Some(next) = visible
                .filter(|&i| !model.is_item_disabled(i))
                .min_by_key(|i| i.abs_diff(index))
            {
                let item = menu::item_ids(tree, state.trigger)[next];
                menu::set_highlighted(tree, state.trigger, item);
            } else {
                // A command scrolled out of view must not remain actionable.
                menu::focus_surface(tree, state.trigger);
            }
        }
        Some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Size, WgpuRendererRegistry};
    use mikui_core::components::{Button, Combobox, ContextMenu, Mikui};
    use std::{cell::RefCell, rc::Rc, time::Instant};

    fn fixture() -> (WgpuApp, NodeId, Rc<RefCell<Vec<usize>>>) {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let log = calls.clone();
        let core = Mikui::new()
            .child(
                ContextMenu::new("Commands")
                    .item_disabled("Cut")
                    .item("Copy")
                    .item_disabled("Paste")
                    .item("Copy")
                    .on_select(move |i| log.borrow_mut().push(i)),
            )
            .child(Button::new("Outside").on_press(|| {}));
        let id = core
            .tree()
            .nodes()
            .find(|node| menu::trigger_for(core.tree(), node.id) == Some(node.id))
            .unwrap()
            .id;
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.resize_scene_viewport(Size::new(500., 350.));
        (app, id, calls)
    }

    fn panel(app: &WgpuApp) -> &panel::Popup {
        app.context_popup.as_ref().unwrap().panel.as_ref().unwrap()
    }

    #[test]
    fn combobox_results_block_secondary_presses_on_the_trigger_below() {
        let core = Mikui::new()
            .child(Combobox::new("Fruit").item("Apple").item("Pear"))
            .child(ContextMenu::new("Document").item("Copy"));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.resize_scene_viewport(Size::new(500., 350.));
        let order = app.focus_order();
        app.apply_tab_press(false);
        assert!(app.open_combobox(order[0]));
        app.rebuild_scene_from_tree();
        let trigger = app.hit_tests.iter().find(|h| h.node == order[1]).unwrap();
        let popup = crate::input_router::from_core_rect(app.comboboxes.overlay.top_rect().unwrap());
        let overlap = trigger.rect.intersect(popup);
        assert!(overlap.size.width > 0. && overlap.size.height > 0.);
        let point = overlap.center();
        assert!(!app.handle_secondary_press(point));
        assert_eq!(app.focused_node, Some(order[0]));
        assert!(app.apply_escape_press());
        app.rebuild_scene_from_tree();
        assert!(app.handle_secondary_press(point));
        assert_eq!(app.focused_node, Some(order[1]));
    }

    #[test]
    fn a_command_can_remove_its_own_menu_during_dispatch() {
        let owner = Rc::new(RefCell::new(std::rc::Weak::<RefCell<Mikui>>::new()));
        let callback = Rc::clone(&owner);
        let core = Mikui::new().child(ContextMenu::new("Commands").item("Remove").on_select(
            move |_| {
                let core = callback.borrow().upgrade().unwrap();
                let mut core = core.borrow_mut();
                let tree = core.tree_mut();
                let wrapper = tree.get(tree.root()).unwrap().children[0];
                tree.remove_node(wrapper).unwrap();
            },
        ));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        *owner.borrow_mut() = Rc::downgrade(app.core().unwrap());
        app.resize_scene_viewport(Size::new(500., 350.));
        app.apply_tab_press(false);
        let id = app.focused_node.unwrap();
        assert!(app.invoke_context_popup(id, None));
        app.rebuild_scene_from_tree();
        assert!(app.context_popup_key(PhysicalKey::Code(KeyCode::Enter), false));
        assert!(app.context_popup.is_none());
        assert!(app.core().unwrap().borrow().tree().get(id).is_none());
        assert_eq!(Rc::strong_count(&owner), 1);
    }

    #[test]
    fn secondary_press_owns_only_its_command_and_keeps_layout_stable() {
        let (mut app, id, calls) = fixture();
        let trigger = app.hit_tests[0].rect.center();
        let outside = app.hit_tests[1].rect;
        app.handle_mouse_press(outside.center(), Instant::now());
        assert!(!app.handle_secondary_press(trigger));
        assert!(app.pointer.armed().is_some());
        app.handle_mouse_release(outside.center());
        assert!(app.handle_secondary_press(trigger));
        app.rebuild_scene_from_tree();
        assert_eq!(app.focused_node, Some(id));
        assert_eq!(app.hit_tests[1].rect, outside);
        let popup = panel(&app);
        assert_eq!(popup.rect.origin, Point::new(trigger.x + 2., trigger.y));
        let mut row = popup.rows.center();
        let height = popup.rows.size.height / 4.;
        row.y = popup.rows.origin.y + height / 2.;
        app.handle_mouse_press(row, Instant::now());
        app.handle_mouse_release(row);
        assert!(calls.borrow().is_empty());
        row.y += height;
        app.handle_mouse_press(row, Instant::now());
        app.handle_mouse_release(Point::new(row.x, row.y + 2. * height));
        assert!(calls.borrow().is_empty());
        app.handle_mouse_press(row, Instant::now());
        assert!(app.handle_mouse_release(row));
        assert_eq!(&*calls.borrow(), &[1]);
        assert!(app.context_popup.is_none());
        assert_eq!(app.focused_node, Some(id));
    }

    #[test]
    fn keyboard_context_invocation_skips_disabled_rows_and_reveals_clipped_commands() {
        let (mut app, id, calls) = fixture();
        app.resize_scene_viewport(Size::new(310., 88.));
        app.apply_tab_press(false);
        assert_eq!(app.focused_node, Some(id));
        let invoke = PhysicalKey::Code(KeyCode::F10);
        assert!(!app.apply_focused_context_menu_key(invoke, false));
        app.shift_held = true;
        assert!(app.apply_focused_context_menu_key(invoke, false));
        assert!(!app.apply_focused_context_menu_key(invoke, true));
        app.shift_held = false;
        app.rebuild_scene_from_tree();
        assert!(panel(&app).count < 4);
        assert!(app.apply_focused_context_menu_key(PhysicalKey::Code(KeyCode::ArrowDown), false));
        app.rebuild_scene_from_tree();
        assert_eq!(panel(&app).first + panel(&app).count, 4);
        let enter = PhysicalKey::Code(KeyCode::Enter);
        assert!(!app.apply_focused_context_menu_key(enter, true));
        assert!(app.apply_focused_context_menu_key(enter, false));
        assert_eq!(&*calls.borrow(), &[3]);
        assert!(app.apply_focused_context_menu_key(PhysicalKey::Code(KeyCode::ContextMenu), false));
        app.rebuild_scene_from_tree();
        assert!(app.apply_escape_press());
        assert_eq!(app.focused_node, Some(id));
        assert!(app.context_popup.is_none());
        assert_eq!(&*calls.borrow(), &[3]);
    }
}
