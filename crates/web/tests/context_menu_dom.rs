#![cfg(target_arch = "wasm32")]
//! Browser regressions for trigger invocation, command dispatch, focus and
//! render-scope disposal. The showcase also exercises trusted Chrome input.

use mikui_core::components::{ContextMenu, Mikui as CoreMikui};
use mikui_runtime::{AppTree, NodeId};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn selecting_an_item_restores_trigger_focus_but_an_outside_click_preserves_focus() {
    let selected = Rc::new(RefCell::new(Vec::new()));
    let selected_in = Rc::clone(&selected);
    let (trigger, tree) = mount_context_menu(
        ContextMenu::new("Options")
            .item("Copy")
            .item("Paste")
            .on_select(move |index| {
                selected_in
                    .borrow_mut()
                    .push((index, document().active_element()));
            }),
    );
    let trigger_id = trigger_node_id(&tree);
    let doc = document();
    let outside = doc
        .create_element("button")
        .unwrap()
        .dyn_into::<web_sys::HtmlButtonElement>()
        .unwrap();
    doc.body().unwrap().append_child(&outside).unwrap();
    let item = trigger
        .next_element_sibling()
        .unwrap()
        .children()
        .item(1)
        .unwrap()
        .dyn_into::<web_sys::HtmlButtonElement>()
        .unwrap();
    // Click a descendant, as can happen when a button has formatted content.
    let label = doc.create_element("span").unwrap();
    item.append_child(&label).unwrap();
    let click_init = web_sys::MouseEventInit::new();
    click_init.set_bubbles(true);
    let click = web_sys::MouseEvent::new_with_mouse_event_init_dict("click", &click_init).unwrap();

    dispatch_keydown(&trigger, "Enter");
    item.focus().unwrap();
    label.dispatch_event(&click).unwrap();
    {
        let selected = selected.borrow();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].0, 1);
        assert!(selected[0].1.as_ref().unwrap().is_same_node(Some(&item)));
    }
    assert!(!mikui_core::components::is_context_menu_open(
        &tree.borrow(),
        trigger_id
    ));
    assert!(doc.active_element().unwrap().is_same_node(Some(&trigger)));

    dispatch_keydown(&trigger, "Enter");
    outside.focus().unwrap();
    outside.click();
    assert!(!mikui_core::components::is_context_menu_open(
        &tree.borrow(),
        trigger_id
    ));
    assert!(doc.active_element().unwrap().is_same_node(Some(&outside)));
    assert_eq!(selected.borrow().len(), 1);
    outside.remove();
    trigger.parent_element().unwrap().remove();
}

#[wasm_bindgen_test]
fn outside_click_dismisses_before_a_focused_button_stops_propagation() {
    let selections = Rc::new(Cell::new(0));
    let selections_in = Rc::clone(&selections);
    let (trigger, tree) = mount_context_menu(
        ContextMenu::new("Options")
            .item("Copy")
            .on_select(move |_| selections_in.set(selections_in.get() + 1)),
    );
    let trigger_id = trigger_node_id(&tree);
    let doc = document();
    let outside = doc
        .create_element("button")
        .unwrap()
        .dyn_into::<web_sys::HtmlButtonElement>()
        .unwrap();
    doc.body().unwrap().append_child(&outside).unwrap();
    let closed_at_target = Rc::new(Cell::new(None));
    let closed_at_target_in = Rc::clone(&closed_at_target);
    let tree_in = Rc::clone(&tree);
    let onclick = wasm_bindgen::closure::Closure::<dyn FnMut(web_sys::Event)>::new(
        move |event: web_sys::Event| {
            event.stop_propagation();
            closed_at_target_in.set(Some(!mikui_core::components::is_context_menu_open(
                &tree_in.borrow(),
                trigger_id,
            )));
        },
    );
    outside.set_onclick(Some(onclick.as_ref().unchecked_ref()));

    dispatch_keydown(&trigger, "Enter");
    assert_eq!(
        trigger.get_attribute("aria-expanded").as_deref(),
        Some("true")
    );
    outside.focus().unwrap();
    outside.click();

    assert_eq!(closed_at_target.get(), Some(true));
    assert_eq!(
        trigger.get_attribute("aria-expanded").as_deref(),
        Some("false")
    );
    assert!(doc.active_element().unwrap().is_same_node(Some(&outside)));
    assert_eq!(selections.get(), 0);
    outside.set_onclick(None);
    outside.remove();
    trigger.parent_element().unwrap().remove();
}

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
    dispatch_keydown_with_repeat(target, key, false);
}

