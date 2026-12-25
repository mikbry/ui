mod fields;
pub use fields::{RadioFields, RadioItem};
use mikui_runtime::reconcile::Facts;
use std::rc::Rc;

use mikui_runtime::{ActionId, AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::json;

use super::{Component, LowerToTree, LoweringRegistry};
use crate::headless::RadioGroup as HeadlessRadioGroup;

/// `selected` is a start value, which the component then owns.
const FACTS: Facts = Facts {
    own_props: &["selected"],
    action_props: &["option_actions.*"],
    ..Facts::NONE
};

/// A choice that the view no longer offers is no choice.
fn declare(tree: &mut AppTree, id: NodeId) {
    tree.set_facts(id, &FACTS);
    let selected = match tree.get(id).map(|node| &node.kind) {
        Some(NodeKind::Custom { props, .. }) => props["selected"].clone(),
        _ => return,
    };
    tree.set_before_compare(id, move |live, id, kind| {
        let no_choice = super::had_no_choice(live, id, kind, "options");
        if let NodeKind::Custom { props, .. } = kind {
            let count = props["options"].as_array().map_or(0, Vec::len);
            if no_choice {
                props["selected"] = selected.clone();
            } else if props["selected"].as_u64() >= Some(count as u64) {
                props["selected"] = serde_json::Value::Null;
            }
        }
    });
}

/// Cross-platform `RadioGroup` component (#581) — a small, fixed set of
/// mutually-exclusive options, exactly one selectable at a time (or none,
/// until the user picks one).
///
/// Structurally near-identical to [`super::SegmentedSelect`] (same
/// per-option `ActionId` `on_change` trick, same "every backend drives
/// the live selection through [`select`]/[`select_next`]/
/// [`select_previous`]" contract) — see
/// [`crate::headless::RadioGroup`]'s own doc for the two differences:
/// wrapping arrow navigation, and an optional (not clamped-to-0) initial
/// selection.
pub struct RadioGroup {
    options: Vec<String>,
    selected: Option<usize>,
    disabled: bool,
    html_id: Option<String>,
    class: String,
    retired: mikui_runtime::tree::Retired,
    on_change: Option<Rc<dyn Fn(usize)>>,
    origin: crate::origin::Origin,
}

impl RadioGroup {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            options: Vec::new(),
            selected: None,
            disabled: false,
            html_id: None,
            class: String::new(),
            retired: Default::default(),
            on_change: None,
        }
    }

    /// Append an option.
    pub fn option(mut self, label: impl Into<String>) -> Self {
        self.options.push(label.into());
        self
    }

    /// Override the initial selection. Validated at lowering time against
    /// the *final* option count (can be called before or after
    /// `.option(...)` calls); an out-of-range index drops to no selection
    /// at all, matching [`crate::headless::RadioGroupBuilder::build`]'s
    /// own behavior — unlike [`super::SegmentedSelect::selected`], there
    /// is no "nearest option" to clamp to.
    pub fn selected(mut self, index: usize) -> Self {
        self.selected = Some(index);
        self
    }

    /// Stable DOM id for the radio group, leaving each option with its own label.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.html_id = Some(id.into());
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

    /// Fires with the newly selected index every time
    /// [`select`]/[`select_next`]/[`select_previous`] actually changes the
    /// selection — same no-op-unless-changed, no-op-when-disabled contract
    /// [`super::SegmentedSelect::on_change`] already has.
    pub fn on_change<F>(mut self, handler: F) -> Self
    where
        F: Fn(usize) + 'static,
    {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl Default for RadioGroup {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self::new()
    }
}

impl Component for RadioGroup {
    fn id(&self) -> Option<&str> {
        self.html_id.as_deref()
    }
}

