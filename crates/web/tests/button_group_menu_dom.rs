#![cfg(target_arch = "wasm32")]

use mikui_core::components::{ButtonGroupOrientation, ButtonSize, DropdownMenu, MenuEntry};
use mikui_web::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlElement, KeyboardEvent, KeyboardEventInit};

wasm_bindgen_test_configure!(run_in_browser);

struct Page(Element, Element, DomMount);

impl Page {
    fn new(group: ButtonGroup) -> Self {
        let style = document().create_element("style").unwrap();
        style.set_text_content(Some(&format!(
            "{}*{{transition:none!important}}.h-12{{height:3rem}}",
            mikui_web::DEFAULT_COMPONENT_CSS
        )));
        document().head().unwrap().append_child(&style).unwrap();
        let host = document().create_element("div").unwrap();
        host.set_id("app");
        document().body().unwrap().append_child(&host).unwrap();
        let app = Mikui::new().unwrap();
        host.remove_attribute("id").unwrap();
        let mount = app.child(group).mount().unwrap();
        Self(host, style, mount)
    }

    fn all(&self, selector: &str) -> Vec<HtmlElement> {
        let found = self.2.root().query_selector_all(selector).unwrap();
        (0..found.length())
            .map(|i| found.get(i).unwrap().dyn_into().unwrap())
            .collect()
    }

    fn get(&self, selector: &str) -> HtmlElement {
        self.all(selector).remove(0)
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.0.remove();
        self.1.remove();
    }
}

const PROPERTIES: [&str; 12] = [
    "border-top-left-radius",
    "border-top-right-radius",
    "border-bottom-right-radius",
    "border-bottom-left-radius",
    "border-top-width",
    "border-right-width",
    "border-bottom-width",
    "border-left-width",
    "width",
    "height",
    "position",
    "z-index",
];

fn drawn(element: &Element) -> Vec<String> {
    let style = web_sys::window()
        .unwrap()
        .get_computed_style(element)
        .unwrap()
        .unwrap();
    PROPERTIES
        .iter()
        .map(|name| format!("{name}: {}", style.get_property_value(name).unwrap()))
        .collect()
}

fn group(vertical: bool, size: Option<ButtonSize>, at: usize, menu: bool) -> ButtonGroup {
    let orientation = if vertical {
        ButtonGroupOrientation::Vertical
    } else {
        ButtonGroupOrientation::Horizontal
    };
    (0..3).fold(ButtonGroup::new().orientation(orientation), |group, i| {
        let label = if i == at { "Go" } else { "A longer label" };
        let mut button = Button::new(label).variant(ButtonVariant::Outline);
        if let Some(size) = size {
            button = button.size(size);
        } else if i != at {
            button = button.class("h-12");
        }
        if menu && i == at {
            group.child(DropdownMenu::new(button).entries([MenuEntry::new("Save")]))
        } else {
            group.child(button.on_press(|| {}))
        }
    })
}

#[wasm_bindgen_test]
fn a_menus_trigger_is_joined_as_a_button_in_every_place() {
    for vertical in [false, true] {
        for size in [None, Some(ButtonSize::Default), Some(ButtonSize::Icon)] {
            for at in 0..3 {
                for direction in ["ltr", "rtl"] {
                    let read = |menu| {
                        let page = Page::new(group(vertical, size, at, menu));
                        page.0.set_attribute("dir", direction).unwrap();
                        let member = page.all("button.btn").remove(at);
                        let rest = drawn(&member);
                        member.focus().unwrap();
                        (rest, drawn(&member))
                    };
                    assert_eq!(
                        read(true),
                        read(false),
                        "vertical={vertical} size={size:?} at={at} {direction}"
                    );
                    if !vertical && size.is_none() {
                        assert_eq!(read(true).0[9], "height: 48px");
                    }
                }
            }
        }
    }
}

fn key(element: &Element, key: &str) {
    let init = KeyboardEventInit::new();
    init.set_key(key);
    init.set_bubbles(true);
    init.set_cancelable(true);
    let event = KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init).unwrap();
    element.dispatch_event(&event).unwrap();
}

fn focused() -> HtmlElement {
    document().active_element().unwrap().dyn_into().unwrap()
}

#[wasm_bindgen_test]
fn a_grouped_menu_opens_keeps_its_choice_and_returns_the_focus() {
    let choice = |label: &str, checked| MenuEntry::new(label).radio("label", checked);
    let menu = DropdownMenu::new(Button::new("More").size(ButtonSize::Default))
        .entries([MenuEntry::new("Label As...")
            .submenu([choice("Personal", true), choice("Work", false)])]);
    let page = Page::new(
        ButtonGroup::new()
            .child(Button::new("Snooze").size(ButtonSize::Default))
            .child(menu),
    );
    let trigger = page.get("[data-slot=dropdown-menu-trigger]");
    let panel = page.get("[data-slot=dropdown-menu-content]");
    let open = || panel.matches(":popover-open").unwrap();

    trigger.click();
    assert!(open());
    let radios = page.all("[role=menuitemradio]");
    assert_eq!(
        radios[0].get_attribute("aria-checked").as_deref(),
        Some("true")
    );
    key(&focused(), "ArrowRight");
    radios[1].click();
    // The first Escape leaves the submenu, the second the menu.
    key(&focused(), "Escape");
    assert!(open());
    key(&focused(), "Escape");
    assert!(!open());
    assert_eq!(focused(), trigger);

    key(&trigger, "ArrowDown");
    assert!(open());
    assert_eq!(
        radios[0].get_attribute("aria-checked").as_deref(),
        Some("false")
    );
    assert_eq!(
        radios[1].get_attribute("aria-checked").as_deref(),
        Some("true")
    );
    key(&focused(), "Escape");
    assert!(!open());
    assert_eq!(focused(), trigger);
}

#[wasm_bindgen_test]
fn a_button_in_a_menus_panel_has_no_shape_of_the_group() {
    let small = || Button::new("Go").size(ButtonSize::Xs);
    let page = Page::new(
        ButtonGroup::new().child(DropdownMenu::new(small()).entries([MenuEntry::new("Save")])),
    );
    // A menu takes no Button as content, so one is put into its panel here.
    let outside = document().create_element("button").unwrap();
    outside.set_class_name("btn btn-outline");
    outside.set_attribute("data-size", "xs").unwrap();
    page.2.root().append_child(&outside).unwrap();
    let inside: Element = outside.clone_node_with_deep(true).unwrap().unchecked_into();
    page.get("[data-slot=dropdown-menu-content]")
        .append_child(&inside)
        .unwrap();
    assert_eq!(drawn(&inside)[..4], drawn(&outside)[..4]);
}
