//! Toggle buttons lower to individual nodes so hit testing, accessible
//! names and focus follow item identity, even inside a scrolling container.
use super::{Component, LowerToTree, LoweringRegistry};
use crate::{
    headless::{ToggleGroupMode, ToggleGroupState, ToggleItemState},
    input::Key,
};
use mikui_runtime::reconcile::{Facts, Ids};
use mikui_runtime::{ActionId, AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::{json, Value};
use std::rc::Rc;

/// `pressed` is a start value, which the item then owns, with the tab stop.
const ITEM: Facts = Facts {
    own_props: &["pressed", "tab_stop"],
    action_props: &["on_press_action", "on_release_action"],
    ..Facts::NONE
};

/// After a comparison, a group keeps one tab stop, and a single choice one
/// pressed item, preferably one it already had.
fn settle(tree: &mut AppTree, group: NodeId, ids: &Ids) {
    let Some(node) = tree.get(group) else { return };
    let NodeKind::Custom { props, .. } = &node.kind else {
        return;
    };
    let single = props["multiple"] != true;
    let mut items = node.children.clone();
    items.sort_by_key(|&item| ids.is_inserted(item));
    for (name, one) in [("pressed", single), ("tab_stop", true)] {
        let has =
            |tree: &AppTree, item| props_of(tree, item).is_some_and(|props| props[name] == true);
        let kept = items.iter().copied().find(|&item| has(tree, item));
        let missing = kept.is_none() && name == "tab_stop";
        let kept = kept.or_else(|| items.first().copied().filter(|_| missing));
        for &item in items.iter().filter(|_| one) {
            if has(tree, item) != (Some(item) == kept) {
                let mut props = props_of(tree, item).cloned().expect("an item");
                props[name] = json!(Some(item) == kept);
                tree.set_custom_props(item, &props);
            }
        }
    }
}

fn props_of(tree: &AppTree, id: NodeId) -> Option<&serde_json::Value> {
    props(tree, id, "toggle_button")
}

#[derive(Default)]
pub struct ToggleGroupItem {
    label: String,
    aria_label: String,
    state: ToggleItemState,
}

impl ToggleGroupItem {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            ..Self::default()
        }
    }

    pub fn aria_label(mut self, name: impl Into<String>) -> Self {
        self.aria_label = name.into();
        self
    }

    pub fn pressed(mut self, pressed: bool) -> Self {
        self.state.pressed = pressed;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.state.disabled = disabled;
        self
    }

    pub(super) fn lower(
        self,
        tree: &mut AppTree,
        parent: NodeId,
        class: String,
        radio: bool,
        tab_stop: bool,
        handler: Option<Rc<dyn Fn(bool)>>,
    ) -> Result<NodeId, ClassParseError> {
        let mut props = json!({
            "label": self.label, "aria_label": self.aria_label,
            "pressed": self.state.pressed, "disabled": self.state.disabled,
            "radio": radio, "tab_stop": tab_stop,
        });
        let id = tree.push_custom(parent, "toggle_button", props.clone(), class)?;
        if let Some(handler) = handler {
            for (key, value) in [("on_press_action", true), ("on_release_action", false)] {
                let handler = Rc::clone(&handler);
                let action = tree.actions_mut().register_local(move |ctx| {
                    handler(value);
                    ctx.mark_dirty();
                });
                tree.own_action(id, action);
                props[key] = json!(action);
            }
            tree.set_custom_props(id, &props);
        }
        tree.set_facts(id, &ITEM);
        Ok(id)
    }
}

/// A named group with one tab stop. Arrows move focus without selecting.
/// In single mode pressing the selected item clears the group.
pub struct ToggleGroup {
    label: String,
    mode: ToggleGroupMode,
    items: Vec<ToggleGroupItem>,
    disabled: bool,
    class: String,
    on_change: Option<Rc<dyn Fn(usize, bool)>>,
    origin: crate::origin::Origin,
}

impl Default for ToggleGroup {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self {
            label: Default::default(),
            mode: Default::default(),
            items: Default::default(),
            disabled: Default::default(),
            class: Default::default(),
            on_change: Default::default(),
            origin: crate::origin::Origin::caller(),
        }
    }
}

