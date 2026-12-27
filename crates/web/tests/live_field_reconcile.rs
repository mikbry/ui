#![cfg(target_arch = "wasm32")]
//! Live insertion and removal keep scoped Direction and Field associations.

use mikui_core::components::{Field, TextField};
use mikui_core::layout::Direction::{Ltr, Rtl};
use mikui_runtime::{FieldSlot, NodeId};
use mikui_web::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlInputElement};

wasm_bindgen_test_configure!(run_in_browser);

fn host_app() -> (Element, Mikui) {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    (host, app)
}

fn children(mount: &DomMount, parent: NodeId) -> Vec<NodeId> {
    mount.tree().get(parent).unwrap().children.clone()
}

fn slot(mount: &DomMount, part: FieldSlot) -> NodeId {
    let tree = mount.tree();
    // Bind the owned id first so the iterator drops before the guard.
    let id = tree
        .nodes()
        .find(|node| tree.field_slot(node.id) == Some(part))
        .map(|node| node.id)
        .unwrap();
    id
}

fn describedby(input: &HtmlInputElement) -> Vec<String> {
    input
        .get_attribute("aria-describedby")
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

#[wasm_bindgen_test]
fn inserted_views_keep_local_direction_including_nested_ltr_in_rtl() {
    let (host, app) = host_app();
    let mount = app.child(Text::new("first")).mount().unwrap();
    let root = mount.tree().root();
    let inserted = mount
        .insert_child(
            root,
            None,
            View::new()
                .direction(Rtl)
                .child(Text::new("arabic"))
                .child(View::new().direction(Ltr).child(Text::new("INV-42")))
                .child(View::new().child(Text::new("inherits"))),
        )
        .unwrap();
    let nested = children(&mount, inserted)[1];
    let plain = children(&mount, inserted)[2];
    {
        let tree = mount.tree();
        assert_eq!(tree.local_direction(inserted), Some(Rtl));
        assert_eq!(tree.local_direction(nested), Some(Ltr));
        assert_eq!(tree.local_direction(plain), None);
        assert_eq!(tree.direction(plain), Rtl);
    }
    let scoped = mount.root().children().item(1).unwrap();
    assert_eq!(scoped.get_attribute("dir").as_deref(), Some("rtl"));
    let inner = scoped.query_selector("[dir=ltr]").unwrap().unwrap();
    assert_eq!(inner.text_content().as_deref(), Some("INV-42"));
    assert_eq!(
        scoped.children().item(2).unwrap().get_attribute("dir"),
        None
    );
    // The inserted scope remains live: a later change reaches both trees.
    assert!(mount.set_direction(inserted, Some(Ltr)).unwrap());
    assert_eq!(scoped.get_attribute("dir").as_deref(), Some("ltr"));
    assert_eq!(mount.tree().local_direction(inserted), Some(Ltr));
    host.remove();
}

fn mounted_field() -> (Element, DomMount, HtmlInputElement) {
    let (host, app) = host_app();
    let mount = app
        .child(
            Field::new("Name", TextField::new("").id("name"))
                .description("Shown to teammates")
                .errors(["Required"]),
        )
        .mount()
        .unwrap();
    let input: HtmlInputElement = mount
        .root()
        .query_selector("input")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    (host, mount, input)
}

fn remove(mount: &DomMount, part: FieldSlot) {
    let id = slot(mount, part);
    let parent = mount.tree().get(id).unwrap().parent.unwrap();
    mount.remove_child(parent, id).unwrap();
}

#[wasm_bindgen_test]
fn removing_a_field_error_keeps_the_help_reference_and_drops_the_error() {
    let (host, mount, input) = mounted_field();
    let before = describedby(&input);
    assert_eq!(before.len(), 2, "help and error: {before:?}");
    let (help, error) = (before[0].clone(), before[1].clone());
    assert!(mount
        .root()
        .query_selector(&format!("[id={error}]"))
        .unwrap()
        .is_some());
    remove(&mount, FieldSlot::Error);
    assert!(mount
        .root()
        .query_selector(&format!("[id={error}]"))
        .unwrap()
        .is_none());
    assert_eq!(describedby(&input), std::slice::from_ref(&help));
    for id in describedby(&input) {
        assert!(
            mount
                .root()
                .query_selector(&format!("[id={id}]"))
                .unwrap()
                .is_some(),
            "{id} must still resolve"
        );
    }
    // Removing the last description empties the list instead of leaving "".
    remove(&mount, FieldSlot::Description);
    assert!(!input.has_attribute("aria-describedby"));
    host.remove();
}

#[wasm_bindgen_test]
fn removing_help_keeps_a_surviving_error_reference() {
    let (host, mount, input) = mounted_field();
    let before = describedby(&input);
    remove(&mount, FieldSlot::Description);
    assert_eq!(describedby(&input), [before[1].clone()]);
    host.remove();
}

#[wasm_bindgen_test]
fn wrapped_controls_receive_labels_and_live_validation() {
    use mikui_core::components::{Select, Toggle};
    let (host, app) = host_app();
    let mount = app
        .child(
            Field::new("Plan", Select::native("Plan").option("Free").id("plan"))
                .description("Choose a plan"),
        )
        .child(Field::new("Sharing", Toggle::new()))
        .mount()
        .unwrap();
    let fields = field_nodes(&mount);
    for id in fields {
        assert!(mount.set_field_errors(id, ["Invalid"]).unwrap());
    }
    for selector in ["select#plan", "input[role=switch]"] {
        let control = mount.root().query_selector(selector).unwrap().unwrap();
        assert_eq!(
            control.get_attribute("aria-invalid").as_deref(),
            Some("true")
        );
        assert!(!control.id().is_empty());
        assert!(mount
            .root()
            .query_selector(&format!("label[for='{}']", control.id()))
            .unwrap()
            .is_some());
        assert!(tokens(&control).iter().any(|id| id.contains("error")));
    }
    assert!(mount
        .root()
        .query_selector("[data-slot=native-select-wrapper] > [data-slot=native-select]")
        .unwrap()
        .is_some());
    host.remove();
}

fn field_nodes(mount: &DomMount) -> Vec<NodeId> {
    let tree = mount.tree();
    // Collect before the guard drops, so no iterator outlives it.
    let ids: Vec<_> = tree
        .nodes()
        .filter(|node| matches!(tree.field_slot(node.id), Some(FieldSlot::Field { .. })))
        .map(|node| node.id)
        .collect();
    ids
}

fn tokens(element: &Element) -> Vec<String> {
    element
        .get_attribute("aria-describedby")
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

fn count(root: &Element, selector: &str) -> u32 {
    root.query_selector_all(selector).unwrap().length()
}

#[wasm_bindgen_test]
fn live_errors_keep_the_control_and_merge_associations() {
    let (host, app) = host_app();
    let mount = app
        .child(
            Field::new("Name", TextField::new("Ada").id("name")).description("Shown to teammates"),
        )
        .mount()
        .unwrap();
    let field = field_nodes(&mount)[0];
    let input: HtmlInputElement = mount
        .root()
        .query_selector("input")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    // Another component's id sits before the Field's own ids.
    let help = tokens(&input);
    assert_eq!(help.len(), 1);
    input
        .set_attribute("aria-describedby", &format!("extra {}", help[0]))
        .unwrap();
    input.focus().unwrap();
    input.set_selection_range(1, 2).unwrap();
    let label = mount
        .root()
        .query_selector("[data-slot=field-label]")
        .unwrap()
        .unwrap();
    assert!(!label.class_name().contains("text-destructive"));

    assert!(mount.set_field_errors(field, ["Required"]).unwrap());
    let same: HtmlInputElement = mount
        .root()
        .query_selector("input")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    assert!(same.is_same_node(Some(&input)));
    assert_eq!(
        document().active_element().as_ref(),
        Some(input.unchecked_ref())
    );
    assert_eq!(input.selection_start().unwrap(), Some(1));
    assert_eq!(input.selection_end().unwrap(), Some(2));
    assert_eq!(input.get_attribute("aria-invalid").as_deref(), Some("true"));
    let alert = mount
        .root()
        .query_selector("[role=alert]")
        .unwrap()
        .unwrap();
    assert_eq!(alert.text_content().as_deref(), Some("Required"));
    let listed = tokens(&input);
    assert_eq!(listed.len(), 3, "{listed:?}");
    assert_eq!(listed[0], "extra");
    assert_eq!(listed[1], help[0]);
    assert_eq!(listed[2], alert.id());
    let field_element = mount
        .root()
        .query_selector("[data-slot=field]")
        .unwrap()
        .unwrap();
    assert_eq!(
        field_element.get_attribute("data-invalid").as_deref(),
        Some("true")
    );
    assert!(label.class_name().contains("text-destructive"));

    // The same call changes nothing. A longer list reuses the one alert.
    assert!(!mount.set_field_errors(field, ["Required"]).unwrap());
    assert!(mount
        .set_field_errors(field, ["Too short", "Starts with a digit"])
        .unwrap());
    assert_eq!(count(mount.root(), "[role=alert]"), 1);
    assert_eq!(count(mount.root(), "[data-slot=field-error] ul"), 1);
    let text = mount
        .root()
        .query_selector("[role=alert]")
        .unwrap()
        .unwrap()
        .text_content()
        .unwrap();
    assert!(text.contains("Too short") && text.contains("Starts with a digit"));
    assert!(!text.contains("Required"));
    for id in tokens(&input).iter().filter(|id| *id != "extra") {
        assert_eq!(count(&document().body().unwrap(), &format!("[id={id}]")), 1);
    }
    assert!(mount.set_field_errors(field, ["Back to one"]).unwrap());
    assert_eq!(count(mount.root(), "[data-slot=field-error] ul"), 0);
    assert_eq!(count(mount.root(), "[role=alert]"), 1);

    assert!(mount.set_field_errors(field, Vec::<String>::new()).unwrap());
    assert_eq!(count(mount.root(), "[role=alert]"), 0);
    assert_eq!(tokens(&input), ["extra".to_owned(), help[0].clone()]);
    assert!(!input.has_attribute("aria-invalid"));
    assert!(!field_element.has_attribute("data-invalid"));
    assert!(!label.class_name().contains("text-destructive"));
    assert_eq!(
        document().active_element().as_ref(),
        Some(input.unchecked_ref())
    );
    // Bindings stay intact: another update still applies.
    assert!(mount.set_field_errors(field, ["Again"]).unwrap());
    assert_eq!(count(mount.root(), "[role=alert]"), 1);
    host.remove();
}

#[wasm_bindgen_test]
fn clearing_live_errors_restores_invalidity_the_caller_declared() {
    let (host, app) = host_app();
    let mount = app
        .child(Field::new(
            "Name",
            TextField::new("").id("name").invalid(true),
        ))
        .mount()
        .unwrap();
    let field = field_nodes(&mount)[0];
    let input = mount.root().query_selector("input").unwrap().unwrap();
    assert_eq!(input.get_attribute("aria-invalid").as_deref(), Some("true"));
    assert!(mount.set_field_errors(field, ["Taken"]).unwrap());
    assert!(mount.set_field_errors(field, Vec::<String>::new()).unwrap());
    assert_eq!(input.get_attribute("aria-invalid").as_deref(), Some("true"));
    assert_eq!(count(mount.root(), "[role=alert]"), 0);
    assert!(!input.has_attribute("aria-describedby"));
    host.remove();
}

#[wasm_bindgen_test]
fn live_errors_cover_every_field_control_and_reject_other_nodes() {
    use mikui_core::components::{Checkbox, RadioGroup, Select, Textarea};
    let (host, app) = host_app();
    let mount = app
        .child(Field::new("Name", TextField::new("").id("name")))
        .child(Field::new("Notify", Checkbox::new()))
        .child(Field::new(
            "Plan",
            RadioGroup::new().option("A").option("B"),
        ))
        .child(Field::new("Lang", Select::new().option("EN").option("FR")))
        .child(Field::new("Bio", Textarea::new("x").id("bio")))
        .mount()
        .unwrap();
    let fields = field_nodes(&mount);
    assert_eq!(fields.len(), 5);
    for field in &fields {
        assert!(mount.set_field_errors(*field, ["Invalid"]).unwrap());
    }
    let elements = mount
        .root()
        .query_selector_all("[data-slot=field]")
        .unwrap();
    assert_eq!(elements.length(), 5);
    for at in 0..elements.length() {
        let element: Element = elements.get(at).unwrap().dyn_into().unwrap();
        // A Select's trigger keeps its own slot.
        let control = element
            .query_selector("[data-slot=field-control], [data-field-control]")
            .unwrap()
            .unwrap();
        let alert = element.query_selector("[role=alert]").unwrap().unwrap();
        assert_eq!(
            control.get_attribute("aria-invalid").as_deref(),
            Some("true")
        );
        assert!(tokens(&control).contains(&alert.id()), "field {at}");
    }
    for field in &fields {
        assert!(mount
            .set_field_errors(*field, Vec::<String>::new())
            .unwrap());
    }
    assert_eq!(count(mount.root(), "[role=alert]"), 0);
    assert_eq!(count(mount.root(), "[aria-invalid=true]"), 0);
    // A node that is not a Field is rejected before any write.
    let root = mount.tree().root();
    assert!(mount.set_field_errors(root, ["x"]).is_err());
    host.remove();
}

#[wasm_bindgen_test]
fn clearing_after_a_supported_message_removal_drops_the_empty_alert() {
    let (host, mount, input) = mounted_field();
    let field = field_nodes(&mount)[0];
    let error = slot(&mount, FieldSlot::Error);
    let message = slot(&mount, FieldSlot::Message);
    mount.remove_child(error, message).unwrap();
    // The supported removal leaves the container and its reference behind.
    assert_eq!(count(mount.root(), "[role=alert]"), 1);
    assert_eq!(describedby(&input).len(), 2);
    assert!(mount.set_field_errors(field, Vec::<String>::new()).unwrap());
    assert_eq!(count(mount.root(), "[role=alert]"), 0);
    assert_eq!(describedby(&input).len(), 1);
    assert!(!input.has_attribute("aria-invalid"));
    // The cleared Field takes messages again.
    assert!(mount.set_field_errors(field, ["Back"]).unwrap());
    assert_eq!(count(mount.root(), "[role=alert]"), 1);
    host.remove();
}

fn has_slot(mount: &DomMount, part: FieldSlot) -> bool {
    let tree = mount.tree();
    let found = tree
        .nodes()
        .any(|node| tree.field_slot(node.id) == Some(part));
    found
}

fn block_append(target: &Element) {
    let fail = js_sys::Function::new_no_args("throw new Error('append blocked')");
    js_sys::Reflect::set(target, &"appendChild".into(), &fail).unwrap();
}

fn allow_append(target: &Element) {
    js_sys::Reflect::delete_property(target, &"appendChild".into()).unwrap();
}

#[wasm_bindgen_test]
fn a_failed_append_leaves_tree_and_dom_unchanged_and_an_identical_retry_mounts() {
    let (host, app) = host_app();
    let mount = app
        .child(Field::new("Name", TextField::new("Ada").id("name")).description("Shown"))
        .mount()
        .unwrap();
    let field = field_nodes(&mount)[0];
    let input: HtmlInputElement = mount
        .root()
        .query_selector("input")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    input.focus().unwrap();
    input.set_selection_range(1, 3).unwrap();
    let before = tokens(&input);
    let content = mount
        .root()
        .query_selector("[data-slot=field-content]")
        .unwrap()
        .unwrap();
    let html = mount.root().inner_html();

    block_append(&content);
    assert!(mount.set_field_errors(field, ["Required"]).is_err());
    allow_append(&content);
    assert!(!has_slot(&mount, FieldSlot::Error));
    assert_eq!(count(mount.root(), "[role=alert]"), 0);
    assert_eq!(mount.root().inner_html(), html);
    assert_eq!(tokens(&input), before);
    assert!(!input.has_attribute("aria-invalid"));
    assert_eq!(
        document().active_element().as_ref(),
        Some(input.unchecked_ref())
    );
    assert_eq!(input.selection_start().unwrap(), Some(1));
    assert_eq!(input.selection_end().unwrap(), Some(3));

    // The same request now succeeds, because nothing was committed early.
    assert!(mount.set_field_errors(field, ["Required"]).unwrap());
    assert_eq!(count(mount.root(), "[role=alert]"), 1);
    assert_eq!(tokens(&input).len(), 2);
    assert_eq!(input.get_attribute("aria-invalid").as_deref(), Some("true"));
    assert_eq!(
        document().active_element().as_ref(),
        Some(input.unchecked_ref())
    );
    assert_eq!(input.selection_start().unwrap(), Some(1));
    assert!(!mount.set_field_errors(field, ["Required"]).unwrap());
    host.remove();
}

#[wasm_bindgen_test]
fn a_failed_replace_restores_the_removed_messages_and_retries_cleanly() {
    let (host, mount, input) = mounted_field();
    let field = field_nodes(&mount)[0];
    input.focus().unwrap();
    // An empty input clamps any range to (0, 0); give it text to select.
    input.set_value("ab");
    input.set_selection_range(0, 1).unwrap();
    let alert = mount
        .root()
        .query_selector("[role=alert]")
        .unwrap()
        .unwrap();
    let before = (mount.root().inner_html(), tokens(&input));
    assert_eq!(alert.text_content().as_deref(), Some("Required"));

    // The old message leaves before the list is appended; rollback must
    // put it back in place.
    block_append(&alert);
    assert!(mount
        .set_field_errors(field, ["Too short", "No digits"])
        .is_err());
    allow_append(&alert);
    assert_eq!((mount.root().inner_html(), tokens(&input)), before);
    assert_eq!(alert.text_content().as_deref(), Some("Required"));
    assert_eq!(count(mount.root(), "[data-slot=field-error] ul"), 0);
    assert_eq!(
        document().active_element().as_ref(),
        Some(input.unchecked_ref())
    );
    assert_eq!(input.selection_end().unwrap(), Some(1));

    assert!(mount
        .set_field_errors(field, ["Too short", "No digits"])
        .unwrap());
    assert_eq!(count(mount.root(), "[role=alert]"), 1);
    assert_eq!(count(mount.root(), "[data-slot=field-error] ul"), 1);
    let text = alert.text_content().unwrap();
    assert!(text.contains("Too short") && text.contains("No digits"));
    assert!(!text.contains("Required"));
    assert_eq!(tokens(&input).len(), 2);
    host.remove();
}

fn computed(element: &Element, property: &str) -> String {
    web_sys::window()
        .unwrap()
        .get_computed_style(element)
        .unwrap()
        .unwrap()
        .get_property_value(property)
        .unwrap()
}

#[wasm_bindgen_test]
fn error_lists_indent_from_the_logical_start_in_ltr_and_rtl() {
    let style = document().create_element("style").unwrap();
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    document().body().unwrap().append_child(&style).unwrap();
    let (host, app) = host_app();
    let scoped = |name: &'static str, direction| {
        View::new().direction(direction).child(
            Field::new(name, TextField::new("").id(name))
                .errors(["First message", "Second message"]),
        )
    };
    let mount = app
        .child(scoped("rtl-name", Rtl))
        .child(scoped("ltr-name", Ltr))
        .mount()
        .unwrap();
    let lists = mount
        .root()
        .query_selector_all("[data-slot=field-error] ul")
        .unwrap();
    assert_eq!(lists.length(), 2);
    let rtl: Element = lists.get(0).unwrap().dyn_into().unwrap();
    let ltr: Element = lists.get(1).unwrap().dyn_into().unwrap();
    // 1rem is 16px at the default root size; the opposite side stays flush.
    assert_eq!(computed(&rtl, "padding-right"), "16px");
    assert_eq!(computed(&rtl, "padding-left"), "0px");
    assert_eq!(computed(&ltr, "padding-left"), "16px");
    assert_eq!(computed(&ltr, "padding-right"), "0px");
    style.remove();
    host.remove();
}
