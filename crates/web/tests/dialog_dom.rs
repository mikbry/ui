#![cfg(target_arch = "wasm32")]
//! The DOM projection of a retained `Dialog`: its panel, its close button and
//! what a footer button does.
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web`.

use mikui_core::components::{Button, Dialog, DialogWidth, Mikui as CoreMikui};
use mikui_runtime::AppTree;
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn mount(dialog: Dialog) -> web_sys::Element {
    let (tree, _) = CoreMikui::new().child(dialog).into_parts();
    let tree: Rc<RefCell<AppTree>> = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &tree.borrow(),
        &document(),
        &WebRendererRegistry::with_defaults(),
        "",
        &tree,
    )
    .expect("render_tree");
    document()
        .body()
        .expect("body")
        .append_child(&wrapper)
        .expect("append");
    wrapper
}

fn find(root: &web_sys::Element, selector: &str) -> Option<web_sys::HtmlElement> {
    root.query_selector(selector)
        .expect("selector")
        .map(|element| element.dyn_into().expect("html element"))
}

fn open(dialog: Dialog) -> (web_sys::Element, web_sys::HtmlElement) {
    let wrapper = mount(dialog);
    find(&wrapper, "button").expect("trigger").click();
    let panel = find(
        &document().body().expect("body"),
        "dialog[open].mikui-retained-dialog",
    )
    .expect("an open dialog");
    (wrapper, panel)
}

#[wasm_bindgen_test]
fn the_panel_names_its_width_and_the_close_button_is_the_shared_ghost_button() {
    let (wrapper, panel) = open(Dialog::new("Open", "Title").width(DialogWidth::Medium));
    assert_eq!(
        panel.get_attribute("data-slot").as_deref(),
        Some("dialog-content")
    );
    assert_eq!(panel.get_attribute("data-width").as_deref(), Some("medium"));
    assert_eq!(panel.get_attribute("dir").as_deref(), Some("ltr"));
    let close = find(&panel, ".dialog-corner-close").expect("close button");
    assert_eq!(close.get_attribute("aria-label").as_deref(), Some("Close"));
    assert_eq!(close.get_attribute("data-size").as_deref(), Some("icon-sm"));
    assert!(close.class_list().contains("btn-ghost"));
    assert!(close.query_selector("svg").expect("selector").is_some());
    assert_eq!(close.text_content().as_deref(), Some(""));
    assert!(find(&panel, "[data-dialog-close]")
        .expect("native")
        .hidden());
    close.click();
    assert!(!panel.has_attribute("open"));
    wrapper.remove();
}

#[wasm_bindgen_test]
fn without_a_close_button_the_footer_closes() {
    let (wrapper, panel) = open(
        Dialog::new("Open", "Title")
            .show_close_button(false)
            .footer_close(Button::new("Done")),
    );
    assert_eq!(
        panel.get_attribute("data-width").as_deref(),
        Some("default")
    );
    assert!(find(&panel, ".dialog-corner-close").is_none());
    find(&panel, ".dialog-footer button")
        .expect("footer button")
        .click();
    assert!(!panel.has_attribute("open"));
    wrapper.remove();
}
