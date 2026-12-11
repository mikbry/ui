#![cfg(target_arch = "wasm32")]
//! Browser regression test for #605 — the `mikui-web` half of issue #68's
//! backend-neutral accessibility tree. `render_node` must actually set the
//! `mikui_a11y::aria_attributes_for_semantics`-derived `role`/`aria-label`/
//! `aria-disabled`/`tabindex` attributes on the real DOM element it
//! creates for each node, not just compute them.
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use mikui_core::components::{Button, Mikui as CoreMikui, Text, TextField, View};
use mikui_runtime::AppTree;
use mikui_web::render::{render_tree, CustomWebRenderable, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn render(core: CoreMikui) -> web_sys::Element {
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
    wrapper
}

#[wasm_bindgen_test]
fn enabled_button_with_a_handler_gets_role_label_and_tabindex() {
    let core = CoreMikui::new().child(Button::new("Save").on_press(|| {}));
    let wrapper = render(core);

    let button = wrapper
        .query_selector("button")
        .expect("query_selector")
        .expect("a button element")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("button is an HtmlElement");

    assert_eq!(button.get_attribute("role"), Some("button".to_string()));
    assert_eq!(button.get_attribute("aria-label"), Some("Save".to_string()));
    assert_eq!(button.get_attribute("tabindex"), Some("0".to_string()));
    assert_eq!(button.get_attribute("aria-disabled"), None);
}

#[wasm_bindgen_test]
fn disabled_button_gets_aria_disabled_and_tabindex_negative_one() {
    let core = CoreMikui::new().child(Button::new("Delete").on_press(|| {}).disabled(true));
    let wrapper = render(core);

    let button = wrapper
        .query_selector("button")
        .expect("query_selector")
        .expect("a button element")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("button is an HtmlElement");

    assert_eq!(
        button.get_attribute("aria-disabled"),
        Some("true".to_string())
    );
    assert_eq!(button.get_attribute("tabindex"), Some("-1".to_string()));
}

#[wasm_bindgen_test]
fn button_with_no_handler_gets_tabindex_negative_one() {
    // Regression (#605 review, folded in from the same round as the
    // `access_semantics` fix): a button with no `on_press` has nothing a
    // Press action could fire, so the DOM element must not be a Tab stop
    // either.
    let core = CoreMikui::new().child(Button::new("Decorative"));
    let wrapper = render(core);

    let button = wrapper
        .query_selector("button")
        .expect("query_selector")
        .expect("a button element")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("button is an HtmlElement");

    assert_eq!(button.get_attribute("tabindex"), Some("-1".to_string()));
}

#[wasm_bindgen_test]
fn button_with_no_handler_is_actually_excluded_from_tab_order() {
    // Regression (second review round): an *absent* `tabindex` does
    // nothing to a native `<button>` — the HTML spec already puts it in
    // the default tab order regardless, so the previous fix (asserting
    // only attribute absence) didn't actually exclude it from keyboard
    // navigation. Exercise the browser-computed `tabIndex` IDL property
    // (the value that actually governs `Tab` traversal
    // https://html.spec.whatwg.org/multipage/interaction.html#the-tabindex-attribute),
    // not just the attribute string, and contrast it against a sibling
    // that has no `tabindex` attribute set at all (a plain native
    // `<button>`, implicitly tabbable) to prove the two are genuinely
    // different outcomes.
    let core = CoreMikui::new().child(Button::new("Decorative"));
    let wrapper = render(core);

    let button = wrapper
        .query_selector("button")
        .expect("query_selector")
        .expect("a button element")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("button is an HtmlElement");
    assert_eq!(
        button.tab_index(),
        -1,
        "tabIndex must be -1, the only value that actually removes a \
         native <button> from sequential Tab navigation"
    );

    let document = document();
    let plain_button = document
        .create_element("button")
        .expect("create plain button")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("plain button is an HtmlElement");
    document
        .body()
        .expect("document body")
        .append_child(&plain_button)
        .expect("append plain button");
    assert_eq!(
        plain_button.tab_index(),
        0,
        "a native <button> with no tabindex attribute is tabbable by default"
    );
}

#[wasm_bindgen_test]
fn plain_view_gets_an_explicit_generic_role_but_text_gets_no_role_or_label() {
    let core = CoreMikui::new().child(View::new().child(Text::new("Profile")));
    let wrapper = render(core);

    let view = wrapper
        .query_selector("div")
        .expect("query_selector")
        .expect("a div element")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("view is an HtmlElement");
    // A bare `<div>` is implicitly the `generic` role already, but this
    // crate has no view into the element's tag — it always sets the role
    // its own derivation settles on, so `role="generic"` lands here too.
    assert_eq!(view.get_attribute("role"), Some("generic".to_string()));
    assert_eq!(view.get_attribute("aria-label"), None);

    let text = wrapper
        .query_selector("p")
        .expect("query_selector")
        .expect("a p element")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("text is an HtmlElement");
    // ARIA 1.2 prohibits naming the `generic` role
    // (https://www.w3.org/TR/wai-aria-1.2/#generic) — `StaticText` has no
    // role of its own either, so neither a `role` nor an `aria-label`
    // attribute (despite the node having a name) should appear.
    assert_eq!(text.get_attribute("role"), None);
    assert_eq!(text.get_attribute("aria-label"), None);
}

#[wasm_bindgen_test]
fn text_field_placeholder_names_the_field_when_there_is_no_native_label() {
    let core = CoreMikui::new().child(TextField::new("").placeholder("name@example.com"));
    let wrapper = render(core);

    let input = wrapper
        .query_selector("input")
        .expect("query_selector")
        .expect("an input element")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("input is an HtmlElement");
    assert_eq!(
        input.get_attribute("aria-label"),
        Some("name@example.com".to_string())
    );
    assert!(
        !input.has_attribute("data-mikui-generated-aria-label"),
        "the internal fallback-tracking marker must never leak into the rendered DOM"
    );
}

#[wasm_bindgen_test]
fn text_field_placeholder_does_not_override_a_real_native_label_association() {
    // Regression (#605 review): `.id("email").placeholder("name@example.com")`
    // plus an external `<label for="email">Email address</label>` must
    // keep the field's real accessible name — an `aria-label` derived
    // from the placeholder would take precedence over the native
    // `label`/`for` association per the accname computation order
    // (https://www.w3.org/TR/accname-1.2/#computation-steps), silently
    // replacing "Email address" with "name@example.com".
    let document = document();
    let label = document.create_element("label").expect("create label");
    label.set_attribute("for", "email").expect("set label for");
    label.set_text_content(Some("Email address"));
    document
        .body()
        .expect("document body")
        .append_child(&label)
        .expect("append label");

    let core = CoreMikui::new().child(
        TextField::new("")
            .id("email")
            .placeholder("name@example.com"),
    );
    let wrapper = render(core);

    let input = wrapper
        .query_selector("input")
        .expect("query_selector")
        .expect("an input element")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("input is an HtmlElement");
    assert_eq!(
        input.get_attribute("aria-label"),
        None,
        "the placeholder fallback must not shadow the real <label for> association"
    );
}

struct DialogRenderer;

impl CustomWebRenderable for DialogRenderer {
    fn type_name(&self) -> &str {
        "dialog_stub"
    }

    fn render_custom(
        &self,
        document: &web_sys::Document,
        _props: &serde_json::Value,
        _registry: &WebRendererRegistry,
        _tree: &AppTree,
    ) -> Result<web_sys::Element, JsValue> {
        let el = document.create_element("div")?;
        el.set_attribute("role", "dialog")?;
        Ok(el)
    }
}

#[wasm_bindgen_test]
fn custom_renderer_role_survives_when_no_explicit_a11y_hint_is_given() {
    // Regression (#605 review): a `CustomWebRenderable` that sets its own
    // `role` and supplies no explicit `"a11y"` props hint must keep that
    // role — the generic apply-attributes pass has only a `Generic`-role
    // default to fall back to in that case, and overwriting with it would
    // discard real semantics the ARIA role enum can't even represent
    // (`dialog` has no `AccessRole` variant).
    let mut tree = AppTree::new();
    let root = tree.root();
    tree.push_custom(root, "dialog_stub", serde_json::json!({}), "")
        .expect("push_custom");
    let tree_rc = Rc::new(RefCell::new(tree));
    let doc = document();
    let mut registry = WebRendererRegistry::with_defaults();
    registry.register(DialogRenderer);
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };

    let dialog = wrapper
        .query_selector("div")
        .expect("query_selector")
        .expect("a div element");
    assert_eq!(
        dialog.get_attribute("role"),
        Some("dialog".to_string()),
        "an unhinted Custom node's own role must not be overwritten"
    );
}

