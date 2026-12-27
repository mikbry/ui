#![cfg(target_arch = "wasm32")]
//! Browser regression test for #605 — the `mikui-web` half of issue #68's
//! backend-neutral accessibility tree. `render_node` must actually set the
//! `mikui_a11y::aria_attributes_for_semantics`-derived `role`/`aria-label`/
//! `aria-disabled`/`tabindex` attributes on the real DOM element it
//! creates for each node, not just compute them.
//!
//! **Exception: `TextField`'s `aria-label`.** Three review rounds tried
//! setting it to the field's `placeholder` and then detecting/removing it
//! again whenever a real native label existed — a fourth round found that
//! no synchronous detect-and-remove pass, however it's timed, can see a
//! `<label>` a host adds to the document (or mounts this tree underneath)
//! *after* that pass already ran. `apply_aria_attributes` now never sets
//! `aria-label` for a `TextField` at all: HTML-AAM's own accessible-name
//! computation already falls back to the native `placeholder` attribute
//! below any real label, live, so leaving the DOM alone gets every case
//! right for free (see `apply_aria_attributes`'s doc comment in
//! `crates/web/src/render.rs`).
//!
//! **Reconciliation for opted-in `Custom` nodes.** `apply_aria_attributes`
//! fully reconciles `role`/`aria-level`/`aria-label`/`aria-labelledby`/`aria-disabled`/
//! `tabindex` for a `NodeKind::Custom` node that opts into the generated
//! semantics via an explicit `"a11y"` props hint — clearing one of these a
//! `CustomWebRenderable` already set that the hint now contradicts, not
//! just adding what the hint supplies. An unhinted `Custom` node never
//! calls this function at all and stays fully untouched either way.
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
fn heading_level_is_independent_of_size_and_preserves_inline_unicode() {
    use mikui_runtime::TextVariant;

    let wrapper = render(
        CoreMikui::new()
            .child(
                Text::from_markup("Été <em>東京</em> &amp; ☀")
                    .variant(TextVariant::Heading4)
                    .class("text-sm"),
            )
            .child(Text::new("Body").class("text-4xl font-bold")),
    );
    let heading = wrapper.query_selector("h4.text-sm").unwrap().unwrap();
    assert_eq!(heading.text_content().as_deref(), Some("Été 東京 & ☀"));
    assert!(heading.query_selector("em").unwrap().is_some());
    assert!(!heading.has_attribute("aria-label"));
    assert!(!heading.has_attribute("tabindex"));
    assert!(wrapper.query_selector("h4 + p.text-4xl").unwrap().is_some());
    wrapper.remove();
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
fn text_field_never_gets_an_aria_label_placeholder_is_its_own_native_fallback() {
    // Regression (#605 review, fourth round): earlier rounds had
    // `mikui-web` set `aria-label` to the field's `placeholder` as a
    // fallback name, then tried to detect and remove it again whenever a
    // real native label existed. That detect-and-remove pass could never
    // see a label the host adds (or mounts this tree underneath) *after*
    // the pass already ran. `apply_aria_attributes` now never sets
    // `aria-label` for a `TextField` at all — HTML-AAM's own
    // accessible-name computation already falls back to the native
    // `placeholder` attribute, live, so there is nothing for this crate
    // to compute or clean up.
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
        None,
        "aria-label must never be set for a TextField; the browser's own \
         accname computation already falls back to `placeholder`"
    );
    assert_eq!(
        input.get_attribute("placeholder"),
        Some("name@example.com".to_string())
    );
}

