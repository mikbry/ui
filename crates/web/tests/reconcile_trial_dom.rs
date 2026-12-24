#![cfg(target_arch = "wasm32")]
//! Trial of the comparison in a browser.
//!
//! A mounted page changes its tree and its document together, so a run is first
//! applied to a tree on the side (a [`Trial`]), [`differences`] says what
//! changed there, and the retained updates of the mount are then asked to make
//! the same change. What they refuse is a result, not a failure.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use mikui_core::components::trial::Trial;
use mikui_core::components::{
    Accordion, AccordionItem, Button, ButtonIconPosition, Checkbox, Collapsible, Component,
    DropdownMenu, MenuEntry, Table, TableCell, TableRow, Text, TextField, View,
};
use mikui_runtime::reconcile::{reconcile, Ids, NodeKey};
use mikui_runtime::tree::Retired;
use mikui_runtime::view_geometry::ElementAttributes;
use mikui_runtime::{ActionId, AppTree, ButtonVariant, NodeId, NodeKind};
use mikui_web::prelude::*;
use serde_json::{json, Value};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlElement, HtmlInputElement};

wasm_bindgen_test_configure!(run_in_browser);

// ---- the page and the tree on the side -------------------------------------

struct Page {
    host: Element,
    mount: DomMount,
}

impl Drop for Page {
    fn drop(&mut self) {
        self.host.remove();
    }
}

fn mount(view: impl Component + 'static) -> Page {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let mount = app.child(view).mount().unwrap();
    Page { host, mount }
}

fn below(tree: &AppTree, id: NodeId) -> Vec<NodeId> {
    let mut found = Vec::new();
    for &child in &tree.get(id).unwrap().children {
        found.push(child);
        found.extend(below(tree, child));
    }
    found
}

fn children(tree: &AppTree, id: NodeId) -> Vec<NodeId> {
    tree.get(id).unwrap().children.clone()
}

fn name(kind: &NodeKind) -> String {
    match kind {
        NodeKind::Custom { type_name, .. } => type_name.clone(),
        kind => format!("{kind:?}")
            .split([' ', '(', '{'])
            .next()
            .unwrap()
            .to_owned(),
    }
}

/// Every node of one kind, in the order shown.
fn all(tree: &AppTree, wanted: &str) -> Vec<NodeId> {
    let nodes = below(tree, tree.root()).into_iter();
    nodes
        .filter(|&id| name(&tree.get(id).unwrap().kind) == wanted)
        .collect()
}

fn first(page: &Page, wanted: &str) -> NodeId {
    all(&page.mount.tree(), wanted)[0]
}

fn fields(kind: &NodeKind) -> Vec<(String, String)> {
    let field = |name: &str, value: String| (name.to_owned(), value);
    match kind {
        NodeKind::Text(text) => vec![field("content", text.content.clone())],
        NodeKind::Button(button) => vec![
            field("label", button.label.clone()),
            field("variant", format!("{:?}", button.variant)),
            field("disabled", button.disabled.to_string()),
            field("details", format!("{:?}", button.details)),
            field("on_press", format!("{:?}", button.on_press)),
        ],
        NodeKind::TextField(input) => vec![
            field("value", input.value.clone()),
            field("placeholder", input.placeholder.clone()),
            field("disabled", input.disabled.to_string()),
            field("invalid", input.invalid.to_string()),
            field("required", input.required.to_string()),
        ],
        NodeKind::Custom { props, .. } => props
            .as_object()
            .unwrap()
            .iter()
            .map(|(name, value)| field(name, value.to_string()))
            .collect(),
        other => vec![field("kind", format!("{other:?}"))],
    }
}

/// What a comparison changes when `after` runs over `before`.
fn differences<C: Component>(before: impl Fn() -> C, after: C) -> Vec<String> {
    let old = Trial::new(before());
    let new = Trial::new(before());
    new.run(after).expect("the run applies");
    let (old, new) = (old.live.borrow(), new.live.borrow());
    let (old_ids, new_ids) = (below(&old, old.root()), below(&new, new.root()));
    let same = Ids::new(HashMap::new(), HashMap::new());
    let mut found = BTreeSet::new();
    for &id in &old_ids {
        if !new_ids.contains(&id) {
            found.insert(format!("{} removed", name(&old.get(id).unwrap().kind)));
        }
    }
    for &id in &new_ids {
        let node = new.get(id).unwrap();
        let what = name(&node.kind);
        if !old_ids.contains(&id) {
            found.insert(format!("{what} inserted"));
            continue;
        }
        let was = old.get(id).unwrap();
        let (then, now) = (fields(&was.kind), fields(&node.kind));
        for (field, value) in &now {
            if !then.contains(&(field.clone(), value.clone())) {
                found.insert(format!("{what}.{field}"));
            }
        }
        if was.class != node.class {
            found.insert(format!("{what} class"));
        }
        // What a component declares as its own is left out of the match below.
        if old.presentation::<ElementAttributes>(id) != new.presentation::<ElementAttributes>(id) {
            found.insert(format!("{what} element attributes"));
        }
        if !old.attachments_match(id, &new, id, &same) {
            found.insert(format!("{what} attachments"));
        }
        let kept: Vec<_> = was
            .children
            .iter()
            .filter(|id| new_ids.contains(id))
            .collect();
        let order: Vec<_> = node
            .children
            .iter()
            .filter(|id| old_ids.contains(id))
            .collect();
        if kept != order {
            found.insert(format!("{what} children reordered"));
        }
    }
    found.into_iter().collect()
}