/// `repeat: true` is what the OS actually sends for every auto-repeat
/// keydown while a key stays physically held — distinct from a second,
/// genuine press.
fn dispatch_keydown_with_repeat(target: &web_sys::EventTarget, key: &str, repeat: bool) -> bool {
    let init = web_sys::KeyboardEventInit::new();
    init.set_key(key);
    init.set_bubbles(true);
    init.set_composed(true);
    init.set_cancelable(true);
    init.set_repeat(repeat);
    let event = web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init)
        .expect("KeyboardEvent::new_with_keyboard_event_init_dict");
    target
        .dispatch_event(&event)
        .expect("dispatch_event should succeed");
    event.default_prevented()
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

    // Escape also works when dispatched from an item.
    dispatch_keydown(&item, "Escape");

    assert!(!mikui_core::components::is_context_menu_open(
        &tree.borrow(),
        trigger_id
    ));
}

#[wasm_bindgen_test]
fn closed_shadow_menu_tracks_focus_and_dispatches_once() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let record = calls.clone();
    let (trigger, tree) = mount_context_menu(
        ContextMenu::new("Commands")
            .item("Copy")
            .item_disabled("Paste")
            .item("Duplicate")
            .on_select(move |i| record.borrow_mut().push(i)),
    );
    let wrapper = trigger.parent_element().unwrap();
    let host = wrapper.parent_element().unwrap();
    let shadow = host
        .attach_shadow(&web_sys::ShadowRootInit::new(
            web_sys::ShadowRootMode::Closed,
        ))
        .unwrap();
    shadow.append_child(&wrapper).unwrap();
    let rows = trigger.next_element_sibling().unwrap().children();
    let copy = rows.item(0).unwrap();
    let duplicate = rows.item(2).unwrap();
    dispatch_keydown(&trigger, "ContextMenu");
    assert_eq!(shadow.active_element(), Some(copy.clone()));
    dispatch_keydown(&copy, "ArrowDown");
    assert_eq!(shadow.active_element(), Some(duplicate.clone()));
    dispatch_keydown(&duplicate, "Escape");
    assert_eq!(shadow.active_element().as_ref(), Some(trigger.as_ref()));
    dispatch_keydown(&trigger, "Enter");
    copy.unchecked_ref::<web_sys::HtmlElement>().click();
    assert_eq!(shadow.active_element().as_ref(), Some(trigger.as_ref()));
    assert_eq!(*calls.borrow(), [0]);

    dispatch_keydown(&trigger, "Enter");
    let owner = Rc::downgrade(&tree);
    drop(tree);
    mikui_web::render::dispose_windowed_collections(&host);
    assert!(owner.upgrade().is_none());
    assert_eq!(
        trigger.get_attribute("aria-expanded").as_deref(),
        Some("false")
    );
    assert!(trigger
        .next_element_sibling()
        .unwrap()
        .has_attribute("hidden"));
    dispatch_keydown(&copy, "Enter");
    copy.unchecked_ref::<web_sys::HtmlElement>().click();
    assert_eq!(*calls.borrow(), [0]);
    host.remove();
}

#[wasm_bindgen_test]
async fn removing_the_popover_reconciles_the_tree_and_releases_open_handlers() {
    let (trigger, tree) = mount_context_menu(ContextMenu::new("Commands").item("Copy"));
    let id = trigger_node_id(&tree);
    let wrapper = trigger.parent_element().unwrap();
    let panel = trigger.next_element_sibling().unwrap();
    dispatch_keydown(&trigger, "Enter");
    trigger.focus().unwrap();
    assert!(panel.matches(":popover-open").unwrap());
    panel.remove();
    wrapper.append_child(&panel).unwrap();
    assert!(!panel.matches(":popover-open").unwrap());
    wasm_bindgen_futures::JsFuture::from(js_sys::Promise::resolve(&wasm_bindgen::JsValue::NULL))
        .await
        .unwrap();
    assert!(!mikui_core::components::is_context_menu_open(
        &tree.borrow(),
        id
    ));
    assert!(panel.has_attribute("hidden"));
    assert_eq!(
        trigger.get_attribute("aria-expanded").as_deref(),
        Some("false")
    );
    assert!(!dispatch_keydown_with_repeat(&trigger, "Escape", false));
    dispatch_keydown(&trigger, "ContextMenu");
    assert!(panel.matches(":popover-open").unwrap());
    assert_eq!(document().active_element(), panel.first_element_child());
    dispatch_keydown(&trigger, "Escape");
    wrapper.remove();
}

