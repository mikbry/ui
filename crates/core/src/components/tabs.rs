use std::rc::Rc;

use mikui_runtime::reconcile::Facts;
use mikui_runtime::{ActionId, AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::json;

use super::{Component, Identities, Identity, LowerToTree, LoweringRegistry};
use crate::headless::Tabs as HeadlessTabs;

/// `selected` is a start value, which the component then owns.
const BAR: Facts = Facts {
    own_props: &["selected"],
    ..DECIDED_BAR
};

/// The view gives the selection.
const DECIDED_BAR: Facts = Facts {
    action_props: &["tab_actions.*"],
    ..Facts::NONE
};

const PANEL: Facts = Facts {
    own_classes: &["hidden"],
    ..Facts::NONE
};

/// The panels follow the tab the bar keeps.
fn declare(
    tree: &mut AppTree,
    bar: NodeId,
    decided: bool,
    selected: serde_json::Value,
    tabs: Identities,
) {
    tree.set_facts(bar, if decided { &DECIDED_BAR } else { &BAR });
    tree.set_binding(bar, tabs.clone());
    tree.set_before_compare(bar, move |live, id, kind| {
        // A decided position is the application's.
        if !decided {
            super::follow_item(live, id, kind, "selected", &tabs);
        }
        super::keep_in_range(live, id, kind, ("selected", &selected), "labels");
    });
    tree.set_after_run(bar, |tree, bar, _| {
        let Some(node) = tree.get(bar) else { return };
        let (Some(wrapper), NodeKind::Custom { props, .. }) = (node.parent, &node.kind) else {
            return;
        };
        let selected = props["selected"].as_u64().unwrap_or(0) as usize;
        update_panel_visibility(tree, wrapper, selected);
    });
}

/// Cross-platform `Tabs` component (#581) — a small, fixed set of
/// mutually-exclusive panels, exactly one visible at a time, switched by a
/// row of triggers. See [`crate::headless::Tabs`]'s own doc for the one
/// behavioral difference from [`super::SegmentedSelect`]: wrapping arrow
/// navigation (the W3C APG "Tabs" pattern).
///
/// ## Why a `View` wrapper, not a single `Custom` node with children
///
/// Every other #580/#581 extension (`Toggle`, `Checkbox`, `RadioGroup`,
/// `Separator`, `Textarea`, …) lowers to one `Custom` leaf node — but a
/// Tabs panel's content is arbitrary caller-supplied subtree, not a fixed
/// prop schema, so it cannot be squeezed into `props` the way a label
/// string or a `checked` bool can. The natural shape would be a `Custom`
/// node that *also* has real children — but `mikui_layout` always treats
/// `Custom` as a measured leaf (`crates/graphics/src/walker.rs`'s own module
/// doc, "one gap this leaves"): a renderer that returns `RecurseChildren`
/// gets children with no entry in the `LayoutResult` at all, falling back
/// to a zero-size rect at the renderer's own cursor position — every panel
/// would paint on top of the same point rather than flowing. No registered
/// wgpu renderer exercises `RecurseChildren` today; teaching `mikui-layout`
/// a real "lay out this `Custom` node's children" path is its own
/// follow-up, not something to fold into this issue's `Tabs` scope.
///
/// So `Tabs` lowers to a plain `View` (the `.class(...)` the caller gave
/// it) containing, in order: one `"tabs"` `Custom` leaf (the trigger bar —
/// labels only, no children, exactly like every other #580/#581 extension)
/// followed by one panel `View` per tab (class `""`, plus
/// `"hidden"` on every panel but the selected one). Every backend's own
/// generic `View`-children recursion already lays out and paints the
/// panels correctly — no backend needs a dedicated "tabs has children"
/// code path at all. [`select`]/[`select_next`]/[`select_previous`] are
/// the *only* write path into a `Tabs`' selection precisely so they can
/// keep the trigger bar's own `selected` prop and the panels' `hidden`
/// classes in lock-step — a caller (or a future backend) that wrote
/// `selected` by any other route would desync the two.
pub struct Tabs {
    tabs: Vec<(String, Box<dyn Component>)>,
    selected: usize,
    /// `selected` is the application's.
    decided: bool,
    disabled: bool,
    class: String,
    retired: mikui_runtime::tree::Retired,
    on_change: Option<Rc<dyn Fn(usize)>>,
    origin: crate::origin::Origin,
}

impl Tabs {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            tabs: Vec::new(),
            selected: 0,
            decided: false,
            disabled: false,
            class: String::new(),
            retired: Default::default(),
            on_change: None,
        }
    }

    /// Append a tab: its trigger label, and the content its panel shows
    /// while selected. Pass a [`super::View`] built up with multiple
    /// `.child(...)` calls for a panel that needs more than one element.
    pub fn tab(mut self, label: impl Into<String>, content: impl Component + 'static) -> Self {
        self.tabs.push((label.into(), Box::new(content)));
        self
    }

    /// The tab selected at the start. The component owns the selection
    /// afterwards. Validated at lowering time against
    /// the *final* tab count (can be called before or after `.tab(...)`
    /// calls); an out-of-range index clamps to the last tab, matching
    /// [`crate::headless::TabsBuilder::build`]'s own behavior.
    ///
    /// When a view runs again, the chosen tab is found by the key of its
    /// content, or by its label.
    /// What is inside a panel, such as typed text, moves with its tab only when
    /// the content has a key, from [`Cx::component`](crate::application::Cx::component).
    pub fn default_selected(mut self, index: usize) -> Self {
        self.selected = index;
        self
    }

    /// The selected tab, decided by the application. A choice reports the
    /// wanted index to [`on_change`](Self::on_change) and changes nothing. An
    /// index out of range is clamped as in
    /// [`default_selected`](Self::default_selected).
    pub fn selected(mut self, index: usize) -> Self {
        self.selected = index;
        self.decided = true;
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
    /// selection, or asks for another one when the application decides
    /// [`selected`](Self::selected) — same no-op-unless-changed, no-op-when-disabled contract
    /// [`super::RadioGroup::on_change`] already has.
    pub fn on_change<F>(mut self, handler: F) -> Self
    where
        F: Fn(usize) + 'static,
    {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl Default for Tabs {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self::new()
    }
}

impl Component for Tabs {}

impl LowerToTree for Tabs {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let tree = &mut *self.retired.scope(tree);
        let tabs = &mut self.tabs;
        let class = std::mem::take(&mut self.class);
        let disabled = self.disabled;
        let on_change = super::take_handler(tree, &mut self.on_change);
        let tab_count = tabs.len();
        let selected = if tab_count == 0 {
            0
        } else {
            self.selected.min(tab_count - 1)
        };

        let wrapper = tree.push_view(parent, class)?;

        let tab_actions: Vec<Option<ActionId>> = (0..tab_count)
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

        let labels: Vec<&str> = tabs.iter().map(|(label, _)| label.as_str()).collect();
        let mut props = json!({
            "labels": labels,
            "selected": selected,
            "disabled": disabled,
            "tab_actions": tab_actions,
        });
        if self.decided {
            props["decided"] = json!(true);
        }
        // `""`, not a hardcoded `"tabs-list"` — the bar's own node carries
        // no caller-facing class hook (`Tabs::class` targets `wrapper`
        // above, matching `RadioGroup`/`SegmentedSelect`'s own pattern of
        // reserving `push_custom`'s class slot for a caller override, not
        // a baked-in identifier). Every backend's own `"tabs"` renderer
        // already supplies the `"tabs-list"` DOM/paint class itself — see
        // `render_tabs`'s own doc — so a non-empty class here would only
        // ever duplicate it.
        let bar = tree.push_custom(wrapper, "tabs", props, "")?;
        tree.own_actions(bar, tab_actions.into_iter().flatten());

        let mut identities = Vec::with_capacity(tab_count);
        for (index, (label, content)) in tabs.iter_mut().enumerate() {
            // Bare `""`/`"hidden"` — not a `""` marker class —
            // since nothing (no CSS rule, no resolver, no renderer) ever
            // reads anything but `hidden` off this node; a structural-only
            // token has no recognized-utility-class counterpart, so
            // `mikui_runtime::style`'s parser would flag every one of
            // these as an "unrecognized class token" (#269) on every
            // lower *and* every later `select`/`select_next` write-back.
            let panel_class = if index == selected { "" } else { "hidden" };
            let panel = tree.push_view(wrapper, panel_class)?;
            tree.set_facts(panel, &PANEL);
            // Before the content, whose states are found by the path to it.
            let key = crate::views::place_key(content.as_ref());
            identities.push(match &key {
                Some(key) => Identity::Key(key.clone()),
                None => Identity::Label(label.clone()),
            });
            if let Some(key) = key {
                tree.set_key(panel, key);
            }
            registry.lower(content.as_mut(), tree, panel)?;
        }
        let identities = Identities(identities);
        declare(tree, bar, self.decided, json!(selected), identities);
        tree.retire(std::mem::take(tabs));

        Ok(wrapper)
    }
}

