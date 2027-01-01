//! A Card's computed padding, with the caller's utilities over the defaults.
#![cfg(target_arch = "wasm32")]

use mikui_core::components::{Card, CardContent, CardFooter, Mikui};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen_test::*;
use web_sys::wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement};

wasm_bindgen_test_configure!(run_in_browser);

/// The utilities the classes name, in Tailwind's order and, as an application's,
/// outside the library's layer.
const UTILITIES: &str = "
    .p-0 { padding: 0 } .p-3 { padding: 12px } .p-4 { padding: 16px }
    .p-6 { padding: 24px } .px-0 { padding-inline: 0 } .px-4 { padding-inline: 16px }
    .pt-0 { padding-top: 0 } .pt-4 { padding-top: 16px }
    .pb-0 { padding-bottom: 0 } .pb-4 { padding-bottom: 16px }
    .bg-card { background-color: rgb(1, 2, 3) }";

fn padding(wrapper: &Element, part: &str) -> String {
    let element = wrapper
        .query_selector(&format!("[data-slot={part}]"))
        .unwrap()
        .unwrap();
    let style = web_sys::window()
        .unwrap()
        .get_computed_style(&element)
        .unwrap()
        .unwrap();
    ["top", "right", "bottom", "left"]
        .map(|side| {
            style
                .get_property_value(&format!("padding-{side}"))
                .unwrap()
        })
        .join(" ")
}

/// The padding of the card, its content and its footer, before and after the
/// picker takes 32px.
fn measure(card: Card) -> [[String; 3]; 2] {
    let body = document().body().unwrap();
    let style = document().create_element("style").unwrap();
    style.set_text_content(Some(&format!(
        "{}{UTILITIES}",
        mikui_web::DEFAULT_COMPONENT_CSS
    )));
    body.append_child(&style).unwrap();
    let (tree, _) = Mikui::new().child(card.spacing_picker([4, 8])).into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = render_tree(&owner.borrow(), &document(), &registry, "", &owner).unwrap();
    body.append_child(&wrapper).unwrap();
    let read = || ["card", "card-content", "card-footer"].map(|part| padding(&wrapper, part));
    let before = read();
    let buttons = wrapper.query_selector_all("button").unwrap();
    let wide: HtmlElement = buttons.item(1).unwrap().dyn_into().unwrap();
    wide.click();
    let after = read();
    wrapper.remove();
    style.remove();
    [before, after]
}

fn card(card: &str, content: &str, footer: &str) -> Card {
    Card::new()
        .class(card)
        .content(CardContent::new().class(content))
        .footer(CardFooter::new().class(footer))
}

#[wasm_bindgen_test]
fn the_default_padding() {
    let [before, after] = measure(card("", "", ""));
    assert_eq!(
        before,
        [
            "16px 0px 0px 0px",
            "0px 16px 0px 16px",
            "16px 16px 16px 16px"
        ]
    );
    // The top follows the variable over the card's `pt-4`, as the reference's
    // follows its spacing.
    assert_eq!(
        after,
        [
            "32px 0px 0px 0px",
            "0px 32px 0px 32px",
            "32px 32px 32px 32px"
        ]
    );
}

#[wasm_bindgen_test]
fn the_callers_padding_stays_under_the_picker() {
    let none = "0px 0px 0px 0px";
    assert_eq!(measure(card("p-0", "p-0", "p-0")), [[none; 3]; 2]);
    let [before, after] = measure(card("p-6", "px-0", "p-3"));
    // The bottom above the footer stays flush.
    let own = ["24px 24px 0px 24px", none, "12px 12px 12px 12px"];
    assert_eq!([before, after], [own; 2]);
}

#[wasm_bindgen_test]
fn the_callers_background_replaces_the_footers_fill() {
    let body = document().body().unwrap();
    let style = document().create_element("style").unwrap();
    style.set_text_content(Some(&format!(
        "{}{UTILITIES}",
        mikui_web::DEFAULT_COMPONENT_CSS
    )));
    body.append_child(&style).unwrap();
    let fill = |class: &str| {
        let (tree, _) = Mikui::new().child(card("", "", class)).into_parts();
        let owner = Rc::new(RefCell::new(tree));
        let registry = WebRendererRegistry::with_defaults();
        let wrapper = render_tree(&owner.borrow(), &document(), &registry, "", &owner).unwrap();
        body.append_child(&wrapper).unwrap();
        let footer = wrapper
            .query_selector("[data-slot=card-footer]")
            .unwrap()
            .unwrap();
        let computed = web_sys::window()
            .unwrap()
            .get_computed_style(&footer)
            .unwrap()
            .unwrap();
        let color = computed.get_property_value("background-color").unwrap();
        wrapper.remove();
        color
    };
    assert_eq!(fill("bg-card"), "rgb(1, 2, 3)");
    assert_ne!(fill(""), "rgb(1, 2, 3)");
    style.remove();
}