impl LowerToTree for RadioGroup {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let tree = &mut *self.retired.scope(tree);
        let options = std::mem::take(&mut self.options);
        let class = std::mem::take(&mut self.class);
        let disabled = self.disabled;
        let on_change = super::take_handler(tree, &mut self.on_change);
        let id = tree.push_custom_with_actions(parent, "radio_group", class, |actions| {
            let option_actions: Vec<Option<ActionId>> = (0..options.len())
                .map(|index| {
                    on_change.as_ref().map(|handler| {
                        let handler = Rc::clone(handler);
                        actions.register_local(move |ctx| {
                            handler(index);
                            ctx.mark_dirty();
                        })
                    })
                })
                .collect();

            let selected = self.selected.filter(|&index| index < options.len());

            let mut props = json!({
                "options": options,
                "selected": selected,
                "disabled": disabled,
                "option_actions": option_actions,
            });
            if let Some(id) = self.html_id.take() {
                props["id"] = id.into();
            }
            props
        })?;
        declare(tree, id);
        Ok(id)
    }
}

/// Reads `id`'s live `selected`/`disabled`/`options`/`option_actions`
/// props, runs `mutate` against a transient
/// [`crate::headless::RadioGroup`] seeded with that state, writes the
/// (possibly unchanged) result back via [`AppTree::set_custom_props`]
/// unconditionally, and returns the matching `option_actions` entry only
/// when the selection actually moved — mirrors
/// [`super::segmented_select::activate_with`]'s own contract exactly.
///
/// Returns `None` if `id` isn't a `"radio_group"` node, the node is
/// disabled, or it has zero options.
fn activate_with(
    tree: &mut AppTree,
    id: NodeId,
    mutate: impl FnOnce(&mut HeadlessRadioGroup),
) -> Option<ActionId> {
    let node = tree.get(id)?;
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return None;
    };
    if type_name != "radio_group" {
        return None;
    }

    let selected = props
        .get("selected")
        .and_then(|v| v.as_u64())
        .map(|v| v as usize);
    let disabled = props
        .get("disabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let option_count = props
        .get("options")
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    let option_actions: Vec<Option<ActionId>> = props
        .get("option_actions")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    if disabled || option_count == 0 {
        return None;
    }

    let mut headless = HeadlessRadioGroup::builder().option_count(option_count);
    if let Some(selected) = selected {
        headless = headless.selected(selected);
    }
    let mut headless = headless.build();
    mutate(&mut headless);
    let new_selected = headless.selected();

    // Clone the whole props bag and overwrite only `selected` — not
    // rebuilt from a fixed key list — mirroring `segmented_select::
    // activate_with`'s own fix so a node carrying backend-specific
    // overrides doesn't lose them on its first click.
    let mut new_props = props.clone();
    new_props["selected"] = json!(new_selected);
    tree.set_custom_props(id, &new_props);

    if new_selected == selected {
        return None;
    }
    new_selected.and_then(|index| option_actions.get(index).cloned().flatten())
}

/// Select `index` directly — the pointer-click entry point.
pub fn select(tree: &mut AppTree, id: NodeId, index: usize) -> Option<ActionId> {
    activate_with(tree, id, |headless| headless.select(index))
}

/// Move to the next option, **wrapping** past the last back to the first
/// — the `ArrowRight`/`ArrowDown` entry point.
pub fn select_next(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    activate_with(tree, id, |headless| headless.select_next())
}

