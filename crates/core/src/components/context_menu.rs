use std::rc::Rc;

use mikui_runtime::{
    ActionId, AppTree, ButtonVariant, ClassParseError, NodeId, NodeKind, StyleClass,
};
use serde_json::json;

use super::{Button, Component, LowerToTree, LoweringRegistry};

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

/// One menu row, as given to [`ContextMenu::item`].
pub struct ContextMenuItem {
    label: String,
}

impl ContextMenuItem {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
        }
    }

    pub fn label(&self) -> &str {
        &self.label
    }
}

/// Cross-platform `Context Menu` (#582) — shadcn's `context-menu.tsx`.
///
/// ## Why a label-only trigger, not arbitrary child content
///
/// Radix's own `ContextMenuTrigger` wraps arbitrary content (an image, a
/// card, a block of text) and opens on a right-click anywhere inside it.
/// `mikui-wgpu` can't hit-test arbitrary content that way: a plain `View`
/// or `Text` node pushes no `HitTestEntry` of its own at all (only
/// `Button`/`TextField`/a few `Custom` renderers do — `render_view`/
/// `render_text` don't) — hit-testing arbitrary trigger content would
/// need a new, general "any container can be a click target" mechanism,
/// well past this issue's own scope. So, like [`super::Command`]'s query
/// box, the trigger is its own `"context_menu_trigger"` `Custom` leaf (a
/// text label, optionally styled like a `Button`) that registers its own
/// hit entry — the same pattern `mikui_wgpu`'s own `CommandQueryRenderer`
/// already established, just for a label instead of an editable value.
///
/// ## Why `open`/`highlighted` live on the trigger's own props, and items
/// are the content `View`'s children, not the wrapper's
///
/// Mirrors `Command`'s "filter in place" shape (see its own doc for why:
/// no action payload, no tree access inside a `Button`'s `on_press`, no
/// `mikui-web` rerender loop to rebuild on). Opening/closing toggles the
/// content `View`'s own `hidden` class via [`mikui_runtime::AppTree::
/// set_class`] — one toggle for the whole menu, unlike `Command`'s
/// per-item filtering, since there's no live query narrowing anything
/// here. Keeping items one level under a dedicated content `View`
/// (rather than flattened into the wrapper, as `Command`'s are) is what
/// lets [`trigger_for`] walk up from a clicked item to its menu with a
/// fixed, two-hop lookup, regardless of how many items there are.
///
/// ## Scope decisions
///
/// No cursor-anchored floating position — the content `View` lays out
/// in-flow, directly below the trigger, zero-height while closed (the
/// same non-floating shape `Command`'s own item list already uses).
/// Floating/anchored positioning is `#271`/`#652`'s shared overlay
/// contract to build; this component doesn't touch `crates/core/src/
/// overlay.rs` or `overlay_binding` at all. Selecting an item does not
/// itself close the menu structurally (same reasoning as `Command`: a
/// `Button`'s `on_press` closure has no tree access to call
/// [`close_context_menu`] with) — each backend's own input-handling code
/// calls [`close_context_menu`] right after firing the selected item's
/// action, the same way it already decides when to fire the action at
/// all. No submenus, checkbox/radio items, or shortcuts hint column —
/// plain labelled rows only, same minimalism `Command`'s own item list
/// has.
pub struct ContextMenu {
    trigger_label: String,
    items: Vec<ContextMenuItem>,
    class: String,
    retired: mikui_runtime::tree::Retired,
    disabled: bool,
    on_select: Option<Rc<dyn Fn(usize)>>,
}

