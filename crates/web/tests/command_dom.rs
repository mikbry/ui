#![cfg(target_arch = "wasm32")]
//! Browser regression test for `sync_command_visibility` (review,
//! request-changes): the empty-state message used to be mounted with
//! `class="hidden"` and then only ever have its inline `display`
//! cleared, never the class itself — on a real page whose CSS defines
//! `.hidden { display: none }` (any host Tailwind-content-scans
//! against this crate, e.g. `examples/web-showcase`), that class rule
//! stayed in control and the empty-state message never actually
//! reappeared once a query matched nothing.
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use mikui_core::components::{Command, Mikui as CoreMikui};
use mikui_runtime::AppTree;
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn mount(app: CoreMikui) -> (web_sys::Element, Rc<RefCell<AppTree>>) {
    let (tree, _unused_registry) = app.into_parts();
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
    (wrapper, tree_rc)
}

fn computed_display(element: &web_sys::Element) -> String {
    web_sys::window()
        .unwrap()
        .get_computed_style(element)
        .unwrap()
        .unwrap()
        .get_property_value("display")
        .unwrap()
}

fn inject_hidden_display_none_rule(document: &web_sys::Document) -> web_sys::Element {
    let style = document.create_element("style").expect("create style");
    style.set_text_content(Some(".hidden { display: none; }"));
    document
        .head()
        .expect("document head")
        .append_child(&style)
        .expect("append style");
    style
}

fn dispatch_input_with_value(input: &web_sys::HtmlInputElement, value: &str) {
    input.set_value(value);
    let event = web_sys::Event::new("input").expect("Event::new");
    input
        .dispatch_event(&event)
        .expect("dispatch_event should succeed");
}

#[wasm_bindgen_test]
fn a_query_matching_nothing_shows_the_empty_state_even_when_a_hidden_class_rule_is_loaded() {
    let style = inject_hidden_display_none_rule(&document());
    let (wrapper, _tree) = mount(
        CoreMikui::new().child(
            Command::new()
                .item("Profile")
                .item("Settings")
                .empty_message("No results found."),
        ),
    );
    let query_input = wrapper
        .query_selector("input.command-query")
        .expect("query_selector")
        .expect("command query input")
        .dyn_into::<web_sys::HtmlInputElement>()
        .expect("HtmlInputElement");
    let all_elements = wrapper.query_selector_all("*").expect("query_selector_all");
    let empty_state_element = (0..all_elements.length())
        .filter_map(|i| all_elements.item(i))
        .filter_map(|n| n.dyn_into::<web_sys::Element>().ok())
        .find(|el| el.text_content().as_deref() == Some("No results found."))
        .expect("empty-state element must be present in the DOM from the start");

    assert_eq!(
        computed_display(&empty_state_element),
        "none",
        "empty state starts hidden — both items match the empty query"
    );

    dispatch_input_with_value(&query_input, "nothing matches this");

    assert_ne!(
        computed_display(&empty_state_element),
        "none",
        "a query matching nothing must actually show the empty state — a \
         class name matching `hidden` without a real `display: none` rule \
         behind it would make the leftover class win for nothing"
    );
    assert!(
        !empty_state_element.class_list().contains("hidden"),
        "the stale `hidden` class token must be cleared, not just \
         overridden inline"
    );

    style.remove();
}
