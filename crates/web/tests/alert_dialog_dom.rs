#![cfg(target_arch = "wasm32")]
//! Browser regression tests for `render_alert_dialog_trigger` (#672
//! round 2, review finding #1: `AlertDialog` didn't exist on any
//! backend).
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use mikui_core::components::AlertDialog;
use mikui_core::components::Mikui as CoreMikui;
use mikui_runtime::{AppTree, NodeId};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// Mounts a single `AlertDialog` and returns its trigger `<button>`
/// plus the tree it's backed by.
fn mount_alert_dialog(dialog: AlertDialog) -> (web_sys::HtmlButtonElement, Rc<RefCell<AppTree>>) {
    let core = CoreMikui::new().child(dialog);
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

    let trigger = wrapper
        .query_selector("button.alert-dialog-trigger")
        .expect("query_selector")
        .expect("a trigger button")
        .dyn_into::<web_sys::HtmlButtonElement>()
        .expect("trigger is an HtmlButtonElement");

    (trigger, tree_rc)
}

/// The trigger's own `NodeId` — `tree`'s root's only child is the
/// `AlertDialog`'s wrapper `View`, whose own first child is the
/// `"alert_dialog_trigger"` node (see `AlertDialog::lower_to_tree`).
fn trigger_node_id(tree: &Rc<RefCell<AppTree>>) -> NodeId {
    let tree_ref = tree.borrow();
    let root = tree_ref.root();
    let wrapper_id = tree_ref.get(root).unwrap().children[0];
    tree_ref.get(wrapper_id).unwrap().children[0]
}

/// `bubbles: true` — the close-on-any-click document listener (see
/// `render_alert_dialog_trigger`'s own doc) needs the click to bubble
/// up from whatever was clicked, and `MouseEvent::new`'s default is
/// `bubbles: false`.
fn dispatch_click(target: &web_sys::EventTarget) {
    let init = web_sys::MouseEventInit::new();
    init.set_bubbles(true);
    let event = web_sys::MouseEvent::new_with_mouse_event_init_dict("click", &init)
        .expect("MouseEvent::new_with_mouse_event_init_dict");
    target
        .dispatch_event(&event)
        .expect("dispatch_event should succeed");
}

fn dispatch_keydown(target: &web_sys::EventTarget, key: &str) {
    let init = web_sys::KeyboardEventInit::new();
    init.set_key(key);
    init.set_bubbles(true);
    let event = web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init)
        .expect("KeyboardEvent::new_with_keyboard_event_init_dict");
    target
        .dispatch_event(&event)
        .expect("dispatch_event should succeed");
}

fn buttons_of(
    trigger: &web_sys::HtmlButtonElement,
) -> (web_sys::HtmlButtonElement, web_sys::HtmlButtonElement) {
    let content = trigger.next_element_sibling().expect("content sibling");
    let children = content.children();
    let mut buttons = Vec::new();
    for i in 0..children.length() {
        let child = children.item(i).unwrap();
        if child.tag_name().eq_ignore_ascii_case("button") {
            buttons.push(child.dyn_into::<web_sys::HtmlButtonElement>().unwrap());
        }
    }
    assert_eq!(buttons.len(), 2, "expected exactly Cancel and Action");
    let action = buttons.pop().unwrap();
    let cancel = buttons.pop().unwrap();
    (cancel, action)
}

#[wasm_bindgen_test]
fn clicking_the_trigger_opens_it_and_focuses_cancel() {
    let (trigger, tree) = mount_alert_dialog(AlertDialog::new("Delete"));
    let trigger_id = trigger_node_id(&tree);

    dispatch_click(&trigger);

    assert!(mikui_core::components::alert_dialog::is_alert_dialog_open(
        &tree.borrow(),
        trigger_id
    ));
    let (cancel, _action) = buttons_of(&trigger);
    assert_eq!(
        document().active_element().unwrap().tag_name(),
        cancel.tag_name()
    );
    assert!(cancel.is_same_node(document().active_element().as_deref()));
}

#[wasm_bindgen_test]
fn escape_closes_it_and_refocuses_the_trigger() {
    let (trigger, tree) = mount_alert_dialog(AlertDialog::new("Delete"));
    let trigger_id = trigger_node_id(&tree);
    dispatch_click(&trigger);
    assert!(mikui_core::components::alert_dialog::is_alert_dialog_open(
        &tree.borrow(),
        trigger_id
    ));

    let (cancel, _action) = buttons_of(&trigger);
    dispatch_keydown(&cancel, "Escape");

    assert!(!mikui_core::components::alert_dialog::is_alert_dialog_open(
        &tree.borrow(),
        trigger_id
    ));
    assert!(trigger.is_same_node(document().active_element().as_deref()));
}

#[wasm_bindgen_test]
fn tab_wraps_between_cancel_and_action_only() {
    let (trigger, tree) = mount_alert_dialog(AlertDialog::new("Delete"));
    dispatch_click(&trigger);
    let (cancel, action) = buttons_of(&trigger);

    assert!(cancel.is_same_node(document().active_element().as_deref()));

    dispatch_keydown(&cancel, "Tab");
    assert!(action.is_same_node(document().active_element().as_deref()));

    dispatch_keydown(&action, "Tab");
    assert!(cancel.is_same_node(document().active_element().as_deref()));

    let _ = tree;
}

#[wasm_bindgen_test]
fn clicking_action_fires_on_action_and_closes_it() {
    let fired = Rc::new(RefCell::new(false));
    let fired_in = Rc::clone(&fired);
    let (trigger, tree) = mount_alert_dialog(
        AlertDialog::new("Delete").on_action(move || *fired_in.borrow_mut() = true),
    );
    let trigger_id = trigger_node_id(&tree);
    dispatch_click(&trigger);

    let (_cancel, action) = buttons_of(&trigger);
    dispatch_click(&action);

    assert!(*fired.borrow());
    assert!(!mikui_core::components::alert_dialog::is_alert_dialog_open(
        &tree.borrow(),
        trigger_id
    ));
}

#[wasm_bindgen_test]
fn clicking_cancel_closes_it_even_with_no_caller_supplied_handler() {
    let (trigger, tree) = mount_alert_dialog(AlertDialog::new("Delete"));
    let trigger_id = trigger_node_id(&tree);
    dispatch_click(&trigger);

    let (cancel, _action) = buttons_of(&trigger);
    dispatch_click(&cancel);

    assert!(!mikui_core::components::alert_dialog::is_alert_dialog_open(
        &tree.borrow(),
        trigger_id
    ));
}

#[wasm_bindgen_test]
fn a_detached_triggers_document_listeners_stop_touching_tree_state() {
    let (trigger, tree) = mount_alert_dialog(AlertDialog::new("Delete"));
    let trigger_id = trigger_node_id(&tree);
    dispatch_click(&trigger);
    assert!(mikui_core::components::alert_dialog::is_alert_dialog_open(
        &tree.borrow(),
        trigger_id
    ));

    trigger.remove();

    let click = web_sys::Event::new("click").expect("Event::new");
    document()
        .dispatch_event(&click)
        .expect("dispatch_event should succeed");

    assert!(
        mikui_core::components::alert_dialog::is_alert_dialog_open(&tree.borrow(), trigger_id),
        "a disconnected trigger's document listener must not keep acting \
         on tree state — it should have detached itself instead"
    );
}