/// Reads `id`'s (the `"tabs"` bar node's) live `selected`/`disabled`/
/// `labels`/`tab_actions` props, runs `mutate` against a transient
/// [`crate::headless::Tabs`] seeded with that state, writes the (possibly
/// unchanged) result back via [`AppTree::set_custom_props`]
/// unconditionally, and — only once the selection actually moved — walks
/// the bar's own parent (the wrapper `View` [`super::Tabs::lower_to_tree`]
/// built) and rewrites every sibling panel's class so exactly the newly
/// selected one drops `"hidden"`. Mirrors
/// [`super::radio_group::activate_with`]'s own contract, plus this one
/// extra side effect — see [`super::Tabs`]'s own doc for why every write
/// path into a `Tabs`' selection must come through here.
///
/// A decided bar and its panels are left as they are; the action is the one
/// of the wanted tab.
///
/// Returns `None` if `id` isn't a `"tabs"` node, the node is disabled, or
/// it has zero tabs.
fn activate_with(
    tree: &mut AppTree,
    id: NodeId,
    mutate: impl FnOnce(&mut HeadlessTabs),
) -> Option<ActionId> {
    let node = tree.get(id)?;
    let parent = node.parent;
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return None;
    };
    if type_name != "tabs" {
        return None;
    }

    let selected = props.get("selected").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let disabled = props
        .get("disabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let tab_count = props
        .get("labels")
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    let tab_actions: Vec<Option<ActionId>> = props
        .get("tab_actions")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    if disabled || tab_count == 0 {
        return None;
    }

    let mut headless = HeadlessTabs::builder()
        .tab_count(tab_count)
        .selected(selected)
        .build();
    mutate(&mut headless);
    let new_selected = headless.selected();

    if props["decided"] == true {
        let wanted = Some(new_selected).filter(|&wanted| wanted != selected);
        return tab_actions.get(wanted?).copied().flatten();
    }

    // Clone the whole props bag and overwrite only `selected` — not
    // rebuilt from a fixed key list — mirroring `radio_group::
    // activate_with`'s own fix so a node carrying backend-specific
    // overrides doesn't lose them on its first click.
    let mut new_props = props.clone();
    new_props["selected"] = json!(new_selected);
    tree.set_custom_props(id, &new_props);

    if new_selected == selected {
        return None;
    }

    if let Some(wrapper) = parent {
        update_panel_visibility(tree, wrapper, new_selected);
    }

    tab_actions.get(new_selected).cloned().flatten()
}