/// The page's tree and a tree on the side hold the same nodes under the same
/// ids, so that an id found in one names the same node in the other.
fn assert_same_nodes(page: &Page, side: &Trial) {
    let (mounted, side) = (page.mount.tree(), side.live.borrow());
    let ids = below(&mounted, mounted.root());
    assert_eq!(ids, below(&side, side.root()));
    for id in ids {
        assert_eq!(mounted.get(id).unwrap().kind, side.get(id).unwrap().kind);
    }
}

/// The call is refused and the page stays as it was.
#[track_caller]
fn refused<T: std::fmt::Debug>(
    page: &Page,
    call: impl FnOnce(&DomMount) -> Result<T, DomUpdateError>,
) {
    let html = page.mount.root().inner_html();
    let result = call(&page.mount);
    assert!(
        matches!(result, Err(DomUpdateError::UnsupportedScope(_))),
        "{result:?}"
    );
    assert_eq!(page.mount.root().inner_html(), html);
}

/// The three structural updates, each refused under `parent`.
#[track_caller]
fn refuses_structure(page: &Page, parent: NodeId) {
    let order = children(&page.mount.tree(), parent);
    let reversed: Vec<_> = order.iter().rev().copied().collect();
    refused(page, |mount| mount.reorder_children(parent, &reversed));
    refused(page, |mount| mount.remove_child(parent, order[0]));
    refused(page, |mount| {
        mount.insert_child(parent, None, Text::new("new"))
    });
}

fn custom_props(page: &Page, id: NodeId) -> Value {
    match &page.mount.tree().get(id).unwrap().kind {
        NodeKind::Custom { props, .. } => props.clone(),
        other => panic!("not a custom node: {other:?}"),
    }
}

fn element<T: JsCast>(page: &Page, selector: &str) -> T {
    page.mount
        .root()
        .query_selector(selector)
        .unwrap()
        .expect(selector)
        .dyn_into::<T>()
        .unwrap_or_else(|_| panic!("{selector}"))
}

// ---- what the comparison produces, and what the retained updates take ------

fn button(label: &str) -> Button {
    Button::new(label).on_press(|| {})
}

#[wasm_bindgen_test]
fn button_label_and_disabled_are_taken_the_rest_is_not() {
    let base = || button("Save");
    assert!(differences(base, base()).is_empty());
    assert_eq!(differences(base, button("Store")), ["Button.label"]);
    assert_eq!(
        differences(base, base().disabled(true)),
        ["Button.disabled"]
    );
    assert_eq!(
        differences(base, base().variant(ButtonVariant::Destructive)),
        ["Button.variant"]
    );
    assert_eq!(differences(base, Button::new("Save")), ["Button.on_press"]);
    let icon = || mikui_core::components::icon::glyph::chevron_document(false);
    let with_icon = || base().icon(ButtonIconPosition::Start, icon());
    assert_eq!(differences(base, with_icon()), ["Button.details"]);

    let page = mount(base());
    let id = first(&page, "Button");
    assert!(page.mount.set_button_state(id, "Store", false).unwrap());
    assert!(page.mount.set_button_state(id, "Store", true).unwrap());
    let native: HtmlElement = element(&page, "button");
    assert_eq!(native.text_content().as_deref(), Some("Store"));
    assert!(native.has_attribute("disabled"));
    // No retained update writes a Button's variant or its handler's presence.
    assert!(!page.mount.set_button_state(id, "Store", true).unwrap());
    assert!(matches!(
        &page.mount.tree().get(id).unwrap().kind,
        NodeKind::Button(props) if props.variant != ButtonVariant::Destructive
    ));
    refused(&page, |mount| mount.set_text_class(id, "btn-destructive"));

    // A Button with an icon takes not even its label.
    let page = mount(with_icon());
    let id = first(&page, "Button");
    refused(&page, |mount| mount.set_button_state(id, "Store", false));
}

fn field(value: &str) -> TextField {
    TextField::new(value)
        .placeholder("Name")
        .on_change(|_| {})
        .trial_decided()
}

#[wasm_bindgen_test]
fn text_field_value_placeholder_and_disabled_are_taken_the_rest_is_not() {
    let base = || field("Ada");
    assert_eq!(differences(base, field("Grace")), ["TextField.value"]);
    assert_eq!(
        differences(base, base().placeholder("Who").disabled(true)),
        ["TextField.disabled", "TextField.placeholder"]
    );
    assert_eq!(
        differences(base, base().invalid(true).required(true)),
        ["TextField.invalid", "TextField.required"]
    );
    assert_eq!(
        differences(base, base().read_only(true)),
        ["TextField class"]
    );

    let page = mount(base());
    let id = first(&page, "TextField");
    let input: HtmlInputElement = element(&page, "input");
    input.focus().unwrap();
    input
        .set_selection_range_with_direction(1, 3, "backward")
        .unwrap();
    assert!(page
        .mount
        .set_text_field_state(id, "Grace", "Who", false)
        .unwrap());
    assert_eq!(
        (input.value().as_str(), input.placeholder().as_str()),
        ("Grace", "Who")
    );
    assert_eq!(input.selection_start().unwrap(), Some(1));
    assert_eq!(input.selection_end().unwrap(), Some(3));
    assert_eq!(document().active_element(), Some(input.clone().into()));
    assert!(page
        .mount
        .set_text_field_state(id, "Grace", "Who", true)
        .unwrap());
    assert!(input.disabled());
    // No retained update writes invalid, required or a TextField's class.
    // (`set_field_errors` marks a control invalid only inside a Field.)
    refused(&page, |mount| mount.set_text_class(id, "readonly"));
    refused(&page, |mount| mount.set_field_errors(id, ["Required"]));
}

fn checkbox(checked: bool) -> Checkbox {
    Checkbox::new()
        .checked(checked)
        .on_change(|_| {})
        .trial_decided()
}

