use std::rc::Rc;

use mikui_runtime::{ActionId, AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::{json, Value};

use super::{Component, LowerToTree, LoweringRegistry};
use crate::headless::Select as HeadlessSelect;

/// A Native Select option. Labels can be translated independently of values.
pub struct SelectOption {
    value: String,
    label: String,
    disabled: bool,
}

impl SelectOption {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            disabled: false,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

struct OptionMeta {
    value: String,
    disabled: bool,
    group: Option<String>,
    group_start: bool,
}

type ValueHandler = Rc<dyn Fn(&str)>;

/// Single-choice control. Both recipes use the same headless selection,
/// original option indices and actions. Native Select adds form metadata
/// and group headings without inserting synthetic options into that index space.
#[derive(Default)]
pub struct Select {
    options: Vec<String>,
    metadata: Vec<OptionMeta>,
    native: bool,
    label: Option<String>,
    name: Option<String>,
    placeholder: Option<String>,
    required: bool,
    small: bool,
    selected: Option<usize>,
    disabled: bool,
    html_id: Option<String>,
    class: String,
    retired: mikui_runtime::tree::Retired,
    on_change: Option<Rc<dyn Fn(usize)>>,
    on_value_change: Option<ValueHandler>,
}

impl Select {
    pub fn new() -> Self {
        Self::default()
    }

    /// Native Select recipe with an accessible name.
    pub fn native(label: impl Into<String>) -> Self {
        Self {
            native: true,
            label: Some(label.into()),
            ..Self::default()
        }
    }

    /// Legacy options retain their decimal index as the browser form value.
    pub fn option(mut self, label: impl Into<String>) -> Self {
        self.push_option(
            SelectOption::new(self.options.len().to_string(), label),
            None,
            false,
        );
        self
    }

    fn push_option(&mut self, option: SelectOption, group: Option<&str>, start: bool) {
        self.options.push(option.label);
        self.metadata.push(OptionMeta {
            value: option.value,
            disabled: option.disabled,
            group: group.map(str::to_owned),
            group_start: start,
        });
    }

    pub fn item(mut self, option: SelectOption) -> Self {
        self.native = true;
        self.push_option(option, None, false);
        self
    }

    pub fn group(
        mut self,
        label: impl Into<String>,
        options: impl IntoIterator<Item = SelectOption>,
    ) -> Self {
        self.native = true;
        let label = label.into();
        for (i, option) in options.into_iter().enumerate() {
            self.push_option(option, Some(&label), i == 0);
        }
        self
    }

    /// A disabled, empty-valued prompt until a real option is committed.
    pub fn placeholder(mut self, prompt: impl Into<String>) -> Self {
        self.native = true;
        self.placeholder = Some(prompt.into());
        self
    }

    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    pub fn small(mut self, small: bool) -> Self {
        self.native = true;
        self.small = small;
        self
    }

    /// Receives the submitted value on the same commit as `on_change`.
    pub fn on_value_change(mut self, handler: impl Fn(&str) + 'static) -> Self {
        self.on_value_change = Some(Rc::new(handler));
        self
    }

    /// Override the construction-time selection. Validated once, at
    /// lowering time, against the *final* option count — see
    /// `SelectBuilder::build`'s own clamp.
    pub fn selected(mut self, index: usize) -> Self {
        self.selected = Some(index);
        self
    }

    /// Stable DOM id for the select.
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

    /// Fires with the newly committed index once an open list's
    /// highlighted option is confirmed (Enter/Space/click) — never while
    /// merely browsing with the highlight, matching
    /// [`crate::headless::Select`]'s own "preview nothing until
    /// committed" contract.
    pub fn on_change<F>(mut self, handler: F) -> Self
    where
        F: Fn(usize) + 'static,
    {
        self.on_change = Some(Rc::new(handler));
        self
    }

    pub fn options(&self) -> &[String] {
        &self.options
    }
}

impl Component for Select {
    fn id(&self) -> Option<&str> {
        self.html_id.as_deref()
    }
}

impl LowerToTree for Select {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let tree = &mut *self.retired.scope(tree);
        let options = std::mem::take(&mut self.options);
        let metadata = std::mem::take(&mut self.metadata);
        let enabled = |i: usize| !metadata[i].disabled;
        let first = (0..options.len()).find(|&i| enabled(i));
        let selected = self
            .selected
            .map(|i| i.min(options.len().saturating_sub(1)))
            .filter(|&i| i < options.len() && enabled(i))
            .or(first.filter(|_| self.placeholder.is_none()))
            .or((!self.native).then_some(0));
        let mut props = json!({
            "options": options,
            "selected": selected,
            "open": false,
            "highlighted": selected.or(first),
            "disabled": self.disabled,
        });
        if self.native {
            props["option_meta"] = Value::Array(
                metadata
                    .iter()
                    .map(|meta| {
                        json!({
                            "value": meta.value, "disabled": meta.disabled,
                            "group": meta.group, "group_start": meta.group_start,
                        })
                    })
                    .collect(),
            );
            props["default_selected"] = json!(selected);
            props["label"] = json!(self.label);
            props["placeholder"] = json!(self.placeholder);
            props["small"] = json!(self.small);
        }
        if let Some(name) = &self.name {
            props["name"] = json!(name);
        }
        if self.required {
            props["required"] = json!(true);
        }
        if let Some(id) = self.html_id.take() {
            props["id"] = id.into();
        }
        // Finish fallible construction before allocating callbacks. Ownership
        // follows the node, independent of subsequent changes to its props.
        let id = tree.push_custom(parent, "select", props, std::mem::take(&mut self.class))?;
        let on_change = super::take_handler(tree, &mut self.on_change);
        let on_value_change = super::take_handler(tree, &mut self.on_value_change);
        let actions: Vec<Option<ActionId>> = metadata
            .iter()
            .enumerate()
            .map(|(index, meta)| {
                if !enabled(index) || (on_change.is_none() && on_value_change.is_none()) {
                    return None;
                }
                let change = on_change.clone();
                let value_change = on_value_change.clone();
                let value = meta.value.clone();
                tree.register_node_action(id, move |ctx| {
                    if let Some(handler) = &change {
                        handler(index);
                    }
                    if let Some(handler) = &value_change {
                        handler(&value);
                    }
                    ctx.mark_dirty();
                })
            })
            .collect();

        let NodeKind::Custom { props, .. } = &mut tree.get_mut(id).unwrap().kind else {
            unreachable!()
        };
        props["option_actions"] = json!(actions);
        Ok(id)
    }
}

/// A presentation row. Only options have indices in the shared model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row<'a> {
    Group(&'a str),
    Option {
        index: usize,
        label: &'a str,
        disabled: bool,
    },
}

/// The common mapping between layout rows and committed option indices.
pub fn rows(props: &Value) -> impl Iterator<Item = Row<'_>> {
    props["options"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .flat_map(move |(index, label)| {
            let meta = &props["option_meta"][index];
            let heading = meta["group"]
                .as_str()
                .filter(|_| meta["group_start"] == true)
                .map(Row::Group);
            heading.into_iter().chain(std::iter::once(Row::Option {
                index,
                label: label.as_str().unwrap_or_default(),
                disabled: meta["disabled"] == true,
            }))
        })
}

/// Rows shown by a renderer with a bounded option panel. Native selects can
/// continue to expose all options through `rows`.
pub fn visible_rows(props: &Value) -> impl Iterator<Item = Row<'_>> {
    let total = rows(props).count();
    let limit = props["visible_rows"].as_u64().unwrap_or(total as u64) as usize;
    let highlighted = props["highlighted"]
        .as_u64()
        .map(|value| value as usize)
        .or_else(|| selected_index(props));
    let first = if limit == 0 || total <= limit {
        0
    } else {
        rows(props)
            .position(|row| matches!(row, Row::Option { index, .. } if Some(index) == highlighted))
            .unwrap_or(0)
            .saturating_sub(limit / 2)
            .min(total - limit)
    };
    rows(props).skip(first).take(limit)
}