#[wasm_bindgen_test]
fn custom_renderer_with_an_explicit_a11y_hint_still_gets_the_generic_pass() {
    // The flip side: supplying any explicit `"a11y"` hint, even a partial
    // one, is still the documented opt-in to the generic derivation —
    // this case legitimately overwrites `role="dialog"` with the
    // `Generic`-role default's `role="generic"`, since the hint didn't
    // mention a role either.
    let mut tree = AppTree::new();
    let root = tree.root();
    tree.push_custom(
        root,
        "dialog_stub",
        serde_json::json!({ "a11y": { "disabled": true } }),
        "",
    )
    .expect("push_custom");
    let tree_rc = Rc::new(RefCell::new(tree));
    let doc = document();
    let mut registry = WebRendererRegistry::with_defaults();
    registry.register(DialogRenderer);
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };

    let dialog = wrapper
        .query_selector("div")
        .expect("query_selector")
        .expect("a div element");
    assert_eq!(dialog.get_attribute("role"), Some("generic".to_string()));
    assert_eq!(
        dialog.get_attribute("aria-disabled"),
        Some("true".to_string())
    );
}

struct LabelForRenderer;

impl CustomWebRenderable for LabelForRenderer {
    fn type_name(&self) -> &str {
        "label_for_stub"
    }