/// Move to the previous option, wrapping past the first back to the last
/// — the `ArrowLeft`/`ArrowUp` entry point.
pub fn select_previous(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    activate_with(tree, id, |headless| headless.select_previous())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use std::cell::RefCell;

    fn props_of(tree: &AppTree, id: NodeId) -> serde_json::Value {
        let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
            panic!("expected a Custom node")
        };
        props.clone()
    }

    #[test]
    fn radio_group_lowers_to_a_custom_node_with_its_construction_time_state() {
        let app = Mikui::new().child(
            RadioGroup::new()
                .option("Small")
                .option("Medium")
                .option("Large")
                .selected(1),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { type_name, props } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(type_name, "radio_group");
        assert_eq!(
            props["options"],
            serde_json::json!(["Small", "Medium", "Large"])
        );
        assert_eq!(props["selected"], serde_json::json!(1));
        assert_eq!(props["disabled"], serde_json::json!(false));
    }

    #[test]
    fn with_no_selected_call_the_initial_selection_is_null() {
        let app = Mikui::new().child(RadioGroup::new().option("A").option("B"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { props, .. } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(props["selected"], serde_json::Value::Null);
    }

    #[test]
    fn out_of_range_initial_selection_drops_to_null_at_lowering_time() {
        let app = Mikui::new().child(RadioGroup::new().option("A").option("B").selected(99));
        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { props, .. } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(props["selected"], serde_json::Value::Null);
    }

    #[test]
    fn select_moves_the_selection_and_writes_it_back_to_the_tree() {
        let mut app = Mikui::new().child(RadioGroup::new().option("A").option("B").option("C"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        let fired = select(app.tree_mut(), id, 2);
        assert!(fired.is_none(), "no on_change was registered");
        assert_eq!(props_of(app.tree(), id)["selected"], serde_json::json!(2));
    }

    #[test]
    fn select_next_and_previous_wrap_at_the_ends() {
        let mut app = Mikui::new().child(
            RadioGroup::new()
                .option("A")
                .option("B")
                .option("C")
                .selected(0),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        select_previous(app.tree_mut(), id);
        assert_eq!(
            props_of(app.tree(), id)["selected"],
            serde_json::json!(2),
            "previous from the first option must wrap to the last"
        );

        select_next(app.tree_mut(), id);
        assert_eq!(props_of(app.tree(), id)["selected"], serde_json::json!(0));
    }

    #[test]
    fn select_next_from_nothing_selected_lands_on_the_first_option() {
        let mut app = Mikui::new().child(RadioGroup::new().option("A").option("B"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        assert_eq!(
            props_of(app.tree(), id)["selected"],
            serde_json::Value::Null
        );
        select_next(app.tree_mut(), id);
        assert_eq!(props_of(app.tree(), id)["selected"], serde_json::json!(0));
    }

    #[test]
    fn activate_fires_on_change_with_the_new_index() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_in = Rc::clone(&seen);
        let mut app = Mikui::new().child(
            RadioGroup::new()
                .option("A")
                .option("B")
                .option("C")
                .selected(0)
                .on_change(move |index| seen_in.borrow_mut().push(index)),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        let action = select_next(app.tree_mut(), id).expect("on_change registers an action");
        app.tree().actions().fire(action);
        assert_eq!(*seen.borrow(), vec![1]);
    }

    #[test]
    fn activate_preserves_props_it_does_not_own() {
        let mut app = Mikui::new();
        let root = app.tree().root();
        let id = app
            .tree_mut()
            .push_custom(
                root,
                "radio_group",
                json!({"options": ["A", "B"], "selected": 0, "x": 5.0}),
                "",
            )
            .unwrap();

        select_next(app.tree_mut(), id);

        let props = props_of(app.tree(), id);
        assert_eq!(props["selected"], serde_json::json!(1));
        assert_eq!(props["x"], serde_json::json!(5.0));
    }

    #[test]
    fn activate_on_a_disabled_group_is_a_no_op() {
        let mut app = Mikui::new().child(
            RadioGroup::new()
                .option("A")
                .option("B")
                .selected(0)
                .disabled(true),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        assert!(select_next(app.tree_mut(), id).is_none());
        assert_eq!(props_of(app.tree(), id)["selected"], serde_json::json!(0));
    }

    #[test]
    fn activate_on_a_non_radio_group_node_is_a_no_op() {
        let mut app = Mikui::new().child(super::super::Badge::new("x"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        assert!(select_next(app.tree_mut(), id).is_none());
    }
}

#[cfg(test)]
mod field_tests;
