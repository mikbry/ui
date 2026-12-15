use std::rc::Rc;

use mikui_runtime::{ActionId, AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::json;

use super::{Component, LowerToTree, LoweringRegistry};
use crate::headless::Select as HeadlessSelect;

/// Cross-platform `Select` component (#581) — a disclosure trigger plus a
/// listbox of options, exactly one selected, shown only while open. Like
/// `RadioGroup`/`SegmentedSelect`, this lowers to a single `Custom` leaf
/// (`type_name = "select"`) carrying every option as a plain string prop
/// — not `Tabs`' "`View` wrapper plus one panel per tab" shape, since an
/// option here is only ever a label, never arbitrary caller content.
///
/// The runtime uses the shared headless Select for disclosure, navigation
/// and value commitment. Native DOM rendering uses a browser select.
/// Wgpu and WebGPU canvas render the option list in the layout flow.
pub struct Select {
    options: Vec<String>,
    selected: usize,
    disabled: bool,
    html_id: Option<String>,
    class: String,
    retired: mikui_runtime::tree::Retired,
    on_change: Option<Rc<dyn Fn(usize)>>,
}

impl Select {
    pub fn new() -> Self {
        Self {
            options: Vec::new(),
            selected: 0,
            disabled: false,
            html_id: None,
            class: String::new(),
            retired: Default::default(),
            on_change: None,
        }
    }

    pub fn option(mut self, label: impl Into<String>) -> Self {
        self.options.push(label.into());
        self
    }

    /// Override the construction-time selection. Validated once, at
    /// lowering time, against the *final* option count — see
    /// `SelectBuilder::build`'s own clamp.
    pub fn selected(mut self, index: usize) -> Self {
        self.selected = index;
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

impl Default for Select {
    fn default() -> Self {
        Self::new()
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
        let class = std::mem::take(&mut self.class);
        let disabled = self.disabled;
        let on_change = super::take_handler(tree, &mut self.on_change);
        tree.push_custom_with_actions(parent, "select", class, |actions| {
            // One action per possible *committed* index — mirroring
            // `SegmentedSelect::lower_to_tree`'s own `option_actions`, read
            // back by `activate_with` once `confirm` resolves which index
            // actually won.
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

            let selected = if options.is_empty() {
                0
            } else {
                self.selected.min(options.len() - 1)
            };

            let mut props = json!({
                "options": options,
                "selected": selected,
                "open": false,
                "highlighted": selected,
                "disabled": disabled,
                "option_actions": option_actions,
            });
            if let Some(id) = self.html_id.take() {
                props["id"] = id.into();
            }
            props
        })
    }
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
    if type_name != "select" {
        return None;
    }

    let selected = props.get("selected").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let open = props.get("open").and_then(|v| v.as_bool()).unwrap_or(false);
    let highlighted = props
        .get("highlighted")
        .and_then(|v| v.as_u64())
        .map(|v| v as usize)
        .unwrap_or(selected);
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

    let mut headless = HeadlessSelect::builder()
        .option_count(option_count)
        .selected(selected)
        .open(open)
        .highlighted(highlighted)
        .build();
    mutate(&mut headless);
    let new_selected = headless.selected();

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
    option_actions.get(new_selected).cloned().flatten()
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

/// Commits the next option directly, **wrapping** past the last back to
/// the first — bypassing `open`/`highlighted` entirely (closed stays
/// closed; open closes). Exists for `mikui-console`'s own minimal
/// treatment of `Select` (#581): with no mouse and no floating popover
/// to open in a terminal, this backend's `Selectable::Select` renders as
/// a single `RadioGroup`/`Tabs`-style cycling row — Left/Right calling
/// this and [`select_previous`] directly — rather than reproducing the
/// disclosure-list interaction `mikui-wgpu`/`mikui-web` give a real
/// pointer/native widget. No-op if disabled or empty.
pub fn select_next(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    activate_with(tree, id, |headless| {
        let count = headless.option_count();
        if count == 0 {
            return;
        }
        headless.select((headless.selected() + 1) % count);
    })
}

/// Commits the previous option directly, wrapping past the first back to
/// the last (see [`select_next`]'s own doc).
pub fn select_previous(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    activate_with(tree, id, |headless| {
        let count = headless.option_count();
        if count == 0 {
            return;
        }
        headless.select((headless.selected() + count - 1) % count);
    })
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
