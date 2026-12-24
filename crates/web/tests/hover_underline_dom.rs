#![cfg(target_arch = "wasm32")]
//! The shared hover underline on the DOM: attributes, variables and the one
//! rule of `styles.css` that reads them.
//!
//! A script cannot give an element `:hover`, so the page's copy of the
//! stylesheet matches an attribute in its place.
//!
//! `wasm-pack test --headless --chrome crates/web`.

use mikui_core::components::{Accordion, AccordionItem, Collapsible, Mikui as CoreMikui, Text};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn decoration(element: &web_sys::Element) -> [String; 3] {
    let style = web_sys::window()
        .unwrap()
        .get_computed_style(element)
        .unwrap()
        .unwrap();
    [
        "text-decoration-line",
        "text-decoration-thickness",
        "text-underline-offset",
    ]
    .map(|name| style.get_property_value(name).unwrap())
}

#[wasm_bindgen_test]
fn disclosure_triggers_underline_on_hover_unless_disabled() {
    let app = CoreMikui::new()
        .child(
            Accordion::new()
                .item(AccordionItem::new("Enabled").child(Text::new("Panel")))
                .item(AccordionItem::new("Disabled").disabled(true)),
        )
        .child(Collapsible::new("Show more").text_preview("A long answer", 4, "Show less"));
    let (tree, _) = app.into_parts();
    let tree = Rc::new(RefCell::new(tree));
    let doc = document();
    let wrapper = render_tree(
        &tree.borrow(),
        &doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &tree,
    )
    .expect("render_tree");
    let style = doc.create_element("style").unwrap();
    style.set_text_content(Some(
        &include_str!("../styles.css").replace(":hover", "[data-test-hover]"),
    ));
    let body = doc.body().unwrap();
    body.append_child(&style).unwrap();
    body.append_child(&wrapper).unwrap();

    let found = wrapper
        .query_selector_all("[data-mikui-hover-underline]")
        .unwrap();
    let triggers: Vec<web_sys::Element> = (0..found.length())
        .map(|i| found.item(i).unwrap().dyn_into().unwrap())
        .collect();
    assert_eq!(triggers.len(), 3, "both accordion triggers and the preview");
    let lines = |hover: bool| -> Vec<[String; 3]> {
        triggers
            .iter()
            .map(|trigger| {
                if hover {
                    trigger.set_attribute("data-test-hover", "").unwrap();
                } else {
                    trigger.remove_attribute("data-test-hover").unwrap();
                }
                decoration(trigger)
            })
            .collect()
    };
    for line in lines(false) {
        assert_eq!(line[0], "none");
    }
    let hovered = lines(true);
    assert_eq!(hovered[0], ["underline", "auto", "auto"]);
    assert_eq!(hovered[1][0], "none", "disabled");
    assert_eq!(hovered[2], ["underline", "auto", "4px"]);

    // Opening a panel updates the trigger in place.
    triggers[0]
        .clone()
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap()
        .click();
    assert_eq!(
        triggers[0].get_attribute("aria-expanded").as_deref(),
        Some("true")
    );
    assert_eq!(lines(true)[0], ["underline", "auto", "auto"]);

    wrapper.remove();
    style.remove();
}

/// A colour the button's own class sets is not overridden, and the shared one
/// has a value on a page that defines no token.
#[wasm_bindgen_test]
fn shared_button_colours_yield_to_the_class_and_have_a_fallback() {
    use mikui_core::components::code_block::CodeAction;
    use mikui_core::components::{Button, CodeBlock};
    use mikui_runtime::ButtonVariant;
    let action = |class: &str| {
        Button::new("Run")
            .variant(ButtonVariant::Ghost)
            .class(class)
    };
    let app = CoreMikui::new()
        .child(CodeBlock::new("a").action(CodeAction::Replay, action("")))
        .child(CodeBlock::new("b").action(CodeAction::Replay, action("text-red-500 hover:bg-card")))
        .child(
            CodeBlock::new("c").action(CodeAction::Replay, action("text-sm hover:text-red-500")),
        );
    let (tree, _) = app.into_parts();
    let tree = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &tree.borrow(),
        &document(),
        &WebRendererRegistry::with_defaults(),
        "",
        &tree,
    )
    .expect("render_tree");
    let buttons = wrapper.query_selector_all("button").unwrap();
    let found: Vec<[bool; 3]> = (0..buttons.length())
        .map(|i| {
            let button: web_sys::Element = buttons.item(i).unwrap().dyn_into().unwrap();
            if i == 0 {
                let style = button.get_attribute("style").unwrap();
                assert!(style.contains("var(--muted-foreground, oklch("), "{style}");
            }
            ["tone", "tone-hover", "tone-fill"]
                .map(|name| button.has_attribute(&format!("data-mikui-{name}")))
        })
        .collect();
    assert_eq!(
        found,
        [[true; 3], [false; 3], [true, false, true]],
        "tone, tone on hover, fill on hover"
    );
}
