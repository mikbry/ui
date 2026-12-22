#![cfg(target_arch = "wasm32")]

use mikui_core::headless::Dropdown;
use mikui_web::{
    dropdown::{DropdownItemVariant, WebDropdown, WebDropdownLayer},
    DEFAULT_COMPONENT_CSS,
};
use std::{cell::Cell, rc::Rc};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};
use web_sys::{Document, Element, HtmlElement};

wasm_bindgen_test_configure!(run_in_browser);

fn document() -> Document {
    web_sys::window().unwrap().document().unwrap()
}

fn style(element: &Element, property: &str) -> String {
    web_sys::window()
        .unwrap()
        .get_computed_style(element)
        .unwrap()
        .unwrap()
        .get_property_value(property)
        .unwrap()
}

fn outline_button(document: &Document, label: &str) -> HtmlElement {
    let button: HtmlElement = document
        .create_element("button")
        .unwrap()
        .dyn_into()
        .unwrap();
    button.set_class_name("btn btn-outline");
    button.set_attribute("data-size", "default").unwrap();
    button.set_text_content(Some(label));
    button
}

#[wasm_bindgen_test]
fn destructive_variant_is_item_metadata_and_uses_production_styles() {
    let document = document();
    let host = document.create_element("div").unwrap();
    host.set_attribute(
        "style",
        "--destructive:rgb(120 40 60);--popover-foreground:rgb(12 18 24)",
    )
    .unwrap();
    let stylesheet = document.create_element("style").unwrap();
    stylesheet.set_text_content(Some(DEFAULT_COMPONENT_CSS));
    host.append_child(&stylesheet).unwrap();
    document.body().unwrap().append_child(&host).unwrap();
    let layer = WebDropdownLayer::new(&document).unwrap();
    let selection = Rc::new(Cell::new(None));
    let selected = Rc::clone(&selection);
    let menu = WebDropdown::new(
        &layer,
        "Actions",
        Dropdown::builder()
            .items(["Open", "Trash", "Help"])
            .on_select(move |index| selected.set(Some(index)))
            .build(),
    )
    .unwrap();
    host.append_child(&menu.element()).unwrap();
    let popup = menu
        .element()
        .query_selector("[data-slot=dropdown-content]")
        .unwrap()
        .unwrap();
    let open = popup.first_element_child().unwrap();
    let trash = open.next_element_sibling().unwrap();
    let help = trash.next_element_sibling().unwrap();

    menu.set_item_variant(1, DropdownItemVariant::Destructive)
        .unwrap();
    assert_eq!(trash.get_attribute("role").as_deref(), Some("menuitem"));
    assert_eq!(
        trash.get_attribute("data-variant").as_deref(),
        Some("destructive")
    );
    assert!(!open.has_attribute("data-variant"));
    assert!(!help.has_attribute("data-variant"));
    assert_eq!(style(&trash, "display"), "flex");
    assert_eq!(style(&trash, "color"), "rgb(120, 40, 60)");
    assert_eq!(style(&help, "color"), "rgb(12, 18, 24)");

    let trigger = menu.element().first_element_child().unwrap();
    trigger.unchecked_ref::<HtmlElement>().click();
    assert!(menu.is_open());
    trash.unchecked_ref::<HtmlElement>().click();
    assert_eq!(selection.get(), Some(1));
    assert!(!menu.is_open());

    menu.set_item_variant(1, DropdownItemVariant::Default)
        .unwrap();
    assert!(!trash.has_attribute("data-variant"));
    trigger.unchecked_ref::<HtmlElement>().click();
    assert_eq!(style(&trash, "color"), "rgb(12, 18, 24)");
    trigger.unchecked_ref::<HtmlElement>().click();
    assert!(menu
        .set_item_variant(3, DropdownItemVariant::Destructive)
        .is_err());
    drop(menu);
    host.remove();
}

#[wasm_bindgen_test]
fn grouped_trigger_joins_the_correct_edges_in_ltr_rtl_and_vertical_groups() {
    let document = document();
    let host = document.create_element("div").unwrap();
    let stylesheet = document.create_element("style").unwrap();
    stylesheet.set_text_content(Some(DEFAULT_COMPONENT_CSS));
    host.append_child(&stylesheet).unwrap();
    document.body().unwrap().append_child(&host).unwrap();

    let group = document.create_element("div").unwrap();
    group.set_attribute("data-slot", "button-group").unwrap();
    group
        .set_attribute("data-orientation", "horizontal")
        .unwrap();
    host.append_child(&group).unwrap();
    let leading = outline_button(&document, "Snooze");
    group.append_child(&leading).unwrap();
    let trigger = outline_button(&document, "More Options");
    let layer = WebDropdownLayer::new(&document).unwrap();
    let menu = WebDropdown::with_trigger(
        &layer,
        trigger.clone(),
        Dropdown::builder().item("Archive").build(),
    )
    .unwrap();
    group.append_child(&menu.element()).unwrap();

    assert_eq!(style(&trigger, "border-top-left-radius"), "0px");
    assert_ne!(style(&trigger, "border-top-right-radius"), "0px");
    assert_eq!(style(&leading, "border-top-right-radius"), "0px");
    assert_eq!(style(&trigger, "border-left-width"), "0px");

    group.set_attribute("dir", "rtl").unwrap();
    assert_eq!(style(&trigger, "border-top-right-radius"), "0px");
    assert_ne!(style(&trigger, "border-top-left-radius"), "0px");
    assert_eq!(style(&leading, "border-top-left-radius"), "0px");
    assert_eq!(style(&trigger, "border-right-width"), "0px");

    group.set_attribute("data-orientation", "vertical").unwrap();
    assert_eq!(style(&trigger, "border-top-left-radius"), "0px");
    assert_ne!(style(&trigger, "border-bottom-left-radius"), "0px");
    assert_eq!(style(&leading, "border-bottom-left-radius"), "0px");
    assert_eq!(style(&trigger, "border-top-width"), "0px");
    assert_eq!(style(&trigger, "flex-grow"), "1");
    drop(menu);
    host.remove();
}