#[wasm_bindgen_test]
fn text_field_placeholder_does_not_override_a_real_native_label_association() {
    // Regression (#605 review): since `aria-label` is never set for a
    // `TextField` at all (see the test above), it trivially never shadows
    // a real `<label for="email">Email address</label>` either — kept as
    // its own regression so a future reintroduction of a placeholder-
    // derived `aria-label` gets caught here specifically, not just by the
    // no-label case above.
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
    tree.push_custom(
        root,
        "dialog_stub",
        serde_json::json!({ "a11y": { "role": { "heading": 4 }, "name": "Été" } }),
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
    let heading = wrapper.query_selector("[role=heading]").unwrap().unwrap();
    assert_eq!(heading.get_attribute("aria-level").as_deref(), Some("4"));
    assert_eq!(heading.get_attribute("aria-label").as_deref(), Some("Été"));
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
    // Regression, kept from earlier review rounds now that `aria-label`
    // is never set for a `TextField` at all (see
    // `text_field_never_gets_an_aria_label_placeholder_is_its_own_native_fallback`):
    // a `label_for_stub` Custom sibling in the same tree trivially can't
    // be shadowed either, since there is no generated `aria-label` left
    // to shadow it.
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
        // `apply_aria_attributes` at all (`NodeKind::Custom` with no
        // explicit `"a11y"` hint skips it entirely), so nothing in this
        // crate ever reads or touches this `aria-label`.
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
        // association. Real accname precedence has a deliberately-set
        // `aria-label` win over *any* native label regardless, so
        // wrapping this in a `<label>` must not change the outcome.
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
    // Regression, kept from an earlier review round that fixed a bug in
    // detecting-and-removing a *generated* `aria-label`: that mechanism
    // is gone now (see `apply_aria_attributes`'s doc comment), but this
    // still guards against ever reintroducing value-based matching
    // (e.g. "`aria-label` happens to equal `placeholder`") as a signal
    // for whether to touch an `<input>` this crate doesn't own.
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
    // Regression, kept from a review round that had fixed a CSS
    // selector-injection bug (a field `id` interpolated unescaped into
    // `label[for="{id}"]`, so a quote in the id produced an invalid
    // selector whose `Err` aborted the entire tree's render). That
    // selector-building code is gone now (see `apply_aria_attributes`'s
    // doc comment — `aria-label` is never set for a `TextField` at all),
    // so this id can no longer reach any selector string in this crate;
    // kept as a general robustness check that an unusual id still
    // renders without error.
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
    assert_eq!(input.get_attribute("aria-label"), None);
    assert_eq!(
        input.get_attribute("placeholder"),
        Some("name@example.com".to_string())
    );
}

#[wasm_bindgen_test]
fn text_field_id_containing_a_backslash_does_not_break_rendering() {
    // Same general robustness check, a different metacharacter-laden id.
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
    assert_eq!(input.get_attribute("aria-label"), None);
    assert_eq!(
        input.get_attribute("placeholder"),
        Some("name@example.com".to_string())
    );
}

#[wasm_bindgen_test]
fn text_field_aria_label_absent_even_when_mounted_under_a_pre_existing_host_label() {
    // Regression (#605 review, fourth round): the detect-and-remove
    // mechanism this test originally covered ran while `render_tree`'s
    // `wrapper` was still detached from `document`, so it could never
    // see a `<label>` the *host* already had wrapping wherever the
    // wrapper was about to be mounted — only a label somewhere inside
    // the detached subtree itself. `apply_aria_attributes` now never
    // sets `aria-label` for a `TextField` at all, so there is nothing
    // left to have missed; this asserts that directly, both before and
    // after mounting under the host's own pre-existing `<label>`. (This
    // can't observe the browser's *computed* accessible name — only the
    // DOM attribute — but the absence of `aria-label` plus a real
    // `placeholder` attribute is exactly what lets HTML-AAM's own
    // accname computation fall back to `<label>Host label<div
    // id="...">` live, the thing a wasm-bindgen-test harness can't
    // directly read.)
    let document = document();
    let host_label = document.create_element("label").expect("create label");
    let mount_point = document.create_element("div").expect("create mount point");
    mount_point
        .set_attribute("id", "host-label-mount-point")
        .expect("set mount point id");
    host_label
        .append_child(&mount_point)
        .expect("append mount point");
    document
        .body()
        .expect("document body")
        .append_child(&host_label)
        .expect("append host label");

    let mut tree = AppTree::new();
    let root = tree.root();
    tree.push_text_field(
        root,
        "",
        "pre-existing-host-label@example.com",
        "",
        false,
        false,
        None,
    )
    .expect("push_text_field");
    let tree_rc = Rc::new(RefCell::new(tree));
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &document, &registry, "", &tree_rc).expect("render_tree")
    };

    let input = wrapper
        .query_selector("input")
        .expect("query_selector")
        .expect("an input element");
    assert_eq!(
        input.get_attribute("aria-label"),
        None,
        "aria-label must be absent even while the wrapper is still detached"
    );

    mount_point
        .append_child(&wrapper)
        .expect("mount wrapper under the pre-existing host label");
    assert_eq!(
        input.get_attribute("aria-label"),
        None,
        "aria-label must stay absent after mounting underneath the host's own <label>"
    );
}