/// Rewrites every panel sibling of the `"tabs"` bar under `wrapper` (the
/// bar is always `wrapper`'s first child — see [`Tabs::lower_to_tree`]) so
/// only the one at `selected` has an empty class — every other panel
/// gets `"hidden"`. Uses [`AppTree::set_class`] (not a direct prop write) so
/// the exact same re-resolve-style-and-mark-dirty path every other class
/// mutation in this tree goes through applies here too.
fn update_panel_visibility(tree: &mut AppTree, wrapper: NodeId, selected: usize) {
    let Some(wrapper_node) = tree.get(wrapper) else {
        return;
    };
    let panel_ids: Vec<NodeId> = wrapper_node.children.iter().skip(1).copied().collect();
    for (index, panel_id) in panel_ids.into_iter().enumerate() {
        let class = if index == selected { "" } else { "hidden" };
        let _ = tree.set_class(panel_id, class);
    }
}

/// Select `index` directly — the pointer-click entry point.
pub fn select(tree: &mut AppTree, id: NodeId, index: usize) -> Option<ActionId> {
    activate_with(tree, id, |headless| headless.select(index))
}

/// Move to the next tab, **wrapping** past the last back to the first —
/// the `ArrowRight`/`ArrowDown` entry point.
pub fn select_next(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    activate_with(tree, id, |headless| headless.select_next())
}

