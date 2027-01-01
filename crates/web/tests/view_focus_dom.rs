#![cfg(target_arch = "wasm32")]
//! The focus of a group of views in the DOM. A script cannot press, touch or
//! Tab as a user does, so `view_focus.mjs` covers those with the browser's own
//! input and the functions exported here.
mod view_focus;

use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::{cell::RefCell, rc::Rc};
use view_focus::{attach, heard, view};
use wasm_bindgen::{prelude::wasm_bindgen, JsCast};
use wasm_bindgen_test::*;
use web_sys::HtmlElement;

wasm_bindgen_test_configure!(run_in_browser);

fn mount(marked: bool) {
    let (app, _) = view(marked);
    let (tree, _) = app.into_parts();
    let tree = Rc::new(RefCell::new(tree));
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = render_tree(&tree.borrow(), &document(), &registry, "", &tree).unwrap();
    attach(&wrapper);
}

/// The runner passes a canvas of its own, which is not used.
#[wasm_bindgen]
pub fn view_focus_mount(canvas: web_sys::Element, marked: bool) {
    canvas.remove();
    mount(marked);
}

/// `[focused member, whether it shows the ring, what the view heard]`.
#[wasm_bindgen]
pub fn view_focus_state() -> String {
    let ring = document()
        .active_element()
        .is_some_and(|at| at.matches(":focus-visible").unwrap());
    let member = focused();
    let ring = member.is_some() && ring;
    serde_json::json!([member, ring, heard()]).to_string()
}

#[wasm_bindgen]
pub fn view_focus_center(name: usize) -> Vec<f64> {
    let rect = member(name).get_bounding_client_rect();
    // Near the start: a block is as wide as the page.
    vec![rect.left() + 8., rect.top() + rect.height() / 2.]
}

fn member(name: usize) -> HtmlElement {
    document()
        .query_selector(&format!("[data-member='{name}']"))
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap()
}

fn focused() -> Option<String> {
    document().active_element()?.get_attribute("data-member")
}

/// Whether the browser's own default was prevented.
fn key(name: &str, key: &str, shift: bool) -> bool {
    let init = web_sys::KeyboardEventInit::new();
    init.set_key(key);
    init.set_shift_key(shift);
    init.set_bubbles(true);
    init.set_cancelable(true);
    let event =
        web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init).unwrap();
    !member(name.parse().unwrap())
        .dispatch_event(&event)
        .unwrap()
}

#[wasm_bindgen_test]
fn arrows_reach_a_disabled_member_which_does_nothing() {
    mount(true);
    member(0).focus().unwrap();
    assert_eq!(
        heard(),
        Vec::<String>::new(),
        "the present member is no news"
    );
    assert!(key("0", "ArrowRight", false));
    assert_eq!(focused().as_deref(), Some("1"));
    assert!(!key("1", "Enter", false));
    member(1).click();
    assert_eq!(heard(), Vec::<String>::new(), "no echo and no activation");
    assert!(key("1", "ArrowRight", false));
    assert_eq!(focused().as_deref(), Some("2"));
    assert!(key("2", "ArrowLeft", false));
    assert_eq!(focused().as_deref(), Some("1"));
    assert!(key("1", "ArrowRight", true), "the plain name arrives");
    assert_eq!(focused().as_deref(), Some("2"));
    assert_eq!(heard(), Vec::<String>::new());
    // A move that the view did not ask for.
    member(3).focus().unwrap();
    assert_eq!(heard(), ["focus 3"]);
    assert_eq!(member(3).get_attribute("tabindex").as_deref(), Some("0"));
}

#[wasm_bindgen_test]
fn an_ordinary_group_hears_no_focus_and_keeps_its_disabled_member_as_before() {
    mount(false);
    member(3).focus().unwrap();
    assert_eq!(heard(), Vec::<String>::new());
    // The click reaches the view, which decides, as before.
    member(2).click();
    assert_eq!(heard(), ["activate 2"]);
    member(1).click();
    assert_eq!(heard(), ["activate 1"]);
}
