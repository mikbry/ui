use std::rc::Rc;

use mikui_runtime::reconcile::Facts;
use mikui_runtime::{
    ActionId, AppTree, ButtonVariant, ClassParseError, NodeId, NodeKind, StyleClass,
};
use serde_json::json;

use crate::geometry::{Point, Rect, Size};
use crate::headless::MenuList;
use crate::overlay::{place_anchored, Anchor, Side};

use super::{Button, Component, LowerToTree, LoweringRegistry};

mod entry;
pub use entry::{
    context_dropdown, context_submenu_rect, point_menu_rect, read_entries, reset_context_checks,
    select_context_entry, side_from_props, ContextEntry, ContextEntryKind,
};

pub const RICH_CONTEXT_TRIGGER: &str = "rich_context_menu_trigger";

/// A key [`apply_trigger_key`] applies to a focused `"context_menu_trigger"`
/// node. Deliberately narrower than [`super::command::CommandKey`] — a
/// trigger carries no text of its own, so there's nothing for `Insert`/
/// `Backspace`/caret-movement keys to apply to.
#[derive(Debug, Clone, Copy)]
pub enum ContextMenuKey {
    /// Opens a closed menu; on an already-open one, moves the highlight
    /// (mirrors how a real context menu's `Down` both opens *and*
    /// navigates depending on state, rather than needing two keys).
    Open,
    Close,
    Up,
    Down,
    /// Confirms the highlighted item, same shape as
    /// [`super::command::confirm_highlighted`]: the caller fires the
    /// returned action, then calls [`close_context_menu`] itself.
    Confirm,
}

pub use crate::headless::MenuListItem as ContextMenuItem;

/// Whether the menu is open, and its highlight, are its own state.
const TRIGGER: Facts = Facts {
    own_props: &["open", "highlighted"],
    ..Facts::NONE
};

/// The host keeps whether a rich menu is open.
const RICH_TRIGGER: Facts = Facts {
    action_props: &["actions.*"],
    ..Facts::NONE
};

const CONTENT: Facts = Facts {
    own_classes: &["hidden"],
    ..Facts::NONE
};

/// A labelled trigger and a flat list of actions. The trigger owns the open
/// state and highlight. Its sibling view owns the original button actions.
/// Floating hosts leave that view out of layout. The explicit tree API still
/// exposes it for hosts that walk the content themselves.
pub struct ContextMenu {
    trigger_label: String,
    items: Vec<ContextMenuItem>,
    rich: Vec<ContextEntry>,
    surface: Option<(u32, u32, String)>,
    popup_width: Option<u32>,
    side: Side,
    class: String,
    retired: mikui_runtime::tree::Retired,
    disabled: bool,
    on_select: Option<Rc<dyn Fn(usize)>>,
    origin: crate::origin::Origin,
}