    fn render_custom(
        &self,
        document: &web_sys::Document,
        props: &serde_json::Value,
        _registry: &WebRendererRegistry,
        _tree: &AppTree,
    ) -> Result<web_sys::Element, JsValue> {
        let for_id = props.get("for").and_then(|v| v.as_str()).unwrap_or("");
        let el = document.create_element("label")?;
        el.set_attribute("for", for_id)?;
        el.set_text_content(Some("Email address"));
        Ok(el)
    }
}

#[wasm_bindgen_test]
fn text_field_placeholder_does_not_override_a_label_rendered_by_a_sibling_in_the_same_tree() {
    // Regression (#605 review, second round): the previous fix checked
    // the live `document` at the point each element was created — which
    // never sees a `<label for="...">` a *sibling* node renders within
    // this very same tree, since `render_tree`'s `wrapper` isn't mounted
    // into `document` yet, and depending on render order the sibling
    // might not even be an element yet. Neither the field's own
    // `TextField` id-field rendering a label (this crate has no `Label`
    // node kind) nor a pre-existing `document` label is involved here —
    // only a `label_for_stub` Custom sibling, to isolate the same-tree
    // case the earlier fix missed.
    let mut tree = AppTree::new();
    let root = tree.root();
    tree.push_text_field(
        root,
        "",
        "name@example.com",
        "",
        false,
        false,
        Some("email".into()),
    )
    .expect("push_text_field");
    tree.push_custom(
        root,
        "label_for_stub",
        serde_json::json!({ "for": "email" }),
        "",
    )
    .expect("push_custom");
    let tree_rc = Rc::new(RefCell::new(tree));
    let doc = document();
    let mut registry = WebRendererRegistry::with_defaults();
    registry.register(LabelForRenderer);
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };

    let input = wrapper
        .query_selector("input")
        .expect("query_selector")
        .expect("an input element");
    assert_eq!(
        input.get_attribute("aria-label"),
        None,
        "a label rendered by a sibling node in the same tree must still be found"
    );
}

struct CustomFieldRenderer;

impl CustomWebRenderable for CustomFieldRenderer {
    fn type_name(&self) -> &str {
        "custom_field_stub"
    }

    fn render_custom(
        &self,
        document: &web_sys::Document,
        props: &serde_json::Value,
        _registry: &WebRendererRegistry,
        _tree: &AppTree,
    ) -> Result<web_sys::Element, JsValue> {
        // A renderer this crate doesn't own, naming its own `<input>` on
        // purpose — `aria-label` happens to equal `placeholder` by that
        // renderer's own deliberate choice, not because this crate's
        // `TextField` fallback produced it. Never routes through
        // `apply_aria_attributes`, so it never carries the internal
        // "generated fallback" marker a real `TextField` would.
        let id = props.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let input = document.create_element("input")?;
        if !id.is_empty() {
            input.set_attribute("id", id)?;
        }
        input.set_attribute("placeholder", "name@example.com")?;
        input.set_attribute("aria-label", "name@example.com")?;
        Ok(input)
    }
}

struct CustomFieldWrappedInLabelRenderer;

impl CustomWebRenderable for CustomFieldWrappedInLabelRenderer {
    fn type_name(&self) -> &str {
        "custom_field_wrapped_in_label_stub"
    }

    fn render_custom(
        &self,
        document: &web_sys::Document,
        _props: &serde_json::Value,
        _registry: &WebRendererRegistry,
        _tree: &AppTree,
    ) -> Result<web_sys::Element, JsValue> {
        // Same deliberate self-naming as `CustomFieldRenderer`, but also
        // nested inside a `<label>` with no `for` — the implicit native
        // association. Real accname precedence still has `aria-label`
        // win over *any* native label, deliberate or not, so wrapping
        // this in a `<label>` must not change the outcome either.
        let label = document.create_element("label")?;
        let input = document.create_element("input")?;
        input.set_attribute("placeholder", "name@example.com")?;
        input.set_attribute("aria-label", "name@example.com")?;
        label.append_child(&input)?;
        Ok(label)
    }
}

