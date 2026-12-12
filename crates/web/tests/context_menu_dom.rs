#![cfg(target_arch = "wasm32")]
//! Browser regression tests for PR #672's own review findings against
//! `render_context_menu_trigger`:
//!
//! 1. Escape only ever closed the menu through the trigger's own local
//!    `onkeydown` — once Tab moved focus onto one of the menu's own
//!    item `<button>`s (a sibling element, outside the trigger's own
//!    bubble path), Escape pressed there left the menu stuck open.
//!    Fixed by installing a document-level `keydown` listener instead
//!    (see that fn's own doc).
//! 2. The document-level `click` listener that closes the menu on an
//!    outside click was a permanent `add_event_listener_with_callback`
//!    + `.forget()`, never paired with a removal — a host that mounts
//!    a fresh app repeatedly would leak one forgotten `Closure`, and
//!    the whole `AppTree` it held alive, per trigger ever rendered, for
//!    the rest of the page's lifetime. Fixed via `add_self_detaching_
//!    document_listener`'s `Element::is_connected()` check.
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use mikui_core::components::{ContextMenu, Mikui as CoreMikui};
use mikui_runtime::{AppTree, NodeId};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// Mounts a single `ContextMenu` and returns its trigger `<button>` plus
/// the tree it's backed by.
fn mount_context_menu(menu: ContextMenu) -> (web_sys::HtmlButtonElement, Rc<RefCell<AppTree>>) {
    let core = CoreMikui::new().child(menu);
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
        .query_selector("button.context-menu-trigger")
        .expect("query_selector")
        .expect("a trigger button")
        .dyn_into::<web_sys::HtmlButtonElement>()
        .expect("trigger is an HtmlButtonElement");

    (trigger, tree_rc)
}

/// The trigger's own `NodeId` — `tree`'s root's only child is the
/// `ContextMenu`'s wrapper `View`, whose own first child is the
/// `"context_menu_trigger"` node (see `ContextMenu::lower_to_tree`).
fn trigger_node_id(tree: &Rc<RefCell<AppTree>>) -> NodeId {
    let tree_ref = tree.borrow();
    let root = tree_ref.root();
    let wrapper_id = tree_ref.get(root).unwrap().children[0];
    tree_ref.get(wrapper_id).unwrap().children[0]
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

#[wasm_bindgen_test]
fn escape_closes_the_menu_even_while_focus_is_on_one_of_its_items() {
    let (trigger, tree) =
        mount_context_menu(ContextMenu::new("Options").item("Copy").item("Paste"));
    let trigger_id = trigger_node_id(&tree);

    // Open it (right-click), then Tab-focus the first item the exact
    // way a real keyboard user navigating the open menu would.
    let open_event = web_sys::MouseEvent::new("contextmenu").expect("MouseEvent::new");
    trigger
        .dispatch_event(&open_event)
        .expect("dispatch_event should succeed");
    assert!(mikui_core::components::is_context_menu_open(
        &tree.borrow(),
        trigger_id
    ));

    let item = trigger
        .next_element_sibling()
        .expect("content sibling")
        .query_selector("button")
        .expect("query_selector")
        .expect("an item button")
        .dyn_into::<web_sys::HtmlButtonElement>()
        .expect("item is an HtmlButtonElement");
    item.focus().expect("focus the item");

    // Escape, dispatched from the ITEM, not the trigger — bubbles up to
    // `document`, which is where the fix's listener lives, not down
    // into the trigger's own now-irrelevant local `onkeydown`.
    dispatch_keydown(&item, "Escape");

    assert!(!mikui_core::components::is_context_menu_open(
        &tree.borrow(),
        trigger_id
    ));
}

#[wasm_bindgen_test]
fn a_detached_triggers_document_click_listener_stops_touching_tree_state() {
    let (trigger, tree) = mount_context_menu(ContextMenu::new("Options").item("Copy"));
    let trigger_id = trigger_node_id(&tree);

    let open_event = web_sys::MouseEvent::new("contextmenu").expect("MouseEvent::new");
    trigger
        .dispatch_event(&open_event)
        .expect("dispatch_event should succeed");
    assert!(mikui_core::components::is_context_menu_open(
        &tree.borrow(),
        trigger_id
    ));

    // Detach the trigger from the document — the same state a host
    // unmounting this whole app/page would leave it in.
    trigger.remove();

    // A document click would normally close any open menu (see
    // `render_context_menu_trigger`'s own doc) — but this trigger's
    // listener must have already detected it's no longer connected and
    // removed itself instead of running that logic.
    let click = web_sys::Event::new("click").expect("Event::new");
    document()
        .dispatch_event(&click)
        .expect("dispatch_event should succeed");

    assert!(
        mikui_core::components::is_context_menu_open(&tree.borrow(), trigger_id),
        "a disconnected trigger's document listener must not keep acting \
         on tree state — it should have detached itself instead"
    );
}

/// Review (#672 round 4, same-class as the AlertDialog finding this
/// round named): a `ContextMenu` has real ArrowUp/ArrowDown/Enter
/// keyboard navigation already, so `role="menu"`/`role="menuitem"`
/// describes real behavior rather than aspirational markup — see
/// `render_context_menu_trigger`'s own doc.
#[wasm_bindgen_test]
fn trigger_advertises_haspopup_menu_and_the_open_content_has_menu_roles() {
    let (trigger, tree) =
        mount_context_menu(ContextMenu::new("Options").item("Copy").item("Paste"));
    let trigger_id = trigger_node_id(&tree);

    assert_eq!(
        trigger.get_attribute("aria-haspopup").as_deref(),
        Some("menu")
    );
    assert_eq!(
        trigger.get_attribute("aria-expanded").as_deref(),
        Some("false")
    );

    let open_event = web_sys::MouseEvent::new("contextmenu").expect("MouseEvent::new");
    trigger
        .dispatch_event(&open_event)
        .expect("dispatch_event should succeed");
    assert!(mikui_core::components::is_context_menu_open(
        &tree.borrow(),
        trigger_id
    ));
    assert_eq!(
        trigger.get_attribute("aria-expanded").as_deref(),
        Some("true")
    );

    let content = trigger.next_element_sibling().expect("content sibling");
    assert_eq!(content.get_attribute("role").as_deref(), Some("menu"));

    let items = content.children();
    assert_eq!(items.length(), 2);
    for i in 0..items.length() {
        let item = items.item(i).unwrap();
        assert_eq!(
            item.get_attribute("role").as_deref(),
            Some("menuitem"),
            "every item button must carry role=\"menuitem\""
        );
    }

    dispatch_keydown(&trigger, "Escape");
    assert_eq!(
        trigger.get_attribute("aria-expanded").as_deref(),
        Some("false")
    );
}