#[wasm_bindgen_test]
fn checkbox_state_is_taken_the_rest_is_not() {
    let base = || checkbox(false);
    assert_eq!(differences(base, checkbox(true)), ["checkbox.checked"]);
    assert_eq!(
        differences(base, base().indeterminate(true).disabled(true)),
        ["checkbox.disabled", "checkbox.indeterminate"]
    );
    assert_eq!(
        differences(base, base().invalid(true)),
        ["checkbox.invalid"]
    );
    assert_eq!(
        differences(base, base().class("size-6")),
        ["checkbox class"]
    );
    assert_eq!(
        differences(base, Checkbox::new().trial_decided()),
        ["checkbox.on_check_action", "checkbox.on_uncheck_action"]
    );

    let page = mount(base());
    let id = first(&page, "checkbox");
    let input: HtmlInputElement = element(&page, "input");
    let mut props = custom_props(&page, id);
    props["checked"] = json!(true);
    props["indeterminate"] = json!(true);
    props["disabled"] = json!(true);
    assert!(page.mount.set_checkbox_props(id, &props).unwrap());
    assert!(input.checked() && input.indeterminate() && input.disabled());
    for (name, value) in [("invalid", json!(true)), ("on_check_action", Value::Null)] {
        let mut other = props.clone();
        other[name] = value;
        assert!(matches!(
            page.mount.set_checkbox_props(id, &other),
            Err(DomUpdateError::UnsupportedCheckboxProps)
        ));
    }
    refused(&page, |mount| mount.set_text_class(id, "size-6"));
}

#[wasm_bindgen_test]
fn a_decided_checkbox_stays_as_it_is_after_a_real_click() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let log = seen.clone();
    let page = mount(
        Checkbox::new()
            .on_change(move |on| log.borrow_mut().push(on))
            .trial_decided(),
    );
    let input: HtmlInputElement = element(&page, "input");
    input.click();
    input.click();
    assert_eq!(*seen.borrow(), [true, true]);
    assert!(!input.checked());
}

fn collapsible(label: &str, text: &str, open: bool) -> Collapsible {
    Collapsible::new(label)
        .child(Text::new(text))
        .child(Text::new("end"))
        .open(open)
        .on_toggle(|| {})
        .trial_decided()
}

#[wasm_bindgen_test]
fn collapsible_takes_only_the_text_of_its_content() {
    let base = || collapsible("More", "one", false);
    let opened = differences(base, collapsible("More", "one", true));
    let renamed = differences(base, collapsible("Other", "one", false));
    let reworded = differences(base, collapsible("More", "two", false));
    assert_eq!(opened, ["View class", "disclosure_trigger.open"]);
    assert_eq!(renamed, ["disclosure_trigger.label"]);
    assert_eq!(reworded, ["Text.content"]);

    let page = mount(base());
    let trigger = first(&page, "disclosure_trigger");
    let wrapper = page.mount.tree().get(trigger).unwrap().parent.unwrap();
    let content = children(&page.mount.tree(), wrapper)[1];
    let text = first(&page, "Text");
    let mut props = custom_props(&page, trigger);
    props["open"] = json!(true);
    // No retained update writes a trigger: these are the nearest ones.
    refused(&page, |mount| mount.set_checkbox_props(trigger, &props));
    refused(&page, |mount| {
        mount.set_button_state(trigger, "Other", false)
    });
    assert!(page.mount.set_text(text, "two").unwrap());
    assert!(element::<Element>(&page, "[aria-expanded]")
        .get_attribute("aria-expanded")
        .is_some_and(|open| open == "false"));
    refuses_structure(&page, content);
    refuses_structure(&page, wrapper);
}

fn accordion(items: &[(&str, bool)]) -> Accordion {
    let mut accordion = Accordion::new().multiple(true);
    for &(key, open) in items {
        accordion = accordion.item(
            AccordionItem::new(format!("title {key}"))
                .trial_key(key)
                .open(open)
                .child(Text::new(format!("content of {key}"))),
        );
    }
    accordion.on_toggle(|_| {}).trial_decided()
}

#[wasm_bindgen_test]
fn accordion_takes_only_the_text_of_a_content() {
    const A: (&str, bool) = ("a", false);
    const B: (&str, bool) = ("b", false);
    let base = || accordion(&[A, B]);
    let opened = differences(base, accordion(&[("a", true), B]));
    assert_eq!(opened, ["View class", "disclosure_trigger.open"]);
    let moved = differences(base, accordion(&[B, A]));
    let grown = differences(base, accordion(&[A, B, ("c", false)]));
    let shrunk = differences(base, accordion(&[A]));
    let titled = |title: &str| {
        Accordion::new().item(
            AccordionItem::new(title)
                .trial_key("a")
                .child(Text::new("content")),
        )
    };
    assert_eq!(
        differences(|| titled("one"), titled("two")),
        ["disclosure_trigger.label"]
    );
    // A new order also moves the divider and the corner classes between items.
    assert_eq!(
        moved,
        [
            "View attachments",
            "View children reordered",
            "View class",
            "disclosure_trigger class",
            "disclosure_trigger.accordion_divider",
        ]
    );
    assert_eq!(
        grown,
        [
            "Text inserted",
            "View attachments",
            "View class",
            "View inserted",
            "disclosure_trigger class",
            "disclosure_trigger inserted",
            "disclosure_trigger.accordion_divider",
        ]
    );
    assert_eq!(
        shrunk,
        [
            "Text removed",
            "View attachments",
            "View class",
            "View removed",
            "disclosure_trigger class",
            "disclosure_trigger removed",
            "disclosure_trigger.accordion_divider",
        ]
    );

    let page = mount(base());
    let trigger = first(&page, "disclosure_trigger");
    let wrapper = page.mount.tree().get(trigger).unwrap().parent.unwrap();
    let mut props = custom_props(&page, trigger);
    props["open"] = json!(true);
    refused(&page, |mount| mount.set_checkbox_props(trigger, &props));
    // The document wraps each item, so the group's children are not the
    // tree's: all three structural updates find the binding stale.
    let order = children(&page.mount.tree(), wrapper);
    let reversed: Vec<_> = order.iter().rev().copied().collect();
    let html = page.mount.root().inner_html();
    let results = [
        page.mount.reorder_children(wrapper, &reversed).map(drop),
        page.mount.remove_child(wrapper, order[0]),
        page.mount
            .insert_child(wrapper, None, Text::new("new"))
            .map(drop),
    ];
    for result in results {
        assert!(
            matches!(result, Err(DomUpdateError::StaleBinding(_))),
            "{result:?}"
        );
    }
    assert_eq!(page.mount.root().inner_html(), html);
    let content = first(&page, "Text");
    assert!(page.mount.set_text(content, "new content").unwrap());
}

