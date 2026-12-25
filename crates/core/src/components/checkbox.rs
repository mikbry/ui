use std::rc::Rc;

use mikui_runtime::reconcile::Facts;
use mikui_runtime::{ActionId, AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::json;

use super::{Component, LowerToTree, LoweringRegistry};
use crate::headless::Checkbox as HeadlessCheckbox;

/// Cross-platform `Checkbox` component (#581).
///
/// Lowers through the [`NodeKind::Custom`] extension slot (`type_name =
/// "checkbox"`) — see [`super::MenuList`]'s doc for why. Structurally
/// identical to [`super::Toggle`]'s own builder (same two-fixed-action
/// `on_change` trick, same "every backend drives the live state through
/// [`activate`]" contract) — the only new data is `indeterminate`, a
/// display-only tri-state flag independent of `checked` (see
/// [`crate::headless::Checkbox`]'s own doc).
///
/// Unlike `Toggle`, a checkbox is normally paired with a separate
/// [`super::Label`] rather than carrying its own inline label text, so
/// this builder has no `.label(...)` — matching shadcn's own `Checkbox`
/// (no built-in label prop) rather than `Toggle`'s console-driven
/// exception. [`Checkbox::id`] is how the two actually get linked — see
/// that method's and [`super::Label::for_id`]'s own doc.
pub struct Checkbox {
    checked: bool,
    /// `checked` and `indeterminate` are the application's.
    decided: bool,
    indeterminate: bool,
    disabled: bool,
    invalid: bool,
    nova: bool,
    name: Option<String>,
    table_role: Option<&'static str>,
    class: String,
    html_id: Option<String>,
    on_change: Option<Rc<dyn Fn(bool)>>,
    origin: crate::origin::Origin,
}

/// The start values, which the component then owns.
const FACTS: Facts = Facts {
    own_props: &["checked", "indeterminate"],
    ..DECIDED_FACTS
};

/// The view gives every value.
const DECIDED_FACTS: Facts = Facts {
    action_props: &["on_check_action", "on_uncheck_action"],
    ..Facts::NONE
};

impl Checkbox {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            checked: false,
            decided: false,
            indeterminate: false,
            disabled: false,
            invalid: false,
            nova: false,
            name: None,
            table_role: None,
            class: String::new(),
            html_id: None,
            on_change: None,
        }
    }

    /// Whether it starts checked. The component owns the value afterwards.
    pub fn default_checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    /// Whether it is checked, decided by the application, and with it the
    /// mark of [`indeterminate`](Self::indeterminate). A press reports the
    /// wanted value to [`on_change`](Self::on_change) and changes nothing.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self.decided = true;
        self
    }

    /// Display-only tri-state flag (e.g. a "select all" checkbox whose
    /// children are only partly checked) — see
    /// [`crate::headless::Checkbox`]'s own doc for why it is independent
    /// of `checked` and why activating the checkbox always clears it.
    pub fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    /// Use the Nova checkbox geometry and check mark.
    pub fn nova(mut self) -> Self {
        self.nova = true;
        self
    }

    /// Supply an accessible name when a visible label cannot be associated.
    pub fn accessible_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// This checkbox selects or clears all participating rows in its table.
    /// A plain table uses a binary header unless the caller opts into
    /// mixed selection with `indeterminate(true)`. Paged tables show the
    /// partial selection of the current page automatically.
    pub fn select_all_rows(mut self) -> Self {
        self.table_role = Some("all");
        self
    }

    /// This checkbox selects its containing row in a selectable table.
    pub fn select_table_row(mut self) -> Self {
        self.table_role = Some("row");
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Sets a DOM `id` on the web backend's own rendered `<input
    /// type="checkbox">` (#581 review round 9) — pair it with a sibling
    /// [`super::Label::for_id`] carrying the same token, so the browser
    /// renders a real, native `<label for="...">`/`<input id="...">`
    /// association: a click on the caption toggles the checkbox, and a
    /// screen reader announces the label text as the checkbox's
    /// accessible name. The retained accessibility tree uses the same
    /// association to name the checkbox on the owned AppKit surface.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.html_id = Some(id.into());
        self
    }

    /// Fires with the checkbox's new value every time [`activate`]
    /// actually flips it, or with the wanted one when the application decides
    /// [`checked`](Self::checked) — same no-op-when-disabled contract
    /// [`crate::headless::Checkbox::set_checked`] already has.
    pub fn on_change<F>(mut self, handler: F) -> Self
    where
        F: Fn(bool) + 'static,
    {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl Default for Checkbox {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self::new()
    }
}