impl ToggleGroup {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn single(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            ..Self::default()
        }
    }

    #[cfg_attr(debug_assertions, track_caller)]
    pub fn multiple(label: impl Into<String>) -> Self {
        Self {
            mode: ToggleGroupMode::Multiple,
            ..Self::single(label)
        }
    }

    pub fn item(mut self, item: ToggleGroupItem) -> Self {
        self.items.push(item);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Fires once per activation with the activated item's original index
    /// and new pressed state, including deselection in single mode.
    pub fn on_change(mut self, handler: impl Fn(usize, bool) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl Component for ToggleGroup {}

impl LowerToTree for ToggleGroup {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let multiple = self.mode == ToggleGroupMode::Multiple;
        let id = tree.push_custom(
            parent,
            "toggle_group",
            json!({
                "label": self.label, "multiple": multiple, "disabled": self.disabled,
            }),
            format!("flex items-center {}", self.class).trim_end(),
        )?;
        let state = ToggleGroupState::new(
            self.mode,
            self.items.iter().map(|item| item.state).collect(),
            None,
        );
        for (index, mut item) in self.items.drain(..).enumerate() {
            item.state = state.items()[index];
            item.state.disabled |= self.disabled;
            let handler = self.on_change.as_ref().map(|callback| {
                let callback = Rc::clone(callback);
                Rc::new(move |value| callback(index, value)) as Rc<dyn Fn(bool)>
            });
            item.lower(
                tree,
                id,
                String::new(),
                !multiple,
                state.focus() == Some(index),
                handler,
            )?;
        }
        tree.set_after_run(id, settle);
        Ok(id)
    }
}

fn props<'a>(tree: &'a AppTree, id: NodeId, kind: &str) -> Option<&'a Value> {
    match &tree.get(id)?.kind {
        NodeKind::Custom { type_name, props } if type_name == kind && props.is_object() => {
            Some(props)
        }
        _ => None,
    }
}

/// Group parent, if this is a grouped button.
pub fn group(tree: &AppTree, id: NodeId) -> Option<NodeId> {
    let parent = tree.get(id)?.parent?;
    props(tree, parent, "toggle_group")?;
    Some(parent)
}

pub fn enabled(tree: &AppTree, id: NodeId) -> bool {
    props(tree, id, "toggle_button").is_some_and(|p| p["disabled"] != true)
        && tree
            .get(id)
            .and_then(|node| node.parent)
            .and_then(|parent| props(tree, parent, "toggle_group"))
            .is_none_or(|p| p["disabled"] != true)
}

fn model(tree: &AppTree, parent: NodeId, focus: Option<usize>) -> Option<ToggleGroupState> {
    let p = props(tree, parent, "toggle_group")?;
    let mode = if p["multiple"] == true {
        ToggleGroupMode::Multiple
    } else {
        ToggleGroupMode::Single
    };
    let children = &tree.get(parent)?.children;
    let mut tab_stop = None;
    let mut items = Vec::with_capacity(children.len());
    for &child in children {
        let item = props(tree, child, "toggle_button")?;
        if item["tab_stop"] == true {
            tab_stop = Some(items.len());
        }
        items.push(ToggleItemState {
            pressed: item["pressed"] == true,
            disabled: p["disabled"] == true || item["disabled"] == true,
        });
    }
    Some(ToggleGroupState::new(mode, items, focus.or(tab_stop)))
}

/// Resolve again after removal or disablement of the previous tab stop.
pub fn tab_stop(tree: &AppTree, parent: NodeId) -> Option<NodeId> {
    let index = model(tree, parent, None)?.focus()?;
    tree.get(parent)?.children.get(index).copied()
}

fn write_group(tree: &mut AppTree, parent: NodeId, state: &ToggleGroupState) -> Option<NodeId> {
    let children = tree.get(parent)?.children.clone();
    for (index, &id) in children.iter().enumerate() {
        let mut p = props(tree, id, "toggle_button")?.clone();
        p["tab_stop"] = json!(state.focus() == Some(index));
        p["pressed"] = json!(state.items()[index].pressed);
        tree.set_custom_props(id, &p);
    }
    children.get(state.focus()?).copied()
}