#[wasm_bindgen_test]
fn text_field_aria_label_absent_even_after_a_label_for_is_added_post_render() {
    // Regression (#605 review, fourth round): a one-shot detect-and-
    // remove pass, no matter when it ran, could never see a
    // `<label for="...">` the host adds to the document *after* that
    // pass already completed — the generated `aria-label` stayed in
    // place and won over the real label per the accname computation
    // order. `apply_aria_attributes` never sets `aria-label` for a
    // `TextField` in the first place, so a label added at any later
    // point — including this one, well after both render and mount —
    // changes nothing about the DOM this test can observe.
    let core = CoreMikui::new().child(
        TextField::new("")
            .id("label-added-after-render")
            .placeholder("label-added-after-render@example.com"),
    );
    let wrapper = render(core);
    let input = wrapper
        .query_selector("input")
        .expect("query_selector")
        .expect("an input element");
    assert_eq!(input.get_attribute("aria-label"), None);

    let document = document();
    let label = document.create_element("label").expect("create label");
    label
        .set_attribute("for", "label-added-after-render")
        .expect("set label for");
    label.set_text_content(Some("Added after render"));
    document
        .body()
        .expect("document body")
        .append_child(&label)
        .expect("append label after render");

    assert_eq!(
        input.get_attribute("aria-label"),
        None,
        "aria-label must stay absent even after a matching <label for> is \
         added to the document well after render and mount"
    );
}

struct ConflictingAttributesRenderer;

impl CustomWebRenderable for ConflictingAttributesRenderer {
    fn type_name(&self) -> &str {
        "conflicting_attrs_stub"
    }

    fn render_custom(
        &self,
        document: &web_sys::Document,
        _props: &serde_json::Value,
        _registry: &WebRendererRegistry,
        _tree: &AppTree,
    ) -> Result<web_sys::Element, JsValue> {
        // Simulates a `CustomWebRenderable` that manages its own ARIA
        // state directly, exactly like `DialogRenderer` — except it also
        // sets `aria-disabled`/`aria-label`/`aria-labelledby` itself,
        // which `DialogRenderer` never does. These are the three
        // attributes the generic apply-attributes pass must actively
        // *clear*, not just skip, whenever an explicit `"a11y"` hint
        // contradicts them (#605 review, reconciliation round).
        let el = document.create_element("div")?;
        el.set_attribute("role", "dialog")?;
        el.set_attribute("aria-disabled", "true")?;
        el.set_attribute("aria-label", "Stale custom label")?;
        el.set_attribute("aria-labelledby", "stale-labelledby-id")?;
        Ok(el)
    }
}

#[wasm_bindgen_test]
fn opted_in_custom_nodes_pre_existing_aria_disabled_is_cleared_when_the_hint_contradicts_it() {
    // Regression (#605 review, reconciliation round): the generic
    // apply-attributes pass only ever *set* the attributes the derived
    // `AriaAttributes` carried a value for — it never cleared one a
    // `CustomWebRenderable` had already set that the hint now
    // contradicts. `AriaAttributes::disabled` is `None` (not
    // `Some(false)`) whenever the node isn't disabled, so a hint saying
    // `disabled: false` produced *no* `aria-disabled` pair at all, and
    // the renderer's own pre-existing `aria-disabled="true"` survived
    // untouched — an opted-in node that should read as enabled still
    // read as disabled to assistive tech.
    //
    // `focusable: true` (and the `tabindex == "0"` assertion below) is
    // load-bearing, not incidental: `CustomAccessHint::default()` is
    // also `disabled: false`, so a malformed/misspelled hint object
    // would silently fall back to that same default and make this test
    // pass for the wrong reason (the hint never actually parsing). A
    // default hint is also non-focusable (`tabindex == "-1"`), so
    // asserting `"0"` here only holds if `{"disabled": false,
    // "focusable": true}` genuinely round-tripped through
    // `CustomAccessHint`'s `serde` shape.
    let mut tree = AppTree::new();
    let root = tree.root();
    tree.push_custom(
        root,
        "conflicting_attrs_stub",
        serde_json::json!({ "a11y": { "disabled": false, "focusable": true } }),
        "",
    )
    .expect("push_custom");
    let tree_rc = Rc::new(RefCell::new(tree));
    let doc = document();
    let mut registry = WebRendererRegistry::with_defaults();
    registry.register(ConflictingAttributesRenderer);
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };

    let dialog = wrapper
        .query_selector("div")
        .expect("query_selector")
        .expect("a div element");
    assert_eq!(
        dialog.get_attribute("tabindex"),
        Some("0".to_string()),
        "the hint must have actually parsed as focusable: true, not fallen \
         back to CustomAccessHint::default()'s non-focusable value"
    );
    assert_eq!(
        dialog.get_attribute("aria-disabled"),
        None,
        "a hint saying disabled: false must clear a pre-existing \
         aria-disabled=\"true\" the renderer set itself, not just skip it"
    );
}