impl ContextMenu {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(trigger_label: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            trigger_label: trigger_label.into(),
            items: Vec::new(),
            rich: Vec::new(),
            surface: None,
            popup_width: None,
            side: Side::Right,
            class: String::new(),
            retired: Default::default(),
            disabled: false,
            on_select: None,
        }
    }

    pub fn item(mut self, label: impl Into<String>) -> Self {
        self.items.push(ContextMenuItem::new(label));
        self
    }

    /// Disabled commands keep their construction index but cannot be selected.
    pub fn item_disabled(mut self, label: impl Into<String>) -> Self {
        self.items.push(ContextMenuItem::new(label).disabled());
        self
    }

    pub fn entries(mut self, entries: impl IntoIterator<Item = ContextEntry>) -> Self {
        self.rich.extend(entries);
        self
    }

    /// Use a context-menu surface with separate mouse and touch instructions.
    pub fn surface(mut self, width: u32, height: u32, touch_label: impl Into<String>) -> Self {
        self.surface = Some((width, height, touch_label.into()));
        self
    }

    pub fn popup_width(mut self, width: u32) -> Self {
        self.popup_width = Some(width.clamp(80, 512));
        self
    }

    pub fn side(mut self, side: Side) -> Self {
        self.side = side;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Fires with the activated item's construction-order index — same
    /// convention as [`super::Command::on_select`].
    pub fn on_select<F>(mut self, handler: F) -> Self
    where
        F: Fn(usize) + 'static,
    {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

impl Component for ContextMenu {}

impl LowerToTree for ContextMenu {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let tree = &mut *self.retired.scope(tree);
        let class = std::mem::take(&mut self.class);
        let trigger_label = std::mem::take(&mut self.trigger_label);
        let items = std::mem::take(&mut self.items);
        let disabled = self.disabled;
        let on_select = super::take_handler(tree, &mut self.on_select);

        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let wrapper_id = tree.push_view_unchecked(parent, style);

        if !self.rich.is_empty() {
            let side = match self.side {
                Side::Top => "top",
                Side::Right => "right",
                Side::Bottom => "bottom",
                Side::Left => "left",
            };
            let (width, height, touch) =
                self.surface
                    .take()
                    .unwrap_or((304, 171, trigger_label.clone()));
            let mut props = json!({
                "label": trigger_label, "touch_label": touch, "disabled": disabled,
                "entries": entry::write_entries(&self.rich), "side": side, "popup_width": self.popup_width,
                "width": width, "height": height,
                "a11y": {"role": "button", "name": trigger_label, "focusable": !disabled, "disabled": disabled},
            });
            let id = tree.push_custom(
                wrapper_id,
                RICH_CONTEXT_TRIGGER,
                props.clone(),
                "rich-context-menu-trigger shrink-0",
            )?;
            if let Some(handler) = on_select {
                let actions: Vec<_> = (0..self.rich.len())
                    .map(|index| {
                        let handler = handler.clone();
                        tree.register_node_action(id, move |ctx| {
                            handler(index);
                            ctx.mark_dirty();
                        })
                    })
                    .collect();
                props["actions"] = json!(actions);
                tree.set_custom_props(id, &props);
            }
            tree.set_facts(id, &RICH_TRIGGER);
            return Ok(wrapper_id);
        }

        let trigger_props = json!({
            "label": trigger_label,
            "open": false,
            "highlighted": 0,
            "disabled": disabled,
        });
        let trigger = tree.push_custom(wrapper_id, "context_menu_trigger", trigger_props, "")?;
        tree.set_facts(trigger, &TRIGGER);

        let content_style = StyleClass::from_str("hidden".to_string());
        let _ = content_style.parse()?;
        let content_id = tree.push_view_unchecked(wrapper_id, content_style);
        tree.set_facts(content_id, &CONTENT);
        for (index, item) in items.into_iter().enumerate() {
            let mut button = Button::new(item.label())
                .variant(ButtonVariant::Ghost)
                .disabled(item.is_disabled());
            if let Some(on_select) = on_select.clone().filter(|_| !item.is_disabled()) {
                button = button.on_press(move || on_select(index));
            }
            registry.lower_boxed(Box::new(button), tree, content_id)?;
        }

        Ok(wrapper_id)
    }
}

/// Action registered for the chosen command's top-level entry.
pub fn rich_action(tree: &AppTree, trigger: NodeId, index: usize) -> Option<ActionId> {
    let NodeKind::Custom { type_name, props } = &tree.get(trigger)?.kind else {
        return None;
    };
    if type_name != RICH_CONTEXT_TRIGGER || props["disabled"] == true {
        return None;
    }
    serde_json::from_value(props["actions"][index].clone()).ok()
}

struct TriggerState {
    open: bool,
    highlighted: Option<usize>,
    disabled: bool,
}

fn read_trigger_state(tree: &AppTree, id: NodeId) -> Option<TriggerState> {
    let node = tree.get(id)?;
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return None;
    };
    if type_name != "context_menu_trigger" {
        return None;
    }
    Some(TriggerState {
        open: props.get("open").and_then(|v| v.as_bool()).unwrap_or(false),
        highlighted: props
            .get("highlighted")
            .and_then(|v| v.as_u64())
            .map(|index| index as usize),
        disabled: props
            .get("disabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    })
}

/// Borrow only this trigger's own command list. Never walk into another
/// menu or resolve a command by label.
pub fn item_ids(tree: &AppTree, trigger_id: NodeId) -> &[NodeId] {
    content_id_of(tree, trigger_id)
        .and_then(|id| tree.get(id))
        .map_or(&[], |node| &node.children)
}

fn content_id_of(tree: &AppTree, trigger_id: NodeId) -> Option<NodeId> {
    let wrapper = tree.get(tree.get(trigger_id)?.parent?)?;
    let &[trigger, content] = wrapper.children.as_slice() else {
        return None;
    };
    (trigger == trigger_id && matches!(tree.get(content)?.kind, NodeKind::View(_)))
        .then_some(content)
}

fn button(tree: &AppTree, id: NodeId) -> Option<&mikui_runtime::ButtonProps> {
    let node = tree.get(id)?;
    match &node.kind {
        NodeKind::Button(props) if !node.resolved.hidden => Some(props),
        _ => None,
    }
}

/// Check the live owner before trusting cached layout or command hits.
pub fn enabled(tree: &AppTree, id: NodeId) -> bool {
    read_trigger_state(tree, id).is_some_and(|s| !s.disabled)
        && tree.get(id).is_some_and(|node| !node.resolved.hidden)
        && content_id_of(tree, id).is_some()
}

/// Project the live button list into the same navigation model used by
/// Dropdown. Keep even unavailable slots so callbacks retain their indices.
pub fn model(tree: &AppTree, id: NodeId) -> Option<MenuList> {
    let state = read_trigger_state(tree, id)?;
    if !enabled(tree, id) {
        return None;
    }
    let mut builder = MenuList::builder();
    for &item in item_ids(tree, id) {
        builder = match button(tree, item) {
            Some(row) if !row.disabled => builder.item(&row.label),
            Some(row) => builder.item_disabled(&row.label),
            None => builder.item_disabled(""),
        };
    }
    let mut menu = builder.build();
    if state.open {
        menu.clear_selection();
        if let Some(index) = state.highlighted.filter(|&i| !menu.is_item_disabled(i)) {
            menu.select_index(index);
        }
    }
    Some(menu)
}

/// Place the top of the surface at the invocation point. The shared
/// placer centers on the cross axis, so offset the virtual point by
/// half the height before flipping and clamping.
pub fn popup_rect(point: Point, size: Size, viewport: Size, gap: f32) -> Rect {
    place_anchored(
        Anchor::Point(Point::new(point.x, point.y + size.height / 2.0)),
        size,
        Side::Right,
        gap,
        viewport,
    )
}

fn write_trigger_props(
    tree: &mut AppTree,
    id: NodeId,
    open: bool,
    highlighted: Option<usize>,
) -> bool {
    let Some(node) = tree.get(id) else {
        return false;
    };
    let NodeKind::Custom { props, .. } = &node.kind else {
        return false;
    };
    let mut new_props = props.clone();
    new_props["open"] = json!(open);
    new_props["highlighted"] = json!(highlighted);
    tree.set_custom_props(id, &new_props)
}

/// Opens the in-flow content and highlights the first enabled command.
/// `false` if `trigger_id` isn't a `"context_menu_trigger"` node, is
/// disabled, or the menu is already open.
pub fn open_context_menu(tree: &mut AppTree, trigger_id: NodeId) -> bool {
    if !open_floating(tree, trigger_id, false) {
        return false;
    }
    if let Some(content) = content_id_of(tree, trigger_id) {
        let _ = tree.set_class(content, "");
    }
    true
}

/// Open without inserting the popup into the host layout. A secondary
/// pointer press focuses the surface, a keyboard invocation the first
/// enabled command.
pub fn open_floating(tree: &mut AppTree, id: NodeId, pointer: bool) -> bool {
    if is_context_menu_open(tree, id) {
        return false;
    }
    let Some(menu) = model(tree, id) else {
        return false;
    };
    write_trigger_props(
        tree,
        id,
        true,
        if pointer { None } else { menu.selected_index() },
    )
}

/// Closes `trigger_id`'s menu. `false` if it isn't a
/// `"context_menu_trigger"` node or is already closed — safe to call
/// unconditionally (e.g. on every outside click) without checking state
/// first.
pub fn close_context_menu(tree: &mut AppTree, trigger_id: NodeId) -> bool {
    let Some(state) = read_trigger_state(tree, trigger_id) else {
        return false;
    };
    if !state.open {
        return false;
    }
    let changed = write_trigger_props(tree, trigger_id, false, state.highlighted);
    if changed {
        if let Some(content_id) = content_id_of(tree, trigger_id) {
            let _ = tree.set_class(content_id, "hidden");
        }
    }
    changed
}

pub fn is_context_menu_open(tree: &AppTree, trigger_id: NodeId) -> bool {
    read_trigger_state(tree, trigger_id).is_some_and(|s| s.open)
}

/// Move the highlighted item by `delta` (`-1`/`+1`), wrapping among the
/// menu's items. No-op on a closed menu or one with no items.
pub fn move_highlight(tree: &mut AppTree, trigger_id: NodeId, delta: i32) -> bool {
    if !is_context_menu_open(tree, trigger_id) || delta == 0 {
        return false;
    }
    let Some(mut menu) = model(tree, trigger_id) else {
        return false;
    };
    let before = menu.selected_index();
    let enabled = menu
        .items()
        .iter()
        .filter(|item| !item.is_disabled())
        .count();
    if enabled == 0 {
        return false;
    }
    // Reduce large deltas before walking. Each enabled row is visited at most once.
    let steps = (delta.unsigned_abs() as usize - 1) % enabled + 1;
    for _ in 0..steps {
        if delta < 0 {
            menu.move_up();
        } else {
            menu.move_down();
        }
    }
    before != menu.selected_index()
        && write_trigger_props(tree, trigger_id, true, menu.selected_index())
}

/// Return logical focus to the surface without dismissing or reopening.
pub fn focus_surface(tree: &mut AppTree, id: NodeId) -> bool {
    read_trigger_state(tree, id).is_some_and(|state| state.open && state.highlighted.is_some())
        && write_trigger_props(tree, id, true, None)
}

/// Only a live, enabled command belonging to this open trigger can be targeted.
pub fn can_select(tree: &AppTree, trigger_id: NodeId, item_id: NodeId) -> bool {
    is_context_menu_open(tree, trigger_id)
        && enabled(tree, trigger_id)
        && button(tree, item_id).is_some_and(|row| !row.disabled)
        && tree.get(item_id).and_then(|item| item.parent) == content_id_of(tree, trigger_id)
}

pub fn set_highlighted(tree: &mut AppTree, trigger_id: NodeId, item_id: NodeId) -> bool {
    if !can_select(tree, trigger_id, item_id) {
        return false;
    }
    let Some(index) = item_ids(tree, trigger_id)
        .iter()
        .position(|&id| id == item_id)
    else {
        return false;
    };
    if read_trigger_state(tree, trigger_id).and_then(|s| s.highlighted) == Some(index) {
        return false;
    }
    write_trigger_props(tree, trigger_id, true, Some(index))
}

/// Resolve an enabled command against the current tree. The caller fires
/// the action and dismisses the menu.
pub fn confirm_highlighted(tree: &AppTree, trigger_id: NodeId) -> Option<Option<ActionId>> {
    read_trigger_state(tree, trigger_id)?;
    Some(highlighted_item_id(tree, trigger_id).and_then(|item| button(tree, item)?.on_press))
}

/// Given any node inside a `ContextMenu` (an item `Button`, the content
/// `View`, or the trigger leaf itself), returns the `"context_menu_
/// trigger"` node id — a fixed two-hop walk (item → content `View` →
/// wrapper → `children[0]`), not a tree-wide search, since `ContextMenu`'s
/// own `lower_to_tree` always builds this exact shape. Backends use this
/// right after firing an item's action, or on an outside click/press, to
/// find which menu (if any) to close.
pub fn trigger_for(tree: &AppTree, node: NodeId) -> Option<NodeId> {
    if read_trigger_state(tree, node).is_some() {
        return Some(node);
    }
    // `node` is either the content `View` itself (one hop from the
    // wrapper) or an item `Button` inside it (two hops) — try both
    // depths rather than assuming which one `node` is.
    let mut current = node;
    for _ in 0..2 {
        let parent = tree.get(current)?.parent?;
        if let Some(&first_child) = tree.get(parent)?.children.first() {
            if content_id_of(tree, first_child) == Some(current)
                && read_trigger_state(tree, first_child).is_some()
            {
                return Some(first_child);
            }
        }
        current = parent;
    }
    None
}

/// The `NodeId` of the item `Button` `trigger_id`'s own `highlighted`
/// index currently names, if any — see [`super::command::
/// highlighted_button_id`], the shared dispatcher every backend actually
/// calls; this is its `"context_menu_trigger"` arm. `None` while closed
/// (nothing to highlight while there's nothing visible) or empty.
pub fn highlighted_item_id(tree: &AppTree, trigger_id: NodeId) -> Option<NodeId> {
    let state = read_trigger_state(tree, trigger_id)?;
    if !state.open {
        return None;
    }
    let item = *item_ids(tree, trigger_id).get(state.highlighted?)?;
    can_select(tree, trigger_id, item).then_some(item)
}

/// Every currently-open `ContextMenu` trigger, anywhere in the tree — a
/// full scan, deliberately not something `WgpuApp`/`mikui-console` track
/// as a dedicated field the way [`super::command::highlighted_button_id`]'s
/// callers must (there's no `WalkCache`-staleness concern here: this is
/// read right before deciding whether to call [`close_context_menu`], not
/// painted from). Backends call this on a click/press that lands outside
/// every open menu's own trigger-plus-content area, closing whichever
/// come back — see each backend's own "outside click" input-handling
/// code for the full rule.
pub fn open_trigger_ids(tree: &AppTree) -> Vec<NodeId> {
    tree.nodes()
        .filter(|n| {
            matches!(&n.kind, NodeKind::Custom { type_name, props }
                if type_name == "context_menu_trigger"
                    && props.get("open").and_then(|v| v.as_bool()).unwrap_or(false))
        })
        .map(|n| n.id)
        .collect()
}

/// Native keystroke entry point (`mikui-graphics`/`mikui-console`). `None`
/// means `trigger_id` isn't (or is no longer) a `"context_menu_trigger"`
/// node; `Some(_)` carries whether anything changed. [`ContextMenuKey::
/// Confirm`] never closes the menu itself — see [`confirm_highlighted`]'s
/// own doc.
pub fn apply_trigger_key(tree: &mut AppTree, id: NodeId, key: ContextMenuKey) -> Option<bool> {
    let state = read_trigger_state(tree, id)?;
    if state.disabled {
        return Some(false);
    }
    Some(match key {
        ContextMenuKey::Open => {
            if state.open {
                move_highlight(tree, id, 1)
            } else {
                open_context_menu(tree, id)
            }
        }
        ContextMenuKey::Close => close_context_menu(tree, id),
        ContextMenuKey::Up => move_highlight(tree, id, -1),
        ContextMenuKey::Down => move_highlight(tree, id, 1),
        ContextMenuKey::Confirm => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;

    fn trigger_id(app: &Mikui) -> NodeId {
        let wrapper = app.tree().get(app.tree().root()).unwrap().children[0];
        app.tree().get(wrapper).unwrap().children[0]
    }

    #[test]
    fn floating_commands_keep_indices_and_skip_disabled_siblings() {
        let mut app = Mikui::new().child(
            ContextMenu::new("Menu")
                .item_disabled("Copy")
                .item("Copy")
                .item_disabled("Cut")
                .item("Paste")
                .on_select(|_| {}),
        );
        let id = trigger_id(&app);
        let rows = item_ids(app.tree(), id).to_vec();
        assert!(open_floating(app.tree_mut(), id, true));
        assert!(
            app.tree()
                .get(content_id_of(app.tree(), id).unwrap())
                .unwrap()
                .resolved
                .hidden
        );
        assert_eq!(highlighted_item_id(app.tree(), id), None);
        assert_eq!(confirm_highlighted(app.tree(), id), Some(None));
        assert!(!set_highlighted(app.tree_mut(), id, rows[0]));
        assert!(move_highlight(app.tree_mut(), id, -1));
        assert_eq!(highlighted_item_id(app.tree(), id), Some(rows[3]));
        assert!(move_highlight(app.tree_mut(), id, 1));
        assert_eq!(highlighted_item_id(app.tree(), id), Some(rows[1]));
        close_context_menu(app.tree_mut(), id);
        assert!(open_floating(app.tree_mut(), id, false));
        assert_eq!(highlighted_item_id(app.tree(), id), Some(rows[1]));
        assert!(confirm_highlighted(app.tree(), id).unwrap().is_some());
        app.tree_mut().set_class(rows[1], "hidden").unwrap();
        assert_eq!(confirm_highlighted(app.tree(), id), Some(None));
    }

    #[test]
    fn placement_flips_and_clamps_to_the_viewport() {
        let viewport = Size::new(200., 120.);
        let size = Size::new(80., 50.);
        assert_eq!(
            popup_rect(Point::new(20., 30.), size, viewport, 2.).origin,
            Point::new(22., 30.)
        );
        assert_eq!(
            popup_rect(Point::new(184., 98.), size, viewport, 2.).origin,
            Point::new(102., 70.)
        );
    }

    #[test]
    fn unavailable_commands_never_receive_focus() {
        let mut app = Mikui::new().child(ContextMenu::new("Menu").item_disabled("Copy"));
        let id = trigger_id(&app);
        assert!(open_floating(app.tree_mut(), id, false));
        assert!(!move_highlight(app.tree_mut(), id, 1));
        assert_eq!(highlighted_item_id(app.tree(), id), None);
    }

    #[test]
    fn lowers_a_trigger_leaf_and_a_hidden_content_view_with_one_button_per_item() {
        let app = Mikui::new().child(
            ContextMenu::new("Right click me")
                .item("Copy")
                .item("Paste"),
        );
        let wrapper = app.tree().get(app.tree().root()).unwrap().children[0];
        let wrapper_node = app.tree().get(wrapper).unwrap();
        assert_eq!(wrapper_node.children.len(), 2);
        assert!(matches!(
            app.tree().get(wrapper_node.children[0]).unwrap().kind,
            NodeKind::Custom { ref type_name, .. } if type_name == "context_menu_trigger"
        ));
        let content = wrapper_node.children[1];
        let content_node = app.tree().get(content).unwrap();
        assert!(content_node.resolved.hidden);
        assert_eq!(content_node.children.len(), 2);
    }

    #[test]
    fn open_shows_the_content_view_and_close_hides_it_again() {
        let mut app = Mikui::new().child(ContextMenu::new("Trigger").item("Copy"));
        let id = trigger_id(&app);
        assert!(open_context_menu(app.tree_mut(), id));
        assert!(is_context_menu_open(app.tree(), id));
        let content = content_id_of(app.tree(), id).unwrap();
        assert!(!app.tree().get(content).unwrap().resolved.hidden);

        assert!(close_context_menu(app.tree_mut(), id));
        assert!(!is_context_menu_open(app.tree(), id));
        assert!(app.tree().get(content).unwrap().resolved.hidden);
    }

    #[test]
    fn opening_an_already_open_menu_is_a_no_op() {
        let mut app = Mikui::new().child(ContextMenu::new("Trigger").item("Copy"));
        let id = trigger_id(&app);
        assert!(open_context_menu(app.tree_mut(), id));
        assert!(!open_context_menu(app.tree_mut(), id));
    }

    #[test]
    fn closing_an_already_closed_menu_is_a_no_op() {
        let mut app = Mikui::new().child(ContextMenu::new("Trigger").item("Copy"));
        let id = trigger_id(&app);
        assert!(!close_context_menu(app.tree_mut(), id));
    }

    #[test]
    fn move_highlight_is_a_no_op_while_closed() {
        let mut app = Mikui::new().child(ContextMenu::new("Trigger").item("Copy").item("Paste"));
        let id = trigger_id(&app);
        assert!(!move_highlight(app.tree_mut(), id, 1));
    }

    #[test]
    fn move_highlight_wraps_from_the_last_item_to_the_first() {
        let mut app = Mikui::new().child(ContextMenu::new("Trigger").item("Copy").item("Paste"));
        let id = trigger_id(&app);
        open_context_menu(app.tree_mut(), id);
        assert!(move_highlight(app.tree_mut(), id, 1));
        assert!(move_highlight(app.tree_mut(), id, 1));
        let props = {
            let node = app.tree().get(id).unwrap();
            let NodeKind::Custom { props, .. } = &node.kind else {
                panic!("expected Custom")
            };
            props.clone()
        };
        assert_eq!(props["highlighted"], json!(0));
    }

    #[test]
    fn set_highlighted_moves_to_the_given_items_own_position() {
        let mut app = Mikui::new().child(
            ContextMenu::new("Trigger")
                .item("Copy")
                .item("Paste")
                .item("Delete"),
        );
        let id = trigger_id(&app);
        open_context_menu(app.tree_mut(), id);
        let items = item_ids(app.tree(), id).to_vec();
        assert!(set_highlighted(app.tree_mut(), id, items[2]));
        let props = {
            let node = app.tree().get(id).unwrap();
            let NodeKind::Custom { props, .. } = &node.kind else {
                panic!("expected Custom")
            };
            props.clone()
        };
        assert_eq!(props["highlighted"], json!(2));
    }

    #[test]
    fn set_highlighted_is_a_no_op_while_closed() {
        let mut app = Mikui::new().child(ContextMenu::new("Trigger").item("Copy").item("Paste"));
        let id = trigger_id(&app);
        let items = item_ids(app.tree(), id).to_vec();
        assert!(!set_highlighted(app.tree_mut(), id, items[1]));
    }

    #[test]
    fn set_highlighted_rejects_a_node_that_is_not_one_of_this_menus_items() {
        let mut app = Mikui::new().child(ContextMenu::new("Trigger").item("Copy").item("Paste"));
        let id = trigger_id(&app);
        open_context_menu(app.tree_mut(), id);
        assert!(!set_highlighted(app.tree_mut(), id, id));
    }

    #[test]
    fn confirm_highlighted_on_a_closed_menu_returns_some_none() {
        let app = Mikui::new().child(ContextMenu::new("Trigger").item("Copy"));
        let id = trigger_id(&app);
        assert_eq!(confirm_highlighted(app.tree(), id), Some(None));
    }

    #[test]
    fn down_then_confirm_fires_on_select_with_the_second_items_index() {
        use std::cell::RefCell;

        let picked = Rc::new(RefCell::new(None));
        let picked_in = Rc::clone(&picked);
        let mut app = Mikui::new().child(
            ContextMenu::new("Trigger")
                .item("Copy")
                .item("Paste")
                .on_select(move |index| *picked_in.borrow_mut() = Some(index)),
        );
        let id = trigger_id(&app);
        open_context_menu(app.tree_mut(), id);
        move_highlight(app.tree_mut(), id, 1);
        let action = confirm_highlighted(app.tree(), id).flatten().unwrap();
        app.tree().actions().fire(action);
        assert_eq!(*picked.borrow(), Some(1));
        // Confirming never closes the menu itself (see the module doc).
        assert!(is_context_menu_open(app.tree(), id));
    }

    #[test]
    fn trigger_for_resolves_from_an_item_the_content_view_or_the_trigger_itself() {
        let mut app = Mikui::new().child(ContextMenu::new("Trigger").item("Copy"));
        let id = trigger_id(&app);
        open_context_menu(app.tree_mut(), id);
        let content = content_id_of(app.tree(), id).unwrap();
        let item = app.tree().get(content).unwrap().children[0];

        assert_eq!(trigger_for(app.tree(), item), Some(id));
        assert_eq!(trigger_for(app.tree(), content), Some(id));
        assert_eq!(trigger_for(app.tree(), id), Some(id));
    }

    #[test]
    fn trigger_for_on_an_unrelated_node_returns_none() {
        let app = Mikui::new().child(crate::components::Text::new("x"));
        let text_id = app.tree().get(app.tree().root()).unwrap().children[0];
        assert_eq!(trigger_for(app.tree(), text_id), None);
    }

    #[test]
    fn open_trigger_ids_finds_only_the_open_one() {
        let mut app = Mikui::new().child(ContextMenu::new("Trigger").item("Copy"));
        let id = trigger_id(&app);
        assert_eq!(open_trigger_ids(app.tree()), Vec::new());
        open_context_menu(app.tree_mut(), id);
        assert_eq!(open_trigger_ids(app.tree()), vec![id]);
        close_context_menu(app.tree_mut(), id);
        assert_eq!(open_trigger_ids(app.tree()), Vec::new());
    }

    #[test]
    fn disabled_trigger_ignores_open() {
        let mut app = Mikui::new().child(ContextMenu::new("Trigger").item("Copy").disabled(true));
        let id = trigger_id(&app);
        assert_eq!(
            apply_trigger_key(app.tree_mut(), id, ContextMenuKey::Open),
            Some(false)
        );
        assert!(!is_context_menu_open(app.tree(), id));
    }

    #[test]
    fn apply_trigger_key_open_then_open_again_moves_the_highlight() {
        let mut app = Mikui::new().child(ContextMenu::new("Trigger").item("Copy").item("Paste"));
        let id = trigger_id(&app);
        assert_eq!(
            apply_trigger_key(app.tree_mut(), id, ContextMenuKey::Open),
            Some(true)
        );
        assert_eq!(
            apply_trigger_key(app.tree_mut(), id, ContextMenuKey::Open),
            Some(true)
        );
        let props = {
            let node = app.tree().get(id).unwrap();
            let NodeKind::Custom { props, .. } = &node.kind else {
                panic!("expected Custom")
            };
            props.clone()
        };
        assert_eq!(props["highlighted"], json!(1));
    }

    #[test]
    fn clicking_an_item_fires_on_select_with_its_original_index() {
        use std::cell::RefCell;

        let picked = Rc::new(RefCell::new(None));
        let picked_in = Rc::clone(&picked);
        let app = Mikui::new().child(
            ContextMenu::new("Trigger")
                .item("Copy")
                .item("Paste")
                .on_select(move |index| *picked_in.borrow_mut() = Some(index)),
        );
        let wrapper = app.tree().get(app.tree().root()).unwrap().children[0];
        let content = app.tree().get(wrapper).unwrap().children[1];
        let paste = app.tree().get(content).unwrap().children[1];
        let NodeKind::Button(b) = &app.tree().get(paste).unwrap().kind else {
            panic!("expected a Button")
        };
        app.tree().actions().fire(b.on_press.unwrap());
        assert_eq!(*picked.borrow(), Some(1));
    }
}
