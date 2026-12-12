#![cfg(target_arch = "wasm32")]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use mikui_core::animation::set_reduced_motion;
use mikui_core::components::{Mikui, SegmentedSelect, TextField};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_test::*;
use web_sys::{Document, Element, HtmlButtonElement, HtmlIFrameElement};

wasm_bindgen_test_configure!(run_in_browser);

fn computed(element: &Element, property: &str) -> String {
    element
        .owner_document()
        .unwrap()
        .default_view()
        .unwrap()
        .get_computed_style(element)
        .unwrap()
        .unwrap()
        .get_property_value(property)
        .unwrap()
}

fn transition_count(element: &Element) -> u32 {
    let get_animations: js_sys::Function =
        js_sys::Reflect::get(element, &JsValue::from_str("getAnimations"))
            .unwrap()
            .dyn_into()
            .unwrap();
    js_sys::Array::from(&get_animations.call0(element).unwrap()).length()
}

#[wasm_bindgen_test]
fn shared_preference_cancels_running_transitions_on_a_mounted_control() {
    assert_shared_preference_controls_transitions(&document());
}

#[wasm_bindgen_test]
fn shared_preference_cancels_running_transitions_in_a_same_origin_iframe() {
    let doc = document();
    let iframe = doc
        .create_element("iframe")
        .unwrap()
        .dyn_into::<HtmlIFrameElement>()
        .unwrap();
    doc.body().unwrap().append_child(&iframe).unwrap();
    let iframe_doc = iframe.content_document().unwrap();

    assert_shared_preference_controls_transitions(&iframe_doc);

    iframe.remove();
}

fn assert_shared_preference_controls_transitions(doc: &Document) {
    set_reduced_motion(true);
    let style = doc.create_element("style").unwrap();
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    doc.head().unwrap().append_child(&style).unwrap();

    let selected = Rc::new(Cell::new(0));
    let current = Rc::clone(&selected);
    let (tree, _) = Mikui::new()
        .child(
            SegmentedSelect::new()
                .option("First")
                .option("Second")
                .on_change(move |index| current.set(index)),
        )
        .child(TextField::new("Example"))
        .into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &owner.borrow(),
        doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    doc.body().unwrap().append_child(&wrapper).unwrap();
    let option = |selector| {
        // The selector guarantees the button type even in a different window.
        wrapper
            .query_selector(selector)
            .unwrap()
            .unwrap()
            .unchecked_into::<HtmlButtonElement>()
    };
    let first = option("button.segmented-select-option:first-child");
    let second = option("button.segmented-select-option:last-child");
    let text_field = wrapper.query_selector(".text-field").unwrap().unwrap();

    assert_eq!(computed(&second, "transition-property"), "none");
    assert_eq!(computed(&text_field, "transition-property"), "none");
    let idle = computed(&second, "background-color");
    second.click();
    let active = computed(&second, "background-color");
    assert_ne!(idle, active);
    assert_eq!(selected.get(), 1);
    assert_eq!(transition_count(&second), 0);

    set_reduced_motion(false);
    assert_eq!(computed(&second, "transition-duration"), "0.15s, 0.15s");
    assert_eq!(
        computed(&text_field, "transition-property"),
        "color, border-color, box-shadow, opacity"
    );
    first.click();
    assert_eq!(
        second.get_attribute("aria-checked").as_deref(),
        Some("false")
    );
    assert_ne!(computed(&second, "background-color"), idle);
    assert!(transition_count(&second) > 0);

    set_reduced_motion(true);
    assert_eq!(computed(&second, "background-color"), idle);
    assert_eq!(computed(&text_field, "transition-property"), "none");
    assert_eq!(transition_count(&second), 0);
    assert_eq!(selected.get(), 0);

    second.click();
    assert_eq!(
        second.get_attribute("aria-checked").as_deref(),
        Some("true")
    );
    assert_eq!(computed(&second, "background-color"), active);
    assert_eq!(transition_count(&second), 0);
    assert_eq!(selected.get(), 1);

    set_reduced_motion(false);
    assert_eq!(computed(&second, "transition-duration"), "0.15s, 0.15s");
    wrapper.remove();
    style.remove();
}
