#![cfg(target_arch = "wasm32")]
//! Browser regression test for #267 (per-node transform).
//!
//! `render_node` applies a non-identity `Node::transform` as an inline
//! `style` attribute (see `mikui_web::render::transform_css`'s own native
//! unit tests for the exact CSS it builds). This mounts a `Text` node,
//! sets its rotation/scale/opacity through `AppTree::set_rotation`/
//! `set_scale`/`set_opacity` *before* rendering, and asserts the rendered
//! `<p>` actually carries the resulting `style` attribute — and that an
//! untransformed sibling carries none at all.
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use mikui_core::components::{Mikui as CoreMikui, Text};
use mikui_runtime::{AppTree, NodeKind};
use mikui_web::render::{render_tree, CustomWebRenderable, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn transformed_node_renders_a_style_attribute() {
    let core = CoreMikui::new().child(Text::new("needle"));
    let (mut tree, _unused_registry) = core.into_parts();

    let root = tree.root();
    let text_id = tree.get(root).expect("root").children[0];
    assert!(matches!(
        tree.get(text_id).expect("text node").kind,
        NodeKind::Text(_)
    ));

    tree.set_rotation(text_id, 1.0);
    tree.set_scale(text_id, 2.0);
    tree.set_opacity(text_id, 0.5);

    let tree_rc = Rc::new(RefCell::new(tree));
    let doc = document();
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };
    doc.body()
        .expect("document body")
        .append_child(&wrapper)
        .expect("append wrapper");

    let el = wrapper
        .query_selector("p")
        .expect("query_selector")
        .expect("a p element")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("p is an HtmlElement");

    let style = el.get_attribute("style").expect("style attribute present");
    assert!(style.contains("rotate(1rad)"), "style was {style:?}");
    assert!(style.contains("scale(2)"), "style was {style:?}");
    assert!(style.contains("opacity:0.5"), "style was {style:?}");
}

#[wasm_bindgen_test]
fn untransformed_node_renders_no_style_attribute() {
    let core = CoreMikui::new().child(Text::new("plain"));
    let (tree, _unused_registry) = core.into_parts();
    let tree_rc = Rc::new(RefCell::new(tree));

    let doc = document();
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };
    doc.body()
        .expect("document body")
        .append_child(&wrapper)
        .expect("append wrapper");

    let el = wrapper
        .query_selector("p")
        .expect("query_selector")
        .expect("a p element")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("p is an HtmlElement");

    assert!(el.get_attribute("style").is_none());
}

/// A stand-in for a downstream `CustomWebRenderable` that sets its own
/// inline `style` — exactly the kind of custom widget review flagged as
/// at risk: applying a transform used to replace the whole `style`
/// attribute, silently wiping out whatever the custom renderer itself had
/// set (width/position/background, …).
struct StyledWidget;

impl CustomWebRenderable for StyledWidget {
    fn type_name(&self) -> &str {
        "styled_widget"
    }

    fn render_custom(
        &self,
        document: &web_sys::Document,
        _props: &serde_json::Value,
        _registry: &WebRendererRegistry,
        _tree: &AppTree,
    ) -> Result<web_sys::Element, wasm_bindgen::JsValue> {
        let el = document.create_element("div")?;
        el.set_attribute("style", "width: 10px; color: red;")?;
        Ok(el)
    }
}

#[wasm_bindgen_test]
fn transform_preserves_a_custom_renderers_own_inline_style() {
    let mut tree = AppTree::new();
    let custom_id = tree
        .push_custom(tree.root(), "styled_widget", serde_json::json!({}), "")
        .expect("push_custom");
    tree.set_opacity(custom_id, 0.5);

    let mut registry = WebRendererRegistry::with_defaults();
    registry.register(StyledWidget);

    let tree_rc = Rc::new(RefCell::new(tree));
    let doc = document();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };
    doc.body()
        .expect("document body")
        .append_child(&wrapper)
        .expect("append wrapper");

    let el = wrapper
        .query_selector("div")
        .expect("query_selector")
        .expect("a div element")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("div is an HtmlElement");

    let style = el.get_attribute("style").expect("style attribute present");
    assert!(
        style.contains("width: 10px") && style.contains("color: red"),
        "the custom renderer's own style was wiped out: {style:?}"
    );
    assert!(
        style.contains("opacity:0.5"),
        "the transform's own style was never applied: {style:?}"
    );
}
