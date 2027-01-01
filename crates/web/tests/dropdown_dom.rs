#![cfg(target_arch = "wasm32")]

use mikui_core::headless::Dropdown;
use mikui_web::{
    dropdown::{DropdownItemVariant, WebDropdown, WebDropdownLayer},
    DEFAULT_COMPONENT_CSS,
};
use std::{cell::Cell, rc::Rc};
use wasm_bindgen::{prelude::wasm_bindgen, JsCast};
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};
use web_sys::{Document, Element, HtmlElement};

wasm_bindgen_test_configure!(run_in_browser);

fn document() -> Document {
    web_sys::window().unwrap().document().unwrap()
}

fn style(element: &Element, property: &str) -> String {
    web_sys::window()
        .unwrap()
        .get_computed_style(element)
        .unwrap()
        .unwrap()
        .get_property_value(property)
        .unwrap()
}

fn outline_button(document: &Document, label: &str) -> HtmlElement {
    let button: HtmlElement = document
        .create_element("button")
        .unwrap()
        .dyn_into()
        .unwrap();
    button.set_class_name("btn btn-outline");
    button.set_attribute("data-size", "default").unwrap();
    button.set_text_content(Some(label));
    button
}

#[wasm_bindgen_test]
fn destructive_variant_is_item_metadata_and_uses_production_styles() {
    let document = document();
    let host = document.create_element("div").unwrap();
    host.set_attribute(
        "style",
        "--destructive:rgb(120 40 60);--popover-foreground:rgb(12 18 24)",
    )
    .unwrap();
    let stylesheet = document.create_element("style").unwrap();
    stylesheet.set_text_content(Some(DEFAULT_COMPONENT_CSS));
    host.append_child(&stylesheet).unwrap();
    document.body().unwrap().append_child(&host).unwrap();
    let layer = WebDropdownLayer::new(&document).unwrap();
    let selection = Rc::new(Cell::new(None));
    let selected = Rc::clone(&selection);
    let menu = WebDropdown::new(
        &layer,
        "Actions",
        Dropdown::builder()
            .items(["Open", "Trash", "Help"])
            .on_select(move |index| selected.set(Some(index)))
            .build(),
    )
    .unwrap();
    host.append_child(&menu.element()).unwrap();
    let popup = menu
        .element()
        .query_selector("[data-slot=dropdown-content]")
        .unwrap()
        .unwrap();
    let open = popup.first_element_child().unwrap();
    let trash = open.next_element_sibling().unwrap();
    let help = trash.next_element_sibling().unwrap();

    menu.set_item_variant(1, DropdownItemVariant::Destructive)
        .unwrap();
    assert_eq!(trash.get_attribute("role").as_deref(), Some("menuitem"));
    assert_eq!(
        trash.get_attribute("data-variant").as_deref(),
        Some("destructive")
    );
    assert!(!open.has_attribute("data-variant"));
    assert!(!help.has_attribute("data-variant"));
    assert_eq!(style(&trash, "display"), "flex");
    assert_eq!(style(&trash, "color"), "rgb(120, 40, 60)");
    assert_eq!(style(&help, "color"), "rgb(12, 18, 24)");

    let trigger = menu.element().first_element_child().unwrap();
    trigger.unchecked_ref::<HtmlElement>().click();
    assert!(menu.is_open());
    trash.unchecked_ref::<HtmlElement>().click();
    assert_eq!(selection.get(), Some(1));
    assert!(!menu.is_open());

    menu.set_item_variant(1, DropdownItemVariant::Default)
        .unwrap();
    assert!(!trash.has_attribute("data-variant"));
    trigger.unchecked_ref::<HtmlElement>().click();
    assert_eq!(style(&trash, "color"), "rgb(12, 18, 24)");
    trigger.unchecked_ref::<HtmlElement>().click();
    assert!(menu
        .set_item_variant(3, DropdownItemVariant::Destructive)
        .is_err());
    drop(menu);
    host.remove();
}

#[wasm_bindgen_test]
async fn grouped_trigger_joins_the_correct_edges_in_ltr_rtl_and_vertical_groups() {
    let document = document();
    let host = document.create_element("div").unwrap();
    // A sized Button's look is scoped to a tree's root.
    host.set_attribute("data-mikui-root", "").unwrap();
    let stylesheet = document.create_element("style").unwrap();
    stylesheet.set_text_content(Some(DEFAULT_COMPONENT_CSS));
    host.append_child(&stylesheet).unwrap();
    document.body().unwrap().append_child(&host).unwrap();

    let group = document.create_element("div").unwrap();
    group.set_attribute("data-slot", "button-group").unwrap();
    group
        .set_attribute("data-orientation", "horizontal")
        .unwrap();
    host.append_child(&group).unwrap();
    let leading = outline_button(&document, "Snooze");
    group.append_child(&leading).unwrap();
    let trigger = outline_button(&document, "More Options");
    let layer = WebDropdownLayer::new(&document).unwrap();
    let menu = WebDropdown::with_trigger(
        &layer,
        trigger.clone(),
        Dropdown::builder().item("Archive").build(),
    )
    .unwrap();
    group.append_child(&menu.element()).unwrap();

    assert_eq!(style(&trigger, "border-top-left-radius"), "0px");
    assert_ne!(style(&trigger, "border-top-right-radius"), "0px");
    assert_eq!(style(&leading, "border-top-right-radius"), "0px");
    assert_eq!(style(&trigger, "border-left-width"), "0px");

    group.set_attribute("dir", "rtl").unwrap();
    ended(&group).await;
    assert_eq!(style(&trigger, "border-top-right-radius"), "0px");
    assert_ne!(style(&trigger, "border-top-left-radius"), "0px");
    assert_eq!(style(&leading, "border-top-left-radius"), "0px");
    assert_eq!(style(&trigger, "border-right-width"), "0px");

    group.set_attribute("data-orientation", "vertical").unwrap();
    ended(&group).await;
    assert_eq!(style(&trigger, "border-top-left-radius"), "0px");
    assert_ne!(style(&trigger, "border-bottom-left-radius"), "0px");
    assert_eq!(style(&leading, "border-bottom-left-radius"), "0px");
    assert_eq!(style(&trigger, "border-top-width"), "0px");
    assert_eq!(style(&trigger, "flex-grow"), "1");
    drop(menu);
    host.remove();
}