fn menu(entries: &[(&str, bool)]) -> DropdownMenu {
    DropdownMenu::new(Button::new("Open")).entries(entries.iter().map(|&(label, checked)| {
        MenuEntry::new(label)
            .checkbox(checked)
            .on_checked_change(|_| {})
            .trial_key(label)
            .trial_decided()
    }))
}

#[wasm_bindgen_test]
fn dropdown_menu_takes_the_trigger_and_only_half_of_a_row_label() {
    const A: (&str, bool) = ("Grid", false);
    const B: (&str, bool) = ("Ruler", false);
    let base = || menu(&[A, B]);
    let checked = differences(base, menu(&[("Grid", true), B]));
    let moved = differences(base, menu(&[B, A]));
    let grown = differences(base, menu(&[A, B, ("Guides", false)]));
    let shrunk = differences(base, menu(&[A]));
    assert_eq!(checked, ["View class", "View element attributes"]);
    assert_eq!(moved, ["ScrollArea children reordered"]);
    assert_eq!(grown, ["Icon inserted", "Text inserted", "View inserted"]);
    assert_eq!(shrunk, ["Icon removed", "Text removed", "View removed"]);
    let renamed = DropdownMenu::new(Button::new("Close")).entries([A, B].map(|(label, _)| {
        MenuEntry::new(label)
            .checkbox(false)
            .on_checked_change(|_| {})
            .trial_key(label)
            .trial_decided()
    }));
    assert_eq!(differences(base, renamed), ["Button.label"]);
    let labelled = |label: &str| {
        DropdownMenu::new(Button::new("Open")).entries([MenuEntry::new(label)
            .on_select(|| {})
            .trial_key("row")
            .trial_decided()])
    };
    let relabelled = differences(|| labelled("Grid"), labelled("Lines"));
    assert_eq!(relabelled, ["Text.content", "View element attributes"]);

    let page = mount(base());
    assert_same_nodes(&page, &Trial::new(base()));
    let panel = first(&page, "ScrollArea");
    let label = *all(&page.mount.tree(), "Text").last().unwrap();
    let button = first(&page, "Button");
    // The rows' parent is a ScrollArea, which takes no structural update.
    refuses_structure(&page, panel);
    assert!(page.mount.set_button_state(button, "Close", false).unwrap());
    // A row's text is taken, but the row keeps its old accessible name.
    assert!(page.mount.set_text(label, "Lines").unwrap());
    assert!(page
        .mount
        .root()
        .query_selector("[aria-label=Ruler]")
        .unwrap()
        .is_some());
}

fn table(rows: &[(u64, &str)], checked: bool) -> Table {
    rows.iter().fold(Table::new(), |table, &(key, label)| {
        table.row(
            TableRow::new()
                .key(key)
                .cell(TableCell::new().child(checkbox(checked)))
                .cell(TableCell::text(label))
                .cell(TableCell::new().child(button(label))),
        )
    })
}

#[wasm_bindgen_test]
fn table_takes_only_the_text_of_a_cell() {
    let base = || table(&[(1, "one"), (2, "two")], false);
    assert_eq!(
        differences(base, table(&[(1, "uno"), (2, "two")], false)),
        ["Button.label", "Text.content"]
    );
    assert_eq!(
        differences(base, table(&[(1, "one"), (2, "two")], true)),
        ["checkbox.checked"]
    );
    assert_eq!(
        differences(base, table(&[(2, "two"), (1, "one")], false)),
        ["TableSection children reordered"]
    );
    let grown = differences(base, table(&[(1, "one"), (2, "two"), (3, "three")], false));
    let shrunk = differences(base, table(&[(1, "one")], false));
    let row_of = |what: &str| {
        ["Button", "TableCell", "TableRow", "Text", "checkbox"].map(|node| format!("{node} {what}"))
    };
    assert_eq!(grown, row_of("inserted"));
    assert_eq!(shrunk, row_of("removed"));

    let page = mount(base());
    let (section, row, text) = (
        first(&page, "TableSection"),
        first(&page, "TableRow"),
        first(&page, "Text"),
    );
    let (press, check) = (first(&page, "Button"), first(&page, "checkbox"));
    assert!(page.mount.set_text(text, "uno").unwrap());
    refused(&page, |mount| mount.set_button_state(press, "uno", false));
    let mut props = custom_props(&page, check);
    props["checked"] = json!(true);
    refused(&page, |mount| mount.set_checkbox_props(check, &props));
    refused(&page, |mount| mount.set_text_class(text, "font-bold"));
    refuses_structure(&page, section);
    refuses_structure(&page, row);
}

