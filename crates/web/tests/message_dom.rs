#![cfg(target_arch = "wasm32")]

use mikui_core::components::{Attachment, Bubble, BubbleGroup, Button, Message, MessageAlign};
use mikui_web::prelude::{document, Mikui};
use std::{cell::Cell, rc::Rc};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};
use web_sys::HtmlElement;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn outgoing_row_keeps_reading_order_group_alignment_and_file_hit_targets() {
    let doc = document();
    let host = doc.create_element("div").unwrap();
    host.set_id("app");
    let style = doc.create_element("style").unwrap();
    // Emulate the caller's responsive utility stylesheet.
    let css = [
        mikui_web::DEFAULT_COMPONENT_CSS,
        r"@media (min-width:640px) { .sm\:w-64 { width:256px } }",
    ]
    .join("\n");
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    let body = doc.body().unwrap();
    body.append_child(&style).unwrap();
    body.append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let presses = Rc::new(Cell::new(0));
    let opened = presses.clone();
    let saved = presses.clone();
    let mount = app
        .child(
            Message::new()
                .inline()
                .align(MessageAlign::End)
                .avatar("AB")
                .class("sm:w-64")
                .child(BubbleGroup::new().child(Bubble::message("Hi")))
                .child(
                    Attachment::file("report.pdf")
                        .on_open(move || opened.set(opened.get() + 1))
                        .action(Button::new("Save").on_press(move || saved.set(saved.get() + 10))),
                ),
        )
        .child(
            Message::new()
                .inline()
                .align(MessageAlign::End)
                .avatar("AB")
                .class("flex-col")
                .child(Bubble::message("Stacked")),
        )
        .mount()
        .unwrap();
    let part = |name| -> HtmlElement {
        mount
            .root()
            .query_selector(&format!("[data-slot={name}]"))
            .unwrap()
            .unwrap()
            .dyn_into()
            .unwrap()
    };
    let row = part("message");
    row.parent_element()
        .unwrap()
        .set_attribute(
            "style",
            "display:flex;flex-direction:column;align-items:center;width:320px",
        )
        .unwrap();
    // With no matching breakpoint utility, the bundled stylesheet must supply full width.
    assert_eq!(row.get_bounding_client_rect().width(), 320.);
    let column = mount
        .root()
        .query_selector("[data-slot=message].flex-col")
        .unwrap()
        .unwrap();
    let top = column
        .query_selector("[data-slot=message-avatar]")
        .unwrap()
        .unwrap();
    let bottom = column
        .query_selector("[data-slot=message-content]")
        .unwrap()
        .unwrap();
    assert!(top.get_bounding_client_rect().bottom() <= bottom.get_bounding_client_rect().top());
    style.set_text_content(Some(&css));
    if web_sys::window()
        .unwrap()
        .inner_width()
        .unwrap()
        .as_f64()
        .unwrap()
        >= 640.
    {
        assert_eq!(row.get_bounding_client_rect().width(), 256.);
    }
    assert_ne!(row.style().get_property_value("width").unwrap(), "100%");
    assert!(row
        .first_element_child()
        .unwrap()
        .contains(Some(&part("message-avatar"))));
    let rect = |name| part(name).get_bounding_client_rect();
    for dir in ["ltr", "rtl"] {
        row.set_attribute("dir", dir).unwrap();
        let content = rect("message-content");
        let bubble = rect("bubble");
        let avatar = rect("message-avatar");
        if dir == "ltr" {
            assert!(avatar.left() >= content.right());
            assert!((bubble.right() - content.right()).abs() < 1.);
        } else {
            assert!(avatar.right() <= content.left());
            assert!((bubble.left() - content.left()).abs() < 1.);
        }
        for (target, increment) in [("attachment-title", 1), ("attachment-action", 10)] {
            let at = rect(target);
            assert!(at.width() > 0. && at.height() > 0.);
            let hit: HtmlElement = doc
                .element_from_point(
                    (at.left() + at.width() / 2.) as f32,
                    (at.top() + at.height() / 2.) as f32,
                )
                .unwrap()
                .dyn_into()
                .unwrap();
            let before = presses.get();
            hit.click();
            assert_eq!(presses.get(), before + increment, "{dir} {target}");
        }
    }
    host.remove();
    style.remove();
}
