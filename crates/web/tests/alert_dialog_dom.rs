#![cfg(target_arch = "wasm32")]
//! Browser regression tests for `render_alert_dialog_trigger` (#672
//! round 2, review finding #1: `AlertDialog` didn't exist on any
//! backend).
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use mikui_core::components::AlertDialog;
use mikui_core::components::Button;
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

/// Same as [`mount_alert_dialog`], plus a sibling `Button` mounted
/// right after it — for proving an outside click never reaches that
/// sibling's own handler while the dialog is open (see
/// `render_alert_dialog_trigger`'s own doc on the capture-phase
/// swallow).
fn mount_alert_dialog_with_sibling_button(
    dialog: AlertDialog,
    sibling: Button,
) -> (
    web_sys::HtmlButtonElement,
    web_sys::HtmlButtonElement,
    Rc<RefCell<AppTree>>,
) {
    let core = CoreMikui::new().child(dialog).child(sibling);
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
    // `AlertDialog::lower_to_tree`'s own wrapper `View` (the trigger's
    // parent) is itself a direct child of the app's own top-level
    // element — the sibling `Button` mounted right after it is that
    // wrapper's own next sibling, not the trigger's (the trigger's own
    // next sibling is the dialog's *content* `View`).
    let sibling_button = trigger
        .parent_element()
        .expect("the AlertDialog's own wrapper View")
        .next_element_sibling()
        .expect("the sibling Button, mounted right after the dialog's own wrapper View")
        .dyn_into::<web_sys::HtmlButtonElement>()
        .expect("sibling is an HtmlButtonElement");

    (trigger, sibling_button, tree_rc)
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

/// `bubbles: true` — `render_alert_dialog_trigger`'s own document-level
/// listeners need the click to bubble (or, for the capture-phase one,
/// simply to be dispatched at all through the normal capture-then-
/// bubble flow) up from whatever was clicked, and `MouseEvent::new`'s
/// default is `bubbles: false`.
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

fn computed_display(element: &web_sys::Element) -> String {
    web_sys::window()
        .unwrap()
        .get_computed_style(element)
        .unwrap()
        .unwrap()
        .get_property_value("display")
        .unwrap()
}

#[wasm_bindgen_test]
fn opening_and_closing_actually_changes_the_contents_computed_display() {
    let (trigger, tree) = mount_alert_dialog(AlertDialog::new("Delete"));
    let trigger_id = trigger_node_id(&tree);
    let content = trigger.next_element_sibling().expect("content sibling");

    assert_eq!(
        computed_display(&content),
        "none",
        "closed by default — inline `display: none` must actually win, \
         not just be set and overridden by some other rule"
    );

    dispatch_click(&trigger);
    assert_ne!(
        computed_display(&content),
        "none",
        "open must make the content's computed display something other \
         than `none` — a class name matching `hidden` without a real \
         `display: none` rule behind it would make `sync_alert_dialog_\
         visibility`'s own inline override silently win for nothing"
    );

    let (cancel, _action) = buttons_of(&trigger);
    dispatch_keydown(&cancel, "Escape");
    assert_eq!(
        computed_display(&content),
        "none",
        "closed again after Escape"
    );

    let _ = trigger_id;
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

    // Every test in this file shares one `document` for the whole
    // binary's run (wasm-bindgen-test never reloads the page between
    // tests) — leaving a dialog open here would leave its capture-
    // phase listener live too, silently swallowing every later test's
    // own trigger click (see `render_alert_dialog_trigger`'s own doc
    // on that listener). Close it before returning, same convention
    // `render_context_menu_trigger`'s own DOM tests already follow.
    dispatch_keydown(&cancel, "Escape");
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

    // See `clicking_the_trigger_opens_it_and_focuses_cancel`'s own
    // cleanup comment — must not leave this dialog open for later
    // tests in the same shared `document`.
    dispatch_keydown(&cancel, "Escape");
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
fn an_outside_click_is_swallowed_entirely_and_the_dialog_stays_open() {
    let clicked = Rc::new(RefCell::new(0u32));
    let clicked_in = Rc::clone(&clicked);
    let (trigger, sibling, tree) = mount_alert_dialog_with_sibling_button(
        AlertDialog::new("Delete"),
        Button::new("Elsewhere").on_press(move || *clicked_in.borrow_mut() += 1),
    );
    let trigger_id = trigger_node_id(&tree);
    dispatch_click(&trigger);
    assert!(mikui_core::components::alert_dialog::is_alert_dialog_open(
        &tree.borrow(),
        trigger_id
    ));

    dispatch_click(&sibling);

    assert_eq!(
        *clicked.borrow(),
        0,
        "the capture-phase listener must swallow the click before the \
         sibling's own handler ever runs — a real modal block, not \
         just a close-on-outside-click"
    );
    assert!(
        mikui_core::components::alert_dialog::is_alert_dialog_open(&tree.borrow(), trigger_id),
        "an outside click must not close the dialog either"
    );

    // See `clicking_the_trigger_opens_it_and_focuses_cancel`'s own
    // cleanup comment — this test's dialog must end up open for its
    // own assertions above, but still must not stay open past this
    // test's return.
    let (cancel, _action) = buttons_of(&trigger);
    dispatch_keydown(&cancel, "Escape");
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

    // Escape, not a click: the close-on-click listener only reacts to
    // Cancel/Action now (see `render_alert_dialog_trigger`'s own doc),
    // so a bare document click would prove nothing either way here —
    // Escape is the listener that still unconditionally acts on
    // `is_alert_dialog_open` state, same as `render_context_menu_
    // trigger`'s own equivalent regression test.
    dispatch_keydown(&document(), "Escape");

    assert!(
        mikui_core::components::alert_dialog::is_alert_dialog_open(&tree.borrow(), trigger_id),
        "a disconnected trigger's document listener must not keep acting \
         on tree state — it should have detached itself instead"
    );
}