// ---- a component that appears, goes or moves under a View -------------------

fn outcome<T>(result: Result<T, DomUpdateError>) -> String {
    match result {
        Ok(_) => "taken".to_owned(),
        Err(error) => format!("{error:?}")
            .split(['(', ' '])
            .next()
            .unwrap()
            .to_owned(),
    }
}

/// Insert the component into a View, remove it from one, and reorder two rows
/// that hold one each.
fn structural<C: Component + 'static>(make: impl Fn() -> C) -> [String; 3] {
    let page = mount(View::new().child(Text::new("a")));
    let list = children(&page.mount.tree(), page.mount.tree().root())[0];
    let inserted = outcome(page.mount.insert_child(list, None, make()));

    let page = mount(View::new().child(Text::new("a")).child(make()));
    let list = children(&page.mount.tree(), page.mount.tree().root())[0];
    let component = children(&page.mount.tree(), list)[1];
    let removed = outcome(page.mount.remove_child(list, component));

    let page = mount(
        View::new()
            .child(View::new().child(make()))
            .child(View::new().child(make())),
    );
    let list = children(&page.mount.tree(), page.mount.tree().root())[0];
    let mut order = children(&page.mount.tree(), list);
    order.reverse();
    let reordered = outcome(page.mount.reorder_children(list, &order));
    [inserted, removed, reordered]
}

#[wasm_bindgen_test]
fn only_a_button_and_a_text_field_can_appear_go_or_move_under_a_view() {
    let found = [
        ("Button", structural(|| button("Save"))),
        ("TextField", structural(|| field("Ada"))),
        ("Checkbox", structural(|| checkbox(false))),
        (
            "Collapsible",
            structural(|| collapsible("More", "one", false)),
        ),
        ("Accordion", structural(|| accordion(&[("a", false)]))),
        ("DropdownMenu", structural(|| menu(&[("Grid", false)]))),
        ("Table", structural(|| table(&[(1, "one")], false))),
    ];
    let all = |name, outcome: &str| (name, [outcome; 3].map(str::to_owned));
    let refused = |name| {
        let scope = "UnsupportedScope".to_owned();
        (
            name,
            ["UnsupportedInsertion".to_owned(), scope.clone(), scope],
        )
    };
    assert_eq!(
        found,
        [
            all("Button", "taken"),
            all("TextField", "taken"),
            refused("Checkbox"),
            refused("Collapsible"),
            // Its items are wrapped in the document, as above.
            (
                "Accordion",
                ["UnsupportedInsertion", "StaleBinding", "StaleBinding"].map(str::to_owned)
            ),
            refused("DropdownMenu"),
            refused("Table"),
        ]
    );
}

// ---- handlers --------------------------------------------------------------

type Seen = Rc<RefCell<Vec<(u32, bool)>>>;

fn versioned(version: u32, seen: &Seen) -> Checkbox {
    let seen = seen.clone();
    Checkbox::new().on_change(move |on| seen.borrow_mut().push((version, on)))
}

fn action(props: &Value, name: &str) -> ActionId {
    serde_json::from_value(props[name].clone()).unwrap()
}

#[wasm_bindgen_test]
fn a_swapped_handler_keeps_the_retained_checkbox_and_a_click_fires_it() {
    let seen = Seen::default();
    let page = mount(versioned(1, &seen));
    let side = Trial::new(versioned(1, &seen));
    assert_same_nodes(&page, &side);
    let id = first(&page, "checkbox");
    let input: HtmlInputElement = element(&page, "input");
    input.click();

    assert!(differences(|| versioned(1, &seen), versioned(2, &seen)).is_empty());
    // Nothing shows, so the comparison may run on the mounted tree itself.
    let spare = side.build(versioned(2, &seen));
    let spare_root = spare.0.root();
    let root = page.mount.tree().root();
    let revision = page.mount.tree().subtree_revision(root);
    page.mount
        .trial_edit(|tree| reconcile(tree, root, spare.0, spare_root, &mut Retired::default()))
        .unwrap()
        .unwrap();
    assert_eq!(page.mount.tree().subtree_revision(root), revision);

    let mut next = custom_props(&page, id);
    next["indeterminate"] = json!(true);
    assert!(page.mount.set_checkbox_props(id, &next).unwrap());
    input.click();
    assert_eq!(*seen.borrow(), [(1, true), (2, false)]);

    // The contrast: the same handlers registered under ids of their own change
    // the props, and the retained update refuses them.
    let mut renumbered = custom_props(&page, id);
    for name in ["on_check_action", "on_uncheck_action"] {
        let old = action(&renumbered, name);
        let new = page
            .mount
            .trial_edit(|tree| {
                let handler = tree.actions().get(old).unwrap().clone();
                tree.actions_mut().register_local_action(handler)
            })
            .unwrap();
        renumbered[name] = json!(new);
    }
    assert!(matches!(
        page.mount.set_checkbox_props(id, &renumbered),
        Err(DomUpdateError::UnsupportedCheckboxProps)
    ));
}

// ---- rows that move --------------------------------------------------------

type Events = Rc<RefCell<Vec<String>>>;

const ROWS: [&str; 4] = ["anna", "bert", "cleo", "dora"];

