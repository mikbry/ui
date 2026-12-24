use std::rc::Rc;

use mikui_runtime::reconcile::Facts;
use mikui_runtime::{ActionId, AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::json;

use super::{Component, LowerToTree, LoweringRegistry};

/// `selected_index` is a start value, which the component then owns.
const FACTS: Facts = Facts {
    own_props: &["selected_index"],
    action_props: &["item_actions.*"],
    ..Facts::NONE
};

/// Cross-platform `MenuList` component — a title-screen/pause-style list
/// with one current selection.
///
/// Unlike [`super::View`]/[`super::Text`]/[`super::Button`], `MenuList`
/// lowers through the
/// [`NodeKind::Custom`] extension slot
/// (`type_name = "menu_list"`) rather than a dedicated `NodeKind` variant —
/// `NodeKind` is not `#[non_exhaustive]`, so a new built-in variant would
/// break every backend's exhaustive match (console, web, wgpu, C, Python,
/// the snapshot code). `Custom` is the designated extension point for
/// exactly this (see the `TestWidget` proof in
/// `crates/core/tests/parity.rs`); each backend decides for itself
/// whether/how to render a `"menu_list"` node (`mikui-console` does, as of
/// this issue — see `mikui_console::components::walk_tree`).
///
/// This is the tree-lowering builder; the keyboard/gamepad navigation
/// state machine lives in [`crate::headless::MenuList`] and is a separate
/// type, matching how this [`super::Button`] and [`crate::headless::Button`]
/// are two independent types for two independent jobs. `selected_index`
/// seeds the selection. Native WGPU and opt-in WebGPU canvas write live
/// selection back to these props; Console retains its existing backend cursor.
/// See the #601 implementation note for the remaining DOM integration path.
pub struct MenuList {
    items: Vec<String>,
    item_disabled: Vec<bool>,
    disabled: bool,
    selected_index: Option<usize>,
    class: String,
    retired: mikui_runtime::tree::Retired,
    on_select: Option<Rc<dyn Fn(usize)>>,
    origin: crate::origin::Origin,
}

impl MenuList {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            items: Vec::new(),
            item_disabled: Vec::new(),
            disabled: false,
            selected_index: None,
            class: String::new(),
            retired: Default::default(),
            on_select: None,
        }
    }

    /// Append an enabled item. The first enabled item is selected by default.
    pub fn item(mut self, label: impl Into<String>) -> Self {
        self.items.push(label.into());
        self.item_disabled.push(false);
        if self.selected_index.is_none() {
            self.selected_index = Some(self.items.len() - 1);
        }
        self
    }

    /// Append a visible, inert item. Integrated backends skip it during
    /// navigation and reject both pointer and keyboard activation.
    pub fn item_disabled(mut self, label: impl Into<String>) -> Self {
        self.items.push(label.into());
        self.item_disabled.push(true);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Override the selection. Validated once, at lowering time, against
    /// the *final* item count — so this can be called before or after
    /// `.item(...)` calls, in either order. An index that ends up out of
    /// range or disabled is ignored, falling back to the first enabled item.
    pub fn selected_index(mut self, index: usize) -> Self {
        self.selected_index = Some(index);
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// `on_select` fires with the activated item's index when a backend's
    /// confirm input (Enter/Space on keyboard, equivalently gamepad) lands
    /// on that item — the `MenuList` analogue of [`super::Button::on_press`].
    /// Lowering registers one [`ActionId`] per item (each closing over its
    /// own fixed index), the same "one id, one fixed outcome" shape every
    /// other action in this crate uses; a backend's render loop is what
    /// decides *which* item's action to fire based on its own live cursor.
    pub fn on_select<F>(mut self, handler: F) -> Self
    where
        F: Fn(usize) + 'static,
    {
        self.on_select = Some(Rc::new(handler));
        self
    }

    pub fn items(&self) -> &[String] {
        &self.items
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected_index
    }

    pub fn class_name(&self) -> &str {
        &self.class
    }
}

impl Default for MenuList {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self::new()
    }
}

impl Component for MenuList {}

impl LowerToTree for MenuList {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let tree = &mut *self.retired.scope(tree);
        let items = std::mem::take(&mut self.items);
        let item_disabled = std::mem::take(&mut self.item_disabled);
        let class = std::mem::take(&mut self.class);
        let on_select = super::take_handler(tree, &mut self.on_select);

        let item_actions: Vec<Option<ActionId>> = items
            .iter()
            .enumerate()
            .map(|(index, _)| {
                on_select.as_ref().map(|handler| {
                    let handler = Rc::clone(handler);
                    // Every action marks dirty + emits RequestRedraw
                    // (issue #51 §7), matching Button::on_press above even
                    // though confirming a menu item doesn't itself change
                    // the tree's structure.
                    tree.actions_mut().register_local(move |ctx| {
                        handler(index);
                        ctx.mark_dirty();
                    })
                })
            })
            .collect();