#[wasm_bindgen_test]
fn opted_in_custom_nodes_pre_existing_name_is_cleared_when_the_resolved_role_is_generic() {
    // Regression (#605 review, reconciliation round): WAI-ARIA 1.2
    // prohibits naming the `generic` role
    // (<https://www.w3.org/TR/wai-aria-1.2/#generic>) — "Setting the
    // accessible name on an element with the generic role negatively
    // impacts users". `aria_attributes_for_semantics` already honors
    // this on the *derived* side (`AriaAttributes::label` is `None`
    // whenever the resolved role is `generic`), but the generic
    // apply-attributes pass only ever set what that derivation added —
    // it never cleared a `CustomWebRenderable`'s own pre-existing
    // `aria-label`/`aria-labelledby` when the hint's role resolved to
    // `generic` (the default `AccessRole` whenever a hint doesn't name
    // one explicitly), so a previously-named custom element kept
    // announcing its old name even after the role change was supposed
    // to make that announcement itself invalid per ARIA 1.2.
    //
    // `focusable: true` again proves the hint parsed rather than
    // silently falling back to `CustomAccessHint::default()` (see the
    // sibling test above for why that matters).
    let mut tree = AppTree::new();
    let root = tree.root();
    tree.push_custom(
        root,
        "conflicting_attrs_stub",
        serde_json::json!({ "a11y": { "focusable": true } }),
        "",
    )
    .expect("push_custom");
    let tree_rc = Rc::new(RefCell::new(tree));
    let doc = document();
    let mut registry = WebRendererRegistry::with_defaults();
    registry.register(ConflictingAttributesRenderer);
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };

    let dialog = wrapper
        .query_selector("div")
        .expect("query_selector")
        .expect("a div element");
    assert_eq!(dialog.get_attribute("tabindex"), Some("0".to_string()));
    assert_eq!(
        dialog.get_attribute("role"),
        Some("generic".to_string()),
        "the unnamed hint's role must resolve to generic, same as every \
         other unhinted-role case"
    );
    assert_eq!(
        dialog.get_attribute("aria-label"),
        None,
        "role=generic prohibits a name; a pre-existing aria-label the \
         renderer set itself must be cleared, not left in place"
    );
    assert_eq!(
        dialog.get_attribute("aria-labelledby"),
        None,
        "role=generic prohibits a name via aria-labelledby too, and \
         AriaAttributes never emits one at all, so it must always be \
         cleared on an opted-in node"
    );
}

#[wasm_bindgen_test]
fn unhinted_custom_nodes_pre_existing_aria_disabled_and_aria_label_stay_untouched() {
    // Sibling to `custom_renderer_role_survives_when_no_explicit_a11y_
    // hint_is_given`, which only checks `role`: an unhinted `Custom`
    // node never calls `apply_aria_attributes` at all (gated on
    // `custom_has_explicit_access_hint`), so the reconciliation fix
    // above must not reach it — `aria-disabled`/`aria-label` the
    // renderer set itself stay exactly as it left them, same as `role`
    // already did.
    let mut tree = AppTree::new();
    let root = tree.root();
    tree.push_custom(root, "conflicting_attrs_stub", serde_json::json!({}), "")
        .expect("push_custom");
    let tree_rc = Rc::new(RefCell::new(tree));
    let doc = document();
    let mut registry = WebRendererRegistry::with_defaults();
    registry.register(ConflictingAttributesRenderer);
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };

    let dialog = wrapper
        .query_selector("div")
        .expect("query_selector")
        .expect("a div element");
    assert_eq!(dialog.get_attribute("role"), Some("dialog".to_string()));
    assert_eq!(
        dialog.get_attribute("aria-disabled"),
        Some("true".to_string()),
        "an unhinted Custom node's own aria-disabled must not be touched"
    );
    assert_eq!(
        dialog.get_attribute("aria-label"),
        Some("Stale custom label".to_string()),
        "an unhinted Custom node's own aria-label must not be touched"
    );
    assert_eq!(
        dialog.get_attribute("aria-labelledby"),
        Some("stale-labelledby-id".to_string()),
        "an unhinted Custom node's own aria-labelledby must not be touched"
    );
}

