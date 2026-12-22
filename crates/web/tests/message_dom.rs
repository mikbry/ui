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

#[wasm_bindgen_test]
async fn reverse_row_tracks_responsive_direction_and_width_in_its_own_viewport() {
    use mikui_web::render::{render_tree, WebRendererRegistry};
    use std::cell::RefCell;
    use wasm_bindgen_futures::JsFuture;
    let host = document();
    let frame = host
        .create_element("iframe")
        .unwrap()
        .unchecked_into::<web_sys::HtmlIFrameElement>();
    frame.set_width("320");
    host.body().unwrap().append_child(&frame).unwrap();
    let doc = frame.content_document().unwrap();
    let body = doc.body().unwrap();
    let style = doc.create_element("style").unwrap();
    style.set_text_content(Some(&[mikui_web::DEFAULT_COMPONENT_CSS,
        r"@media (min-width:640px) { .sm\:w-64 { width:256px } .sm\:flex-row { flex-direction:row } }",
        r".legacy.flex-col { flex-direction:column } @media (min-width:1024px) { .legacy.lg\:flex-row-reverse { flex-direction:row-reverse } }",
        r"@media (min-width:768px) { .md\:flex-col { flex-direction:column } }",
    ].join("\n")));
    body.append_child(&style).unwrap();
    let app = mikui_core::components::Mikui::new()
        .child(
            Message::new()
                .inline()
                .align(MessageAlign::End)
                .avatar("AB")
                .class("flex-col sm:flex-row md:flex-col sm:w-64")
                .child(Bubble::message("Hello")),
        )
        .child(
            Message::new()
                .align(MessageAlign::End)
                .class("legacy flex-col lg:flex-row-reverse")
                .child(Bubble::new("Styled by host")),
        );
    let (tree, _) = app.into_parts();
    let tree = Rc::new(RefCell::new(tree));
    let root = render_tree(
        &tree.borrow(),
        &doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &tree,
    )
    .unwrap();
    body.append_child(&root).unwrap();
    let row = root
        .query_selector("[data-slot=message]")
        .unwrap()
        .unwrap()
        .unchecked_into::<HtmlElement>();
    row.parent_element()
        .unwrap()
        .set_attribute(
            "style",
            "display:flex;flex-direction:column;align-items:center;width:320px",
        )
        .unwrap();
    let legacy = root.query_selector(".legacy").unwrap().unwrap();
    let window = frame.content_window().unwrap();
    for (width, expected, direction) in [
        (320, 320., "column"),
        (700, 256., "row-reverse"),
        (840, 256., "column"),
        (1024, 256., "column"),
        (640, 256., "row-reverse"),
        (480, 320., "column"),
    ] {
        frame.set_width(&width.to_string());
        for _ in 0..2 {
            let frame_ready = js_sys::Promise::new(&mut |resolve, _| {
                web_sys::window()
                    .unwrap()
                    .request_animation_frame(&resolve)
                    .unwrap();
            });
            JsFuture::from(frame_ready).await.unwrap();
        }
        let computed = window.get_computed_style(&legacy).unwrap().unwrap();
        assert_eq!(
            computed.get_property_value("flex-direction").unwrap(),
            if width >= 1024 {
                "row-reverse"
            } else {
                "column"
            }
        );
        assert_eq!(
            row.get_bounding_client_rect().width(),
            expected,
            "at {width}"
        );
        assert_eq!(
            row.style().get_property_value("flex-direction").unwrap(),
            direction,
            "at {width}"
        );
    }
    mikui_web::render::dispose_windowed_collections(&root);
    frame.remove();
}