impl Component for Checkbox {
    fn id(&self) -> Option<&str> {
        self.html_id.as_deref()
    }
}

impl LowerToTree for Checkbox {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let class = std::mem::take(&mut self.class);
        let checked = self.checked;
        let indeterminate = self.indeterminate;
        let disabled = self.disabled;
        let html_id = self.html_id.take();
        let id = tree.push_custom_with_actions(parent, "checkbox", class, |actions| {
            let on_change = self.on_change.take();
            let on_check_action: Option<ActionId> = on_change.as_ref().map(|handler| {
                let handler = Rc::clone(handler);
                actions.register_local(move |ctx| {
                    handler(true);
                    ctx.mark_dirty();
                })
            });
            let on_uncheck_action: Option<ActionId> = on_change.map(|handler| {
                actions.register_local(move |ctx| {
                    handler(false);
                    ctx.mark_dirty();
                })
            });

            let mut props = json!({
                "checked": checked,
                "indeterminate": indeterminate,
                "disabled": disabled,
                "id": html_id,
                "on_check_action": on_check_action,
                "on_uncheck_action": on_uncheck_action,
            });
            // An explicit accessibility hint opts out of retained native
            // control updates, even when the value is null.
            if let Some(name) = self.name.take() {
                props["a11y"] = json!({"name": name});
            }
            if self.invalid {
                props["invalid"] = json!(true);
            }
            if self.decided {
                props["decided"] = json!(true);
            }
            if self.nova {
                props["nova"] = json!(true);
            }
            if let Some(role) = self.table_role {
                props["table_selection"] = json!(role);
            }
            props
        })?;
        let facts = if self.decided { &DECIDED_FACTS } else { &FACTS };
        tree.set_facts(id, facts);
        if self.table_role == Some("all") && indeterminate {
            tree.set_binding(id, MixedSelection);
        }
        Ok(id)
    }
}

/// Keep the partial-selection policy separate from the current check state.
#[derive(PartialEq)]
pub(super) struct MixedSelection;

/// Flip a `"checkbox"` node's `checked` prop (clearing `indeterminate`)
/// through a transient [`crate::headless::Checkbox`], write the result
/// back via [`AppTree::set_custom_props`], and return whichever of
/// `on_check_action`/`on_uncheck_action` matches the new value — mirrors
/// [`super::toggle::activate`] exactly; see that function's own doc for
/// the full contract every backend's activation path relies on.
///
/// A decided checkbox is left as it is, and so is the rest of its table; the
/// action is the one for the wanted value.
///
/// Returns `None` if `id` isn't a `"checkbox"` node, or the node is
/// disabled.
pub fn activate(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    let node = tree.get(id)?;
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return None;
    };
    if type_name != "checkbox" {
        return None;
    }

    let checked = props
        .get("checked")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let indeterminate = props
        .get("indeterminate")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let disabled = props
        .get("disabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let on_check: Option<ActionId> = props
        .get("on_check_action")
        .and_then(|v| serde_json::from_value(v.clone()).ok());
    let on_uncheck: Option<ActionId> = props
        .get("on_uncheck_action")
        .and_then(|v| serde_json::from_value(v.clone()).ok());

    if disabled {
        return None;
    }

    let mut headless = HeadlessCheckbox::builder()
        .checked(checked)
        .indeterminate(indeterminate)
        .build();
    headless.toggle();
    let new_checked = headless.is_checked();

    let action = if new_checked { on_check } else { on_uncheck };
    if is_decided(props) {
        return action;
    }

    let mut new_props = props.clone();
    new_props["checked"] = json!(new_checked);
    new_props["indeterminate"] = json!(headless.is_indeterminate());
    tree.set_custom_props(id, &new_props);

    if let Some(table) = selection_table(tree, id) {
        if new_props["table_selection"] == "all" {
            for member in table_checkboxes(tree, table) {
                if selection_kind(tree, member) == Some("row") {
                    let Some(mut member_props) = checkbox_props(tree, member).cloned() else {
                        continue;
                    };
                    if member_props["disabled"] != true && !is_decided(&member_props) {
                        member_props["checked"] = json!(new_checked);
                        member_props["indeterminate"] = json!(false);
                        tree.set_custom_props(member, &member_props);
                    }
                }
            }
        }
        sync_table_selection(tree, table);
    }

    action
}