/// #581 review round 9: "A sibling `Label::new("Email alerts")` renders
/// as a `<label>` with no `for` target, while the checkbox has no
/// accessible name. Clicking the caption does nothing, and a screen
/// reader has no name to announce for the checkbox." `Label::for_id`
/// paired with `Checkbox::id` must produce a real, native
/// `<label for="...">`/`<input id="...">` association.
#[wasm_bindgen_test]
fn label_for_id_and_checkbox_id_produce_a_real_label_for_association() {
    use mikui_core::components::{Checkbox, Label, View};

    let core = CoreMikui::new().child(
        View::new()
            .child(Label::new("Email alerts").for_id("email-alerts"))
            .child(Checkbox::new().id("email-alerts")),
    );
    let wrapper = render(core);

    let label = wrapper
        .query_selector("label")
        .expect("query_selector")
        .expect("a label element");
    let checkbox = wrapper
        .query_selector("input[type=\"checkbox\"]")
        .expect("query_selector")
        .expect("a checkbox input element");

    assert_eq!(checkbox.id(), "email-alerts");
    assert_eq!(
        label.get_attribute("for"),
        Some("email-alerts".to_string()),
        "the label's `for` must match the checkbox's own `id` exactly"
    );
}

/// #581 review round 9 adversarial self-review: a `Label` with no
/// `for_id` (every existing caller, before this round) must render
/// exactly as before — no stray `for` attribute appears just because
/// the field now exists on `TextProps`.
#[wasm_bindgen_test]
fn label_with_no_for_id_gets_no_for_attribute() {
    use mikui_core::components::Label;

    let core = CoreMikui::new().child(Label::new("Plain caption"));
    let wrapper = render(core);

    let label = wrapper
        .query_selector("label")
        .expect("query_selector")
        .expect("a label element");
    assert_eq!(label.get_attribute("for"), None);
}

/// #581 review round 9 adversarial self-review: a `Checkbox` with no
/// `.id(...)` (every existing caller, before this round) must render
/// exactly as before — no stray `id` attribute appears just because the
/// prop now exists.
#[wasm_bindgen_test]
fn checkbox_with_no_id_gets_no_id_attribute() {
    use mikui_core::components::Checkbox;

    let core = CoreMikui::new().child(Checkbox::new());
    let wrapper = render(core);

    let checkbox = wrapper
        .query_selector("input[type=\"checkbox\"]")
        .expect("query_selector")
        .expect("a checkbox input element");
    assert_eq!(checkbox.get_attribute("id"), None);
}

#[wasm_bindgen_test]
fn field_required_reaches_the_control_independently_of_invalidity() {
    use mikui_core::components::{Field, Textarea};
    for (required, invalid) in [(false, false), (true, false), (false, true), (true, true)] {
        let wrapper = render(
            CoreMikui::new()
                .child(
                    Field::new("Email", TextField::new(""))
                        .required(required)
                        .invalid(invalid),
                )
                .child(
                    Field::new("Bio", Textarea::default())
                        .required(required)
                        .invalid(invalid),
                ),
        );
        for selector in ["input", "textarea"] {
            let control = wrapper.query_selector(selector).unwrap().unwrap();
            let field = control.closest("[data-slot=field]").unwrap().unwrap();
            let state = (required, invalid, selector);
            assert_eq!(
                control.get_attribute("aria-required").as_deref(),
                required.then_some("true"),
                "{state:?}"
            );
            assert_eq!(field.has_attribute("data-required"), required, "{state:?}");
            assert_eq!(
                control.get_attribute("aria-invalid").as_deref(),
                invalid.then_some("true"),
                "{state:?}"
            );
            assert_eq!(field.has_attribute("data-invalid"), invalid, "{state:?}");
        }
    }
}