        // Validated here (not in `selected_index()`) so that builder method
        // can be called in either order relative to `.item(...)`: an index
        // that is out of range against the *final* item count falls back
        // to the first enabled item, rather
        // than silently keeping a now-meaningless value.
        let selected_index = self
            .selected_index
            .filter(|&index| index < items.len() && !item_disabled[index])
            .or_else(|| item_disabled.iter().position(|disabled| !disabled));

        let props = json!({
            "items": items,
            "selected_index": selected_index,
            "item_actions": item_actions,
            "item_disabled": item_disabled,
            "disabled": self.disabled,
        });
        let id = tree.push_custom(parent, "menu_list", props, class)?;
        tree.own_actions(id, item_actions.into_iter().flatten());
        tree.set_facts(id, &FACTS);
        let selected = json!(selected_index);
        tree.set_before_compare(id, move |live, id, kind| {
            super::keep_in_range(live, id, kind, ("selected_index", &selected), "items");
        });
        Ok(id)
    }
}

/// Decode the tree representation into the existing immediate headless
/// navigation model. Missing disabled flags mean enabled for older trees.
/// Item identity is its index in the ordered `items` array; duplicate labels
/// are distinct slots. Native and canvas integrations keep live selection here.
pub fn model(props: &serde_json::Value) -> crate::headless::MenuList {
    let mut builder = crate::headless::MenuList::builder();
    for (index, label) in props["items"].as_array().into_iter().flatten().enumerate() {
        let label = label.as_str().unwrap_or_default();
        builder = if item_is_disabled(props, index) {
            builder.item_disabled(label)
        } else {
            builder.item(label)
        };
    }
    let mut menu = builder.build();
    if let Some(index) = props["selected_index"].as_u64().map(|value| value as usize) {
        if !menu.is_item_disabled(index) {
            menu.select_index(index);
        }
    }
    menu
}

pub fn item_is_disabled(props: &serde_json::Value, index: usize) -> bool {
    props["disabled"].as_bool().unwrap_or(false)
        || props["item_disabled"][index].as_bool().unwrap_or(false)
}

/// Navigate without activation. Tab and dismissal remain host-owned. Both
/// keyboard and host/gamepad callers use the shared headless delegate.
pub fn navigate(
    tree: &mut AppTree,
    id: NodeId,
    intent: crate::input::NavigationIntent,
) -> crate::input::Routed {
    use crate::input::{NavigationDelegate, NavigationIntent, Routed};
    if !matches!(intent, NavigationIntent::Next | NavigationIntent::Previous) {
        return Routed::Ignored;
    }
    let Some(NodeKind::Custom { type_name, props }) = tree.get(id).map(|node| &node.kind) else {
        return Routed::Ignored;
    };
    if type_name != "menu_list" {
        return Routed::Ignored;
    }
    let mut menu = model(props);
    let routed = menu.navigate(intent);
    if routed.is_consumed() {
        let mut props = props.clone();
        props["selected_index"] = json!(menu.selected_index());
        tree.set_custom_props(id, &props);
    }
    routed
}

