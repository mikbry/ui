#![cfg(target_arch = "wasm32")]

use mikui_core::components::{Mikui, View};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn author_classes_do_not_create_structural_parts_or_replace_styles() {
    let names = [
        "breadcrumb-page",
        "breadcrumb-nav",
        "command-list",
        "command-option",
        "card-footer",
        "accordion",
    ];
    let mut app = Mikui::new();
    for class in names {
        app = app.child(View::new().class(class));
    }
    let (tree, _) = app.into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &owner.borrow(),
        &document(),
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    for class in names {
        let node = wrapper
            .query_selector(&format!(".{class}"))
            .unwrap()
            .unwrap();
        assert_eq!(node.tag_name(), "DIV", "{class}");
        assert!(!node.has_attribute("data-slot"), "{class}");
        assert!(!node.has_attribute("aria-current"), "{class}");
        assert!(
            !matches!(
                node.get_attribute("role").as_deref(),
                Some("listbox" | "link" | "option")
            ),
            "{class}"
        );
        assert!(
            !node
                .get_attribute("style")
                .unwrap_or_default()
                .contains("padding"),
            "{class}"
        );
    }
}
