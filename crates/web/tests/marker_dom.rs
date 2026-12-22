#![cfg(target_arch = "wasm32")]

use mikui_core::components::{Icon, IconLabel, IconStatus, Marker, Mikui};
use mikui_web::render::{render_tree, WebRendererRegistry};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn icon_only_marker_has_a_nameable_root_and_a_decorative_glyph() {
    let doc = web_sys::window().unwrap().document().unwrap();
    let core = Mikui::new().child(
        Marker::new("")
            .icon(Icon::status(IconStatus::Ok, IconLabel::Decorative))
            .accessible_name("Synced"),
    );
    let (tree, _) = core.into_parts();
    let tree = Rc::new(RefCell::new(tree));
    let root = render_tree(
        &tree.borrow(),
        &doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &tree,
    )
    .unwrap();
    let marker = root.query_selector("[data-slot=marker]").unwrap().unwrap();
    assert_eq!(marker.get_attribute("role").as_deref(), Some("img"));
    assert_eq!(
        marker.get_attribute("aria-label").as_deref(),
        Some("Synced")
    );
    let icon = marker
        .query_selector("[data-slot=marker-icon]")
        .unwrap()
        .unwrap();
    assert_eq!(icon.get_attribute("aria-hidden").as_deref(), Some("true"));
    assert!(marker
        .query_selector("[data-slot=marker-content]")
        .unwrap()
        .is_none());
}