pub fn selected_index(props: &Value) -> Option<usize> {
    props["selected"]
        .as_u64()
        .map(|i| i as usize)
        .or_else(|| props.get("selected").is_none().then_some(0))
}

pub fn trigger_label(props: &Value) -> &str {
    selected_index(props)
        .and_then(|i| props["options"][i].as_str())
        .or_else(|| props["placeholder"].as_str())
        .unwrap_or_default()
}

/// Resolve the current form value from the committed index, never the highlight.
pub fn selected_value(props: &Value) -> Option<&str> {
    props["option_meta"][selected_index(props)?]["value"].as_str()
}

/// Reads `id`'s live `selected`/`open`/`highlighted`/`disabled`/
/// `options`/`option_actions` props, replays `mutate` against a
/// transient [`HeadlessSelect`] seeded with that *exact* live state (not
/// just `selected`, unlike `segmented_select`'s/`tabs`' own
/// `activate_with` — `Select` additionally persists `open`/`highlighted`
/// across calls, since unlike those two, browsing an open list's
/// highlight must survive from one key press to the next without
/// committing), writes the result back via [`AppTree::set_custom_props`]
/// unconditionally, and returns the matching `option_actions` entry only
/// when `confirm` actually committed a *changed* selection — mirroring
/// [`super::toggle::activate`]'s "always write back, the caller always
/// marks dirty regardless of the return value" contract.
///
/// Returns `None` if `id` isn't a `"select"` node, the node is disabled,
/// or it has zero options.
fn activate_with(
    tree: &mut AppTree,
    id: NodeId,
    mutate: impl FnOnce(&mut HeadlessSelect),
) -> Option<ActionId> {
    let node = tree.get(id)?;
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return None;
    };
    if type_name != "select" || props["disabled"] == true {
        return None;
    }
    let selected = selected_index(props);
    let mut builder = HeadlessSelect::builder()
        .trigger()
        .open(props["open"] == true);
    for row in rows(props) {
        if let Row::Option {
            label, disabled, ..
        } = row
        {
            builder = if disabled {
                builder.item_disabled(label)
            } else {
                builder.item(label)
            };
        }
    }
    if let Some(index) = selected {
        builder = builder.value(index);
    }
    if let Some(index) = props["highlighted"]
        .as_u64()
        .map(|i| i as usize)
        .or(selected)
    {
        builder = builder.highlighted(index);
    }
    let mut headless = builder.build();
    if headless.items().iter().all(|item| item.is_disabled()) {
        return None;
    }
    mutate(&mut headless);
    let new_selected = headless.value();

    // Clone the whole props bag and overwrite only the live fields —
    // not rebuilt from a fixed key list — mirroring `toggle::activate`'s
    // own fix so a node carrying backend-specific overrides doesn't lose
    // them on its first interaction.
    let mut new_props = props.clone();
    new_props["selected"] = json!(new_selected);
    new_props["open"] = json!(headless.is_open());
    new_props["highlighted"] = json!(headless.highlighted());
    tree.set_custom_props(id, &new_props);

    if new_selected == selected {
        return None;
    }
    let index = new_selected?;
    super::calendar::change_caption(tree, id, index);
    serde_json::from_value(new_props["option_actions"][index].clone()).ok()
}

