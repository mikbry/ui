#![cfg(target_arch = "wasm32")]
//! Browser regression test for a PR #662 review finding (#581).
//!
//! `render_radio_group` generated its native `<input type="radio">`
//! `name` attribute solely from the radio group's own tree-local
//! `NodeId` (`index`/`generation`). Two independent `Mikui`/`WebApp`
//! mounts on the same page — each a fresh `AppTree`, so each one's first
//! radio group gets the same raw `(index, generation)` — produced the
//! *same* generated `name`. The browser's own radio-grouping is purely
//! `name`-based and document-wide, not scoped to either mount's own DOM
//! subtree, so selecting an option in one mount's group silently
//! unchecked the other mount's own selection in the DOM, without ever
//! touching that other mount's tree (whose own `selected` prop stayed
//! stale, now disagreeing with what the browser itself shows checked).
//!
//! Mirrors `dispatch_scope.rs`'s own "two mounts with colliding raw ids"
//! pattern, for the radio-group `name` collision instead of an action id
//! one.
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use std::cell::RefCell;
use std::rc::Rc;

use mikui_core::components::{Mikui as CoreMikui, RadioGroup};
use mikui_runtime::NodeKind;
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// Build a tree with a single radio group (`"A"`/`"B"`, nothing selected
/// initially), render it into a wrapper appended to `<body>`, and return
/// the tree's own `owner` handle (to read `selected` back afterward) plus
/// the two real `<input type="radio">` elements the test can `.click()`.
fn mount_radio_group_tree() -> (
    Rc<RefCell<mikui_runtime::AppTree>>,
    web_sys::HtmlInputElement,
    web_sys::HtmlInputElement,
) {
    let core = CoreMikui::new().child(RadioGroup::new().option("A").option("B"));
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

    let input_a = wrapper
        .query_selector(".radio-group-option:nth-child(1) input")
        .expect("query_selector")
        .expect("option A's radio input")
        .dyn_into::<web_sys::HtmlInputElement>()
        .expect("input is an HtmlInputElement");
    let input_b = wrapper
        .query_selector(".radio-group-option:nth-child(2) input")
        .expect("query_selector")
        .expect("option B's radio input")
        .dyn_into::<web_sys::HtmlInputElement>()
        .expect("input is an HtmlInputElement");

    (tree_rc, input_a, input_b)
}

fn selected_option(tree_rc: &Rc<RefCell<mikui_runtime::AppTree>>) -> Option<u64> {
    let tree_ref = tree_rc.borrow();
    let root = tree_ref.get(tree_ref.root()).expect("root node");
    let group_id = root.children[0];
    let NodeKind::Custom { props, .. } = &tree_ref.get(group_id).expect("group node").kind else {
        panic!("expected a Custom radio_group node")
    };
    props.get("selected").and_then(|v| v.as_u64())
}

#[wasm_bindgen_test]
fn two_mounts_with_colliding_group_names_select_independently() {
    let (tree_a, input_a0, input_a1) = mount_radio_group_tree();
    let (tree_b, input_b0, input_b1) = mount_radio_group_tree();

    // Precondition: both trees are fresh `AppTree`s, so the first radio
    // group registered in each gets the exact same raw `(index,
    // generation)` — the collision this test guards against, not a
    // contrived one. The old, unfixed `name` generation would have made
    // these two groups share one native group name.
    assert_ne!(
        input_a0.name(),
        input_b0.name(),
        "each mount's radio group must get its own unique native \
         `name`, not one shared with the other mount"
    );

    input_a1.click();
    assert_eq!(
        selected_option(&tree_a),
        Some(1),
        "clicking A's second option must select it in A's own tree"
    );
    assert_eq!(
        selected_option(&tree_b),
        None,
        "clicking A's option must not touch B's tree at all"
    );
    assert!(
        !input_b0.checked() && !input_b1.checked(),
        "clicking A's option must not uncheck B's own (still-unselected) \
         radio inputs in the DOM"
    );

    input_b0.click();
    assert_eq!(
        selected_option(&tree_a),
        Some(1),
        "clicking B's option must not change A's own tree selection"
    );
    assert!(
        input_a1.checked(),
        "A's own selected input must stay checked in the DOM after B's \
         unrelated group changes"
    );
    assert_eq!(
        selected_option(&tree_b),
        Some(0),
        "clicking B's first option must select it in B's own tree"
    );
}
