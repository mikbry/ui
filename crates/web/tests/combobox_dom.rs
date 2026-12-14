#![cfg(target_arch = "wasm32")]

use std::{cell::RefCell, rc::Rc};

use mikui_core::components::{Combobox, Mikui};
use mikui_web::render::{dispose_windowed_collections, render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::{Element, Event, HtmlElement, HtmlInputElement, KeyboardEvent, KeyboardEventInit};

wasm_bindgen_test_configure!(run_in_browser);

fn mount(app: Mikui) -> Element {
    let (tree, _) = app.into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let doc = document();
    let root = render_tree(
        &owner.borrow(),
        &doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    doc.body().unwrap().append_child(&root).unwrap();
    root
}

fn find(root: &Element, selector: &str) -> Element {
    root.query_selector(selector).unwrap().unwrap()
}

fn input(root: &Element, label: &str) -> HtmlInputElement {
    find(root, &format!("input[aria-label='{label}']"))
        .dyn_into()
        .unwrap()
}

fn set_query(input: &HtmlInputElement, query: &str) {
    input.set_value(query);
    input.dispatch_event(&Event::new("input").unwrap()).unwrap();
}

fn key(input: &HtmlInputElement, key: &str) -> bool {
    let init = KeyboardEventInit::new();
    init.set_key(key);
    init.set_bubbles(true);
    init.set_cancelable(true);
    let event = KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init).unwrap();
    !input.dispatch_event(&event).unwrap()
}

fn active(input: &HtmlInputElement) -> Option<String> {
    let id = input.get_attribute("aria-activedescendant")?;
    let option = document().get_element_by_id(&id).unwrap();
    assert!(!option.has_attribute("hidden"));
    let list_id = input.get_attribute("aria-controls").unwrap();
    assert_eq!(option.parent_element().unwrap().id(), list_id);
    option.text_content()
}

fn assert_focused(input: &HtmlInputElement) {
    assert_eq!(document().active_element().as_ref(), Some(input.as_ref()));
}

fn assert_closed(input: &HtmlInputElement) {
    assert_eq!(
        input.get_attribute("aria-expanded").as_deref(),
        Some("false")
    );
    assert_eq!(active(input), None);
    let list = document()
        .get_element_by_id(&input.get_attribute("aria-controls").unwrap())
        .unwrap();
    assert!(list.parent_element().unwrap().has_attribute("hidden"));
}

fn dispose(root: Element) {
    dispose_windowed_collections(&root);
    root.remove();
}

#[wasm_bindgen_test]
fn keyboard_navigation_and_native_input_keep_focus_and_commit_by_original_index() {
    let hits = Rc::new(RefCell::new(Vec::new()));
    let selections = Rc::clone(&hits);
    let root = mount(
        Mikui::new().child(
            Combobox::new("Fruit")
                .item("Apple")
                .item_disabled("Apricot")
                .item("Red Pear")
                .item("Banana")
                .value(3)
                .on_select(move |i| selections.borrow_mut().push(i)),
        ),
    );
    let input = input(&root, "Fruit");
    let list_id = input.get_attribute("aria-controls").unwrap();
    let list = document().get_element_by_id(&list_id).unwrap();
    assert_eq!(list.get_attribute("role").as_deref(), Some("listbox"));
    assert_eq!(input.get_attribute("role").as_deref(), Some("combobox"));
    assert_eq!(
        input.get_attribute("aria-autocomplete").as_deref(),
        Some("list")
    );
    assert_eq!(input.value(), "Banana");
    assert_closed(&input);
    input.focus().unwrap();

    assert!(key(&input, "ArrowDown"));
    assert_eq!(active(&input).as_deref(), Some("Banana"));
    set_query(&input, "A");
    input.set_selection_range(0, 0).unwrap();
    assert_eq!(active(&input).as_deref(), Some("Apple"));
    assert_eq!(input.selection_start().unwrap(), Some(0));
    assert!(key(&input, "ArrowDown"));
    assert_eq!(active(&input).as_deref(), Some("Red Pear"));
    assert!(key(&input, "ArrowUp"));
    assert_eq!(active(&input).as_deref(), Some("Apple"));
    assert!(key(&input, "ArrowUp"));
    assert_eq!(active(&input).as_deref(), Some("Banana"));

    assert!(!key(&input, " "));
    set_query(&input, "d P");
    assert_eq!(active(&input).as_deref(), Some("Red Pear"));
    assert!(find(&list, "[aria-selected='true']").has_attribute("hidden"));
    assert!(hits.borrow().is_empty());
    assert!(key(&input, "Enter"));
    assert_eq!(*hits.borrow(), [2]);
    assert_eq!(input.value(), "Red Pear");
    assert_eq!(
        find(&list, "[aria-selected='true']")
            .text_content()
            .as_deref(),
        Some("Red Pear")
    );
    assert_closed(&input);
    assert_focused(&input);
    assert!(!key(&input, "Enter"));
    assert_eq!(*hits.borrow(), [2]);
    dispose(root);
}

#[wasm_bindgen_test]
fn escape_blur_outside_pointer_and_option_click_have_distinct_effects() {
    let hits = Rc::new(RefCell::new(Vec::new()));
    let selections = Rc::clone(&hits);
    let root = mount(
        Mikui::new()
            .child(
                Combobox::new("Fruit")
                    .item("Apple")
                    .item_disabled("Apricot")
                    .item("Banana")
                    .value(0)
                    .empty_message("No fruit")
                    .on_select(move |i| selections.borrow_mut().push(i)),
            )
            .child(mikui_core::components::Button::new("Next control")),
    );
    let input = input(&root, "Fruit");
    let next: HtmlElement = find(&root, "button").dyn_into().unwrap();
    input.focus().unwrap();
    input.click();
    set_query(&input, "Apr");
    assert_eq!(active(&input), None);
    assert!(!find(&root, "[aria-disabled='true']").has_attribute("hidden"));
    assert!(key(&input, "Enter"));
    assert_eq!(
        input.get_attribute("aria-expanded").as_deref(),
        Some("true")
    );

    set_query(&input, "missing");
    let status = find(&root, "[role='status']");
    assert!(!status.has_attribute("hidden"));
    assert_eq!(status.text_content().as_deref(), Some("No fruit"));
    assert_eq!(active(&input), None);
    assert!(key(&input, "Escape"));
    assert_closed(&input);
    assert_focused(&input);
    assert_eq!(input.value(), "Apple");
    input.click();
    assert_eq!(input.value(), "missing");
    assert!(!key(&input, "Tab"));
    next.focus().unwrap();
    assert_closed(&input);
    assert_eq!(document().active_element().as_ref(), Some(next.as_ref()));

    input.focus().unwrap();
    input.click();
    let outside = web_sys::MouseEventInit::new();
    outside.set_bubbles(true);
    next.dispatch_event(
        &web_sys::MouseEvent::new_with_mouse_event_init_dict("pointerdown", &outside).unwrap(),
    )
    .unwrap();
    assert_closed(&input);
    assert_focused(&input);
    assert!(hits.borrow().is_empty());

    set_query(&input, "ap");
    let disabled: HtmlElement = find(&root, "[aria-disabled='true']").dyn_into().unwrap();
    disabled.click();
    assert!(hits.borrow().is_empty());
    set_query(&input, "an");
    let banana = document()
        .get_element_by_id(&input.get_attribute("aria-activedescendant").unwrap())
        .unwrap();
    banana.unchecked_ref::<HtmlElement>().click();
    assert_eq!(input.value(), "Banana");
    assert_eq!(*hits.borrow(), [2]);
    assert_closed(&input);
    assert_focused(&input);
    dispose(root);
}

#[wasm_bindgen_test]
fn separate_mounts_have_unique_aria_ids_and_disabled_inputs_stay_closed() {
    let first = mount(Mikui::new().child(Combobox::new("First").item("One")));
    let second = mount(Mikui::new().child(Combobox::new("Second").disabled(true).item("Two")));
    let one = input(&first, "First");
    let two = input(&second, "Second");
    assert_ne!(
        one.get_attribute("aria-controls"),
        two.get_attribute("aria-controls")
    );
    one.focus().unwrap();
    one.click();
    assert_eq!(active(&one).as_deref(), Some("One"));
    assert!(two.disabled());
    two.click();
    assert!(!key(&two, "ArrowDown"));
    assert_closed(&two);
    dispose(first);
    dispose(second);
}

#[wasm_bindgen_test]
fn inside_pointer_events_survive_closed_shadow_retargeting() {
    let doc = document();
    let host = doc.create_element("div").unwrap();
    doc.body().unwrap().append_child(&host).unwrap();
    let shadow = host
        .attach_shadow(&web_sys::ShadowRootInit::new(
            web_sys::ShadowRootMode::Closed,
        ))
        .unwrap();
    let root = mount(Mikui::new().child(Combobox::new("Inside").item("One")));
    shadow.append_child(&root).unwrap();

    let input = input(&root, "Inside");
    input.focus().unwrap();
    input.click();
    let option: HtmlElement = find(&root, "[role='option']").dyn_into().unwrap();
    let pointer = web_sys::MouseEventInit::new();
    pointer.set_bubbles(true);
    pointer.set_composed(true);
    let press =
        web_sys::MouseEvent::new_with_mouse_event_init_dict("pointerdown", &pointer).unwrap();
    option.dispatch_event(&press).unwrap();
    assert_eq!(
        input.get_attribute("aria-expanded").as_deref(),
        Some("true")
    );
    option.click();
    assert_eq!(input.value(), "One");
    assert_eq!(shadow.active_element().as_ref(), Some(input.as_ref()));
    dispose(root);
    host.remove();
}