/// Restore a browser form's default without firing change callbacks.
pub fn reset(tree: &mut AppTree, id: NodeId) {
    let Some(NodeKind::Custom { type_name, props }) = tree.get(id).map(|node| &node.kind) else {
        return;
    };
    if type_name != "select" || props.get("default_selected").is_none() {
        return;
    }
    let mut props = props.clone();
    props["selected"] = props["default_selected"].clone();
    props["highlighted"] = props["selected"].clone();
    props["open"] = json!(false);
    tree.set_custom_props(id, &props);
}

/// Opens the list — the trigger-click/`ArrowDown`-while-closed entry
/// point.
pub fn open(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    activate_with(tree, id, |headless| headless.open())
}

/// Closes the list without committing the highlight — the Escape entry
/// point.
pub fn close(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    activate_with(tree, id, |headless| headless.close())
}

pub fn toggle(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    activate_with(tree, id, |headless| headless.toggle())
}

/// Commits the live highlight into the selection and closes — the
/// Enter/Space-while-open entry point.
pub fn confirm(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    activate_with(tree, id, |headless| headless.confirm())
}

/// Commits `index` directly — the click-an-option entry point, where
/// there is no separate highlight-then-confirm gesture to replay (works
/// whether the list is open or closed when the click lands).
pub fn select(tree: &mut AppTree, id: NodeId, index: usize) -> Option<ActionId> {
    activate_with(tree, id, |headless| headless.select(index))
}

