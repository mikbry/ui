#![cfg(target_arch = "wasm32")]
//! Browser regression test for a PR #662 review finding (#581): only one
//! trigger is a Tab stop, and the stop follows the arrow keys, which move from
//! the focused trigger.
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use std::cell::RefCell;
use std::rc::Rc;

use mikui_core::components::{Mikui as CoreMikui, Tabs};
use mikui_core::prelude::{Text, View};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// Build a tree with one three-tab `Tabs` (A/B/C, A selected), render it
/// into a wrapper appended to `<body>`, and return the three real
/// `<button role="tab">` trigger elements in order.
fn mount_tabs_tree(activate_on_focus: bool) -> Vec<web_sys::HtmlButtonElement> {
    let core = CoreMikui::new().child(
        Tabs::new()
            .tab("A", View::new().child(Text::new("a")))
            .tab("B", View::new().child(Text::new("b")))
            .tab("C", View::new().child(Text::new("c")))
            .activate_on_focus(activate_on_focus),
    );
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

    (1..=3)
        .map(|i| {
            wrapper
                .query_selector(&format!(".tabs-list > button:nth-child({i})"))
                .expect("query_selector")
                .expect("a trigger button")
                .dyn_into::<web_sys::HtmlButtonElement>()
                .expect("trigger is an HtmlButtonElement")
        })
        .collect()
}

#[wasm_bindgen_test]
fn only_the_selected_trigger_is_a_tab_stop() {
    let buttons = mount_tabs_tree(false);
    assert_eq!(
        buttons[0].get_attribute("tabindex"),
        Some("0".to_string()),
        "the initially-selected trigger (A) must be the one Tab stop"
    );
    assert_eq!(
        buttons[1].get_attribute("tabindex"),
        Some("-1".to_string()),
        "an unselected trigger (B) must be skipped by a plain Tab keystroke"
    );
    assert_eq!(
        buttons[2].get_attribute("tabindex"),
        Some("-1".to_string()),
        "an unselected trigger (C) must be skipped by a plain Tab keystroke"
    );
}

#[wasm_bindgen_test]
fn roving_tabindex_follows_arrow_key_selection() {
    let buttons = mount_tabs_tree(true);

    // With `activate_on_focus`, an arrow key moves the focus and selects, and
    // `tabindex="0"` rolls forward onto the newly selected trigger.
    let right = web_sys::KeyboardEventInit::new();
    buttons[0].focus().expect("focus A");
    right.set_key("ArrowRight");
    // Heard on the list, as a real key is.
    right.set_bubbles(true);
    let event = web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &right)
        .expect("build ArrowRight KeyboardEvent");
    buttons[0]
        .dispatch_event(&event)
        .expect("dispatch ArrowRight");

    assert_eq!(
        buttons[0].get_attribute("tabindex"),
        Some("-1".to_string()),
        "A is no longer selected, so it must drop out of the Tab sequence"
    );
    assert_eq!(
        buttons[1].get_attribute("tabindex"),
        Some("0".to_string()),
        "B is now selected, so it must become the one Tab stop"
    );
    assert_eq!(
        buttons[2].get_attribute("tabindex"),
        Some("-1".to_string()),
        "C is still unselected and must stay out of the Tab sequence"
    );

    // From B, a real keyboard user tabbing into the bar (or already
    // focused on B from the previous move) pressing Right again must
    // advance to C next — not back to B relative to a stale A, the bug
    // this regression guards against.
    let event = web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &right)
        .expect("build ArrowRight KeyboardEvent");
    buttons[1]
        .dispatch_event(&event)
        .expect("dispatch ArrowRight");
    assert_eq!(
        buttons[2].get_attribute("tabindex"),
        Some("0".to_string()),
        "C must become the one Tab stop after a second ArrowRight from B"
    );
    assert_eq!(
        buttons[2].get_attribute("aria-selected"),
        Some("true".to_string())
    );
}
