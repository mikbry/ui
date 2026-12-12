#![cfg(target_arch = "wasm32")]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use mikui_core::animation::set_reduced_motion;
use mikui_core::components::{Mikui, SegmentedSelect};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::{document, window};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlButtonElement};

wasm_bindgen_test_configure!(run_in_browser);

fn computed(element: &Element, property: &str) -> String {
    window()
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
    set_reduced_motion(true);
    let doc = document();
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
        .into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &owner.borrow(),
        &doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    doc.body().unwrap().append_child(&wrapper).unwrap();
    let option = |selector| {
        wrapper
            .query_selector(selector)
            .unwrap()
            .unwrap()
            .dyn_into::<HtmlButtonElement>()
            .unwrap()
    };
    let first = option(".segmented-select-option:first-child");
    let second = option(".segmented-select-option:last-child");

    assert_eq!(computed(&second, "transition-property"), "none");
    let idle = computed(&second, "background-color");
    second.click();
    let active = computed(&second, "background-color");
    assert_ne!(idle, active);
    assert_eq!(selected.get(), 1);
    assert_eq!(transition_count(&second), 0);

    set_reduced_motion(false);
    assert_eq!(computed(&second, "transition-duration"), "0.15s, 0.15s");
    first.click();
    assert_eq!(
        second.get_attribute("aria-checked").as_deref(),
        Some("false")
    );
    assert_ne!(computed(&second, "background-color"), idle);
    assert!(transition_count(&second) > 0);

    set_reduced_motion(true);
    assert_eq!(computed(&second, "background-color"), idle);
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
