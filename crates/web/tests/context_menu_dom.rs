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
//! 3. ArrowUp/ArrowDown/Enter had the exact same gap Escape's own fix
//!    (finding 1) already covered: wired only to the trigger's own
//!    `onkeydown`, they stopped moving between items the moment a real
//!    keyboard user Tabbed off the trigger onto one of the menu's own
//!    item `<button>`s. Fixed by moving them into the same
//!    document-level listener Escape already uses, and by moving real
//!    DOM focus onto the highlighted item on open and after every move
//!    so focus and the highlight never drift apart.
//! 4. Opening via `ArrowDown`/`Enter` on the trigger immediately
//!    re-triggered finding 3's own document-level listener on the very
//!    same keydown, since the trigger's local `onkeydown` never
//!    stopped the event from bubbling further — for `Enter`, this
//!    confirmed (and fired the action of) the just-opened menu's first
//!    item in the same keypress that opened it, before the user ever
//!    chose anything. Fixed with `event.stop_propagation()` once the
//!    trigger's own handler has finished opening.
//! 5. The document-level listener's `ArrowUp`/`ArrowDown`/`Enter` arms
//!    acted on every keydown document-wide once the menu was open, with
//!    no check on where the keypress actually came from — pressing
//!    Enter on a *different*, unrelated focused button while this
//!    menu happened to still be open ran this menu's own highlighted
//!    action too. Fixed by scoping those three keys (not `Escape`,
//!    which is deliberately still document-wide) to keydowns actually
//!    originating within the trigger or its content.
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use mikui_core::components::{ContextMenu, Mikui as CoreMikui};
use mikui_runtime::{AppTree, NodeId};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::{Cell, RefCell};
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

/// Review (request-changes, finding 3): opening used to leave real DOM
/// focus on the trigger, and `ArrowUp`/`ArrowDown` were wired only to
/// the trigger's own `onkeydown` — once a real keyboard user Tabbed off
/// the trigger onto one of the menu's own item `<button>`s, arrow keys
/// stopped moving between items entirely (same gap finding 1 already
/// fixed for Escape, just not yet fixed for navigation).
#[wasm_bindgen_test]
fn opening_focuses_the_first_item_and_arrow_keys_still_navigate_once_tabbed_onto_an_item() {
    let (trigger, tree) = mount_context_menu(
        ContextMenu::new("Options")
            .item("Copy")
            .item("Paste")
            .item("Delete"),
    );
    let trigger_id = trigger_node_id(&tree);

    let open_event = web_sys::MouseEvent::new("contextmenu").expect("MouseEvent::new");
    trigger
        .dispatch_event(&open_event)
        .expect("dispatch_event should succeed");
    assert!(mikui_core::components::is_context_menu_open(
        &tree.borrow(),
        trigger_id
    ));

    let content = trigger.next_element_sibling().expect("content sibling");
    let items = content.children();
    let item = |i: u32| {
        items
            .item(i)
            .unwrap()
            .dyn_into::<web_sys::HtmlElement>()
            .unwrap()
    };

    let active = || document().active_element();
    assert_eq!(
        active(),
        Some(item(0).into()),
        "opening must move real DOM focus onto the first (highlighted) \
         item, not leave it on the trigger"
    );
    assert!(item(0).class_list().contains("command-item-highlighted"));

    // A real keyboard user Tabbing past the highlighted item lands real
    // DOM focus somewhere the tree's own `highlighted` index doesn't
    // know about — Tab is native browser behavior, not something this
    // component's own code runs on. Simulated the same way the Escape
    // test above does, by focusing an item directly rather than
    // dispatching a synthetic Tab keypress (which jsdom/Chrome headless
    // wouldn't act on identically to a real browser's own focus-order
    // traversal anyway).
    item(2).focus().expect("focus the third item");

    // ArrowDown, dispatched from the ITEM that now has focus (not the
    // still-highlighted item, and not the trigger) — must still move
    // the highlight forward from wherever it actually was (item 0),
    // and pull real focus back to match it, exactly as it would if the
    // trigger still had focus.
    dispatch_keydown(&item(2), "ArrowDown");

    assert!(
        !item(0).class_list().contains("command-item-highlighted"),
        "the previously-highlighted item must lose the highlight"
    );
    assert!(
        item(1).class_list().contains("command-item-highlighted"),
        "ArrowDown must move the highlight forward from wherever it \
         actually was, regardless of which item Tab had focused"
    );
    assert_eq!(
        active(),
        Some(item(1).into()),
        "real DOM focus must follow the new highlight, not stay on the \
         item Tab last landed on"
    );

    dispatch_keydown(&item(1), "ArrowDown");
    assert!(!item(1).class_list().contains("command-item-highlighted"));
    assert!(item(2).class_list().contains("command-item-highlighted"));
    assert_eq!(active(), Some(item(2).into()));

    // Enter, dispatched from the focused item, must confirm it and
    // close the menu, same as it already did from the trigger.
    dispatch_keydown(&item(2), "Enter");
    assert!(!mikui_core::components::is_context_menu_open(
        &tree.borrow(),
        trigger_id
    ));
}

