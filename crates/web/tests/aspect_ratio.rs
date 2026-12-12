#![cfg(target_arch = "wasm32")]

use mikui_core::components::{AspectRatio, Button, Mikui, Text, View};
use mikui_web::render::{render_tree, WebRendererRegistry};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn ratio_tracks_parent_constraints_without_measuring_content_and_keeps_actions() {
    let doc = web_sys::window().unwrap().document().unwrap();
    for (w, h) in [(16, 9), (1, 1), (9, 16)] {
        let activated = Rc::new(Cell::new(false));
        let action = activated.clone();
        let app = Mikui::new().child(
            View::new().child(
                AspectRatio::new()
                    .ratio(w, h)
                    .class("preview")
                    .child(Text::new("Preview"))
                    .child(Button::new("Play").on_press(move || action.set(true))),
            ),
        );
        let (tree, _) = app.into_parts();
        let owner = Rc::new(RefCell::new(tree));
        let mounted = render_tree(
            &owner.borrow(),
            &doc,
            &WebRendererRegistry::with_defaults(),
            "",
            &owner,
        )
        .unwrap();
        doc.body().unwrap().append_child(&mounted).unwrap();
        let content = mounted
            .query_selector("[data-slot=aspect-ratio]")
            .unwrap()
            .unwrap();
        let frame = content.parent_element().unwrap();
        assert!(frame.has_attribute("data-radix-aspect-ratio-wrapper"));
        assert_eq!(content.class_name(), "preview");
        assert!(!content.has_attribute("role"));
        let host = frame
            .parent_element()
            .unwrap()
            .dyn_into::<web_sys::HtmlElement>()
            .unwrap();
        for width in [320.0, 160.0, 96.0, 0.0] {
            host.style()
                .set_property("width", &format!("{width}px"))
                .unwrap();
            let rect = content.get_bounding_client_rect();
            assert!((rect.width() - width).abs() < 0.02);
            assert!((rect.height() - width * h as f64 / w as f64).abs() < 0.02);
            assert_eq!(frame.get_bounding_client_rect().height(), rect.height());
        }
        let button = content
            .query_selector("button")
            .unwrap()
            .unwrap()
            .dyn_into::<web_sys::HtmlElement>()
            .unwrap();
        button.click();
        assert!(activated.get());
        let before = frame.get_bounding_client_rect().height();
        content
            .query_selector("p")
            .unwrap()
            .unwrap()
            .set_attribute("style", "height:1000px")
            .unwrap();
        assert_eq!(frame.get_bounding_client_rect().height(), before);
        mounted.remove();
    }
}
