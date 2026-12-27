#![cfg(target_arch = "wasm32")]

use mikui_core::components::{Mikui, Select, SelectOption};
use mikui_web::render::{dispose_windowed_collections, render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::{Element, Event, HtmlSelectElement};

wasm_bindgen_test_configure!(run_in_browser);

fn mount(control: Select) -> (Element, HtmlSelectElement) {
    let app = Mikui::new().child(control);
    let owner = Rc::new(RefCell::new(app.into_parts().0));
    let root = render_tree(
        &owner.borrow(),
        &document(),
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    document().body().unwrap().append_child(&root).unwrap();
    let select = root
        .query_selector("select")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    (root, select)
}

fn change(select: &HtmlSelectElement, value: &str) {
    select.set_value(value);
    select
        .dispatch_event(&Event::new("change").unwrap())
        .unwrap();
}

#[wasm_bindgen_test]
fn legacy_options_keep_decimal_indices_in_the_browsers_menu() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&seen);
    let (root, select) = mount(
        Select::native("Theme")
            .option("Light")
            .option("Dark")
            .selected(1)
            .on_change(move |index| record.borrow_mut().push(index)),
    );
    assert_eq!(select.value(), "1");
    assert_eq!(select.class_name(), "select");
    assert_eq!(
        select.get_attribute("data-slot").as_deref(),
        Some("native-select")
    );
    change(&select, "0");
    change(&select, "0");
    assert_eq!(*seen.borrow(), [0]);
    dispose_windowed_collections(&root);
    change(&select, "1");
    assert_eq!(*seen.borrow(), [0]);
    root.remove();
}

#[wasm_bindgen_test]
fn native_select_scopes_changes_to_the_mount_and_rejects_disabled_or_disposed_changes() {
    let language = |seen: Rc<RefCell<Vec<String>>>| {
        Select::native("Language")
            .placeholder("Choose")
            .group(
                "Compiled",
                [
                    SelectOption::new("10", "Rust"),
                    SelectOption::new("11", "C++").disabled(true),
                ],
            )
            .item(SelectOption::new("js", "JavaScript"))
            .on_value_change(move |value| seen.borrow_mut().push(value.to_owned()))
    };
    let a = Rc::new(RefCell::new(Vec::new()));
    let b = Rc::new(RefCell::new(Vec::new()));
    let (left, first) = mount(language(a.clone()));
    let (right, second) = mount(language(b.clone()));
    assert_eq!(
        first
            .query_selector_all("optgroup option")
            .unwrap()
            .length(),
        2
    );
    change(&first, "10");
    change(&first, "10");
    change(&first, "11");
    assert_eq!(first.value(), "10");
    assert_eq!(second.value(), "");
    assert_eq!(*a.borrow(), ["10"]);
    assert!(b.borrow().is_empty());
    dispose_windowed_collections(&left);
    change(&first, "js");
    change(&second, "js");
    assert_eq!(*a.borrow(), ["10"]);
    assert_eq!(*b.borrow(), ["js"]);
    dispose_windowed_collections(&right);
    left.remove();
    right.remove();
}

#[wasm_bindgen_test]
fn native_select_projects_invalid_size_and_disabled_group_by_position() {
    let changes = Rc::new(RefCell::new(Vec::new()));
    let output = changes.clone();
    let (root, select) = mount(
        Select::native("Department")
            .small(true)
            .invalid(true)
            .item(SelectOption::new("", "Select department"))
            .group("Team", [SelectOption::new("one", "First")])
            .disabled_group("Team", [SelectOption::new("two", "Second")])
            .on_value_change(move |value| output.borrow_mut().push(value.to_owned())),
    );
    assert_eq!(
        select.get_attribute("aria-invalid").as_deref(),
        Some("true")
    );
    assert_eq!(select.get_attribute("data-size").as_deref(), Some("sm"));
    assert_eq!(select.query_selector_all("optgroup").unwrap().length(), 2);
    assert!(select
        .query_selector("optgroup[disabled] option[value=two]")
        .unwrap()
        .is_some());
    assert!(select
        .query_selector("option[value='']:enabled")
        .unwrap()
        .is_some());
    change(&select, "one");
    change(&select, "two");
    assert_eq!(select.value(), "one");
    change(&select, "");
    assert_eq!(*changes.borrow(), ["one", ""]);
    dispose_windowed_collections(&root);
    root.remove();
}
