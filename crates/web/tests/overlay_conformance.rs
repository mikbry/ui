#![cfg(target_arch = "wasm32")]
//! Browser regression test, review (#271, this round): the existing
//! `WebMenuHarness` unit test (`crates/web/src/overlay.rs`) drives
//! `mikui_core::overlay::OverlayBinding`/`Dropdown` by calling
//! `from_dom_key_str`/`handle_key` directly from Rust — it proves the
//! *logic* (what a key does to the menu and the stack), but never
//! dispatches a real `KeyboardEvent` through a real DOM listener, and
//! never checks that focus actually lands on a real DOM element
//! afterward; its own `focus` field is a local `MenuFocus` enum, set by
//! the test harness itself, not read back from the browser. This test
//! wires the exact same production `OverlayBinding`/`Dropdown` pair to a
//! real `<button>` trigger and a real stand-in menu item (see below),
//! both under one container `keydown` listener (test-only glue —
//! `mikui-web` has no production listener to reuse yet, since neither
//! `Dropdown`/`Select`/`Combobox` nor their trigger are a `NodeKind` the
//! walker integrates (#601)), fires real synthetic `KeyboardEvent`s at
//! whichever real DOM element actually holds focus, and asserts
//! `document().active_element()` lands back on the trigger after
//! Escape.
//!
//! A second real, focusable element stands in for the menu's own first
//! item (not itself part of this test's claim — real menu-item DOM
//! elements are exactly the #601 gap — but necessary scaffolding:
//! without *some* real focus actually leaving the trigger while the
//! menu is open, "Escape returns focus to the trigger" would be true
//! whether or not the production refocus call underneath it ever ran at
//! all, since the trigger never lost focus to begin with). The listener
//! lives on a shared container ancestor, not the trigger alone, so
//! dispatching Escape at whichever element is actually focused — the
//! stand-in item, same as a real menu's own items — exercises the real
//! dismissal path a bubbling keydown would take, rather than relying on
//! the test calling the trigger's own listener directly regardless of
//! where focus really is.
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use std::cell::RefCell;
use std::rc::Rc;

use mikui_core::geometry::{Point, Rect, Size};
use mikui_core::headless::Dropdown;
use mikui_core::overlay::{OverlayBinding, OverlayStack};
use mikui_runtime::NodeId;
use mikui_web::overlay::from_dom_key_str;
use mikui_web::utils::document;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn popover_rect() -> Rect {
    Rect::new(Point::new(0.0, 0.0), Size::new(0.0, 0.0))
}

fn mount_button(parent: &web_sys::Element, tabindex: Option<&str>) -> web_sys::HtmlButtonElement {
    let doc = document();
    let button = doc
        .create_element("button")
        .expect("create button")
        .dyn_into::<web_sys::HtmlButtonElement>()
        .expect("button element");
    if let Some(tabindex) = tabindex {
        button
            .set_attribute("tabindex", tabindex)
            .expect("set tabindex");
    }
    parent.append_child(&button).expect("append button");
    button
}