#[wasm_bindgen(inline_js = "export function ended(element) {
    return Promise.all(element.getAnimations({ subtree: true }).map(animation => animation.finished));
}")]
extern "C" {
    /// Waits for the transitions a change starts.
    async fn ended(element: &web_sys::Element);
}

async fn frames(count: usize) {
    for _ in 0..count {
        let painted = js_sys::Promise::new(&mut |done, _| {
            web_sys::window()
                .unwrap()
                .request_animation_frame(&done)
                .unwrap();
        });
        wasm_bindgen_futures::JsFuture::from(painted).await.unwrap();
    }
}

#[wasm_bindgen_test]
async fn a_cut_menu_keeps_its_place_when_scrolled_and_grows_again() {
    let document = document();
    let host = document.create_element("div").unwrap();
    let stylesheet = document.create_element("style").unwrap();
    stylesheet.set_text_content(Some(DEFAULT_COMPONENT_CSS));
    host.append_child(&stylesheet).unwrap();
    document.body().unwrap().append_child(&host).unwrap();
    let layer = WebDropdownLayer::new(&document).unwrap();
    let items: Vec<String> = (0..80).map(|at| format!("Item {at}")).collect();
    let menu = WebDropdown::new(&layer, "Long", Dropdown::builder().items(items).build()).unwrap();
    host.append_child(&menu.element()).unwrap();
    let popup: HtmlElement = menu
        .element()
        .query_selector("[data-slot=dropdown-content]")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    menu.element()
        .first_element_child()
        .unwrap()
        .unchecked_into::<HtmlElement>()
        .click();
    let limit = popup.style().get_property_value("max-height").unwrap();
    frames(3).await;
    assert!(popup.scroll_height() > popup.client_height() + 100);

    let events = Rc::new(Cell::new(0));
    let seen = Rc::clone(&events);
    let listener = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || {
        seen.set(seen.get() + 1);
    });
    popup
        .add_event_listener_with_callback("scroll", listener.as_ref().unchecked_ref())
        .unwrap();
    popup.set_scroll_top(50);
    frames(5).await;
    let early = events.get();
    frames(10).await;
    assert_eq!(popup.scroll_top(), 50);
    assert_eq!((early, events.get()), (1, 1), "scroll events");

    popup.style().set_property("max-height", "40px").unwrap();
    web_sys::window()
        .unwrap()
        .dispatch_event(&web_sys::Event::new("resize").unwrap())
        .unwrap();
    assert_eq!(
        popup.style().get_property_value("max-height").unwrap(),
        limit
    );

    drop(menu);
    host.remove();
}

/// Rows and borders of heights that are not whole leave no rounded-off cut.
#[wasm_bindgen_test]
fn a_menu_that_fits_grows_back_to_its_whole_height() {
    let document = document();
    let host = document.create_element("div").unwrap();
    let stylesheet = document.create_element("style").unwrap();
    host.append_child(&stylesheet).unwrap();
    document.body().unwrap().append_child(&host).unwrap();
    let layer = WebDropdownLayer::new(&document).unwrap();
    let model = Dropdown::builder().items(["One", "Two", "Three"]).build();
    let menu = WebDropdown::new(&layer, "Short", model).unwrap();
    host.append_child(&menu.element()).unwrap();
    let popup: HtmlElement = menu
        .element()
        .query_selector("[data-slot=dropdown-content]")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    let trigger: HtmlElement = menu
        .element()
        .first_element_child()
        .unwrap()
        .unchecked_into();
    for row in ["20.2px", "20.4px", "20.6px", "20.8px"] {
        stylesheet.set_text_content(Some(&format!(
            "{DEFAULT_COMPONENT_CSS} [data-slot=dropdown-content] {{ border: 1px solid; padding: 4.3px; }} \
             [data-slot=dropdown-content] > * {{ height: {row}; min-height: 0; padding-block: 0; }}"
        )));
        trigger.click();
        let whole = popup.get_bounding_client_rect().height();
        popup.style().set_property("max-height", "40px").unwrap();
        web_sys::window()
            .unwrap()
            .dispatch_event(&web_sys::Event::new("resize").unwrap())
            .unwrap();
        let grown = popup.get_bounding_client_rect().height();
        assert!((grown - whole).abs() < 0.05, "{row}: {grown}, not {whole}");
        assert_eq!(popup.scroll_height(), popup.client_height(), "{row}");
        trigger.click();
    }
    drop(menu);
    host.remove();
}