fn rows(names: &[&'static str], events: &Events) -> View {
    names.iter().fold(View::new(), |list, &name| {
        let events = events.clone();
        list.child(
            View::new().child(Text::new(name)).child(
                TextField::new(name)
                    .on_change(move |text| events.borrow_mut().push(format!("report {text}"))),
            ),
        )
    })
}

/// A run of the keyed rows. A View has no public key, so the trial sets it.
fn run_rows(side: &Trial, names: &[&'static str], events: &Events) {
    let mut spare = side.build(rows(names, events));
    let list = children(&spare.0, spare.0.root())[0];
    for (row, &name) in children(&spare.0, list).into_iter().zip(names) {
        spare.0.set_key(row, NodeKey::from(name));
    }
    side.apply(spare).unwrap();
}

/// A mounted list and the order a run gives it.
struct List {
    page: Rc<Page>,
    id: NodeId,
    start: Vec<NodeId>,
    events: Events,
    side: Trial,
}

impl List {
    fn new() -> Self {
        let events = Events::default();
        let page = Rc::new(mount(rows(&ROWS, &events)));
        let side = Trial::default();
        run_rows(&side, &ROWS, &events);
        assert_same_nodes(&page, &side);
        let id = children(&page.mount.tree(), page.mount.tree().root())[0];
        let start = children(&page.mount.tree(), id);
        Self {
            page,
            id,
            start,
            events,
            side,
        }
    }

    /// The order of the rows' ids after a run with `names`.
    fn order(&self, names: &[&'static str]) -> Vec<NodeId> {
        run_rows(&self.side, names, &self.events);
        children(&self.side.live.borrow(), self.id)
    }

    fn element(&self) -> Element {
        self.page.mount.root().first_element_child().unwrap()
    }

    fn rows(&self) -> Vec<Element> {
        elements(&self.element())
    }

    fn input(&self, name: &str) -> HtmlInputElement {
        let at = ROWS.iter().position(|row| *row == name).unwrap();
        let row = self.start[at];
        let at = children(&self.page.mount.tree(), self.id)
            .iter()
            .position(|id| *id == row)
            .unwrap();
        self.rows()[at]
            .query_selector("input")
            .unwrap()
            .unwrap()
            .dyn_into()
            .unwrap()
    }

    /// Note the events that show focus or a composition ending.
    fn watch(&self) -> Vec<Listener> {
        ["focusout", "compositionend"]
            .into_iter()
            .map(|name| {
                let events = self.events.clone();
                Listener::new(&self.element(), name, move || {
                    events.borrow_mut().push(name.to_owned());
                })
            })
            .collect()
    }

    fn take_events(&self) -> Vec<String> {
        std::mem::take(&mut self.events.borrow_mut())
    }
}

fn elements(parent: &Element) -> Vec<Element> {
    (0..parent.children().length())
        .map(|at| parent.children().item(at).unwrap())
        .collect()
}

struct Listener {
    target: Element,
    name: &'static str,
    closure: Closure<dyn FnMut()>,
}

impl Listener {
    fn new(target: &Element, name: &'static str, run: impl FnMut() + 'static) -> Self {
        let closure = Closure::<dyn FnMut()>::new(run);
        target
            .add_event_listener_with_callback(name, closure.as_ref().unchecked_ref())
            .unwrap();
        Self {
            target: target.clone(),
            name,
            closure,
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let callback = self.closure.as_ref().unchecked_ref();
        let _ = self
            .target
            .remove_event_listener_with_callback(self.name, callback);
    }
}

fn selection(input: &HtmlInputElement) -> (u32, u32, String) {
    (
        input.selection_start().unwrap().unwrap(),
        input.selection_end().unwrap().unwrap(),
        input.selection_direction().unwrap().unwrap(),
    )
}

fn select(input: &HtmlInputElement) {
    input.focus().unwrap();
    input
        .set_selection_range_with_direction(1, 3, "backward")
        .unwrap();
}

fn dispatch(input: &HtmlInputElement, name: &str) {
    let init = web_sys::MouseEventInit::new();
    init.set_bubbles(true);
    input
        .dispatch_event(&web_sys::MouseEvent::new_with_mouse_event_init_dict(name, &init).unwrap())
        .unwrap();
}

/// What an input method does before it ends: events made by a script, not by
/// an input method, which a test in a browser cannot drive.
fn compose(input: &HtmlInputElement, text: &str) {
    dispatch(input, "compositionstart");
    input.set_value(text);
    input.set_selection_range(1, 1).unwrap();
    dispatch(input, "input");
}

fn focused(input: &HtmlInputElement) -> bool {
    document().active_element().as_ref() == Some(input.as_ref())
}

#[wasm_bindgen_test]
fn moved_rows_keep_focus_and_selection_with_move_before() {
    let list = List::new();
    let input = list.input("anna");
    select(&input);
    let _watch = list.watch();
    let order = list.order(&["dora", "cleo", "bert", "anna"]);
    assert!(list.page.mount.reorder_children(list.id, &order).unwrap());
    assert_eq!(list.input("anna"), input);
    assert!(focused(&input));
    assert_eq!(selection(&input), (1, 3, "backward".to_owned()));
    assert_eq!(list.take_events(), Vec::<String>::new());
}

#[wasm_bindgen_test]
fn move_before_blurs_nothing_and_leaves_the_composition_open_in_the_tree() {
    let list = List::new();
    let input = list.input("bert");
    select(&input);
    compose(&input, "bért");
    let _watch = list.watch();
    let order = list.order(&["bert", "dora", "anna", "cleo"]);
    assert!(list.page.mount.reorder_children(list.id, &order).unwrap());
    assert!(focused(&input));
    assert_eq!(input.value(), "bért");
    assert_eq!(selection(&input).0, 1);
    // Nothing ended: no event, and the tree has queued no report.
    assert_eq!(list.take_events(), Vec::<String>::new());
    dispatch(&input, "compositionend");
    assert_eq!(list.take_events(), ["report bért", "compositionend"]);
}

#[wasm_bindgen_test]
fn insert_before_during_a_composition_ends_it_early() {
    let list = List::new();
    let input = list.input("bert");
    select(&input);
    compose(&input, "bért");
    let _watch = list.watch();
    let row = list.rows()[1].clone();
    list.element().append_child(&row).unwrap();
    // The blur ends the composition in the tree and reports the half-made text.
    assert_eq!(list.take_events(), ["report bért", "focusout"]);
}

// ---- the fallback without moveBefore ---------------------------------------

/// `Element.prototype.moveBefore` taken away until dropped.
struct NoMoveBefore(js_sys::Object, JsValue);

impl NoMoveBefore {
    fn new() -> Self {
        let element = js_sys::Reflect::get(&js_sys::global(), &"Element".into()).unwrap();
        let prototype: js_sys::Object = js_sys::Reflect::get(&element, &"prototype".into())
            .unwrap()
            .unchecked_into();
        let saved =
            js_sys::Reflect::get_own_property_descriptor(&prototype, &"moveBefore".into()).unwrap();
        assert!(!saved.is_undefined(), "this browser has moveBefore");
        js_sys::Reflect::delete_property(&prototype, &"moveBefore".into()).unwrap();
        Self(prototype, saved)
    }
}

impl Drop for NoMoveBefore {
    fn drop(&mut self) {
        let _ =
            js_sys::Reflect::define_property(&self.0, &"moveBefore".into(), self.1.unchecked_ref());
    }
}

/// The rows that stay where they are: the longest run of `old` positions that
/// already is in order, and that holds `focused` if there is one.
fn staying(old: &[usize], focused: Option<usize>) -> Vec<usize> {
    let weight = |at: usize| {
        if Some(at) == focused {
            old.len() + 1
        } else {
            1
        }
    };
    let mut best: Vec<(usize, Vec<usize>)> = Vec::new();
    for &at in old {
        let (total, mut run) = best
            .iter()
            .filter(|(_, run)| *run.last().unwrap() < at)
            .max_by_key(|(total, _)| *total)
            .cloned()
            .unwrap_or_default();
        run.push(at);
        best.push((total + weight(at), run));
    }
    best.into_iter()
        .max_by_key(|(total, _)| *total)
        .map_or_else(Vec::new, |(_, run)| run)
}

/// Remove and insert the rows that have to move, then put the tree in the same
/// order. Returns how many rows moved.
fn move_rows(mount: &DomMount, list: NodeId, element: &Element, order: &[NodeId]) -> usize {
    let current = children(&mount.tree(), list);
    let rows = elements(element);
    let old: Vec<_> = order
        .iter()
        .map(|id| current.iter().position(|row| row == id).unwrap())
        .collect();
    let active = document().active_element();
    let focused = rows
        .iter()
        .position(|row| active.as_ref().is_some_and(|a| row.contains(Some(a))));
    let stay = staying(&old, focused);

    // Removing a node takes the document's selection out of it.
    let selected = document().get_selection().unwrap().unwrap();
    let ends = selected
        .anchor_node()
        .zip(selected.focus_node())
        // While a field has focus the document's selection is collapsed, and
        // writing it back would reset the field's own selection.
        .filter(|(anchor, _)| !selected.is_collapsed() && element.contains(Some(anchor)))
        .map(|(anchor, focus)| {
            (
                anchor,
                selected.anchor_offset(),
                focus,
                selected.focus_offset(),
            )
        });

    let mut moved = 0;
    let mut before: Option<&Element> = None;
    for &at in old.iter().rev() {
        if !stay.contains(&at) {
            element
                .insert_before(&rows[at], before.map(AsRef::as_ref))
                .unwrap();
            moved += 1;
        }
        before = Some(&rows[at]);
    }
    if let Some((anchor, anchor_at, focus, focus_at)) = ends {
        selected
            .set_base_and_extent(&anchor, anchor_at, &focus, focus_at)
            .unwrap();
    }
    mount
        .trial_edit(|tree| tree.reorder_children(list, order))
        .unwrap();
    moved
}

/// The fallback: a move asked for during a composition waits for its end.
struct Fallback {
    page: Rc<Page>,
    id: NodeId,
    element: Element,
    composing: Rc<Cell<bool>>,
    waiting: Rc<RefCell<Option<Vec<NodeId>>>>,
    events: Events,
    _listeners: Vec<Listener>,
}

impl Fallback {
    fn new(list: &List) -> Self {
        let composing = Rc::new(Cell::new(false));
        let waiting = Rc::new(RefCell::new(None::<Vec<NodeId>>));
        let element = list.element();
        let start = composing.clone();
        // A field that loses focus may get no `compositionend`.
        let mut listeners = vec![Listener::new(&element, "compositionstart", move || {
            start.set(true);
        })];
        for name in ["compositionend", "focusout"] {
            let (page, id, target) = (list.page.clone(), list.id, element.clone());
            let (composing, waiting) = (composing.clone(), waiting.clone());
            let events = list.events.clone();
            // On the list, so the field's own listeners have run.
            listeners.push(Listener::new(&element, name, move || {
                if !composing.replace(false) {
                    return;
                }
                let order = waiting.borrow_mut().take();
                if let Some(order) = order {
                    move_rows(&page.mount, id, &target, &order);
                    events.borrow_mut().push("rows moved".to_owned());
                }
            }));
        }
        Self {
            page: list.page.clone(),
            id: list.id,
            element,
            composing,
            waiting,
            events: list.events.clone(),
            _listeners: listeners,
        }
    }

    /// How many rows moved now, or `None` if the move waits.
    fn ask(&self, order: Vec<NodeId>) -> Option<usize> {
        if self.composing.get() {
            self.events.borrow_mut().push("move waits".to_owned());
            *self.waiting.borrow_mut() = Some(order);
            return None;
        }
        Some(move_rows(&self.page.mount, self.id, &self.element, &order))
    }
}

#[wasm_bindgen_test]
fn without_move_before_the_library_refuses_and_the_fallback_keeps_the_focused_row() {
    // The focused row, the new order, and how few rows move with and without
    // having to spare that row.
    let cases: [(&str, [&str; 4], usize, usize); 4] = [
        ("anna", ["dora", "anna", "bert", "cleo"], 1, 1),
        ("dora", ["dora", "anna", "bert", "cleo"], 3, 1),
        ("anna", ["bert", "cleo", "dora", "anna"], 3, 1),
        ("cleo", ["dora", "cleo", "bert", "anna"], 3, 3),
    ];
    for (name, next, with_focus, without_focus) in cases {
        let list = List::new();
        let gone = NoMoveBefore::new();
        let input = list.input(name);
        select(&input);
        let order = list.order(&next);
        assert!(matches!(
            list.page.mount.reorder_children(list.id, &order),
            Err(DomUpdateError::MoveBeforeUnavailable)
        ));
        let old: Vec<_> = order
            .iter()
            .map(|id| list.start.iter().position(|row| row == id).unwrap())
            .collect();
        assert_eq!(old.len() - staying(&old, None).len(), without_focus);
        let rows = list.rows();
        let expected: Vec<_> = old.iter().map(|&at| rows[at].clone()).collect();
        let _watch = list.watch();
        let moved = Fallback::new(&list).ask(order.clone()).unwrap();
        assert_eq!(moved, with_focus, "{name} {next:?}");
        assert_eq!(list.rows(), expected);
        assert_eq!(children(&list.page.mount.tree(), list.id), order);
        assert!(focused(&input), "{name} {next:?}");
        assert_eq!(selection(&input), (1, 3, "backward".to_owned()));
        assert_eq!(list.take_events(), Vec::<String>::new());
        // The bindings are in step: the library's own reorder takes them.
        drop(gone);
        let start = list.start.clone();
        assert!(list.page.mount.reorder_children(list.id, &start).unwrap());
    }
}

#[wasm_bindgen_test]
fn moving_the_focused_row_loses_focus_and_only_focus_has_to_be_restored() {
    let list = List::new();
    let input = list.input("anna");
    let other = list.input("bert");
    other
        .set_selection_range_with_direction(1, 2, "backward")
        .unwrap();
    select(&input);
    let _watch = list.watch();
    // What the fallback never does.
    let rows = list.rows();
    list.element().append_child(&rows[0]).unwrap();
    list.element().append_child(&rows[1]).unwrap();
    assert!(!focused(&input));
    assert_eq!(list.take_events(), ["focusout"]);
    assert_eq!(list.page.mount.tree().focused_text_field(), None);
    // A field keeps its selection while out of the document, focused or not.
    assert_eq!(selection(&input), (1, 3, "backward".to_owned()));
    assert_eq!(selection(&other), (1, 2, "backward".to_owned()));
    input.focus().unwrap();
    assert!(focused(&input));
    assert_eq!(selection(&input), (1, 3, "backward".to_owned()));
    assert!(list.page.mount.tree().focused_text_field().is_some());
}

#[wasm_bindgen_test]
fn without_move_before_selected_page_text_in_a_moved_row_is_restored() {
    let list = List::new();
    let _gone = NoMoveBefore::new();
    let row = list.rows()[0].clone();
    let text = row.first_element_child().unwrap().first_child().unwrap();
    let selected = document().get_selection().unwrap().unwrap();
    selected.set_base_and_extent(&text, 3, &text, 1).unwrap();
    let order = list.order(&["bert", "cleo", "dora", "anna"]);
    Fallback::new(&list).ask(order).unwrap();
    assert_eq!(selected.anchor_node(), Some(text.clone()));
    assert_eq!((selected.anchor_offset(), selected.focus_offset()), (3, 1));
    selected.remove_all_ranges().unwrap();
}

#[wasm_bindgen_test]
fn without_move_before_a_move_waits_for_the_composition_to_end() {
    let list = List::new();
    let _gone = NoMoveBefore::new();
    let fallback = Fallback::new(&list);
    let input = list.input("bert");
    select(&input);
    compose(&input, "bért");
    let _watch = list.watch();
    let order = list.order(&["bert", "dora", "anna", "cleo"]);
    let rows = list.rows();
    assert_eq!(fallback.ask(order.clone()), None);
    assert_eq!(list.rows(), rows);
    assert_eq!(children(&list.page.mount.tree(), list.id), list.start);
    dispatch(&input, "compositionend");
    assert_eq!(children(&list.page.mount.tree(), list.id), order);
    assert_eq!(list.input("bert"), input);
    assert!(focused(&input));
    assert_eq!(input.value(), "bért");
    // The library's listener reports, then the list's listeners run in the
    // order they were added: the fallback, then the watch.
    assert_eq!(
        list.take_events(),
        ["move waits", "report bért", "rows moved", "compositionend"]
    );
}

#[wasm_bindgen_test]
fn without_move_before_a_waiting_move_also_happens_when_the_field_loses_focus() {
    let list = List::new();
    let _gone = NoMoveBefore::new();
    let fallback = Fallback::new(&list);
    let input = list.input("bert");
    select(&input);
    compose(&input, "bért");
    let _watch = list.watch();
    let order = list.order(&["bert", "dora", "anna", "cleo"]);
    assert_eq!(fallback.ask(order.clone()), None);
    input.blur().unwrap();
    assert_eq!(children(&list.page.mount.tree(), list.id), order);
    assert_eq!(
        list.take_events(),
        ["move waits", "report bért", "rows moved", "focusout"]
    );
}