/// Move to the previous tab, wrapping past the first back to the last —
/// the `ArrowLeft`/`ArrowUp` entry point.
pub fn select_previous(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    activate_with(tree, id, |headless| headless.select_previous())
}

/// Jump to the first tab — the `Home` entry point. Unlike `RadioGroup`/
/// `SegmentedSelect`, which never exposed this at the component layer (no
/// backend wires `Home`/`End` for either today), real shadcn/Radix Tabs'
/// own keyboard contract includes it, so it's part of `Tabs`' write
/// surface from the start.
pub fn select_first(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    activate_with(tree, id, |headless| headless.select_first())
}

/// Jump to the last tab — the `End` entry point (see [`select_first`]).
pub fn select_last(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    activate_with(tree, id, |headless| headless.select_last())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Mikui, Text, View};
    use std::cell::RefCell;

    fn props_of(tree: &AppTree, id: NodeId) -> serde_json::Value {
        let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
            panic!("expected a Custom node")
        };
        props.clone()
    }

    fn bar_and_panels(tree: &AppTree, wrapper: NodeId) -> (NodeId, Vec<NodeId>) {
        let children = &tree.get(wrapper).unwrap().children;
        (children[0], children[1..].to_vec())
    }

    #[test]
    fn tabs_lowers_to_a_wrapper_view_with_a_bar_and_one_panel_per_tab() {
        let app = Mikui::new().child(
            Tabs::new()
                .tab("Account", Text::new("account content"))
                .tab("Password", Text::new("password content"))
                .default_selected(1),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = root.children[0];
        let (bar, panels) = bar_and_panels(app.tree(), wrapper);

        let NodeKind::Custom { type_name, .. } = &app.tree().get(bar).unwrap().kind else {
            panic!("expected a Custom bar node")
        };
        assert_eq!(type_name, "tabs");
        assert_eq!(props_of(app.tree(), bar)["selected"], serde_json::json!(1));
        assert_eq!(
            props_of(app.tree(), bar)["labels"],
            serde_json::json!(["Account", "Password"])
        );

        assert_eq!(panels.len(), 2, "one panel per tab");
        assert_eq!(app.tree().get(panels[0]).unwrap().class.raw(), "hidden");
        assert_eq!(app.tree().get(panels[1]).unwrap().class.raw(), "");
    }

    #[test]
    fn select_moves_the_selection_and_toggles_the_matching_panels_hidden_class() {
        let mut app = Mikui::new().child(
            Tabs::new()
                .tab("A", View::new())
                .tab("B", View::new())
                .tab("C", View::new()),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = root.children[0];
        let (bar, panels) = bar_and_panels(app.tree(), wrapper);

        let fired = select(app.tree_mut(), bar, 2);
        assert!(fired.is_none(), "no on_change was registered");
        assert_eq!(props_of(app.tree(), bar)["selected"], serde_json::json!(2));
        assert_eq!(app.tree().get(panels[0]).unwrap().class.raw(), "hidden");
        assert_eq!(app.tree().get(panels[1]).unwrap().class.raw(), "hidden");
        assert_eq!(app.tree().get(panels[2]).unwrap().class.raw(), "");
    }

    #[test]
    fn select_next_and_previous_wrap_at_the_ends() {
        let mut app = Mikui::new().child(
            Tabs::new()
                .tab("A", View::new())
                .tab("B", View::new())
                .tab("C", View::new()),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = root.children[0];
        let (bar, _) = bar_and_panels(app.tree(), wrapper);

        select_previous(app.tree_mut(), bar);
        assert_eq!(
            props_of(app.tree(), bar)["selected"],
            serde_json::json!(2),
            "previous from the first tab must wrap to the last"
        );
        select_next(app.tree_mut(), bar);
        assert_eq!(props_of(app.tree(), bar)["selected"], serde_json::json!(0));
    }

    #[test]
    fn activate_fires_on_change_with_the_new_index() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_in = Rc::clone(&seen);
        let mut app = Mikui::new().child(
            Tabs::new()
                .tab("A", View::new())
                .tab("B", View::new())
                .tab("C", View::new())
                .on_change(move |index| seen_in.borrow_mut().push(index)),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = root.children[0];
        let (bar, _) = bar_and_panels(app.tree(), wrapper);

        let action = select_next(app.tree_mut(), bar).expect("on_change registers an action");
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
                "tabs",
                json!({"labels": ["A", "B"], "selected": 0, "x": 5.0}),
                "",
            )
            .unwrap();

        select_next(app.tree_mut(), id);

        let props = props_of(app.tree(), id);
        assert_eq!(props["selected"], serde_json::json!(1));
        assert_eq!(props["x"], serde_json::json!(5.0));
    }

    #[test]
    fn activate_on_a_disabled_tabs_is_a_no_op() {
        let mut app = Mikui::new().child(
            Tabs::new()
                .tab("A", View::new())
                .tab("B", View::new())
                .disabled(true),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = root.children[0];
        let (bar, panels) = bar_and_panels(app.tree(), wrapper);

        assert!(select_next(app.tree_mut(), bar).is_none());
        assert_eq!(props_of(app.tree(), bar)["selected"], serde_json::json!(0));
        assert_eq!(
            app.tree().get(panels[1]).unwrap().class.raw(),
            "hidden",
            "a no-op activation must not touch panel visibility either"
        );
    }

    #[test]
    fn activate_on_a_non_tabs_node_is_a_no_op() {
        let mut app = Mikui::new().child(super::super::Badge::new("x"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        assert!(select_next(app.tree_mut(), id).is_none());
    }

    #[test]
    fn out_of_range_initial_selection_clamps_at_lowering_time() {
        let app = Mikui::new().child(
            Tabs::new()
                .tab("A", View::new())
                .tab("B", View::new())
                .default_selected(99),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = root.children[0];
        let (bar, panels) = bar_and_panels(app.tree(), wrapper);
        assert_eq!(props_of(app.tree(), bar)["selected"], serde_json::json!(1));
        assert_eq!(app.tree().get(panels[1]).unwrap().class.raw(), "");
    }

    #[test]
    fn select_first_and_last_jump_and_toggle_panels() {
        let mut app = Mikui::new().child(
            Tabs::new()
                .tab("A", View::new())
                .tab("B", View::new())
                .tab("C", View::new())
                .default_selected(1),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = root.children[0];
        let (bar, panels) = bar_and_panels(app.tree(), wrapper);

        select_last(app.tree_mut(), bar);
        assert_eq!(props_of(app.tree(), bar)["selected"], serde_json::json!(2));
        assert_eq!(app.tree().get(panels[2]).unwrap().class.raw(), "");

        select_first(app.tree_mut(), bar);
        assert_eq!(props_of(app.tree(), bar)["selected"], serde_json::json!(0));
        assert_eq!(app.tree().get(panels[0]).unwrap().class.raw(), "");
        assert_eq!(app.tree().get(panels[2]).unwrap().class.raw(), "hidden");
    }
}
