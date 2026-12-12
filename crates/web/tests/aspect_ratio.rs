#![cfg(target_arch = "wasm32")]

use mikui_core::components::{AspectRatio, Button, Mikui, Text, View};
use mikui_web::render::{render_tree, CustomWebRenderable, WebRendererRegistry};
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
        assert!(!frame.has_attribute("role"));
        assert_eq!(content.class_name(), "preview");
        assert!(!content.has_attribute("role"));
        let host = frame
            .parent_element()
            .unwrap()
            .dyn_into::<web_sys::HtmlElement>()
            .unwrap();
        // The exception is limited to the ratio wrappers, not all Views.
        assert_eq!(host.get_attribute("role").as_deref(), Some("generic"));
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
        assert_eq!(button.get_attribute("role").as_deref(), Some("button"));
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

struct AuthoredRole;

impl CustomWebRenderable for AuthoredRole {
    fn type_name(&self) -> &str {
        "authored_role"
    }

    fn render_custom(
        &self,
        document: &web_sys::Document,
        props: &serde_json::Value,
        _registry: &WebRendererRegistry,
        _tree: &mikui_runtime::AppTree,
    ) -> Result<web_sys::Element, wasm_bindgen::JsValue> {
        let element = document.create_element("div")?;
        element.set_attribute("data-authored-role", "")?;
        element.set_attribute("role", props["role"].as_str().unwrap())?;
        Ok(element)
    }
}

#[wasm_bindgen_test]
fn ratio_positioning_preserves_authored_roles() {
    let doc = web_sys::window().unwrap().document().unwrap();
    for role in ["group", "generic"] {
        for direct_child in [false, true] {
            let (mut tree, _) = Mikui::new().child(AspectRatio::new()).into_parts();
            let frame = tree.get(tree.root()).unwrap().children[0];
            let parent = if direct_child {
                frame
            } else {
                tree.get(frame).unwrap().children[0]
            };
            tree.push_custom(
                parent,
                "authored_role",
                serde_json::json!({"role": role}),
                "authored",
            )
            .unwrap();
            let owner = Rc::new(RefCell::new(tree));
            let mut registry = WebRendererRegistry::with_defaults();
            registry.register(AuthoredRole);
            let mounted = render_tree(&owner.borrow(), &doc, &registry, "", &owner).unwrap();
            let authored = mounted
                .query_selector("[data-authored-role]")
                .unwrap()
                .unwrap();
            assert_eq!(authored.get_attribute("role").as_deref(), Some(role));
            if direct_child {
                assert!(authored.has_attribute("data-slot"));
            }
        }
    }
}