impl ContextMenu {
    pub fn new(trigger_label: impl Into<String>) -> Self {
        Self {
            trigger_label: trigger_label.into(),
            items: Vec::new(),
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
        let tree = &mut *self.retired.scope(tree);
        let class = std::mem::take(&mut self.class);
        let trigger_label = std::mem::take(&mut self.trigger_label);
        let items = std::mem::take(&mut self.items);
        let disabled = self.disabled;
        let on_select = super::take_handler(tree, &mut self.on_select);

        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let wrapper_id = tree.push_view_unchecked(parent, style);

        let trigger_props = json!({
            "label": trigger_label,
            "open": false,
            "highlighted": 0,
            "disabled": disabled,
        });
        tree.push_custom(
            wrapper_id,
            "context_menu_trigger",
            trigger_props,
            "context-menu-trigger",
        )?;

        let content_style = StyleClass::from_str("hidden".to_string());
        let _ = content_style.parse()?;
        let content_id = tree.push_view_unchecked(wrapper_id, content_style);
        for (index, item) in items.into_iter().enumerate() {
            let mut button = Button::new(item.label).variant(ButtonVariant::Ghost);
            if let Some(on_select) = on_select.clone() {
                button = button.on_press(move || on_select(index));
            }
            registry.lower_boxed(Box::new(button), tree, content_id)?;
        }

        Ok(wrapper_id)
    }
}

struct TriggerState {
    open: bool,
    highlighted: usize,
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
            .unwrap_or(0) as usize,
        disabled: props
            .get("disabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    })
}

/// `trigger_id`'s content `View` — its only child, pushed right after it
/// in [`ContextMenu`]'s own `lower_to_tree`.
fn content_id_of(tree: &AppTree, trigger_id: NodeId) -> Option<NodeId> {
    let wrapper_id = tree.get(trigger_id)?.parent?;
    let children = tree.get(wrapper_id)?.children.clone();
    let trigger_index = children.iter().position(|&c| c == trigger_id)?;
    children.get(trigger_index + 1).copied()
}

fn item_ids(tree: &AppTree, trigger_id: NodeId) -> Vec<NodeId> {
    let Some(content_id) = content_id_of(tree, trigger_id) else {
        return Vec::new();
    };
    tree.get(content_id)
        .map(|n| n.children.clone())
        .unwrap_or_default()
}

fn write_trigger_props(tree: &mut AppTree, id: NodeId, open: bool, highlighted: usize) -> bool {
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

/// Opens `trigger_id`'s menu (resets the highlight to the first item).
/// `false` if `trigger_id` isn't a `"context_menu_trigger"` node, is
/// disabled, or the menu is already open.
pub fn open_context_menu(tree: &mut AppTree, trigger_id: NodeId) -> bool {
    let Some(state) = read_trigger_state(tree, trigger_id) else {
        return false;
    };
    if state.disabled || state.open {
        return false;
    }
    let changed = write_trigger_props(tree, trigger_id, true, 0);
    if changed {
        if let Some(content_id) = content_id_of(tree, trigger_id) {
            let _ = tree.set_class(content_id, "");
        }
    }
    changed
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
    let Some(state) = read_trigger_state(tree, trigger_id) else {
        return false;
    };
    if !state.open {
        return false;
    }
    let items = item_ids(tree, trigger_id);
    if items.is_empty() {
        return false;
    }
    let len = items.len() as i32;
    let next = (state.highlighted as i32 + delta).rem_euclid(len) as usize;
    if next == state.highlighted {
        return false;
    }
    write_trigger_props(tree, trigger_id, state.open, next)
}

/// Sets the highlighted item directly to `item_id`'s own position among
/// the menu's items — the absolute-index counterpart to [`move_highlight`]'s
/// relative one. Review (request-changes): `mikui-web`'s DOM backend lets
/// real keyboard Tab move focus onto any item `<button>` directly, which
/// never goes through [`apply_trigger_key`]/`move_highlight` at all (Tab is
/// native browser behavior, not a keypress this component's own code ever
/// sees) — before that backend acts on an `Enter`/arrow keydown whose own
/// target is a specific item, it calls this to bring the highlight back in
/// sync with wherever real focus actually landed, so [`confirm_highlighted`]
/// reads the item the user is actually looking at rather than whichever one
/// was highlighted before Tab moved focus away from it. `false` if
/// `trigger_id` isn't a `"context_menu_trigger"` node, the menu is closed,
/// `item_id` isn't one of its own items, or it was already the highlighted
/// one.
pub fn set_highlighted(tree: &mut AppTree, trigger_id: NodeId, item_id: NodeId) -> bool {
    let Some(state) = read_trigger_state(tree, trigger_id) else {
        return false;
    };
    if !state.open {
        return false;
    }
    let items = item_ids(tree, trigger_id);
    let Some(index) = items.iter().position(|&id| id == item_id) else {
        return false;
    };
    if index == state.highlighted {
        return false;
    }
    write_trigger_props(tree, trigger_id, state.open, index)
}

/// Fire the currently-highlighted item's `on_press`, if any. `None` means
/// `trigger_id` isn't a `"context_menu_trigger"` node; `Some(None)` means
/// the menu is closed or empty; `Some(Some(action))` is the action the
/// caller must fire — the caller is also responsible for calling
/// [`close_context_menu`] afterwards (see this module's own "Scope
/// decisions" doc for why that can't happen inside the item's own
/// `on_press`).
pub fn confirm_highlighted(tree: &AppTree, trigger_id: NodeId) -> Option<Option<ActionId>> {
    let state = read_trigger_state(tree, trigger_id)?;
    if !state.open {
        return Some(None);
    }
    let items = item_ids(tree, trigger_id);
    let Some(&target) = items.get(state.highlighted) else {
        return Some(None);
    };
    let Some(target_node) = tree.get(target) else {
        return Some(None);
    };
    let NodeKind::Button(b) = &target_node.kind else {
        return Some(None);
    };
    Some(b.on_press)
}

/// Given any node inside a `ContextMenu` (an item `Button`, the content
/// `View`, or the trigger leaf itself), returns the `"context_menu_
/// trigger"` node id — a fixed two-hop walk (item → content `View` →
/// wrapper → `children[0]`), not a tree-wide search, since `ContextMenu`'s
/// own `lower_to_tree` always builds this exact shape. Backends use this
/// right after firing an item's action, or on an outside click/press, to
/// find which menu (if any) to close — see this module's "Scope
/// decisions" doc.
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
            if read_trigger_state(tree, first_child).is_some() {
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
pub(crate) fn highlighted_item_id(tree: &AppTree, trigger_id: NodeId) -> Option<NodeId> {
    let state = read_trigger_state(tree, trigger_id)?;
    if !state.open {
        return None;
    }
    item_ids(tree, trigger_id).get(state.highlighted).copied()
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

/// Native keystroke entry point (`mikui-wgpu`/`mikui-console`). `None`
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
        let items = item_ids(app.tree(), id);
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
        let items = item_ids(app.tree(), id);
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