/// Moves the highlight to the next option (opening a closed select
/// first, seeded at the current selection) — the `ArrowDown` entry
/// point.
pub fn highlight_next(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    activate_with(tree, id, |headless| {
        if headless.is_open() {
            headless.highlight_next();
        } else {
            headless.open();
        }
    })
}

/// Moves the highlight to the previous option (opening a closed select
/// first) — the `ArrowUp` entry point (see [`highlight_next`]).
pub fn highlight_previous(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    activate_with(tree, id, |headless| {
        if headless.is_open() {
            headless.highlight_previous();
        } else {
            headless.open();
        }
    })
}

/// Handle a trigger key through the same model on retained hosts.
pub fn key_down(tree: &mut AppTree, id: NodeId, key: &str) -> Option<ActionId> {
    use crate::headless::KeyboardInteractable;
    activate_with(tree, id, |select| select.handle_key_down(key))
}

/// Console Left/Right cycling commits immediately, skipping disabled items.
fn cycle(tree: &mut AppTree, id: NodeId, forward: bool) -> Option<ActionId> {
    activate_with(tree, id, |select| {
        select.close();
        select.open();
        if select.value().is_none() {
            if !forward {
                select.highlight_last();
            }
        } else if forward {
            select.highlight_next();
        } else {
            select.highlight_previous();
        }
        select.confirm();
    })
}

pub fn select_next(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    cycle(tree, id, true)
}

