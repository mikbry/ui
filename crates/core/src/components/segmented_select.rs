use std::rc::Rc;

use mikui_runtime::reconcile::Facts;
use mikui_runtime::{ActionId, AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::json;

use super::{Component, LowerToTree, LoweringRegistry};
use crate::headless::SegmentedSelect as HeadlessSegmentedSelect;

/// `selected` is a start value, which the component then owns.
const FACTS: Facts = Facts {
    own_props: &["selected"],
    action_props: &["option_actions.*"],
    ..Facts::NONE
};

/// Cross-platform `SegmentedSelect`/"Toggle Group" component (#580) — a
/// small, fixed set of mutually-exclusive options (language picker, a
/// small enum choice) selectable by index.
///
/// Like [`super::Toggle`], this lowers through the
/// [`NodeKind::Custom`] extension slot (`type_name = "segmented_select"`)
/// — see [`super::MenuList`]'s doc for why. `mikui-graphics`'s
/// `components::segmented_select`/`crate::headless::SegmentedSelect`
/// predate this issue but, before #580, had no `AppTree` wiring on *any*
/// backend. This builder is `mikui-core`'s declarative front door onto
/// that same headless logic.
///
/// `on_change` fires with the *newly selected* index — one fixed-outcome
/// [`ActionId`] per option, registered at construction time (only if
/// `.on_change(...)` was set), the same mechanism [`super::MenuList::
/// on_select`] uses per item: activation returns only an action id, and the
/// option count is fixed at construction time (unlike [`super::Slider`]'s
/// continuous range), so "one action per possible outcome" scales here the
/// same way it does for `MenuList`.
///
/// Every backend's activation path drives the live selection through
/// [`select`]/[`select_next`]/[`select_previous`] below — the single
/// place a transient [`crate::headless::SegmentedSelect`] actually runs.
pub struct SegmentedSelect {
    options: Vec<String>,
    selected: usize,
    disabled: bool,
    class: String,
    retired: mikui_runtime::tree::Retired,
    on_change: Option<Rc<dyn Fn(usize)>>,
    origin: crate::origin::Origin,
}

impl SegmentedSelect {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            options: Vec::new(),
            selected: 0,
            disabled: false,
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
    /// `.option(...)` calls); an out-of-range index clamps to the last
    /// option, matching [`crate::headless::SegmentedSelectBuilder::build`]'s
    /// own clamp.
    pub fn selected(mut self, index: usize) -> Self {
        self.selected = index;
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
    /// selection (never when the click/key press lands on the
    /// already-selected option, and never on a disabled node — same
    /// no-op-unless-changed contract [`crate::headless::SegmentedSelect::
    /// select`] already has).
    pub fn on_change<F>(mut self, handler: F) -> Self
    where
        F: Fn(usize) + 'static,
    {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl Default for SegmentedSelect {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self::new()
    }
}

impl Component for SegmentedSelect {}

impl LowerToTree for SegmentedSelect {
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

        let option_actions: Vec<Option<ActionId>> = (0..options.len())
            .map(|index| {
                on_change.as_ref().map(|handler| {
                    let handler = Rc::clone(handler);
                    tree.actions_mut().register_local(move |ctx| {
                        handler(index);
                        ctx.mark_dirty();
                    })
                })
            })
            .collect();

        let selected = if options.is_empty() {
            0
        } else {
            self.selected.min(options.len() - 1)
        };

        let props = json!({
            "options": options,
            "selected": selected,
            "disabled": disabled,
            "option_actions": option_actions,
        });
        let id = tree.push_custom(parent, "segmented_select", props, class)?;
        tree.own_actions(id, option_actions.into_iter().flatten());
        tree.set_facts(id, &FACTS);
        let selected = json!(selected);
        tree.set_before_compare(id, move |live, id, kind| {
            super::keep_in_range(live, id, kind, ("selected", &selected), "options");
        });
        Ok(id)
    }
}

/// Reads `id`'s live `selected`/`disabled`/`options`/`option_actions`
/// props, runs `mutate` against a transient
/// [`crate::headless::SegmentedSelect`] seeded with that state, writes the
/// (possibly unchanged) result back via [`AppTree::set_custom_props`]
/// unconditionally, and returns the matching `option_actions` entry only
/// when the selection actually moved — mirroring
/// [`super::toggle::activate`]'s "always write back, the caller always
/// marks dirty regardless of the return value" contract, so a click/key
/// press that lands on the already-selected option (or a keyboard step
/// clamped at either end) still redraws rather than going stale.
///
/// Returns `None` if `id` isn't a `"segmented_select"` node, the node is
/// disabled, or it has zero options.
fn activate_with(
    tree: &mut AppTree,
    id: NodeId,
    mutate: impl FnOnce(&mut HeadlessSegmentedSelect),
) -> Option<ActionId> {
    let node = tree.get(id)?;
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return None;
    };
    if type_name != "segmented_select" {
        return None;
    }

    let selected = props.get("selected").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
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

    let mut headless = HeadlessSegmentedSelect::builder()
        .option_count(option_count)
        .selected(selected)
        .build();
    mutate(&mut headless);
    let new_selected = headless.selected();

    // Clone the whole props bag and overwrite only `selected` — not
    // rebuilt from a fixed key list — mirroring `toggle::activate`'s own
    // fix so a node carrying backend-specific overrides (e.g. a future
    // `mikui-graphics` `x`/`y`/`width`/`height`) doesn't lose them on its
    // first click.
    let mut new_props = props.clone();
    new_props["selected"] = json!(new_selected);
    tree.set_custom_props(id, &new_props);

    if new_selected == selected {
        return None;
    }
    option_actions.get(new_selected).cloned().flatten()
}

/// Select `index` directly — the pointer-click entry point. Clamped by
/// the headless type the same way [`crate::headless::SegmentedSelect::
/// select`] always is.
pub fn select(tree: &mut AppTree, id: NodeId, index: usize) -> Option<ActionId> {
    activate_with(tree, id, |headless| headless.select(index))
}

/// Move to the next option — the `ArrowRight`/`ArrowDown` entry point.
pub fn select_next(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    activate_with(tree, id, |headless| headless.select_next())
}

/// Move to the previous option — the `ArrowLeft`/`ArrowUp` entry point.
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
    fn segmented_select_lowers_to_a_custom_node_with_its_construction_time_state() {
        let app = Mikui::new().child(
            SegmentedSelect::new()
                .option("EN")
                .option("FR")
                .option("DE")
                .selected(1),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { type_name, props } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(type_name, "segmented_select");
        assert_eq!(props["options"], serde_json::json!(["EN", "FR", "DE"]));
        assert_eq!(props["selected"], serde_json::json!(1));
        assert_eq!(props["disabled"], serde_json::json!(false));
    }

    #[test]
    fn out_of_range_initial_selection_clamps_at_lowering_time() {
        let app = Mikui::new().child(SegmentedSelect::new().option("A").option("B").selected(99));
        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { props, .. } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(props["selected"], serde_json::json!(1));
    }

    #[test]
    fn select_moves_the_selection_and_writes_it_back_to_the_tree() {
        let mut app =
            Mikui::new().child(SegmentedSelect::new().option("A").option("B").option("C"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        let fired = select(app.tree_mut(), id, 2);
        assert!(fired.is_none(), "no on_change was registered");
        assert_eq!(props_of(app.tree(), id)["selected"], serde_json::json!(2));
    }

    #[test]
    fn select_on_the_already_selected_option_is_a_no_op_that_still_writes_back() {
        let mut app = Mikui::new().child(SegmentedSelect::new().option("A").option("B"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        assert_eq!(props_of(app.tree(), id)["selected"], serde_json::json!(0));
        assert!(select(app.tree_mut(), id, 0).is_none());
        assert_eq!(props_of(app.tree(), id)["selected"], serde_json::json!(0));
    }

    #[test]
    fn select_next_and_previous_clamp_instead_of_wrapping() {
        let mut app =
            Mikui::new().child(SegmentedSelect::new().option("A").option("B").option("C"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        assert!(
            select_previous(app.tree_mut(), id).is_none(),
            "already at 0"
        );
        assert_eq!(props_of(app.tree(), id)["selected"], serde_json::json!(0));

        select_next(app.tree_mut(), id);
        select_next(app.tree_mut(), id);
        assert_eq!(props_of(app.tree(), id)["selected"], serde_json::json!(2));
        assert!(
            select_next(app.tree_mut(), id).is_none(),
            "already at the last option"
        );
    }

    #[test]
    fn activate_fires_on_change_with_the_new_index() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_in = Rc::clone(&seen);
        let mut app = Mikui::new().child(
            SegmentedSelect::new()
                .option("A")
                .option("B")
                .option("C")
                .on_change(move |index| seen_in.borrow_mut().push(index)),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        let action = select_next(app.tree_mut(), id).expect("on_change registers an action");
        app.tree().actions().fire(action);
        assert_eq!(*seen.borrow(), vec![1]);

        let action = select(app.tree_mut(), id, 2).expect("on_change registers an action");
        app.tree().actions().fire(action);
        assert_eq!(*seen.borrow(), vec![1, 2]);
    }

    #[test]
    fn activate_preserves_props_it_does_not_own() {
        let mut app = Mikui::new();
        let root = app.tree().root();
        let id = app
            .tree_mut()
            .push_custom(
                root,
                "segmented_select",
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
    fn activate_on_a_disabled_select_is_a_no_op() {
        let mut app = Mikui::new().child(
            SegmentedSelect::new()
                .option("A")
                .option("B")
                .disabled(true),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        assert!(select_next(app.tree_mut(), id).is_none());
        assert_eq!(props_of(app.tree(), id)["selected"], serde_json::json!(0));
    }

    #[test]
    fn activate_on_a_non_segmented_select_node_is_a_no_op() {
        let mut app = Mikui::new().child(super::super::Badge::new("x"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        assert!(select_next(app.tree_mut(), id).is_none());
    }
}