#[wasm_bindgen_test]
async fn detaching_an_ancestor_closes_the_retained_menu_before_another_event() {
    let (trigger, tree) = mount_context_menu(ContextMenu::new("Commands").item("Copy"));
    let id = trigger_node_id(&tree);
    let wrapper = trigger.parent_element().unwrap();
    let host = wrapper.parent_element().unwrap();
    let parent = host.parent_node().unwrap();
    let panel = trigger.next_element_sibling().unwrap();
    // Keep an incidental focusout from closing the menu during removal.
    let stop =
        wasm_bindgen::closure::Closure::<dyn Fn(web_sys::Event)>::new(|event: web_sys::Event| {
            event.stop_propagation()
        });
    host.add_event_listener_with_callback_and_bool("focusout", stop.as_ref().unchecked_ref(), true)
        .unwrap();
    dispatch_keydown(&trigger, "Enter");
    assert!(panel.matches(":popover-open").unwrap());
    host.remove();
    parent.append_child(&host).unwrap();
    assert!(!panel.matches(":popover-open").unwrap());
    wasm_bindgen_futures::JsFuture::from(js_sys::Promise::resolve(&wasm_bindgen::JsValue::NULL))
        .await
        .unwrap();
    assert!(!mikui_core::components::is_context_menu_open(
        &tree.borrow(),
        id
    ));
    assert!(panel.has_attribute("hidden"));
    host.remove_event_listener_with_callback_and_bool(
        "focusout",
        stop.as_ref().unchecked_ref(),
        true,
    )
    .unwrap();
    host.remove();
}

#[wasm_bindgen_test]
fn keyboard_anchor_escapes_a_transformed_clipping_parent() {
    let (trigger, _tree) = mount_context_menu(ContextMenu::new("Commands").item("Copy"));
    let wrapper = trigger.parent_element().unwrap();
    wrapper
        .set_attribute(
            "style",
            "position:fixed;left:30px;top:24px;transform:scale(.8);\
         transform-origin:top left;overflow:hidden;height:32px",
        )
        .unwrap();
    dispatch_keydown(&trigger, "ContextMenu");
    let anchor = trigger.get_bounding_client_rect();
    let panel = trigger.next_element_sibling().unwrap();
    let rect = panel.get_bounding_client_rect();
    assert!(
        (rect.left() - anchor.left() - 2.).abs() < 1.,
        "left {}",
        rect.left()
    );
    assert!(
        (rect.top() - anchor.bottom()).abs() < 1.,
        "top {}",
        rect.top()
    );
    let hit = document()
        .element_from_point(rect.left() as f32 + 12., rect.bottom() as f32 - 8.)
        .unwrap();
    assert!(panel.contains(Some(&hit)));
    dispatch_keydown(&trigger, "Escape");
    wrapper.remove();
}

#[wasm_bindgen_test]
fn command_callback_can_move_focus_outside_without_restoration() {
    let outside = document()
        .create_element("button")
        .unwrap()
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap();
    document().body().unwrap().append_child(&outside).unwrap();
    let destination = outside.clone();
    let (trigger, tree) = mount_context_menu(
        ContextMenu::new("Commands")
            .item("Go")
            .on_select(move |_| destination.focus().unwrap()),
    );
    dispatch_keydown(&trigger, "Enter");
    let item = trigger
        .next_element_sibling()
        .unwrap()
        .first_element_child()
        .unwrap();
    dispatch_keydown(&item, "Enter");
    assert_eq!(document().active_element().as_ref(), Some(outside.as_ref()));
    assert!(!mikui_core::components::is_context_menu_open(
        &tree.borrow(),
        trigger_node_id(&tree)
    ));
    outside.remove();
    trigger.parent_element().unwrap().remove();
}

#[wasm_bindgen_test]
fn reopening_from_a_command_keeps_one_keyboard_handler() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let record = calls.clone();
    let (trigger, _tree) = mount_context_menu(
        ContextMenu::new("Commands")
            .item("Again")
            .item("Done")
            .on_select(move |i| {
                record.borrow_mut().push(i);
                if i == 0 {
                    let trigger = document()
                        .active_element()
                        .unwrap()
                        .parent_element()
                        .unwrap()
                        .previous_element_sibling()
                        .unwrap();
                    dispatch_keydown(&trigger, "ContextMenu");
                }
            }),
    );
    let rows = trigger.next_element_sibling().unwrap().children();
    let again = rows.item(0).unwrap();
    let done = rows.item(1).unwrap();
    dispatch_keydown(&trigger, "Enter");
    dispatch_keydown(&again, "Enter");
    assert_eq!(document().active_element(), Some(again.clone()));
    dispatch_keydown(&again, "ArrowDown");
    assert_eq!(document().active_element(), Some(done.clone()));
    dispatch_keydown(&done, "Enter");
    assert_eq!(*calls.borrow(), [0, 1]);
    assert_eq!(document().active_element().as_ref(), Some(trigger.as_ref()));
    let wrapper = trigger.parent_element().unwrap();
    mikui_web::render::dispose_windowed_collections(&wrapper);
    wrapper.remove();
}

