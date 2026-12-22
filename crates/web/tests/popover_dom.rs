#![cfg(target_arch = "wasm32")]
//! Native focus transitions between ordinary child controls and nested dialogs.
use mikui_core::components::{Button, Popover, TextField};
use mikui_web::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::HtmlElement;

wasm_bindgen_test_configure!(run_in_browser);

fn element(mount: &DomMount, selector: &str) -> HtmlElement {
    mount
        .root()
        .query_selector(selector)
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap()
}

#[wasm_bindgen_test]
fn action_only_panel_receives_focus_and_preserves_trigger_attributes() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let mount = Mikui::new()
        .unwrap()
        .child(
            Popover::with_trigger(Button::new("Open").title("More options"))
                .child(Button::new("Apply").on_press(|| {})),
        )
        .mount()
        .unwrap();
    let trigger = element(&mount, "[data-slot=popover-trigger]");
    assert_eq!(trigger.title(), "More options");
    trigger.click();
    assert!(element(&mount, "dialog button").matches(":focus").unwrap());
    host.remove();
}

#[wasm_bindgen_test]
fn focus_leaving_nested_scopes_closes_only_the_panels_it_exits() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let mount = Mikui::new()
        .unwrap()
        .child(
            Popover::with_trigger(Button::new("Outer"))
                .child(Popover::with_trigger(Button::new("Inner")).child(TextField::new("Edit")))
                .child(Button::new("Keep open").title("Inside").on_press(|| {})),
        )
        .child(Button::new("Next").title("Outside").on_press(|| {}))
        .mount()
        .unwrap();
    let outer = element(&mount, "[data-slot=popover-trigger]");
    let inner = element(&mount, "dialog [data-slot=popover-trigger]");
    let expanded =
        |trigger: &HtmlElement| trigger.get_attribute("aria-expanded").as_deref() == Some("true");
    outer.click();
    assert!(inner.matches(":focus").unwrap());
    inner.click();
    assert!(element(&mount, "input").matches(":focus").unwrap());
    element(&mount, "[title=Inside]").focus().unwrap();
    assert!(expanded(&outer));
    assert!(!expanded(&inner));
    inner.click();
    assert!(element(&mount, "input").matches(":focus").unwrap());
    let outside = element(&mount, "[title=Outside]");
    outside.focus().unwrap();
    assert!(outside.matches(":focus").unwrap());
    assert!(!expanded(&inner));
    assert!(!expanded(&outer));
    host.remove();
}

#[wasm_bindgen_test]
fn focus_leaving_a_programmatically_opened_sibling_does_not_close_both() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let mount = Mikui::new()
        .unwrap()
        .child(Popover::with_trigger(Button::new("One").title("First")).text("First panel"))
        .child(Popover::with_trigger(Button::new("Two").title("Second")).text("Second panel"))
        .child(Button::new("Next").title("Outside").on_press(|| {}))
        .mount()
        .unwrap();
    let first = element(&mount, "[title=First]");
    let second = element(&mount, "[title=Second]");
    let expanded =
        |trigger: &HtmlElement| trigger.get_attribute("aria-expanded").as_deref() == Some("true");
    first.click();
    second.click();
    assert!(expanded(&first) && expanded(&second));
    element(&mount, "[title=Outside]").focus().unwrap();
    assert!(!expanded(&second));
    assert!(expanded(&first));
    host.remove();
}
