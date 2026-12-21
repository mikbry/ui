#![cfg(target_arch = "wasm32")]

use mikui_core::components::{DropdownMenu, MenuEntry};
use mikui_runtime::NodeKind;
use mikui_web::prelude::*;
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlElement, KeyboardEvent, KeyboardEventInit};

wasm_bindgen_test_configure!(run_in_browser);

const TRIGGER: &str = "[data-slot=dropdown-menu-trigger]";
const MENU: &str = "[data-slot=dropdown-menu-content]";
const CHECKBOX: &str = "[role=menuitemcheckbox]";
const ITEM: &str = "[role=menuitem]";

fn host_app() -> (Element, Mikui) {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    (host, app)
}

fn element(mount: &DomMount, selector: &str) -> HtmlElement {
    mount
        .root()
        .query_selector(selector)
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap()
}

fn replace_text(mount: &DomMount, before: &str, after: &str) {
    let node = mount
        .tree()
        .nodes()
        .find(|node| matches!(&node.kind, NodeKind::Text(text) if text.content == before))
        .unwrap()
        .id;
    assert!(mount.set_text(node, after).unwrap());
}

#[wasm_bindgen_test]
fn menu_callbacks_can_patch_their_own_mount_after_projection() {
    let (host, app) = host_app();
    let slot = Rc::new(RefCell::new(None::<DomMount>));
    let change = slot.clone();
    let select = slot.clone();
    let close = slot.clone();
    let menu = DropdownMenu::new(Button::new("Options")).entries([
        MenuEntry::new("Notifications")
            .checkbox(false)
            .on_checked_change(move |checked| {
                assert!(checked);
                let slot = change.borrow();
                let mount = slot.as_ref().unwrap();
                assert_eq!(
                    element(mount, CHECKBOX)
                        .get_attribute("aria-checked")
                        .as_deref(),
                    Some("true")
                );
                replace_text(mount, "status", "checked");
            })
            .on_select(move || {
                let slot = select.borrow();
                replace_text(slot.as_ref().unwrap(), "checked", "selected");
            }),
        MenuEntry::new("Save").on_select(move || {
            let slot = close.borrow();
            let mount = slot.as_ref().unwrap();
            assert!(!element(mount, MENU).matches(":popover-open").unwrap());
            replace_text(mount, "selected", "saved");
        }),
    ]);
    let mount = app.child(Text::new("status")).child(menu).mount().unwrap();
    let trigger = element(&mount, TRIGGER);
    let checkbox = element(&mount, CHECKBOX);
    let item = element(&mount, ITEM);
    *slot.borrow_mut() = Some(mount);

    trigger.click();
    checkbox.click();
    item.click();

    let mount = slot.borrow_mut().take().unwrap();
    assert!(mount.root().text_content().unwrap().contains("saved"));
    assert_eq!(document().active_element().unwrap(), Element::from(trigger));
    drop(mount);
    host.remove();
}

fn keydown(element: &HtmlElement, key: &str, repeat: bool) -> KeyboardEvent {
    let init = KeyboardEventInit::new();
    init.set_key(key);
    init.set_repeat(repeat);
    init.set_bubbles(true);
    init.set_cancelable(true);
    let event = KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init).unwrap();
    element.dispatch_event(&event).unwrap();
    event
}

#[wasm_bindgen_test]
fn held_activation_does_not_open_or_toggle_menu_again() {
    let (host, app) = host_app();
    let mount = app
        .child(DropdownMenu::new(Button::new("Options")).entries([
            MenuEntry::new("Notifications").checkbox(false),
            MenuEntry::new("Save"),
        ]))
        .mount()
        .unwrap();
    let trigger = element(&mount, TRIGGER);
    let menu = element(&mount, MENU);
    assert!(keydown(&trigger, "Enter", true).default_prevented());
    assert!(!menu.matches(":popover-open").unwrap());
    trigger.click();
    assert!(menu.matches(":popover-open").unwrap());
    let checkbox = element(&mount, CHECKBOX);
    assert_eq!(
        document().active_element().unwrap(),
        Element::from(checkbox.clone())
    );
    assert!(keydown(&checkbox, "Enter", true).default_prevented());
    assert_eq!(
        checkbox.get_attribute("aria-checked").as_deref(),
        Some("false")
    );

    assert!(keydown(&checkbox, " ", false).default_prevented());
    assert!(keydown(&checkbox, " ", true).default_prevented());
    assert_eq!(
        checkbox.get_attribute("aria-checked").as_deref(),
        Some("true")
    );
    assert!(keydown(&checkbox, "ArrowDown", true).default_prevented());
    assert_eq!(
        document().active_element().unwrap(),
        Element::from(element(&mount, ITEM))
    );
    drop(mount);
    host.remove();
}