/// Review (request-changes, finding 4): the trigger's own local
/// `onkeydown` opened the menu on `ArrowDown`/`Enter` but never stopped
/// the same keydown from bubbling to the document-level navigation
/// listener, which immediately saw the now-open menu and acted on the
/// very same keypress — confirming (and firing the action of) the
/// first item in the same keystroke that opened the menu, before the
/// user ever chose anything.
#[wasm_bindgen_test]
fn opening_via_enter_on_the_trigger_does_not_also_confirm_the_first_item() {
    let selected = Rc::new(Cell::new(None));
    let selected_in = Rc::clone(&selected);
    let (trigger, tree) = mount_context_menu(
        ContextMenu::new("Options")
            .item("Delete")
            .item("Rename")
            .on_select(move |index| selected_in.set(Some(index))),
    );
    let trigger_id = trigger_node_id(&tree);

    dispatch_keydown(&trigger, "Enter");

    assert!(
        mikui_core::components::is_context_menu_open(&tree.borrow(), trigger_id),
        "Enter on a closed trigger must open the menu"
    );
    assert_eq!(
        selected.get(),
        None,
        "opening must not also confirm (and fire the action of) the \
         first item in the same keypress that opened the menu"
    );
}

/// Same finding, `ArrowDown` side: opening must leave the highlight on
/// the first item, not silently advance it to the second as a side
/// effect of the same keydown that opened the menu also reaching the
/// document-level listener's own `ArrowDown` handling.
#[wasm_bindgen_test]
fn opening_via_arrow_down_on_the_trigger_does_not_also_advance_the_highlight() {
    let (trigger, tree) =
        mount_context_menu(ContextMenu::new("Options").item("Copy").item("Paste"));
    let trigger_id = trigger_node_id(&tree);

    dispatch_keydown(&trigger, "ArrowDown");
    assert!(mikui_core::components::is_context_menu_open(
        &tree.borrow(),
        trigger_id
    ));

    let content = trigger.next_element_sibling().expect("content sibling");
    let items = content.children();
    let item = |i: u32| items.item(i).unwrap();

    assert!(
        item(0).class_list().contains("command-item-highlighted"),
        "opening must leave the highlight on the first item"
    );
    assert!(!item(1).class_list().contains("command-item-highlighted"));
}

/// Review (request-changes, finding 5): the document-level navigation
/// listener acted on `Enter`/`ArrowUp`/`ArrowDown` from anywhere on the
/// page once the menu was open, with no check on where the keydown
/// actually came from — a real page's own, unrelated focused button
/// pressing Enter for its own purposes while this menu happened to
/// still be open would also confirm this menu's highlighted item.
#[wasm_bindgen_test]
fn an_unrelated_focused_buttons_enter_does_not_confirm_this_menus_highlighted_item() {
    let selected = Rc::new(Cell::new(None));
    let selected_in = Rc::clone(&selected);
    let (trigger, tree) = mount_context_menu(
        ContextMenu::new("Options")
            .item("Delete")
            .on_select(move |index| selected_in.set(Some(index))),
    );
    let trigger_id = trigger_node_id(&tree);

    let open_event = web_sys::MouseEvent::new("contextmenu").expect("MouseEvent::new");
    trigger
        .dispatch_event(&open_event)
        .expect("dispatch_event should succeed");
    assert!(mikui_core::components::is_context_menu_open(
        &tree.borrow(),
        trigger_id
    ));

    // An unrelated button elsewhere on the page, nothing to do with
    // this menu at all.
    let unrelated = document()
        .create_element("button")
        .expect("create_element")
        .dyn_into::<web_sys::HtmlButtonElement>()
        .expect("HtmlButtonElement");
    document()
        .body()
        .expect("document body")
        .append_child(&unrelated)
        .expect("append unrelated button");
    unrelated.focus().expect("focus the unrelated button");

    dispatch_keydown(&unrelated, "Enter");

    assert_eq!(
        selected.get(),
        None,
        "an unrelated button's own Enter must not confirm this menu's \
         highlighted item"
    );
    assert!(
        mikui_core::components::is_context_menu_open(&tree.borrow(), trigger_id),
        "the menu must still be open — an unrelated Enter must not \
         close it either"
    );

    unrelated.remove();
}
