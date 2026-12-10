#![cfg(target_arch = "wasm32")]
//! Browser regression test for #605 — the `mikui-web` half of issue #68's
//! backend-neutral accessibility tree. `render_node` must actually set the
//! `mikui_a11y::aria_attributes_for_semantics`-derived `role`/`aria-label`/
//! `aria-disabled`/`tabindex` attributes on the real DOM element it
//! creates for each node, not just compute them.
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use mikui_core::components::{Button, Mikui as CoreMikui, Text, View};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn render(core: CoreMikui) -> web_sys::Element {
    let (tree, _unused_registry) = core.into_parts();
    let tree_rc = Rc::new(RefCell::new(tree));
    let doc = document();
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };
    doc.body()
        .expect("document body")
        .append_child(&wrapper)
        .expect("append wrapper");
    wrapper
}

#[wasm_bindgen_test]
fn enabled_button_with_a_handler_gets_role_label_and_tabindex() {
    let core = CoreMikui::new().child(Button::new("Save").on_press(|| {}));
    let wrapper = render(core);

    let button = wrapper
        .query_selector("button")
        .expect("query_selector")
        .expect("a button element")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("button is an HtmlElement");

    assert_eq!(button.get_attribute("role"), Some("button".to_string()));
    assert_eq!(button.get_attribute("aria-label"), Some("Save".to_string()));
    assert_eq!(button.get_attribute("tabindex"), Some("0".to_string()));
    assert_eq!(button.get_attribute("aria-disabled"), None);
}

#[wasm_bindgen_test]
fn disabled_button_gets_aria_disabled_and_no_tabindex() {
    let core = CoreMikui::new().child(Button::new("Delete").on_press(|| {}).disabled(true));
    let wrapper = render(core);

    let button = wrapper
        .query_selector("button")
        .expect("query_selector")
        .expect("a button element")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("button is an HtmlElement");

    assert_eq!(
        button.get_attribute("aria-disabled"),
        Some("true".to_string())
    );
    assert_eq!(button.get_attribute("tabindex"), None);
}

#[wasm_bindgen_test]
fn button_with_no_handler_gets_no_tabindex() {
    // Regression (#605 review, folded in from the same round as the
    // `access_semantics` fix): a button with no `on_press` has nothing a
    // Press action could fire, so the DOM element must not be a Tab stop
    // either.
    let core = CoreMikui::new().child(Button::new("Decorative"));
    let wrapper = render(core);

    let button = wrapper
        .query_selector("button")
        .expect("query_selector")
        .expect("a button element")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("button is an HtmlElement");

    assert_eq!(button.get_attribute("tabindex"), None);
}

#[wasm_bindgen_test]
fn plain_view_gets_an_explicit_generic_role_but_text_gets_no_role_or_label() {
    let core = CoreMikui::new().child(View::new().child(Text::new("Profile")));
    let wrapper = render(core);

    let view = wrapper
        .query_selector("div")
        .expect("query_selector")
        .expect("a div element")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("view is an HtmlElement");
    // A bare `<div>` is implicitly the `generic` role already, but this
    // crate has no view into the element's tag — it always sets the role
    // its own derivation settles on, so `role="generic"` lands here too.
    assert_eq!(view.get_attribute("role"), Some("generic".to_string()));
    assert_eq!(view.get_attribute("aria-label"), None);

    let text = wrapper
        .query_selector("p")
        .expect("query_selector")
        .expect("a p element")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("text is an HtmlElement");
    // ARIA 1.2 prohibits naming the `generic` role
    // (https://www.w3.org/TR/wai-aria-1.2/#generic) — `StaticText` has no
    // role of its own either, so neither a `role` nor an `aria-label`
    // attribute (despite the node having a name) should appear.
    assert_eq!(text.get_attribute("role"), None);
    assert_eq!(text.get_attribute("aria-label"), None);
}