pub fn select_previous(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    cycle(tree, id, false)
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

    fn grouped() -> Select {
        Select::native("Language")
            .placeholder("Choose")
            .name("language")
            .required(true)
            .group(
                "Compiled",
                [
                    SelectOption::new("rs", "Rust"),
                    SelectOption::new("cpp", "C++").disabled(true),
                ],
            )
            .group("Other", [SelectOption::new("js", "JavaScript")])
            .item(SelectOption::new("other", "Other"))
    }

    #[test]
    fn removing_select_retires_only_its_original_option_actions() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let registry = LoweringRegistry::with_defaults();
        let external = tree.actions_mut().register_remote();
        let mut previous = Vec::new();
        for mut control in [
            grouped().on_value_change(|_| {}),
            Select::new().option("A").option("B").on_change(|_| {}),
        ] {
            let id = control.lower_to_tree(&mut tree, root, &registry).unwrap();
            let mut props = props_of(&tree, id);
            let actions: Vec<Option<ActionId>> =
                serde_json::from_value(props["option_actions"].clone()).unwrap();
            let owned: Vec<_> = actions.into_iter().flatten().collect();
            assert_eq!(
                owned.len(),
                if props["option_meta"].is_array() {
                    3
                } else {
                    2
                }
            );
            assert!(owned.iter().all(|&action| tree.actions().contains(action)));
            assert!(previous
                .iter()
                .all(|&action| !tree.actions().contains(action)));

            // A host can replace the props. Referencing an existing ID does
            // not transfer its ownership to the Select.
            props["option_actions"] = json!([external]);
            tree.set_custom_props(id, &props);
            tree.remove_node(id).unwrap();
            assert!(tree.actions().contains(external));
            assert!(owned.iter().all(|&action| !tree.actions().contains(action)));
            previous = owned;
        }
    }

    #[test]
    fn native_select_commits_original_index_and_value_once() {
        let indices = Rc::new(RefCell::new(Vec::new()));
        let values = Rc::new(RefCell::new(Vec::new()));
        let (i, v) = (indices.clone(), values.clone());
        let mut app = Mikui::new().child(
            grouped()
                .on_change(move |index| i.borrow_mut().push(index))
                .on_value_change(move |value| v.borrow_mut().push(value.to_owned())),
        );
        let tree = app.tree_mut();
        let id = tree.get(tree.root()).unwrap().children[0];
        let props = props_of(tree, id);
        assert!(props["selected"].is_null());
        assert_eq!(trigger_label(&props), "Choose");
        assert_eq!(rows(&props).count(), 6);
        assert!(props["option_actions"][1].is_null());

        open(tree, id);
        assert!(select(tree, id, 1).is_none());
        assert_eq!(props_of(tree, id)["open"], true);
        highlight_next(tree, id);
        assert_eq!(props_of(tree, id)["highlighted"], 2);
        key_down(tree, id, "Escape");
        assert_eq!(selected_value(&props_of(tree, id)), None);
        open(tree, id);
        assert_eq!(props_of(tree, id)["highlighted"], 0);
        highlight_next(tree, id);
        let action = confirm(tree, id).unwrap();
        assert!(values.borrow().is_empty());
        tree.fire_action(action);
        assert_eq!(selected_value(&props_of(tree, id)), Some("js"));
        assert_eq!(trigger_label(&props_of(tree, id)), "JavaScript");
        assert!(select(tree, id, 2).is_none());
        assert_eq!(*indices.borrow(), [2]);
        assert_eq!(*values.borrow(), ["js"]);
        reset(tree, id);
        assert_eq!(trigger_label(&props_of(tree, id)), "Choose");
        assert_eq!(values.borrow().len(), 1);
    }

    #[test]
    fn native_select_cycles_from_a_prompt_and_skips_disabled_items_both_ways() {
        let mut app = Mikui::new().child(grouped().selected(1));
        let tree = app.tree_mut();
        let id = tree.get(tree.root()).unwrap().children[0];
        assert_eq!(selected_value(&props_of(tree, id)), None);
        for (forward, expected) in [(true, "rs"), (true, "js"), (false, "rs"), (false, "other")] {
            if forward {
                select_next(tree, id);
            } else {
                select_previous(tree, id);
            }
            assert_eq!(selected_value(&props_of(tree, id)), Some(expected));
            assert_eq!(props_of(tree, id)["open"], false);
        }
    }

    #[test]
    fn native_select_disabled_defaults_never_commit() {
        let unavailable = || SelectOption::new("a", "A").disabled(true);
        let mut app = Mikui::new()
            .child(
                Select::native("One")
                    .item(unavailable())
                    .item(SelectOption::new("b", "B")),
            )
            .child(Select::native("None").item(unavailable()))
            .child(grouped().disabled(true));
        let tree = app.tree_mut();
        let ids = tree.get(tree.root()).unwrap().children.clone();
        assert_eq!(selected_value(&props_of(tree, ids[0])), Some("b"));
        for &id in &ids[1..] {
            let before = props_of(tree, id);
            open(tree, id);
            select(tree, id, 0);
            select_next(tree, id);
            assert_eq!(before, props_of(tree, id));
        }
    }

    #[test]
    fn select_lowers_to_a_custom_node_with_its_construction_time_state() {
        let app = Mikui::new().child(
            Select::new()
                .option("Light")
                .option("Dark")
                .option("System")
                .selected(1),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];
        let props = props_of(app.tree(), id);
        assert_eq!(
            props["options"],
            serde_json::json!(["Light", "Dark", "System"])
        );
        assert_eq!(props["selected"], serde_json::json!(1));
        assert_eq!(props["highlighted"], serde_json::json!(1));
        assert_eq!(props["open"], serde_json::json!(false));
        assert_eq!(props["disabled"], serde_json::json!(false));
    }

    #[test]
    fn out_of_range_initial_selection_clamps_at_lowering_time() {
        let app = Mikui::new().child(Select::new().option("A").option("B").selected(99));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];
        assert_eq!(props_of(app.tree(), id)["selected"], serde_json::json!(1));
    }

    #[test]
    fn open_seeds_the_highlight_and_toggle_closes_again() {
        let mut app = Mikui::new().child(Select::new().option("A").option("B").selected(1));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        open(app.tree_mut(), id);
        let props = props_of(app.tree(), id);
        assert_eq!(props["open"], serde_json::json!(true));
        assert_eq!(props["highlighted"], serde_json::json!(1));

        toggle(app.tree_mut(), id);
        assert_eq!(props_of(app.tree(), id)["open"], serde_json::json!(false));
    }

    #[test]
    fn highlight_next_then_confirm_commits_and_fires_on_change_once() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_in = Rc::clone(&seen);
        let mut app = Mikui::new().child(
            Select::new()
                .option("A")
                .option("B")
                .option("C")
                .on_change(move |index| seen_in.borrow_mut().push(index)),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        highlight_next(app.tree_mut(), id); // opens, seeded at 0
        highlight_next(app.tree_mut(), id); // 0 -> 1
        highlight_next(app.tree_mut(), id); // 1 -> 2
        let action = confirm(app.tree_mut(), id).expect("on_change registers an action");
        app.tree().actions().fire(action);

        let props = props_of(app.tree(), id);
        assert_eq!(props["selected"], serde_json::json!(2));
        assert_eq!(props["open"], serde_json::json!(false));
        assert_eq!(*seen.borrow(), vec![2]);
    }

    #[test]
    fn escape_equivalent_close_does_not_commit_the_highlight() {
        let mut app = Mikui::new().child(Select::new().option("A").option("B").selected(0));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        open(app.tree_mut(), id);
        highlight_next(app.tree_mut(), id);
        close(app.tree_mut(), id);

        let props = props_of(app.tree(), id);
        assert_eq!(props["open"], serde_json::json!(false));
        assert_eq!(
            props["selected"],
            serde_json::json!(0),
            "closing must not commit the highlight"
        );
    }

    #[test]
    fn select_an_index_directly_commits_it_in_one_step() {
        let mut app = Mikui::new().child(Select::new().option("A").option("B").option("C"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        select(app.tree_mut(), id, 2);

        let props = props_of(app.tree(), id);
        assert_eq!(props["selected"], serde_json::json!(2));
        assert_eq!(props["open"], serde_json::json!(false));
    }

    #[test]
    fn select_next_and_previous_wrap_at_the_ends_without_ever_opening() {
        let mut app = Mikui::new().child(Select::new().option("A").option("B").option("C"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        select_previous(app.tree_mut(), id); // wraps 0 -> 2
        assert_eq!(props_of(app.tree(), id)["selected"], serde_json::json!(2));
        assert_eq!(props_of(app.tree(), id)["open"], serde_json::json!(false));

        select_next(app.tree_mut(), id); // wraps 2 -> 0
        assert_eq!(props_of(app.tree(), id)["selected"], serde_json::json!(0));
        assert_eq!(props_of(app.tree(), id)["open"], serde_json::json!(false));
    }

    #[test]
    fn activate_on_a_disabled_select_is_a_no_op() {
        let mut app = Mikui::new().child(Select::new().option("A").option("B").disabled(true));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];
        assert!(open(app.tree_mut(), id).is_none());
        assert_eq!(props_of(app.tree(), id)["open"], serde_json::json!(false));
    }

    #[test]
    fn activate_on_a_non_select_node_is_a_no_op() {
        let mut app = Mikui::new().child(crate::components::View::new());
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];
        assert!(open(app.tree_mut(), id).is_none());
    }

    #[test]
    fn activate_preserves_props_it_does_not_own() {
        let mut app = Mikui::new();
        let root = app.tree().root();
        let id = app
            .tree_mut()
            .push_custom(
                root,
                "select",
                json!({
                    "options": ["A", "B"], "selected": 0, "open": false,
                    "highlighted": 0, "x": 5.0,
                }),
                "",
            )
            .unwrap();

        open(app.tree_mut(), id);

        assert_eq!(
            props_of(app.tree(), id)["x"],
            serde_json::json!(5.0),
            "a prop this component doesn't own must survive a write-back"
        );
    }
}