/// Select and activate an enabled slot, returning its live action for dispatch
/// outside the tree borrow. `Some(None)` is a handlerless activation.
pub fn activate(tree: &mut AppTree, id: NodeId, index: usize) -> Option<Option<ActionId>> {
    let NodeKind::Custom { type_name, props } = &tree.get(id)?.kind else {
        return None;
    };
    if type_name != "menu_list"
        || index >= props["items"].as_array()?.len()
        || item_is_disabled(props, index)
    {
        return None;
    }
    let action = serde_json::from_value(props["item_actions"][index].clone()).ok();
    let mut props = props.clone();
    props["selected_index"] = json!(index);
    tree.set_custom_props(id, &props);
    Some(action)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::NodeKind;
    use std::cell::RefCell;

    #[test]
    fn disabled_slots_share_headless_navigation_and_live_tree_selection() {
        use crate::input::{NavigationIntent, Routed};
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_in = Rc::clone(&seen);
        let mut app = Mikui::new().child(
            MenuList::new()
                .selected_index(0)
                .item_disabled("Unavailable")
                .item("Same")
                .item_disabled("Unavailable")
                .item("Same")
                .on_select(move |index| seen_in.borrow_mut().push(index)),
        );
        let id = app.tree().get(app.tree().root()).unwrap().children[0];
        let selection = |tree: &AppTree| {
            let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
                unreachable!()
            };
            model(props).selected_index()
        };
        assert_eq!(selection(app.tree()), Some(1));
        assert_eq!(
            navigate(app.tree_mut(), id, NavigationIntent::Next),
            Routed::Consumed
        );
        assert_eq!(selection(app.tree()), Some(3));
        assert_eq!(
            navigate(app.tree_mut(), id, NavigationIntent::Next),
            Routed::Consumed
        );
        assert_eq!(selection(app.tree()), Some(1));
        assert_eq!(
            navigate(app.tree_mut(), id, NavigationIntent::Previous),
            Routed::Consumed
        );
        assert_eq!(selection(app.tree()), Some(3));
        for intent in [NavigationIntent::Activate, NavigationIntent::Back] {
            assert_eq!(navigate(app.tree_mut(), id, intent), Routed::Ignored);
        }
        assert_eq!(activate(app.tree_mut(), id, 0), None);
        assert_eq!(activate(app.tree_mut(), id, 9), None);
        let action = activate(app.tree_mut(), id, 1).unwrap().unwrap();
        assert!(seen.borrow().is_empty(), "caller owns dispatch");
        app.tree().actions().fire(action);
        assert_eq!(*seen.borrow(), [1]);
        assert_eq!(selection(app.tree()), Some(1));
    }

    #[test]
    fn empty_disabled_and_handlerless_tree_menus_have_explicit_semantics() {
        use crate::input::{NavigationIntent, Routed};
        for menu in [
            MenuList::new(),
            MenuList::new().item_disabled("A"),
            MenuList::new().item("A").disabled(true),
        ] {
            let mut app = Mikui::new().child(menu);
            let id = app.tree().get(app.tree().root()).unwrap().children[0];
            assert_eq!(
                navigate(app.tree_mut(), id, NavigationIntent::Next),
                Routed::Ignored
            );
            assert_eq!(activate(app.tree_mut(), id, 0), None);
        }
        let mut app = Mikui::new().child(MenuList::new().item("A").item("B"));
        let id = app.tree().get(app.tree().root()).unwrap().children[0];
        assert_eq!(activate(app.tree_mut(), id, 1), Some(None));
        let legacy = json!({"items": ["A", "B"], "selected_index": 1});
        assert_eq!(model(&legacy).selected_index(), Some(1));
        assert!(!item_is_disabled(&legacy, 0));
    }

    #[test]
    fn menu_list_lowers_to_a_custom_node_with_items_and_selection() {
        let app = Mikui::new().child(
            MenuList::new()
                .item("New Game")
                .item("Continue")
                .item("Quit")
                .selected_index(1),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { type_name, props } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(type_name, "menu_list");
        assert_eq!(
            props["items"],
            serde_json::json!(["New Game", "Continue", "Quit"])
        );
        assert_eq!(props["selected_index"], serde_json::json!(1));
    }

    #[test]
    fn menu_list_defaults_to_selecting_the_first_item() {
        let app = Mikui::new().child(MenuList::new().item("A").item("B"));

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { props, .. } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(props["selected_index"], serde_json::json!(0));
    }

    #[test]
    fn menu_list_out_of_range_selection_is_ignored() {
        let app = Mikui::new().child(MenuList::new().item("A").item("B").selected_index(5));

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { props, .. } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(
            props["selected_index"],
            serde_json::json!(0),
            "an out-of-range selected_index() call must not override the default"
        );
    }

    #[test]
    fn menu_list_on_select_registers_one_action_per_item_fired_with_its_own_index() {
        let fired = Rc::new(RefCell::new(Vec::new()));
        let fired_in = Rc::clone(&fired);

        let app = Mikui::new().child(
            MenuList::new()
                .item("New Game")
                .item("Continue")
                .item("Quit")
                .on_select(move |index| fired_in.borrow_mut().push(index)),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { props, .. } = &node.kind else {
            panic!("expected a Custom node")
        };
        let item_actions = props["item_actions"]
            .as_array()
            .expect("item_actions must be an array");
        assert_eq!(item_actions.len(), 3, "one action id per item");
        assert!(
            item_actions.iter().all(|v| !v.is_null()),
            "every item must get an action id when on_select is set"
        );

        // Firing the action registered for item 1 ("Continue") must call the
        // handler with index 1 — regardless of which item a backend's own
        // live cursor currently has selected, matching the "one id, one
        // fixed outcome" contract documented on `MenuList::on_select`.
        let continue_action: mikui_runtime::ActionId =
            serde_json::from_value(item_actions[1].clone()).unwrap();
        app.tree().actions().fire(continue_action);
        assert_eq!(*fired.borrow(), vec![1]);

        let quit_action: mikui_runtime::ActionId =
            serde_json::from_value(item_actions[2].clone()).unwrap();
        app.tree().actions().fire(quit_action);
        assert_eq!(*fired.borrow(), vec![1, 2]);
    }

    #[test]
    fn menu_list_without_on_select_has_no_item_actions() {
        let app = Mikui::new().child(MenuList::new().item("A").item("B"));

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { props, .. } = &node.kind else {
            panic!("expected a Custom node")
        };
        let item_actions = props["item_actions"]
            .as_array()
            .expect("item_actions must be an array");
        assert!(item_actions.iter().all(|v| v.is_null()));
    }

    #[test]
    fn menu_list_selected_index_before_items_is_validated_at_lowering_time() {
        // `.selected_index()` is validated once, at `lower_to_tree` time,
        // against the *final* item count — not against however many items
        // happened to exist at the moment it was called. Calling it before
        // any `.item(...)` must not silently get dropped.
        let app = Mikui::new().child(
            MenuList::new()
                .selected_index(2)
                .item("New Game")
                .item("Continue")
                .item("Quit"),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { props, .. } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(props["selected_index"], serde_json::json!(2));
    }
}