#[wasm_bindgen_test]
fn disposing_the_open_menu_subtree_releases_its_callbacks_immediately() {
    let calls = Rc::new(Cell::new(0));
    let record = Rc::clone(&calls);
    let (trigger, tree) = mount_context_menu(
        ContextMenu::new("Commands")
            .item("Copy")
            .on_select(move |_| record.set(record.get() + 1)),
    );
    let menu = trigger.parent_element().unwrap();
    let wrapper = menu.parent_element().unwrap();
    let item = trigger
        .next_element_sibling()
        .unwrap()
        .first_element_child()
        .unwrap();
    dispatch_keydown(&trigger, "Enter");
    assert_eq!(document().active_element(), Some(item.clone()));
    let owner = Rc::downgrade(&tree);
    drop(tree);
    mikui_web::render::dispose_windowed_collections(&menu);
    assert!(owner.upgrade().is_none());
    dispatch_keydown(&item, "Enter");
    item.unchecked_ref::<web_sys::HtmlElement>().click();
    assert_eq!(calls.get(), 0);
    mikui_web::render::dispose_windowed_collections(&wrapper);
    wrapper.remove();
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

    // Outside clicks must ignore a trigger that has left the document.
    let click = web_sys::Event::new("click").expect("Event::new");
    document()
        .dispatch_event(&click)
        .expect("dispatch_event should succeed");

    assert!(
        mikui_core::components::is_context_menu_open(&tree.borrow(), trigger_id),
        "a disconnected trigger's document listener must not keep acting \
         on tree state"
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
    let doc = document();
    let style = doc.create_element("style").unwrap();
    style.set_text_content(Some("[role='menu'] { display: flex; }"));
    doc.head().unwrap().append_child(&style).unwrap();
    let (trigger, tree) = mount_context_menu(
        ContextMenu::new("Options")
            .item("Copy")
            .item("Paste")
            .item("Delete"),
    );
    let trigger_id = trigger_node_id(&tree);
    let content = trigger.next_element_sibling().expect("content sibling");
    let closed_display = web_sys::window()
        .unwrap()
        .get_computed_style(&content)
        .unwrap()
        .unwrap()
        .get_property_value("display")
        .unwrap();
    style.remove();
    assert_eq!(
        closed_display, "none",
        "host layout must keep the menu closed"
    );

    let open_event = web_sys::MouseEvent::new("contextmenu").expect("MouseEvent::new");
    trigger
        .dispatch_event(&open_event)
        .expect("dispatch_event should succeed");
    assert!(mikui_core::components::is_context_menu_open(
        &tree.borrow(),
        trigger_id
    ));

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
    // still-highlighted item, and not the trigger) — review (request-
    // changes, finding 1's own class): must first reconcile the stale
    // highlight (item 0) to match where focus actually is (item 2),
    // THEN move from there — wrapping from the last item back to the
    // first — not move relative to the stale highlighted index as if
    // Tab had never happened. A reconciliation bug here would move to
    // item 1 (one past the *stale* highlight) instead of item 0 (one
    // past where focus actually was).
    dispatch_keydown(&item(2), "ArrowDown");

    assert!(
        !item(2).class_list().contains("command-item-highlighted"),
        "the item focus had just been reconciled onto must not still \
         be highlighted after moving on from it"
    );
    assert!(
        item(0).class_list().contains("command-item-highlighted"),
        "ArrowDown must move the highlight forward from wherever real \
         focus actually was (item 2, wrapping to item 0), not from the \
         stale highlighted index (item 0, which would land on item 1)"
    );
    assert_eq!(
        active(),
        Some(item(0).into()),
        "real DOM focus must follow the new highlight"
    );

    // From here on, highlight and focus stay in lockstep (every move
    // already re-focuses), so a plain ArrowDown dispatched from the
    // now-actually-focused item advances normally.
    dispatch_keydown(&item(0), "ArrowDown");
    assert!(!item(0).class_list().contains("command-item-highlighted"));
    assert!(item(1).class_list().contains("command-item-highlighted"));
    assert_eq!(active(), Some(item(1).into()));

    // Enter, dispatched from the focused item, must confirm it and
    // close the menu, same as it already did from the trigger.
    dispatch_keydown(&item(1), "Enter");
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

    assert!(
        !mikui_core::components::is_context_menu_open(&tree.borrow(), trigger_id),
        "focus leaving the menu should dismiss it before any unrelated input"
    );
    assert_eq!(
        document().active_element().as_ref(),
        Some(unrelated.as_ref())
    );
    dispatch_keydown(&unrelated, "Enter");

    assert_eq!(
        selected.get(),
        None,
        "an unrelated button's own Enter must not confirm this menu's \
         highlighted item"
    );
    unrelated.remove();
}

/// Review (request-changes, finding 6): Tab moved real DOM focus from
/// one open item directly to another without ever touching the tree's
/// own `highlighted` index — Enter then confirmed the stale highlighted
/// item, not the one the user had actually Tabbed to and pressed Enter
/// on.
#[wasm_bindgen_test]
fn pressing_enter_after_tabbing_to_a_different_item_confirms_that_item_not_the_stale_highlight() {
    let selected = Rc::new(Cell::new(None));
    let selected_in = Rc::clone(&selected);
    let (trigger, tree) = mount_context_menu(
        ContextMenu::new("Options")
            .item("Copy")
            .item("Paste")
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

    let content = trigger.next_element_sibling().expect("content sibling");
    let items = content.children();
    let second_item = items
        .item(1)
        .unwrap()
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap();

    // Opening highlighted the first item; Tab past it to the second
    // without ever pressing ArrowDown.
    second_item.focus().expect("focus the second item");

    dispatch_keydown(&second_item, "Enter");

    assert_eq!(
        selected.get(),
        Some(1),
        "Enter must confirm the item Tab actually landed on (index 1), \
         not the stale highlighted index left over from opening \
         (index 0)"
    );
    assert!(!mikui_core::components::is_context_menu_open(
        &tree.borrow(),
        trigger_id
    ));
}

/// Review (request-changes, finding 7): holding Enter down on a closed
/// trigger opened the menu on the real keydown, then the first OS
/// auto-repeat keydown (same physical hold, no release in between)
/// immediately confirmed the first item too.
#[wasm_bindgen_test]
fn holding_enter_does_not_also_confirm_the_first_item_without_a_fresh_press() {
    let selected = Rc::new(Cell::new(None));
    let selected_in = Rc::clone(&selected);
    let (trigger, tree) = mount_context_menu(
        ContextMenu::new("Options")
            .item("Delete")
            .on_select(move |index| selected_in.set(Some(index))),
    );
    let trigger_id = trigger_node_id(&tree);

    // The real, non-repeat keydown that opens the menu.
    dispatch_keydown_with_repeat(&trigger, "Enter", false);
    assert!(mikui_core::components::is_context_menu_open(
        &tree.borrow(),
        trigger_id
    ));

    // Opening moves focus to the item. A held key repeats on that button.
    let item = trigger
        .next_element_sibling()
        .unwrap()
        .first_element_child()
        .unwrap();
    assert_eq!(document().active_element(), Some(item.clone()));
    assert!(
        dispatch_keydown_with_repeat(&item, "Enter", true),
        "auto-repeat on a focused menu button must cancel its native click"
    );

    assert_eq!(
        selected.get(),
        None,
        "an auto-repeat Enter must not confirm the first item — only a \
         fresh press, after releasing the key, may do that"
    );
    assert!(
        mikui_core::components::is_context_menu_open(&tree.borrow(), trigger_id),
        "the menu must still be open — an auto-repeat Enter must not \
         close it either"
    );

    // A genuine fresh press, after releasing, must still confirm.
    dispatch_keydown_with_repeat(&item, "Enter", false);
    assert_eq!(selected.get(), Some(0));
    assert!(!mikui_core::components::is_context_menu_open(
        &tree.borrow(),
        trigger_id
    ));

    // Confirmation returns focus to the trigger while Enter may still be held.
    assert_eq!(document().active_element(), Some(trigger.clone().into()));
    assert!(dispatch_keydown_with_repeat(&trigger, "Enter", true));
    assert!(!mikui_core::components::is_context_menu_open(
        &tree.borrow(),
        trigger_id
    ));
}