/// Whether the application decides the value.
fn is_decided(props: &serde_json::Value) -> bool {
    props["decided"] == true
}

fn checkbox_props(tree: &AppTree, id: NodeId) -> Option<&serde_json::Value> {
    match &tree.get(id)?.kind {
        NodeKind::Custom { type_name, props } if type_name == "checkbox" => Some(props),
        _ => None,
    }
}

fn selection_kind(tree: &AppTree, id: NodeId) -> Option<&str> {
    checkbox_props(tree, id)?.get("table_selection")?.as_str()
}

/// The nearest table participating in this checkbox's row selection.
pub fn selection_table(tree: &AppTree, checkbox: NodeId) -> Option<NodeId> {
    selection_kind(tree, checkbox)?;
    let mut node = tree.get(checkbox)?;
    while let Some(parent) = node.parent {
        node = tree.get(parent)?;
        if matches!(node.kind, NodeKind::Table(_)) {
            return Some(node.id);
        }
    }
    None
}

fn table_checkboxes(tree: &AppTree, root: NodeId) -> Vec<NodeId> {
    let Some(node) = tree.get(root) else {
        return Vec::new();
    };
    let mut pending = node.children.clone();
    let mut selected = Vec::new();
    while let Some(id) = pending.pop() {
        let Some(node) = tree.get(id) else { continue };
        if node.resolved.hidden {
            continue;
        }
        if selection_kind(tree, id).is_some() {
            selected.push(id);
        }
        if !matches!(node.kind, NodeKind::Table(_)) {
            pending.extend(node.children.iter().copied());
        }
    }
    selected
}

/// Whether any checkbox below `table`, shown or not, selects its rows.
pub(crate) fn has_selection(tree: &AppTree, table: NodeId) -> bool {
    tree.get(table).is_some_and(|node| {
        node.children
            .iter()
            .any(|&id| selection_kind(tree, id).is_some() || has_selection(tree, id))
    })
}

pub(crate) fn sync_table_selection(tree: &mut AppTree, table: NodeId) {
    let items = table_checkboxes(tree, table);
    let (checked_rows, unchecked_rows) = items
        .iter()
        .filter(|&&id| selection_kind(tree, id) == Some("row"))
        .filter_map(|&id| checkbox_props(tree, id))
        .filter(|props| props["disabled"] != true)
        .fold((false, false), |(any_checked, any_unchecked), props| {
            let checked = props["checked"] == true;
            (any_checked || checked, any_unchecked || !checked)
        });
    for id in items {
        if selection_kind(tree, id) == Some("all") {
            let props = checkbox_props(tree, id).filter(|props| !is_decided(props));
            if let Some(mut props) = props.cloned() {
                props["checked"] = json!(checked_rows && !unchecked_rows);
                let mixed = tree.binding::<MixedSelection>(table).is_some()
                    || tree.binding::<MixedSelection>(id).is_some();
                props["indeterminate"] = json!(mixed && checked_rows && unchecked_rows);
                tree.set_custom_props(id, &props);
            }
        }
    }
}