/// Mounts a container `<div>` holding a real `<button>` trigger and a
/// second real button standing in for the menu's own first item (see
/// the module doc). Wires a single real `keydown` listener on the
/// *container* — not the trigger alone — so a key dispatched at
/// whichever child element actually holds focus still reaches it via
/// bubbling, the same as a real menu's own event delegation would.
/// Drives `OverlayBinding`/`Dropdown` through the shared #271 contract:
/// opens on Enter/Space while the trigger holds focus and the menu is
/// closed (moving real focus onto the stand-in item, the way a real
/// menu's own first item would grab it), forwards every other key into
/// `handle_key` while open, and calls the trigger's own real `.focus()`
/// whenever `handle_key` reports a `refocus` destination — the one
/// piece of this contract any real host integration will eventually
/// need, written here as the production `OverlayBinding`/
/// `from_dom_key_str` functions intend it to be used, not reimplemented.
/// Returns `(trigger, stand_in_item)` so the test can dispatch synthetic
/// events at whichever one really holds focus and read
/// `document().active_element()` back at each step.
fn mount_trigger_with_real_keydown_dispatch(
) -> (web_sys::HtmlButtonElement, web_sys::HtmlButtonElement) {
    let doc = document();
    let container = doc.create_element("div").expect("create container");
    doc.body()
        .expect("document body")
        .append_child(&container)
        .expect("append container");
    let trigger = mount_button(&container, None);
    let stand_in_item = mount_button(&container, Some("0"));

    let stack = Rc::new(RefCell::new(OverlayStack::new()));
    let menu = Rc::new(RefCell::new(
        Dropdown::builder().item("One").item("Two").build(),
    ));
    let trigger_node = NodeId::from_raw(1, 0);
    let popover_node = NodeId::from_raw(2, 0);
    let binding = Rc::new(OverlayBinding::new(popover_node, trigger_node));

    let trigger_for_closure = trigger.clone();
    let stand_in_for_closure = stand_in_item.clone();
    let closure = Closure::wrap(Box::new(move |event: web_sys::KeyboardEvent| {
        let Some(key) = from_dom_key_str(&event.key()) else {
            return;
        };
        let mut menu_ref = menu.borrow_mut();
        if !menu_ref.is_open() {
            if key.is_activation() {
                binding.open(
                    &mut stack.borrow_mut(),
                    &mut *menu_ref,
                    popover_rect(),
                    vec![],
                );
                let _ = stand_in_for_closure.focus();
            }
            return;
        }
        let outcome = binding.handle_key(&mut stack.borrow_mut(), &mut *menu_ref, key);
        if outcome.refocus.is_some() {
            let _ = trigger_for_closure.focus();
        }
    }) as Box<dyn FnMut(web_sys::KeyboardEvent)>);
    container
        .add_event_listener_with_callback("keydown", closure.as_ref().unchecked_ref())
        .expect("add keydown listener");
    closure.forget();

    (trigger, stand_in_item)
}

/// Dispatches a real `KeyboardEvent` at `target`, letting it bubble —
/// the test always passes whichever real DOM element currently holds
/// focus, matching what a real key press actually targets.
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

fn active_element_is(expected: &web_sys::HtmlButtonElement) -> bool {
    document()
        .active_element()
        .is_some_and(|active| active.is_same_node(Some(expected)))
}

#[wasm_bindgen_test]
fn escape_returns_real_dom_focus_to_the_trigger_through_a_real_keydown_dispatch() {
    let (trigger, stand_in_item) = mount_trigger_with_real_keydown_dispatch();

    // Real focus starts on the trigger, the same way a real host's own
    // click or Tab navigation would have put it there before Enter ever
    // opens the menu.
    trigger.focus().expect("focus the trigger");
    assert!(
        active_element_is(&trigger),
        "precondition: real DOM focus must start on the trigger"
    );

    dispatch_keydown(&trigger, "Enter");
    assert!(
        active_element_is(&stand_in_item),
        "opening must move real focus onto the menu's own first item \
         (simulated here — see the module doc), not leave it on the \
         trigger, or Escape bringing focus back later would prove \
         nothing"
    );

    // Dispatch from the element that actually holds focus right now —
    // the stand-in item, not the trigger — the same element a real key
    // press would target. The listener lives on their shared container,
    // so this exercises the real bubbling dismissal path instead of
    // calling the trigger's own listener directly regardless of where
    // focus really is.
    dispatch_keydown(&stand_in_item, "Escape");
    assert!(
        active_element_is(&trigger),
        "a real keydown dispatch of Escape, from the element that \
         actually holds focus, through the real \
         OverlayBinding::handle_key the production contract uses, must \
         land real DOM focus back on the trigger — not just report the \
         right NodeId internally, and not leave it stranded on the \
         menu's own now-closed item"
    );
}

#[wasm_bindgen_test]
fn an_unopened_trigger_does_not_react_to_escape() {
    let (trigger, _stand_in_item) = mount_trigger_with_real_keydown_dispatch();
    trigger.focus().expect("focus the trigger");

    dispatch_keydown(&trigger, "Escape");
    assert!(
        active_element_is(&trigger),
        "nothing was open — Escape must be a no-op, not move focus \
         anywhere"
    );
}