/// Return the sibling to focus, without firing a change callback.
pub fn navigate(tree: &mut AppTree, id: NodeId, key: Key) -> Option<NodeId> {
    if !enabled(tree, id) {
        return None;
    }
    let parent = group(tree, id)?;
    let index = tree
        .get(parent)?
        .children
        .iter()
        .position(|&child| child == id)?;
    let mut state = model(tree, parent, Some(index))?;
    state.navigate(key)?;
    write_group(tree, parent, &state)
}

/// Commit before dispatch. The outer option distinguishes a refused
/// activation from a successful change with no callback.
pub fn activate(tree: &mut AppTree, id: NodeId) -> Option<Option<ActionId>> {
    if !enabled(tree, id) {
        return None;
    }
    let pressed = if let Some(parent) = group(tree, id) {
        let index = tree
            .get(parent)?
            .children
            .iter()
            .position(|&child| child == id)?;
        let mut state = model(tree, parent, Some(index))?;
        let card_picker = props(tree, parent, "toggle_group")
            .is_some_and(|group| group.get("card_target").is_some());
        if card_picker && state.items().get(index)?.pressed {
            return Some(None);
        }
        let pressed = state.activate(index)?;
        write_group(tree, parent, &state)?;
        if card_picker {
            super::card::apply_spacing_choice(tree, parent);
        }
        pressed
    } else {
        let mut p = props(tree, id, "toggle_button")?.clone();
        let mut toggle = crate::headless::Toggle::builder()
            .checked(p["pressed"] == true)
            .build();
        toggle.toggle();
        p["pressed"] = json!(toggle.is_checked());
        tree.set_custom_props(id, &p);
        toggle.is_checked()
    };
    let key = if pressed {
        "on_press_action"
    } else {
        "on_release_action"
    };
    Some(serde_json::from_value(props(tree, id, "toggle_button")?[key].clone()).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{toggle, Mikui, SegmentedSelect, Toggle};
    use mikui_runtime::{access_semantics, AccessRole};
    use std::cell::RefCell;

    fn role(tree: &AppTree, id: NodeId) -> AccessRole {
        access_semantics(tree.get(id).unwrap()).role
    }

    #[test]
    fn pressed_is_opt_in_and_old_wire_shapes_stay_unchanged() {
        let mut app = Mikui::new()
            .child(Toggle::new().label("Music").checked(true))
            .child(SegmentedSelect::new().option("A").option("B").selected(1))
            .child(Toggle::new().label("B").aria_label("Bold").pressed(false));
        let tree = app.tree_mut();
        let [switch, segmented, button] = tree.get(tree.root()).unwrap().children[..] else {
            panic!()
        };
        assert_eq!(
            props(tree, switch, "toggle").unwrap(),
            &json!({
                "checked":true,"label":"Music","disabled":false,"on_check_action":null,"on_uncheck_action":null
            })
        );
        let original = props(tree, segmented, "segmented_select").unwrap().clone();
        assert_eq!(
            original,
            json!({
                "options": ["A", "B"], "selected": 1, "disabled": false, "option_actions": [null, null]
            })
        );
        assert_eq!(activate(tree, switch), None);
        assert_eq!(activate(tree, segmented), None);
        assert_eq!(activate(tree, button), Some(None));
        let semantics = access_semantics(tree.get(button).unwrap());
        assert_eq!(semantics.name.as_deref(), Some("Bold"));
        assert_eq!(semantics.role, AccessRole::ToggleButton(true));
        assert_eq!(activate(tree, button), Some(None));
        assert_eq!(role(tree, button), AccessRole::ToggleButton(false));
        assert_eq!(
            props(tree, segmented, "segmented_select").unwrap(),
            &original
        );
    }

    #[test]
    fn standalone_fires_both_outcomes_and_rejects_stale_id() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let log = Rc::clone(&seen);
        let mut app = Mikui::new().child(
            Toggle::new()
                .label("Bold")
                .pressed(false)
                .on_change(move |value| log.borrow_mut().push(value)),
        );
        let tree = app.tree_mut();
        let id = tree.get(tree.root()).unwrap().children[0];
        for _ in 0..2 {
            let action = toggle::activate(tree, id).unwrap();
            tree.actions().fire(action);
        }
        assert_eq!(*seen.borrow(), [true, false]);
        tree.remove_node(id);
        assert_eq!(Rc::strong_count(&seen), 1);
        assert_eq!(activate(tree, id), None);
    }

    #[test]
    fn single_normalizes_clears_and_retires_callbacks_on_removal() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let log = Rc::clone(&seen);
        let mut app = Mikui::new().child(
            ToggleGroup::single("Text")
                .item(ToggleGroupItem::new("A").pressed(true))
                .item(ToggleGroupItem::new("B").disabled(true))
                .item(ToggleGroupItem::new("C").pressed(true))
                .on_change(move |i, value| log.borrow_mut().push((i, value))),
        );
        let tree = app.tree_mut();
        let group = tree.get(tree.root()).unwrap().children[0];
        let [a, b, c] = tree.get(group).unwrap().children[..] else {
            panic!()
        };
        assert_eq!(role(tree, c), AccessRole::Radio(false));
        assert_eq!(activate(tree, b), None);
        assert!(!access_semantics(tree.get(b).unwrap()).focusable);
        assert_eq!(navigate(tree, a, Key::Right), Some(c));
        assert_eq!(role(tree, a), AccessRole::Radio(true));
        assert_eq!(tab_stop(tree, group), Some(c));
        let press = activate(tree, c).unwrap().unwrap();
        assert_eq!(role(tree, a), AccessRole::Radio(false));
        assert_eq!(role(tree, c), AccessRole::Radio(true));
        assert!(seen.borrow().is_empty());
        tree.actions().fire(press);
        let clear = activate(tree, c).unwrap().unwrap();
        tree.actions().fire(clear);
        assert_eq!(role(tree, c), AccessRole::Radio(false));
        assert_eq!(*seen.borrow(), [(2, true), (2, false)]);
        tree.remove_node(c);
        assert_eq!(tab_stop(tree, group), Some(a));
        assert_eq!(activate(tree, c), None);
        assert!(tree.actions().get(press).is_none());
        assert!(tree.actions().get(clear).is_none());
    }

    #[test]
    fn multiple_preserves_siblings_and_live_props_and_respects_disabled_groups() {
        let mut app = Mikui::new()
            .child(
                ToggleGroup::multiple("Tools")
                    .item(ToggleGroupItem::new("A"))
                    .item(ToggleGroupItem::new("B").pressed(true)),
            )
            .child(
                ToggleGroup::single("Locked")
                    .disabled(true)
                    .item(ToggleGroupItem::new("C")),
            );
        let tree = app.tree_mut();
        let [group, locked] = tree.get(tree.root()).unwrap().children[..] else {
            panic!()
        };
        let [a, b] = tree.get(group).unwrap().children[..] else {
            panic!()
        };
        assert_eq!(tab_stop(tree, group), Some(b));
        let mut p = props(tree, a, "toggle_button").unwrap().clone();
        p["extra"] = json!(42);
        tree.set_custom_props(a, &p);
        assert_eq!(activate(tree, a), Some(None));
        assert_eq!(role(tree, a), AccessRole::ToggleButton(true));
        assert_eq!(role(tree, b), AccessRole::ToggleButton(true));
        assert_eq!(props(tree, a, "toggle_button").unwrap()["extra"], 42);
        p["disabled"] = json!(true);
        tree.set_custom_props(a, &p);
        assert_eq!(tab_stop(tree, group), Some(b));
        assert_eq!(activate(tree, a), None);
        assert_eq!(tab_stop(tree, locked), None);
        let c = tree.get(locked).unwrap().children[0];
        assert_eq!(activate(tree, c), None);
        assert_eq!(navigate(tree, c, Key::End), None);
    }
}