#[wasm_bindgen_test]
fn field_validation_and_disabled_state_target_the_whole_control() {
    use mikui_core::components::{Field, FieldGroup, FieldSet, RadioGroup, Select, Textarea};
    let fields = FieldGroup::new()
        .child(Field::new("Details", Textarea::default()).errors(["Short", "Short"]))
        .child(Field::new("Country", Select::new().option("France")).invalid(true))
        .child(
            Field::new("Mode", RadioGroup::new().option("One").option("Two"))
                .description("Pick a mode")
                .errors(["Required"]),
        );
    let wrapper = render(CoreMikui::new().child(FieldSet::new("Settings", fields).disabled(true)));
    let find = |selector: &str| wrapper.query_selector(selector).unwrap().unwrap();
    assert!(find("fieldset").has_attribute("disabled"));
    for selector in ["textarea", "[role=combobox]"] {
        let control = find(selector);
        assert!(control.has_attribute("disabled"));
        assert_eq!(
            control.get_attribute("aria-invalid").as_deref(),
            Some("true")
        );
        assert_eq!(
            find(&format!("label[for='{}']", control.id())).tag_name(),
            "LABEL"
        );
    }
    let radio = find("[role=radiogroup]");
    assert_eq!(radio.get_attribute("aria-invalid").as_deref(), Some("true"));
    assert_eq!(
        radio.get_attribute("aria-disabled").as_deref(),
        Some("true")
    );
    assert!(!radio.has_attribute("tabindex"));
    let caption = document()
        .get_element_by_id(&radio.get_attribute("aria-labelledby").unwrap())
        .unwrap();
    assert_eq!(caption.text_content().as_deref(), Some("Mode"));
    assert!(!caption.has_attribute("for"));
    assert!(wrapper
        .query_selector("input:not(:disabled), input[aria-invalid], input[aria-describedby]")
        .unwrap()
        .is_none());
    let descriptions = radio.get_attribute("aria-describedby").unwrap();
    let messages = descriptions
        .split_whitespace()
        .map(|id| {
            document()
                .get_element_by_id(id)
                .unwrap()
                .text_content()
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(messages, ["Pick a mode", "Required"]);
    assert_eq!(
        find("[role=alert]").text_content().as_deref(),
        Some("Short")
    );
    wrapper.remove();
}

#[wasm_bindgen_test]
fn standalone_responsive_fields_follow_their_container_and_scope_generated_labels() {
    use mikui_core::components::{Field, FieldOrientation};
    let style = document().create_element("style").unwrap();
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    document().body().unwrap().append_child(&style).unwrap();
    let mount = || {
        render(
            CoreMikui::new().child(
                Field::new("Name", TextField::new(""))
                    .orientation(FieldOrientation::Responsive)
                    .description("Long supporting text. ".repeat(30))
                    .errors(["Required".to_owned(), "x".repeat(300)]),
            ),
        )
    };
    let first = mount();
    let second = mount();
    let input = first.query_selector("input").unwrap().unwrap();
    assert_ne!(
        input.id(),
        second.query_selector("input").unwrap().unwrap().id()
    );
    let label = first.query_selector("label").unwrap().unwrap();
    assert_eq!(label.get_attribute("for").unwrap(), input.id());
    for style in [
        "width:fit-content",
        "display:inline-flex",
        "display:inline-grid",
    ] {
        first.set_attribute("style", style).unwrap();
        let host = first.get_bounding_client_rect();
        for element in [&label, &input] {
            let rect = element.get_bounding_client_rect();
            assert!(
                rect.width() > 0.
                    && rect.left() >= host.left()
                    && rect.right() <= host.right() + 0.1,
                "{style}"
            );
        }
    }
    for width in [720, 449, 448, 447, 260, 720] {
        first
            .set_attribute("style", &format!("width:{width}px"))
            .unwrap();
        let caption = label.get_bounding_client_rect();
        let control = input.get_bounding_client_rect();
        assert!(first.scroll_width() <= first.client_width(), "{width}px");
        assert!(
            control.width() > 0.
                && control.right() <= first.get_bounding_client_rect().right() + 0.1
        );
        if width < 448 {
            assert!(control.top() >= caption.bottom());
        } else {
            assert!(control.left() >= caption.right());
        }
    }
    first.remove();
    second.remove();
    style.remove();
}
