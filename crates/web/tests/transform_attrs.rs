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

use mikui_core::components::{Button, Mikui as CoreMikui, Text, TextField};
use mikui_runtime::{AppTree, NodeKind};
use mikui_web::render::{render_tree, CustomWebRenderable, WebRendererRegistry};
use mikui_web::utils::{document, window};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// Inject `mikui_web::DEFAULT_COMPONENT_CSS` (the opt-in `button.btn:disabled`/
/// `.text-field:disabled` dim this file's disabled-control tests exercise)
/// into `doc` as a real `<style>` element. These tests are the one place in
/// this crate that needs the CSS cascade actually live — everywhere else,
/// `DEFAULT_COMPONENT_CSS.contains(...)` string checks in `mikui-web`'s own
/// native unit tests are enough.
fn inject_default_css(doc: &web_sys::Document) {
    let style = doc.create_element("style").expect("create style element");
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    doc.head()
        .expect("document head")
        .append_child(&style)
        .expect("append style");
}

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
    assert!(
        style.contains("opacity:calc(var(--mikui-disabled-opacity, 1) * 0.5)"),
        "style was {style:?}"
    );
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
        style.contains("opacity:calc(var(--mikui-disabled-opacity, 1) * 0.5)"),
        "the transform's own style was never applied: {style:?}"
    );
}

fn computed_opacity(el: &web_sys::HtmlElement) -> f64 {
    let computed = window()
        .get_computed_style(el)
        .expect("get_computed_style")
        .expect("computed style present");
    computed
        .get_property_value("opacity")
        .expect("opacity property")
        .parse()
        .expect("opacity parses as a number")
}

/// #267 review follow-up: a disabled `Button`'s CSS dim (`styles.css`'s
/// `button.btn:disabled { opacity: 0.5; }`, pre-fix) sat in a plain
/// `opacity` declaration, which a `set_opacity`-driven inline `style`
/// always outranks on specificity — so setting the node's own opacity
/// used to *replace* the disabled dim outright instead of multiplying with
/// it. The literal repro: nudging a disabled button's opacity from `1.0`
/// to `0.99` used to render it *more* opaque (`0.99`) than its disabled
/// dim alone (`0.5`), and restoring `1.0` made the dim vanish entirely.
/// With the fix, the rendered opacity is always the product of the two.
#[wasm_bindgen_test]
fn disabled_buttons_dim_composes_multiplicatively_with_set_opacity() {
    let doc = document();
    inject_default_css(&doc);

    let core = CoreMikui::new().child(Button::new("Disabled").disabled(true));
    let (mut tree, _unused_registry) = core.into_parts();
    let root = tree.root();
    let button_id = tree.get(root).expect("root").children[0];
    assert!(matches!(
        tree.get(button_id).expect("button node").kind,
        NodeKind::Button(_)
    ));
    tree.set_opacity(button_id, 0.99);

    let tree_rc = Rc::new(RefCell::new(tree));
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
        .query_selector("button")
        .expect("query_selector")
        .expect("a button element")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("button is an HtmlElement");

    let opacity = computed_opacity(&el);
    assert!(
        (opacity - 0.5 * 0.99).abs() < 0.01,
        "disabled dim (0.5) must compose multiplicatively with set_opacity \
         (0.99) to ~0.495 — not override it (reading back ~0.99) or get \
         overridden by it (reading back ~0.5): got {opacity}"
    );
}

/// Same contract as the `Button` test above, for `TextField` — the
/// review's other named example (`styles.css`'s `.text-field:disabled`).
/// A different opacity value (`0.4`, vs. the `Button` test's `0.99`) so
/// the two tests can't pass by coincidentally sharing one hard-coded
/// expected product.
#[wasm_bindgen_test]
fn disabled_text_fields_dim_composes_multiplicatively_with_set_opacity() {
    let doc = document();
    inject_default_css(&doc);

    let core = CoreMikui::new().child(TextField::new("").disabled(true));
    let (mut tree, _unused_registry) = core.into_parts();
    let root = tree.root();
    let field_id = tree.get(root).expect("root").children[0];
    assert!(matches!(
        tree.get(field_id).expect("text field node").kind,
        NodeKind::TextField(_)
    ));
    tree.set_opacity(field_id, 0.4);

    let tree_rc = Rc::new(RefCell::new(tree));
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
        .query_selector("input")
        .expect("query_selector")
        .expect("an input element")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("input is an HtmlElement");

    let opacity = computed_opacity(&el);
    assert!(
        (opacity - 0.5 * 0.4).abs() < 0.01,
        "disabled dim (0.5) must compose multiplicatively with set_opacity \
         (0.4) to ~0.2 — not override it (reading back ~0.4) or get \
         overridden by it (reading back ~0.5): got {opacity}"
    );
}
