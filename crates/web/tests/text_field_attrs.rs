#![cfg(target_arch = "wasm32")]
//! Browser regression test for #405/#564.
//!
//! `mikui-web`'s `render_text_field` used to never set an `id` attribute
//! on the native `<input>` it creates — there was no way to ask it to,
//! since `TextFieldProps` carried no such field. This mounts a
//! `TextField` built with `.id(...)` and asserts the rendered `<input>`
//! actually carries the HTML attribute.
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use mikui_core::components::{Mikui as CoreMikui, TextField};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn text_field_renders_id_attribute() {
    let core = CoreMikui::new().child(TextField::new("hi").id("email-field"));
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

    let input = wrapper
        .query_selector("input")
        .expect("query_selector")
        .expect("an input element")
        .dyn_into::<web_sys::HtmlInputElement>()
        .expect("input is an HtmlInputElement");

    assert_eq!(input.id(), "email-field");
}

#[wasm_bindgen_test]
fn text_field_without_id_renders_no_id_attribute() {
    let core = CoreMikui::new().child(TextField::new("hi"));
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

    let input = wrapper
        .query_selector("input")
        .expect("query_selector")
        .expect("an input element")
        .dyn_into::<web_sys::HtmlInputElement>()
        .expect("input is an HtmlInputElement");

    assert_eq!(input.id(), "");
}