/// Whether a participating checkbox selects this row.
pub fn table_row_selected(tree: &AppTree, row: NodeId) -> bool {
    table_checkboxes(tree, row).into_iter().any(|id| {
        selection_kind(tree, id) == Some("row")
            && checkbox_props(tree, id).is_some_and(|props| props["checked"] == true)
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
    fn checkbox_lowers_to_a_custom_node_with_its_construction_time_state() {
        let app = Mikui::new().child(
            Checkbox::new()
                .default_checked(true)
                .indeterminate(false)
                .disabled(false),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { type_name, props } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(type_name, "checkbox");
        assert_eq!(props["checked"], serde_json::json!(true));
        assert_eq!(props["indeterminate"], serde_json::json!(false));
        assert_eq!(props["disabled"], serde_json::json!(false));
    }

    #[test]
    fn selectable_table_syncs_its_header_rows_and_disabled_members() {
        use crate::components::{Table, TableCell, TableRow};

        let header = || {
            TableRow::new()
                .cell(TableCell::header().child(Checkbox::new().id("all").select_all_rows()))
        };
        let row = |id, checked, disabled| {
            TableRow::new().cell(
                TableCell::new().child(
                    Checkbox::new()
                        .id(id)
                        .default_checked(checked)
                        .disabled(disabled)
                        .select_table_row(),
                ),
            )
        };
        let mut app = Mikui::new().child(
            Table::new()
                .header(header())
                .row(row("a", true, false))
                .row(row("b", false, false))
                .row(row("disabled", false, true)),
        );
        let tree = app.tree_mut();
        let id = |wanted| {
            tree.nodes()
                .find_map(|node| {
                    (checkbox_props(tree, node.id)?.get("id")?.as_str()? == wanted)
                        .then_some(node.id)
                })
                .unwrap()
        };
        let (all, a, b, disabled) = (id("all"), id("a"), id("b"), id("disabled"));
        assert_eq!(props_of(tree, all)["checked"], false);
        assert_eq!(props_of(tree, all)["indeterminate"], false);
        activate(tree, all);
        assert!(table_row_selected(
            tree,
            tree.get(a)
                .and_then(|n| n.parent)
                .and_then(|cell| tree.get(cell)?.parent)
                .unwrap()
        ));
        assert_eq!(props_of(tree, a)["checked"], true);
        assert_eq!(props_of(tree, b)["checked"], true);
        assert_eq!(props_of(tree, disabled)["checked"], false);
        assert_eq!(props_of(tree, all)["checked"], true);
        activate(tree, b);
        assert_eq!(props_of(tree, all)["checked"], false);
        assert_eq!(props_of(tree, all)["indeterminate"], false);
        activate(tree, all);
        activate(tree, all);
        assert_eq!(props_of(tree, a)["checked"], false);
        assert_eq!(props_of(tree, b)["checked"], false);
    }

    #[test]
    fn plain_table_can_explicitly_request_a_mixed_header() {
        use crate::components::{Table, TableCell, TableRow};
        let header = Checkbox::new()
            .id("all")
            .indeterminate(true)
            .select_all_rows();
        let row = |id, checked| {
            TableRow::new().cell(
                TableCell::new().child(
                    Checkbox::new()
                        .id(id)
                        .default_checked(checked)
                        .select_table_row(),
                ),
            )
        };
        let mut app = Mikui::new().child(
            Table::new()
                .header(TableRow::new().cell(TableCell::header().child(header)))
                .row(row("a", true))
                .row(row("b", false)),
        );
        let tree = app.tree_mut();
        let find = |name| {
            tree.nodes()
                .find(|node| checkbox_props(tree, node.id).is_some_and(|p| p["id"] == name))
                .unwrap()
                .id
        };
        let (header, a, b) = (find("all"), find("a"), find("b"));
        assert_eq!(props_of(tree, header)["indeterminate"], true);
        for (row, mixed) in [(b, false), (a, true), (b, false)] {
            activate(tree, row);
            assert_eq!(props_of(tree, header)["indeterminate"], mixed);
        }
    }

    #[test]
    fn retained_table_header_tracks_mixed_checked_and_empty_pages() {
        use crate::components::{
            data_table::{TableAction, TableController},
            DataTableView, TableCell, TableRow, TextField, View, ViewUpdate,
        };

        let controller = TableController::default();
        let header = TableRow::new()
            .cell(TableCell::header().child(Checkbox::new().id("all").select_all_rows()));
        let view = DataTableView::new(controller.clone(), TextField::new(""), View::new(), header)
            .page_size(2);
        let view = [
            ("a", true, false),
            ("b", false, false),
            ("off", false, true),
        ]
        .into_iter()
        .fold(view, |view, (id, checked, disabled)| {
            view.row(
                id,
                id,
                TableRow::new().cell(
                    TableCell::new().child(
                        Checkbox::new()
                            .id(id)
                            .default_checked(checked)
                            .disabled(disabled)
                            .select_table_row(),
                    ),
                ),
            )
        });
        let mut app = Mikui::new().child(view);
        let tree = app.tree_mut();
        let root = tree.get(tree.root()).unwrap().children[0];
        let id = |wanted| {
            tree.nodes()
                .find_map(|node| {
                    (checkbox_props(tree, node.id)?["id"] == wanted).then_some(node.id)
                })
                .unwrap()
        };
        let (all, a, b) = (id("all"), id("a"), id("b"));
        let state = |tree: &AppTree| {
            let header = props_of(tree, all);
            (header["checked"] == true, header["indeterminate"] == true)
        };
        assert_eq!(state(tree), (false, true));

        activate(tree, b);
        assert_eq!(state(tree), (true, false));
        activate(tree, a);
        assert_eq!(state(tree), (false, true));
        activate(tree, b);
        assert_eq!(state(tree), (false, false));
        activate(tree, all);
        assert_eq!(state(tree), (true, false));

        controller.request(TableAction::Next);
        ViewUpdate::refresh(tree, root).unwrap();
        assert_eq!(state(tree), (false, false));
        assert_eq!(props_of(tree, a)["checked"], true);
        assert_eq!(props_of(tree, b)["checked"], true);
        controller.request(TableAction::Previous);
        ViewUpdate::refresh(tree, root).unwrap();
        assert_eq!(state(tree), (true, false));
    }

    #[test]
    fn activate_flips_checked_and_writes_it_back_to_the_tree() {
        let mut app = Mikui::new().child(Checkbox::new().default_checked(false));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        let fired = activate(app.tree_mut(), id);
        assert!(fired.is_none(), "no on_change was registered");
        assert_eq!(props_of(app.tree(), id)["checked"], serde_json::json!(true));

        activate(app.tree_mut(), id);
        assert_eq!(
            props_of(app.tree(), id)["checked"],
            serde_json::json!(false)
        );
    }

    #[test]
    fn activate_on_an_indeterminate_checkbox_clears_it() {
        let mut app =
            Mikui::new().child(Checkbox::new().default_checked(false).indeterminate(true));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        activate(app.tree_mut(), id);
        let props = props_of(app.tree(), id);
        assert_eq!(props["checked"], serde_json::json!(true));
        assert_eq!(props["indeterminate"], serde_json::json!(false));
    }

    #[test]
    fn activate_preserves_props_it_does_not_own() {
        let mut app = Mikui::new();
        let root = app.tree().root();
        let id = app
            .tree_mut()
            .push_custom(
                root,
                "checkbox",
                json!({"checked": false, "x": 5.0, "width": 18.0}),
                "",
            )
            .unwrap();

        activate(app.tree_mut(), id);

        let props = props_of(app.tree(), id);
        assert_eq!(props["checked"], serde_json::json!(true));
        assert_eq!(props["x"], serde_json::json!(5.0));
        assert_eq!(props["width"], serde_json::json!(18.0));
    }

    #[test]
    fn activate_fires_on_change_with_the_new_value() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_in = Rc::clone(&seen);
        let mut app = Mikui::new().child(
            Checkbox::new()
                .default_checked(false)
                .on_change(move |checked| seen_in.borrow_mut().push(checked)),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        let action = activate(app.tree_mut(), id).expect("on_change registers an action");
        app.tree().actions().fire(action);
        assert_eq!(*seen.borrow(), vec![true]);
    }

    #[test]
    fn activate_on_a_disabled_checkbox_is_a_no_op() {
        let mut app = Mikui::new().child(Checkbox::new().default_checked(false).disabled(true));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        assert!(activate(app.tree_mut(), id).is_none());
        assert_eq!(
            props_of(app.tree(), id)["checked"],
            serde_json::json!(false)
        );
    }

    /// #581 review round 9: `id` must reach the lowered `"checkbox"`
    /// node's own props unchanged, and survive an `activate` round-trip
    /// the same way the existing `x`/`width` props already do
    /// ([`activate_preserves_props_it_does_not_own`]).
    #[test]
    fn checkbox_id_reaches_the_lowered_node_and_survives_activate() {
        let mut app = Mikui::new().child(Checkbox::new().default_checked(false).id("email-alerts"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];
        assert_eq!(
            props_of(app.tree(), id)["id"],
            serde_json::json!("email-alerts")
        );

        activate(app.tree_mut(), id);
        assert_eq!(
            props_of(app.tree(), id)["id"],
            serde_json::json!("email-alerts"),
            "activate must not drop the id prop it doesn't own"
        );
    }

    #[test]
    fn activate_on_a_non_checkbox_node_is_a_no_op() {
        let mut app = Mikui::new().child(super::super::Badge::new("x"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        assert!(activate(app.tree_mut(), id).is_none());
    }
}
