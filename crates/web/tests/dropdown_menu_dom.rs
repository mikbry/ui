#![cfg(target_arch = "wasm32")]

use mikui_core::components::{DropdownMenu, MenuEntry};
use mikui_runtime::NodeKind;
use mikui_web::prelude::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::{Element, Event, HtmlElement, KeyboardEvent, KeyboardEventInit};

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
fn fixed_popup_preserves_focus_and_dismissal_without_the_popover_api() {
    let (host, app) = host_app();
    let mount = app
        .child(DropdownMenu::new(Button::new("Options")).entries([MenuEntry::new("Save")]))
        .mount()
        .unwrap();
    let trigger = element(&mount, TRIGGER);
    let menu = element(&mount, MENU);
    // Shadow the platform method on this one instance only.
    assert!(js_sys::Reflect::set(
        menu.as_ref(),
        &"showPopover".into(),
        &wasm_bindgen::JsValue::UNDEFINED
    )
    .unwrap());
    for _ in 0..2 {
        trigger.click();
        assert!(menu.has_attribute("open"));
        assert!(!menu.has_attribute("popover"));
        assert!(menu.get_bounding_client_rect().height() > 0.);
        let item = element(&mount, ITEM);
        assert_eq!(
            document().active_element().unwrap(),
            Element::from(item.clone())
        );
        keydown(&item, "Escape", false);
        assert!(!menu.has_attribute("open"));
        assert_eq!(
            document().active_element().unwrap(),
            Element::from(trigger.clone())
        );
    }
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn fixed_submenu_click_and_enter_run_the_selected_action_exactly_once() {
    use mikui_core::components::{Menubar, MenubarPanel};
    let (host, app) = host_app();
    let style = document().create_element("style").unwrap();
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    document().head().unwrap().append_child(&style).unwrap();
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let mount = app
        .child(
            Menubar::new("Commands").dropdown(MenubarPanel::new("File").entries([
                MenuEntry::new("Share").submenu([
                    MenuEntry::new("Email link").on_select(move || count.set(count.get() + 1)),
                    MenuEntry::new("Messages"),
                ]),
            ])),
        )
        .mount()
        .unwrap();
    let trigger = element(&mount, "[data-slot=menubar-trigger]");
    let panel = element(&mount, "[data-slot=menubar-content]");
    let branch = element(&mount, "[data-slot=menubar-sub-trigger]");
    let submenu = element(&mount, "[data-slot=menubar-sub-content]");
    let action = element(&mount, "[aria-label='Email link']");
    for popup in [&panel, &submenu] {
        assert!(js_sys::Reflect::set(
            popup.as_ref(),
            &"showPopover".into(),
            &wasm_bindgen::JsValue::UNDEFINED
        )
        .unwrap());
    }
    for expected in [1, 2] {
        keydown(&trigger, "ArrowDown", false);
        keydown(&branch, "ArrowRight", false);
        assert!(panel.has_attribute("open") && submenu.has_attribute("open"));
        assert_eq!(
            document().active_element().unwrap(),
            Element::from(action.clone())
        );
        assert_eq!(calls.get(), expected - 1);
        if expected == 1 {
            action.click();
        } else {
            assert!(keydown(&action, "Enter", false).default_prevented());
        }
        assert_eq!(calls.get(), expected);
        assert!(!panel.has_attribute("open") && !submenu.has_attribute("open"));
        assert_eq!(
            document().active_element().unwrap(),
            Element::from(trigger.clone())
        );
    }
    drop(mount);
    style.remove();
    host.remove();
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

#[wasm_bindgen_test]
fn clipping_a_submenu_anchor_dismisses_only_its_branch_and_restores_visible_focus() {
    let (host, app) = host_app();
    let style = document().create_element("style").unwrap();
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    document().head().unwrap().append_child(&style).unwrap();
    let calls = Rc::new(Cell::new(0));
    let action = calls.clone();
    let entries = [MenuEntry::new("Recent").submenu([
        MenuEntry::new("Open recent file").on_select(move || action.set(action.get() + 1))
    ])]
    .into_iter()
    .chain((1..80).map(|row| MenuEntry::new(format!("Item {row}"))));
    let mount = app
        .child(DropdownMenu::new(Button::new("Options")).entries(entries))
        .mount()
        .unwrap();
    let trigger = element(&mount, TRIGGER);
    let menu = element(&mount, MENU);
    let branch = element(&mount, "[data-slot=dropdown-menu-sub-trigger]");
    let submenu = element(&mount, "[data-slot=dropdown-menu-sub-content]");
    let child = element(&mount, "[aria-label='Open recent file']");
    let scroller: HtmlElement = branch
        .closest(".scroll-area")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    trigger.click();
    assert!(scroller.scroll_height() > scroller.client_height());

    for deliver_scroll in [false, true] {
        scroller.set_scroll_top(0);
        branch.click();
        assert!(submenu.matches(":popover-open").unwrap());
        assert_eq!(
            document().active_element().unwrap(),
            Element::from(child.clone())
        );
        scroller.set_scroll_top(scroller.scroll_height());
        assert!(
            branch.get_bounding_client_rect().bottom() < scroller.get_bounding_client_rect().top()
        );
        if deliver_scroll {
            scroller
                .dispatch_event(&Event::new("scroll").unwrap())
                .unwrap();
        } else {
            keydown(&child, "Enter", false);
        }
        assert!(!submenu.matches(":popover-open").unwrap());
        assert!(menu.matches(":popover-open").unwrap());
        let focused = document().active_element().unwrap();
        assert!(menu.contains(Some(&focused)));
        assert_eq!(focused.get_attribute("role").as_deref(), Some("menuitem"));
        assert!(
            focused.get_bounding_client_rect().bottom() > scroller.get_bounding_client_rect().top()
        );
        assert!(
            branch.get_bounding_client_rect().bottom() < scroller.get_bounding_client_rect().top()
        );
        assert_eq!(calls.get(), 0);
    }
    let focused = document().active_element().unwrap().dyn_into().unwrap();
    assert!(keydown(&focused, "Enter", false).default_prevented());
    assert!(!menu.matches(":popover-open").unwrap());
    drop(mount);
    style.remove();
    host.remove();
}

#[wasm_bindgen_test]
fn tab_dismisses_a_menu_whose_only_item_is_disabled() {
    let (host, app) = host_app();
    let mount = app
        .child(
            DropdownMenu::new(Button::new("Options"))
                .entries([MenuEntry::new("Unavailable").disabled(true)]),
        )
        .mount()
        .unwrap();
    let trigger = element(&mount, TRIGGER);
    let menu = element(&mount, MENU);
    for shift in [false, true] {
        trigger.click();
        assert!(menu.matches(":popover-open").unwrap());
        assert_eq!(
            document().active_element().unwrap(),
            Element::from(menu.clone())
        );
        let init = KeyboardEventInit::new();
        init.set_key("Tab");
        init.set_shift_key(shift);
        init.set_bubbles(true);
        init.set_cancelable(true);
        let event = KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init).unwrap();
        menu.dispatch_event(&event).unwrap();
        assert!(!event.default_prevented());
        assert!(!menu.matches(":popover-open").unwrap());
        assert_eq!(
            document().active_element().unwrap(),
            Element::from(trigger.clone())
        );
    }
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn scrolling_a_menu_keeps_focus_available_for_navigation() {
    let (host, app) = host_app();
    let style = document().create_element("style").unwrap();
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    document().head().unwrap().append_child(&style).unwrap();
    let mount = app
        .child(
            DropdownMenu::new(Button::new("Options"))
                .entries((0..80).map(|row| MenuEntry::new(format!("Item {row}")))),
        )
        .mount()
        .unwrap();
    let trigger = element(&mount, TRIGGER);
    let menu = element(&mount, MENU);
    let first = element(&mount, "[aria-label='Item 0']");
    let last = element(&mount, "[aria-label='Item 79']");
    let scroller = element(&mount, "[data-slot=dropdown-menu-content] .scroll-area");
    trigger.click();
    assert_eq!(
        document().active_element().unwrap(),
        Element::from(first.clone())
    );

    scroller.set_scroll_top(scroller.scroll_height());
    assert!(first.get_bounding_client_rect().bottom() < scroller.get_bounding_client_rect().top());
    // Keydown can reach the old focused element before the browser delivers scroll.
    assert!(keydown(&first, "ArrowDown", false).default_prevented());
    let focused = document().active_element().unwrap();
    assert_ne!(focused, Element::from(first.clone()));
    assert!(menu.contains(Some(&focused)));
    assert!(keydown(&focused.dyn_into().unwrap(), "End", false).default_prevented());
    assert_eq!(
        document().active_element().unwrap(),
        Element::from(last.clone())
    );

    scroller.set_scroll_top(0);
    scroller
        .dispatch_event(&Event::new("scroll").unwrap())
        .unwrap();
    assert_eq!(
        document().active_element().unwrap(),
        Element::from(first.clone())
    );
    assert!(keydown(&first, "Escape", false).default_prevented());
    assert!(!menu.matches(":popover-open").unwrap());
    assert_eq!(document().active_element().unwrap(), Element::from(trigger));
    drop(mount);
    style.remove();
    host.remove();
}