#[wasm_bindgen_test]
fn a_custom_renderers_deliberate_aria_label_survives_a_wrapping_label() {
    // Regression (#605 review, third round): matching cleanup on
    // "`aria-label` happens to equal `placeholder`" isn't proof this
    // crate's `TextField` fallback produced that `aria-label` — a
    // renderer this crate doesn't own can set both on purpose, and that
    // is a real, explicit accessible name this pass must never delete,
    // wrapping `<label>` or not. (This also exercises the *implicit*
    // wrapping association itself — `<label>...<input>...</label>`, no
    // `for` — since that's the only way to put a literal `<label>` tag
    // around an `<input>` without a `Label` node kind, which this crate
    // has none of.)
    let mut tree = AppTree::new();
    let root = tree.root();
    tree.push_custom(
        root,
        "custom_field_wrapped_in_label_stub",
        serde_json::json!({}),
        "",
    )
    .expect("push_custom");
    let tree_rc = Rc::new(RefCell::new(tree));
    let doc = document();
    let mut registry = WebRendererRegistry::with_defaults();
    registry.register(CustomFieldWrappedInLabelRenderer);
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };

    let input = wrapper
        .query_selector("input")
        .expect("query_selector")
        .expect("an input element");
    assert_eq!(
        input.get_attribute("aria-label"),
        Some("name@example.com".to_string()),
        "a deliberately-set aria-label must survive even inside a wrapping <label>"
    );
}

#[wasm_bindgen_test]
fn a_custom_renderers_deliberate_aria_label_survives_a_for_matching_sibling_label() {
    // Same concern as the wrapping-label case above, but for the other
    // native association (`<label for="...">`): a `for=`-matching
    // sibling label existing is not proof this crate's `TextField`
    // fallback produced the matching `<input>`'s `aria-label`.
    let mut tree = AppTree::new();
    let root = tree.root();
    tree.push_custom(
        root,
        "custom_field_stub",
        serde_json::json!({ "id": "custom-field-survives-for-label" }),
        "",
    )
    .expect("push_custom");
    tree.push_custom(
        root,
        "label_for_stub",
        serde_json::json!({ "for": "custom-field-survives-for-label" }),
        "",
    )
    .expect("push_custom");
    let tree_rc = Rc::new(RefCell::new(tree));
    let doc = document();
    let mut registry = WebRendererRegistry::with_defaults();
    registry.register(CustomFieldRenderer);
    registry.register(LabelForRenderer);
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };

    let input = wrapper
        .query_selector("input")
        .expect("query_selector")
        .expect("an input element");
    assert_eq!(
        input.get_attribute("aria-label"),
        Some("name@example.com".to_string()),
        "a deliberately-set aria-label must survive a for=-matching sibling label too"
    );
}

#[wasm_bindgen_test]
fn text_field_id_containing_a_quote_does_not_break_rendering() {
    // Regression (#605 review, second round): the previous fix
    // interpolated the field's `id` directly into a CSS selector string
    // (`label[for="{id}"]`) with no escaping. An id containing a double
    // quote produced an invalid selector, and — because this check ran
    // unconditionally for every placeholder-named `TextField` — the
    // resulting `Err` propagated out of `render_tree` and prevented the
    // *entire* UI from mounting, not just this one field. The fix must
    // never build a selector string from caller-controlled data.
    let core = CoreMikui::new().child(
        TextField::new("")
            .id(r#"email"field"#)
            .placeholder("name@example.com"),
    );
    let wrapper = render(core);

    let input = wrapper
        .query_selector("input")
        .expect("query_selector")
        .expect("an input element")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("input is an HtmlElement");
    assert_eq!(input.id(), r#"email"field"#);
    // No real `<label>` exists for this id, so the placeholder fallback
    // still applies — rendering must simply not have errored out above.
    assert_eq!(
        input.get_attribute("aria-label"),
        Some("name@example.com".to_string())
    );
}

#[wasm_bindgen_test]
fn text_field_id_containing_a_backslash_does_not_break_rendering() {
    // Same regression, a different selector-metacharacter-laden id.
    let core = CoreMikui::new().child(
        TextField::new("")
            .id(r#"email\field"#)
            .placeholder("name@example.com"),
    );
    let wrapper = render(core);

    let input = wrapper
        .query_selector("input")
        .expect("query_selector")
        .expect("an input element")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("input is an HtmlElement");
    assert_eq!(input.id(), r#"email\field"#);
    assert_eq!(
        input.get_attribute("aria-label"),
        Some("name@example.com".to_string())
    );
}
