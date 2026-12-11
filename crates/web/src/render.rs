//! Web renderer — walks an [`mikui_runtime::AppTree`] and produces DOM.
//!
//! Sprint 4: the renderer consumes the runtime tree directly. Built-in node
//! kinds (`View`, `Text`, `Button`) render through fixed paths inside this
//! module; [`NodeKind::Custom`] dispatches through [`WebRendererRegistry`]
//! keyed by `type_name`, so downstream crates can plug in `Card`, `Tabs`,
//! `Separator`, … without forking `mikui-web`.
//!
//! ## Adding a custom component
//!
//! ```ignore
//! use mikui_web::render::{CustomWebRenderable, WebRendererRegistry};
//! use mikui_runtime::AppTree;
//! use wasm_bindgen::JsValue;
//! use web_sys::{Document, Element};
//!
//! struct Card;
//! impl CustomWebRenderable for Card {
//!     fn type_name(&self) -> &str { "card" }
//!     fn render_custom(
//!         &self,
//!         document: &Document,
//!         props: &serde_json::Value,
//!         _registry: &WebRendererRegistry,
//!         _tree: &AppTree,
//!     ) -> Result<Element, JsValue> {
//!         let el = document.create_element("section")?;
//!         if let Some(title) = props.get("title").and_then(|v| v.as_str()) {
//!             el.set_text_content(Some(title));
//!         }
//!         Ok(el)
//!     }
//! }
//! ```

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use mikui_runtime::{
    AppTree, ButtonVariant, ImageFit, ImageFormat, ImageSource, NodeId, NodeKind, RuntimeSignal,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element};

/// Backend-specific render trait for custom (`NodeKind::Custom`) node
/// types. Built-in `View` / `Text` / `Button` rendering is hard-wired
/// inside [`render_tree`]; only extension types go through this trait.
pub trait CustomWebRenderable: 'static {
    fn type_name(&self) -> &str;
    fn render_custom(
        &self,
        document: &Document,
        props: &serde_json::Value,
        registry: &WebRendererRegistry,
        tree: &AppTree,
    ) -> Result<Element, JsValue>;
}

type CustomRenderFn = Box<
    dyn Fn(
        &Document,
        &serde_json::Value,
        &WebRendererRegistry,
        &AppTree,
    ) -> Result<Element, JsValue>,
>;

/// Registry of custom-component handlers keyed by `type_name`.
///
/// Built-in node kinds bypass this registry; only `NodeKind::Custom` nodes
/// look up their renderer here. Unknown types either hit the configured
/// fallback or surface a `JsValue` error.
pub struct WebRendererRegistry {
    custom: HashMap<String, CustomRenderFn>,
    fallback: Option<CustomRenderFn>,
}

impl WebRendererRegistry {
    pub fn new() -> Self {
        Self {
            custom: HashMap::new(),
            fallback: None,
        }
    }

    /// Equivalent to `new()` — kept for symmetry with the v0.4.x API.
    /// Sprint 4 has no built-in custom components, only the three runtime
    /// node kinds (`View` / `Text` / `Button`) which render directly.
    pub fn with_defaults() -> Self {
        Self::new()
    }

    /// Register a custom renderable.
    pub fn register<T: CustomWebRenderable>(&mut self, component: T) -> &mut Self {
        let type_name = component.type_name().to_string();
        self.custom.insert(
            type_name,
            Box::new(move |document, props, registry, tree| {
                component.render_custom(document, props, registry, tree)
            }),
        );
        self
    }

    /// Install a deliberate fallback handler for `NodeKind::Custom` nodes
    /// whose `type_name` is not registered.
    pub fn set_fallback<F>(&mut self, f: F) -> &mut Self
    where
        F: Fn(
                &Document,
                &serde_json::Value,
                &WebRendererRegistry,
                &AppTree,
            ) -> Result<Element, JsValue>
            + 'static,
    {
        self.fallback = Some(Box::new(f));
        self
    }

    pub fn has_renderer_for(&self, type_name: &str) -> bool {
        self.custom.contains_key(type_name)
    }

    pub fn has_fallback(&self) -> bool {
        self.fallback.is_some()
    }

    fn render_custom_node(
        &self,
        document: &Document,
        type_name: &str,
        props: &serde_json::Value,
        tree: &AppTree,
    ) -> Result<Element, JsValue> {
        if let Some(handler) = self.custom.get(type_name) {
            return handler(document, props, self, tree);
        }
        if let Some(fallback) = &self.fallback {
            return fallback(document, props, self, tree);
        }
        let msg = format!(
            "mikui-web: no renderer registered for custom node type {type_name:?}. \
             Register a CustomWebRenderable via Mikui::register or install a fallback."
        );
        debug_assert!(false, "{msg}");
        Err(JsValue::from_str(&msg))
    }
}

impl Default for WebRendererRegistry {
    fn default() -> Self {
        Self::with_defaults()
    }
}

/// Render the [`AppTree`] under `document`, returning the wrapper element
/// containing all top-level children of the runtime root.
pub fn render_tree(
    tree: &AppTree,
    document: &Document,
    registry: &WebRendererRegistry,
    wrapper_class: &str,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let wrapper = document.create_element("div")?;
    if !wrapper_class.is_empty() {
        wrapper.set_class_name(wrapper_class);
    }
    let root = tree
        .get(tree.root())
        .ok_or_else(|| JsValue::from_str("AppTree root is missing"))?;
    for child_id in &root.children {
        let element = render_node(tree, *child_id, document, registry, owner)?;
        wrapper.append_child(&element)?;
    }
    // Must run only once the whole subtree exists (see this fn's own
    // doc), so this happens here — after every `render_node` call above
    // has returned — rather than inline in `apply_aria_attributes`.
    resolve_native_label_associations(document, &wrapper)?;
    Ok(wrapper)
}

fn render_node(
    tree: &AppTree,
    id: NodeId,
    document: &Document,
    registry: &WebRendererRegistry,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let node = tree
        .get(id)
        .ok_or_else(|| JsValue::from_str("stale NodeId encountered during render"))?;
    let element = match &node.kind {
        NodeKind::Root => return Err(JsValue::from_str("Root cannot be rendered as a child")),
        NodeKind::View(_) => {
            let el = document.create_element("div")?;
            if !node.class.raw().is_empty() {
                el.set_class_name(node.class.raw());
            }
            for child_id in &node.children {
                let child = render_node(tree, *child_id, document, registry, owner)?;
                el.append_child(&child)?;
            }
            el
        }
        NodeKind::Text(t) => {
            let el = document.create_element("p")?;
            if !node.class.raw().is_empty() {
                el.set_class_name(node.class.raw());
            }
            el.set_text_content(Some(&t.content));
            // Children of a Text node are unusual but the schema permits
            // them — emit them so the DOM still mirrors the tree.
            for child_id in &node.children {
                let child = render_node(tree, *child_id, document, registry, owner)?;
                el.append_child(&child)?;
            }
            el
        }
        NodeKind::Card(_) => {
            // Card chrome comes from the opt-in public DEFAULT_COMPONENT_CSS
            // recipe or application-owned `.card` styles. Preserve user classes.
            let el = document.create_element("div")?;
            let class = if node.class.raw().is_empty() {
                "card".to_string()
            } else {
                format!("card {}", node.class.raw())
            };
            el.set_class_name(&class);
            for child_id in &node.children {
                let child = render_node(tree, *child_id, document, registry, owner)?;
                el.append_child(&child)?;
            }
            el
        }
        NodeKind::ScrollArea(_) => {
            // #328: a real `overflow-y: auto` box — the browser owns
            // scrolling (position, wheel/touch/keyboard/scrollbar input)
            // entirely natively, same as the rest of the web backend
            // leans on native primitives (`<input>` for `TextField`).
            // Chrome comes from the opt-in `DEFAULT_COMPONENT_CSS`
            // `.scroll-area` recipe, mirroring `Card`'s `.card` above.
            let el = document.create_element("div")?;
            let class = if node.class.raw().is_empty() {
                "scroll-area".to_string()
            } else {
                format!("scroll-area {}", node.class.raw())
            };
            el.set_class_name(&class);
            for child_id in &node.children {
                let child = render_node(tree, *child_id, document, registry, owner)?;
                el.append_child(&child)?;
            }
            el
        }
        NodeKind::Button(b) => render_button(tree, node, b, document, owner)?,
        NodeKind::TextField(f) => render_text_field(node, f, document, owner)?,
        NodeKind::Image(img) => render_image(node, img, document)?,
        NodeKind::Custom { type_name, props } => {
            // Custom renderers are responsible for their own children; we
            // do not recurse automatically because a Custom may want to
            // inject DOM around or instead of the children.
            registry.render_custom_node(document, type_name, props, tree)?
        }
    };
    // #605 review: a `Custom` node whose props carry no explicit `"a11y"`
    // hint is managing its own semantics directly (e.g. a renderer that
    // sets `role="dialog"` itself) — `custom_access_semantics` only has a
    // `Generic`-role/unnamed/non-focusable default to fall back to in
    // that case, and applying that here would silently clobber whatever
    // real role/attributes the renderer already set. Every other node
    // kind is one this module fully owns the semantics of, so it always
    // applies.
    let apply_generic_aria = match &node.kind {
        NodeKind::Custom { props, .. } => mikui_runtime::custom_has_explicit_access_hint(props),
        _ => true,
    };
    if apply_generic_aria {
        apply_aria_attributes(&element, node)?;
    }
    Ok(element)
}

/// Set the ARIA attributes [`mikui_a11y::aria_attributes_for_semantics`]
/// derives for `node` onto the element just rendered for it — #605's
/// `mikui-web` half of issue #68's web adapter (the `mikui-wgpu`/native
/// `AccessKit` half stays separately tracked, blocked on #56).
///
/// This only ever adds attributes; it never reads or clears one a node's
/// own render path set (`aria-invalid` on `TextField`, `disabled`/`src`
/// et al.), since none of those overlap with
/// `role`/`aria-label`/`aria-disabled`/`tabindex`. A `TextField`'s
/// placeholder-derived `aria-label` set here is provisional — see
/// [`resolve_native_label_associations`], which runs once the whole
/// subtree exists and may remove it in favor of a real native label.
fn apply_aria_attributes(element: &Element, node: &mikui_runtime::Node) -> Result<(), JsValue> {
    let semantics = mikui_runtime::access_semantics(node);
    let aria = mikui_a11y::aria_attributes_for_semantics(&semantics);
    for (name, value) in aria.attribute_pairs() {
        element.set_attribute(name, &value)?;
    }
    // Tag exactly the `aria-label`s this fallback actually generated (a
    // `TextField`'s own placeholder-derived name — see
    // `resolve_native_label_associations`), so that later cleanup pass
    // can tell this apart from an `aria-label` a custom renderer set on
    // its own `<input>` on purpose, which happens to equal that same
    // renderer's own `placeholder` value by coincidence or deliberate
    // choice (#605 review, third round) — matching on attribute *value*
    // equality can't tell those apart, but matching on "did this
    // function put it there" can.
    if aria.label.is_some() && matches!(node.kind, NodeKind::TextField(_)) {
        element.set_attribute(GENERATED_ARIA_LABEL_MARKER, "")?;
    }
    Ok(())
}

/// Internal-only marker attribute [`apply_aria_attributes`] sets on a
/// `TextField`'s `<input>` when the `aria-label` it just applied is the
/// placeholder-derived fallback (not any real app-supplied name) —
/// [`resolve_native_label_associations`] is the only reader, and always
/// strips it back off before `render_tree` returns, so it never appears
/// in the rendered DOM a caller or test observes.
const GENERATED_ARIA_LABEL_MARKER: &str = "data-mikui-generated-aria-label";

/// Remove a `TextField`'s placeholder-derived `aria-label` wherever a
/// real native label already identifies it — per the accname
/// computation order
/// (<https://www.w3.org/TR/accname-1.2/#computation-steps>), `aria-label`
/// takes precedence over native labelling, so leaving the fallback one
/// in place would silently replace the field's *real* accessible name
/// rather than losing a tie-break to it.
///
/// Must run only after `wrapper`'s entire subtree is built (called once
/// from [`render_tree`], not inline per-node from `apply_aria_attributes`
/// above): a per-node check querying the live `document` at the point
/// each element is created can't see a `<label for="...">` a *sibling*
/// node in the very same tree renders, since `wrapper` isn't mounted
/// into `document` yet and that sibling may not even exist as an element
/// yet depending on render order (#605 review, second round). Walking
/// the now-complete `wrapper` directly — plus `document`, for a label
/// that's part of the host page rather than this tree — fixes both:
/// order no longer matters, and it also catches the implicit "wrapping"
/// association (`<label>...<input>...</label>`, no `for` at all), which
/// a `for`-only check always missed.
///
/// Never builds a CSS selector string from the field's `id` (the
/// previous approach's second bug): that `id` is HTML the application
/// authored, not something this crate controls, so interpolating it
/// un-escaped into `label[for="{id}"]` turns a quote in the id into an
/// invalid selector — and since this always runs, a `Result::Err` from
/// that would abort the *entire* tree's render, not just this one
/// field's attribute. Comparing the `for` attribute's value directly,
/// after a selector-free `query_selector_all("label")`, has no injection
/// surface at all.
fn resolve_native_label_associations(
    document: &Document,
    wrapper: &Element,
) -> Result<(), JsValue> {
    let wrapper_labels = wrapper.query_selector_all("label")?;
    let document_labels = document.query_selector_all("label")?;
    let candidates = wrapper.query_selector_all("input")?;
    for i in 0..candidates.length() {
        let input = candidates
            .get(i)
            .expect("index < length")
            .dyn_into::<Element>()
            .expect("query_selector_all only yields Element nodes");
        // Only ever touch an `<input>` `apply_aria_attributes` itself
        // marked as carrying its own placeholder-derived fallback (#605
        // review, third round): matching on "`aria-label` happens to
        // equal `placeholder`" instead was wrong, because a custom
        // renderer never routed through that function can deliberately
        // set both to the same value on purpose, and that's a real,
        // explicit accessible name this pass must never delete.
        if !input.has_attribute(GENERATED_ARIA_LABEL_MARKER) {
            continue;
        }
        // A `for`-based association needs a real `id` to match against,
        // but the implicit *wrapping* association
        // (`<label>...<input>...</label>`, no `for` at all) needs none
        // — so this must run unconditionally rather than behind the
        // same early-exit an empty `id` used to apply to both checks
        // (#605 review, third round): an id-less field whose fallback
        // label should lose to a wrapping `<label>` was otherwise never
        // getting that check run at all.
        let id = input.id();
        let has_for_label = if id.is_empty() {
            false
        } else {
            label_list_has_for(&wrapper_labels, &id) || label_list_has_for(&document_labels, &id)
        };
        if has_for_label || has_wrapping_label_ancestor(&input) {
            input.remove_attribute("aria-label")?;
        }
        // Internal bookkeeping only — never meant to be observable in
        // the rendered DOM.
        input.remove_attribute(GENERATED_ARIA_LABEL_MARKER)?;
    }
    Ok(())
}

/// Does any `<label>` in `labels` (already queried with the static,
/// non-interpolated selector `"label"` — see
/// [`resolve_native_label_associations`]) have a `for` attribute equal
/// to `id`?
fn label_list_has_for(labels: &web_sys::NodeList, id: &str) -> bool {
    for i in 0..labels.length() {
        let Some(label) = labels
            .get(i)
            .and_then(|node| node.dyn_into::<Element>().ok())
        else {
            continue;
        };
        if label.get_attribute("for").as_deref() == Some(id) {
            return true;
        }
    }
    false
}

/// Is `input` nested inside a `<label>` with no `for` attribute at all —
/// the other native way an `<input>` gets associated with a label
/// (`<label>Email <input></label>`)? Walks ancestors until one is
/// `<label>` or there are none left; `input` is still part of a detached
/// subtree when this runs, so the walk naturally stops at its root
/// rather than escaping into the live document.
fn has_wrapping_label_ancestor(input: &Element) -> bool {
    let mut current = input.parent_element();
    while let Some(el) = current {
        if el.tag_name().eq_ignore_ascii_case("label") {
            return true;
        }
        current = el.parent_element();
    }
    false
}

fn render_button(
    tree: &AppTree,
    node: &mikui_runtime::Node,
    b: &mikui_runtime::ButtonProps,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let button = document
        .create_element("button")?
        .dyn_into::<web_sys::HtmlButtonElement>()?;
    button.set_type("button");
    button.set_text_content(Some(&b.label));

    let variant_class = match b.variant {
        ButtonVariant::Primary => "btn btn-primary",
        ButtonVariant::Secondary => "btn btn-secondary",
        ButtonVariant::Destructive => "btn btn-destructive",
        ButtonVariant::Outline => "btn btn-outline",
        ButtonVariant::Ghost => "btn btn-ghost",
        ButtonVariant::Link => "btn btn-link",
        // ButtonVariant is `#[non_exhaustive]`; fall back to primary.
        _ => "btn btn-primary",
    };
    let class = if node.class.raw().is_empty() {
        variant_class.to_string()
    } else {
        format!("{} {}", variant_class, node.class.raw())
    };
    button.set_class_name(&class);

    // Native disabled semantics suppress activation. The public recipe keeps
    // pointer-events enabled so the painted button blocks controls beneath it;
    // no onclick handler is installed on disabled buttons.
    button.set_disabled(b.disabled);

    if !b.disabled {
        if let Some(action_id) = b.on_press {
            // Capture the action id *and* a clone of this button's own
            // mount's tree. wasm_bindgen closures must be `'static +
            // FnMut(JsValue)`, so a borrowed `&AppTree` can't cross into
            // the closure — but a thread-local pointer (the pre-#305
            // design) is scoped to the *process*, not the mount: a second
            // `Mikui::run()` in the same document overwrites it, so a stale
            // closure from the first mount resolves its action against the
            // second mount's registry whenever the two reuse the same raw
            // `ActionId`. Cloning `owner` here ties resolution to the exact
            // tree this button was rendered from, regardless of how many
            // other trees are mounted in the document.
            let action_idx = action_id.index();
            let action_gen = action_id.generation();
            let owner = Rc::clone(owner);
            let onclick = Closure::wrap(Box::new(move |_event: web_sys::Event| {
                fire_action(&owner, action_idx, action_gen);
            }) as Box<dyn FnMut(_)>);
            button
                .dyn_ref::<web_sys::HtmlElement>()
                .unwrap()
                .set_onclick(Some(onclick.as_ref().unchecked_ref()));
            onclick.forget();
        }
    }

    let _ = tree; // children currently unused on Button
    Ok(button.into())
}

/// Fire `(index, generation)` against `owner` and propagate its
/// [`mikui_runtime::RuntimeCtx`] signals to that tree.
///
/// ## Listener ownership
///
/// Each button's onclick closure (installed in [`render_button`]) holds a
/// strong `Rc` clone of the tree it was rendered from — not a lookup
/// through shared/global state. That is what scopes dispatch to "the tree
/// that owns the mount": two `Mikui::run()` calls in the same document, even
/// if their trees allocated the same raw `ActionId`, each resolve through
/// their own closure's own `owner`, never each other's.
///
/// ## If the mount has been dropped
///
/// `render_button` always `Closure::forget()`s the onclick handler, which
/// deliberately leaks it for the life of the page — so as long as *any* of
/// a mount's buttons remain wired up, `owner` keeps that mount's tree
/// alive, and there is no path through this API where `owner` itself can
/// go stale. The staleness that can happen instead is per-action: `id`'s
/// generation stops matching the tree's slot once the action has been
/// removed (`ActionRegistry::remove`, e.g. via `AppTree::remove_node`) —
/// expected when a button's DOM node outlives its tree-side removal because
/// there is no live re-render loop yet (#296). `ActionRegistry::fire`
/// already treats a generation mismatch as "nothing to fire": it returns a
/// non-dirty `RuntimeCtx` with no emitted signals, so a stale click is a
/// silent no-op rather than firing a recycled slot's unrelated callback.
fn fire_action(owner: &Rc<RefCell<AppTree>>, index: u32, generation: u32) -> bool {
    let id = mikui_runtime::ActionId::from_raw(index, generation);
    // Fire on an immutable borrow (the registry only needs `&self`), then
    // re-borrow mutably to propagate the dirty bit if needed. Splitting the
    // borrows keeps `RefCell` happy without holding a mutable borrow across
    // `fire`.
    let mut ctx = owner.borrow().actions().fire(id);
    if ctx.is_dirty() {
        owner.borrow_mut().mark_dirty();
    }
    // Drain the signal list so a future re-entry doesn't see stale
    // emissions; today we only ack `RequestRedraw`, but the runtime is set
    // up for additional signals (text input, focus moves).
    ctx.drain_emitted()
        .iter()
        .any(|s| matches!(s, RuntimeSignal::RequestRedraw))
}

/// Convert a UTF-16 code-unit offset (the unit JS string indices and a
/// native `<input>`'s `selectionStart`/`selectionEnd` use) into a UTF-8
/// byte offset into `s` (#312 — the unit `mikui_runtime::TextFieldProps`
/// carries). Required because the two units diverge for any character
/// outside the Basic Latin range (accents, CJK, emoji): treating a
/// `selectionStart` value as a byte offset directly would misplace the
/// caret, or — worse — land mid-character and panic a later byte slice.
fn utf16_offset_to_byte_offset(s: &str, utf16_offset: usize) -> usize {
    let mut utf16_count = 0usize;
    for (byte_idx, ch) in s.char_indices() {
        if utf16_count >= utf16_offset {
            return byte_idx;
        }
        utf16_count += ch.len_utf16();
    }
    s.len()
}

/// The inverse of [`utf16_offset_to_byte_offset`] (#329): convert a UTF-8
/// byte offset — the unit `mikui_runtime::TextFieldProps::caret`/`anchor`
/// carry — into the UTF-16 code-unit offset `setSelectionRange` expects.
/// Needed to restore a field's supplied `caret`/`anchor` on render, the
/// mirror image of [`sync_text_field`] reading them back out.
fn byte_offset_to_utf16_offset(s: &str, byte_offset: usize) -> usize {
    let mut utf16_count = 0usize;
    for (byte_idx, ch) in s.char_indices() {
        if byte_idx >= byte_offset {
            return utf16_count;
        }
        utf16_count += ch.len_utf16();
    }
    utf16_count
}

/// Read `input`'s current value and selection and write them into
/// `owner`'s `TextField` node at `(index, generation)` (#312). Called from
/// a `TextField`'s `oninput`/`onblur` closures installed in
/// [`render_text_field`] — same per-mount `owner` clone [`fire_action`]
/// uses, for the same `'static` closure-capture reason (#305). #329 adds
/// `selectionchange`/`keyup`/`mouseup` to that same closure set so a
/// selection-only change (no value edit) also round-trips, not just the
/// value-changing `input`/`blur` pair.
///
/// `selectionStart`/`selectionEnd` are always reported in UTF-16 order
/// (`start <= end`) regardless of which end the user is actually dragging
/// from; `selectionDirection` says which end is the live caret, so this
/// re-derives the directional `(caret, anchor)` pair
/// `mikui_runtime::TextFieldProps` carries, then converts both from UTF-16
/// code units to UTF-8 bytes via `utf16_offset_to_byte_offset`. Returns
/// `true` if anything in the tree actually changed.
fn sync_text_field(
    owner: &Rc<RefCell<AppTree>>,
    index: u32,
    generation: u32,
    input: &web_sys::HtmlInputElement,
) -> bool {
    let id = NodeId::from_raw(index, generation);
    let value = input.value();
    let start = input.selection_start().ok().flatten().unwrap_or(0) as usize;
    let end = input
        .selection_end()
        .ok()
        .flatten()
        .map(|v| v as usize)
        .unwrap_or(start);
    let backward = input.selection_direction().ok().flatten().as_deref() == Some("backward");
    let (caret_utf16, anchor_utf16) = if start == end {
        (start, None)
    } else if backward {
        (start, Some(end))
    } else {
        (end, Some(start))
    };
    let caret = utf16_offset_to_byte_offset(&value, caret_utf16);
    let anchor = anchor_utf16.map(|a| utf16_offset_to_byte_offset(&value, a));
    owner
        .borrow_mut()
        .set_text_field_value(id, &value, caret, anchor)
}

/// Focus the `TextField` node at `(index, generation)` as `owner`'s one
/// live [`mikui_runtime::AppTree::focused_text_field`] (#312). Called from
/// a `TextField`'s `onfocus` closure installed in [`render_text_field`].
fn focus_text_field(owner: &Rc<RefCell<AppTree>>, index: u32, generation: u32) -> bool {
    let id = NodeId::from_raw(index, generation);
    owner.borrow_mut().focus_text_field(id)
}

/// Blur whichever `TextField` is focused in `owner`, if any (#312). Called
/// from a `TextField`'s `onblur` closure — a singleton clear, same as
/// [`mikui_runtime::AppTree::blur_text_field`] itself, since only one field
/// is ever focused at a time.
fn blur_text_field(owner: &Rc<RefCell<AppTree>>) -> bool {
    owner.borrow_mut().blur_text_field()
}

/// Renders [`mikui_runtime::NodeKind::TextField`] (#312) through a real
/// `<input>` — a native element gets focus/caret/selection, keyboard
/// editing, and IME composition for free, which is exactly the "mikui-web
/// becomes a renderer of the contract" promise ADR 0015 describes for
/// `Card`, now for an interactive leaf instead of a static container.
/// `disabled`/`invalid` map to the real `disabled` attribute and the
/// shadcn `aria-invalid` convention; `oninput`/`onfocus`/`onblur` (plus
/// #329's `selectionchange`/`keyup`/`mouseup`) write the live
/// value/caret/selection (and the tree's singleton `focused_text_field`)
/// back into the exact tree this node was rendered from — a cloned
/// `owner` [`render_button`]'s `onclick` already uses, not the pre-#305
/// thread-local dance, so two mounted trees that happen to allocate the
/// same raw `NodeId` never cross-write each other's state. #329 also
/// restores the supplied `caret`/`anchor` on the native element at render
/// time — `set_value` alone always leaves the caret at the end.
fn render_text_field(
    node: &mikui_runtime::Node,
    field: &mikui_runtime::TextFieldProps,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let input = document
        .create_element("input")?
        .dyn_into::<web_sys::HtmlInputElement>()?;
    input.set_type("text");
    input.set_value(&field.value);
    input.set_placeholder(&field.placeholder);
    input.set_disabled(field.disabled);

    // #405: `id` is how a `<label for="...">` associates with this field
    // and how autofill/test automation targets it — no-op (attribute left
    // unset) when absent, matching every other optional field above.
    if let Some(id) = &field.id {
        input.set_id(id);
    }

    // #329: restore the supplied `caret`/`anchor`, not just `value` —
    // `set_value` alone always leaves the native caret at the end.
    // `caret`/`anchor` mirror `sync_text_field`'s read-back: equal (or no
    // `anchor`) is a collapsed caret; otherwise the smaller of the two is
    // `selectionStart` and `selectionDirection` says which end `caret`
    // actually is.
    let caret_utf16 = byte_offset_to_utf16_offset(&field.value, field.caret) as u32;
    match field.anchor {
        Some(anchor) => {
            let anchor_utf16 = byte_offset_to_utf16_offset(&field.value, anchor) as u32;
            let (start, end, direction) = if field.caret <= anchor {
                (caret_utf16, anchor_utf16, "backward")
            } else {
                (anchor_utf16, caret_utf16, "forward")
            };
            input.set_selection_range_with_direction(start, end, direction)?;
        }
        None => input.set_selection_range(caret_utf16, caret_utf16)?,
    }

    let class = if node.class.raw().is_empty() {
        "text-field".to_string()
    } else {
        format!("text-field {}", node.class.raw())
    };
    input.set_class_name(&class);

    let html: &web_sys::HtmlElement = input.dyn_ref().unwrap();
    if field.invalid {
        html.set_attribute("aria-invalid", "true")?;
    } else {
        html.remove_attribute("aria-invalid")?;
    }

    // Disabled native inputs never fire `input`/`focus` — no listeners to
    // install, same as `render_button` skipping `onclick` on a disabled
    // button.
    if !field.disabled {
        let node_idx = node.id.index();
        let node_gen = node.id.generation();

        let owner_for_input = Rc::clone(owner);
        let input_for_input = input.clone();
        let oninput = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            sync_text_field(&owner_for_input, node_idx, node_gen, &input_for_input);
        }) as Box<dyn FnMut(_)>);
        input.set_oninput(Some(oninput.as_ref().unchecked_ref()));
        oninput.forget();

        let owner_for_focus = Rc::clone(owner);
        let onfocus = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            focus_text_field(&owner_for_focus, node_idx, node_gen);
        }) as Box<dyn FnMut(_)>);
        input.set_onfocus(Some(onfocus.as_ref().unchecked_ref()));
        onfocus.forget();

        let owner_for_blur = Rc::clone(owner);
        let input_for_blur = input.clone();
        let onblur = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            sync_text_field(&owner_for_blur, node_idx, node_gen, &input_for_blur);
            blur_text_field(&owner_for_blur);
        }) as Box<dyn FnMut(_)>);
        input.set_onblur(Some(onblur.as_ref().unchecked_ref()));
        onblur.forget();

        // #329: `input`/`blur` only fire on a value change, so a
        // selection-only change (arrow-key caret movement, a mouse-driven
        // selection) never reached the tree before. The DOM's `select`
        // event turns out *not* to cover this — verified in a real
        // browser, it only fires once a non-empty range exists (a
        // Shift+Arrow or a drag), not on a bare caret move — so caret-only
        // navigation needs `selectionchange` instead: unlike
        // `Document::onselectionchange` (no IDL property on the element
        // itself, hence `add_event_listener_with_callback` rather than a
        // `set_on*` setter), it fires directly on the `<input>` for both a
        // keyboard caret move and a mouse click/drag. `keyup`/`mouseup`
        // ride along as a fallback for engines that don't dispatch
        // `selectionchange` on the element itself.
        let owner_for_selection = Rc::clone(owner);
        let input_for_selection = input.clone();
        let onselectionchange = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            sync_text_field(
                &owner_for_selection,
                node_idx,
                node_gen,
                &input_for_selection,
            );
        }) as Box<dyn FnMut(_)>);
        input.add_event_listener_with_callback(
            "selectionchange",
            onselectionchange.as_ref().unchecked_ref(),
        )?;
        onselectionchange.forget();

        let owner_for_keyup = Rc::clone(owner);
        let input_for_keyup = input.clone();
        let onkeyup = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            sync_text_field(&owner_for_keyup, node_idx, node_gen, &input_for_keyup);
        }) as Box<dyn FnMut(_)>);
        input.set_onkeyup(Some(onkeyup.as_ref().unchecked_ref()));
        onkeyup.forget();

        let owner_for_mouseup = Rc::clone(owner);
        let input_for_mouseup = input.clone();
        let onmouseup = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            sync_text_field(&owner_for_mouseup, node_idx, node_gen, &input_for_mouseup);
        }) as Box<dyn FnMut(_)>);
        input.set_onmouseup(Some(onmouseup.as_ref().unchecked_ref()));
        onmouseup.forget();
    }

    Ok(input.into())
}

/// Renders an `Image` node (#196).
///
/// [`ImageSource::Encoded`] gets the "native `<img>`" half of the issue's
/// web option: the bytes mikui-core already decoded once (to validate them
/// and recover `width`/`height`) are handed to the browser's *own* decoder
/// as a `data:` URI, so mikui-web never re-decodes or re-encodes anything.
/// [`ImageSource::Texture`] has no web equivalent — a host's GPU texture
/// handle names a resource this backend cannot see — so it renders as the
/// documented placeholder `styles.css`/`DEFAULT_COMPONENT_CSS` style under
/// `.image-texture-placeholder`.
fn render_image(
    node: &mikui_runtime::Node,
    img: &mikui_runtime::ImageProps,
    document: &Document,
) -> Result<Element, JsValue> {
    let fit_class = match img.fit {
        ImageFit::Contain => "image-contain",
        ImageFit::Cover => "image-cover",
        // ImageFit is `#[non_exhaustive]`; fall back to the non-cropping default.
        _ => "image-contain",
    };

    match &img.source {
        ImageSource::Encoded { format, bytes } => {
            let el = document.create_element("img")?;
            let class = if node.class.raw().is_empty() {
                format!("image {fit_class}")
            } else {
                format!("image {fit_class} {}", node.class.raw())
            };
            el.set_class_name(&class);
            let mime = match format {
                ImageFormat::Png => "image/png",
                ImageFormat::WebP => "image/webp",
                // ImageFormat is `#[non_exhaustive]`; #196 scopes decoding
                // to exactly these two, so `sniff_format` never yields
                // anything else for bytes that made it into the tree.
                _ => "application/octet-stream",
            };
            el.set_attribute(
                "src",
                &format!("data:{mime};base64,{}", base64_encode(bytes)),
            )?;
            el.set_attribute("width", &img.width.to_string())?;
            el.set_attribute("height", &img.height.to_string())?;
            Ok(el)
        }
        ImageSource::Texture(_) => {
            let el = document.create_element("div")?;
            let class = if node.class.raw().is_empty() {
                "image-texture-placeholder".to_string()
            } else {
                format!("image-texture-placeholder {}", node.class.raw())
            };
            el.set_class_name(&class);
            el.set_text_content(Some(&format!(
                "[gpu texture image {}x{}]",
                img.width, img.height
            )));
            Ok(el)
        }
    }
}

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Hand-rolled base64 (RFC 4648 standard alphabet, `=` padding) — #196
/// deliberately avoids a `base64` crate dependency for one `data:` URI
/// call site.
fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        let n = (b0 as u32) << 16 | (b1 as u32) << 8 | b2 as u32;
        out.push(BASE64_ALPHABET[((n >> 18) & 0x3F) as usize] as char);
        out.push(BASE64_ALPHABET[((n >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            BASE64_ALPHABET[((n >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            BASE64_ALPHABET[(n & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_starts_empty_by_default() {
        let registry = WebRendererRegistry::with_defaults();
        assert!(!registry.has_renderer_for("anything"));
    }

    #[test]
    fn fallback_hook_is_installed_when_set() {
        let mut registry = WebRendererRegistry::new();
        assert!(!registry.has_fallback());
        registry.set_fallback(|_document, _props, _registry, _tree| {
            Err(JsValue::from_str("unsupported"))
        });
        assert!(registry.has_fallback());
    }

    // `utf16_offset_to_byte_offset` is pure Rust — no DOM, so it's one of
    // the few `TextField` (#312) code paths this crate can unit test
    // natively (see `tests/web_smoke.rs`'s module doc for why the
    // DOM-touching paths can't).

    #[test]
    fn ascii_utf16_and_byte_offsets_coincide() {
        assert_eq!(utf16_offset_to_byte_offset("hello", 3), 3);
    }

    #[test]
    fn multi_byte_char_before_the_offset_shifts_the_byte_offset_forward() {
        // "é" is 1 UTF-16 code unit but 2 UTF-8 bytes.
        assert_eq!(utf16_offset_to_byte_offset("é is nice", 1), 2);
        assert_eq!(utf16_offset_to_byte_offset("é is nice", 0), 0);
    }

    #[test]
    fn an_offset_past_the_end_clamps_to_the_strings_byte_length() {
        assert_eq!(utf16_offset_to_byte_offset("hi", 999), 2);
    }

    #[test]
    fn a_surrogate_pair_char_counts_as_two_utf16_units() {
        // "😀" (U+1F600) is one Unicode scalar, 2 UTF-16 code units, 4
        // UTF-8 bytes. An offset of 1 falls between the two UTF-16 units
        // of that single surrogate pair — not a boundary a byte offset
        // could ever land on — so it rounds forward to the next real char
        // boundary (4) rather than returning a mid-character byte index.
        let s = "😀x";
        assert_eq!(utf16_offset_to_byte_offset(s, 0), 0);
        assert_eq!(utf16_offset_to_byte_offset(s, 1), 4);
        assert_eq!(utf16_offset_to_byte_offset(s, 2), 4);
    }

    // `byte_offset_to_utf16_offset` (#329) is `utf16_offset_to_byte_offset`'s
    // inverse — restoring a field's `caret`/`anchor` on render needs the
    // same byte<->UTF-16 conversion in the opposite direction.

    #[test]
    fn ascii_byte_and_utf16_offsets_coincide() {
        assert_eq!(byte_offset_to_utf16_offset("hello", 3), 3);
    }

    #[test]
    fn multi_byte_char_before_the_offset_shifts_the_utf16_offset_backward() {
        // "é" is 2 UTF-8 bytes but 1 UTF-16 code unit.
        assert_eq!(byte_offset_to_utf16_offset("é is nice", 2), 1);
        assert_eq!(byte_offset_to_utf16_offset("é is nice", 0), 0);
    }

    #[test]
    fn a_byte_offset_at_the_strings_end_yields_its_full_utf16_length() {
        assert_eq!(byte_offset_to_utf16_offset("hi", 2), 2);
    }

    #[test]
    fn a_surrogate_pair_char_counts_as_two_utf16_units_going_backward_too() {
        // "😀" (U+1F600) is one Unicode scalar, 4 UTF-8 bytes, 2 UTF-16
        // code units — the byte offset right after it (4) must land past
        // both of those code units (2), not just one.
        let s = "😀x";
        assert_eq!(byte_offset_to_utf16_offset(s, 0), 0);
        assert_eq!(byte_offset_to_utf16_offset(s, 4), 2);
        assert_eq!(byte_offset_to_utf16_offset(s, 5), 3);
    }

    #[test]
    fn round_trips_with_utf16_offset_to_byte_offset() {
        let s = "é😀hello";
        for byte_offset in [0, 2, 6, 7, 8, s.len()] {
            let utf16 = byte_offset_to_utf16_offset(s, byte_offset);
            assert_eq!(utf16_offset_to_byte_offset(s, utf16), byte_offset);
        }
    }

    #[test]
    fn base64_encode_matches_known_vectors() {
        // RFC 4648 §10 test vectors.
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
        assert_eq!(base64_encode(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn base64_encode_handles_arbitrary_binary_bytes() {
        let bytes: Vec<u8> = (0u8..=255).collect();
        let encoded = base64_encode(&bytes);
        // No crate to decode against here, but length + alphabet are a
        // meaningful structural check: 256 bytes -> ceil(256/3)*4 chars,
        // and only the standard alphabet (plus trailing '=' padding) appears.
        assert_eq!(encoded.len(), bytes.len().div_ceil(3) * 4);
        assert!(encoded
            .trim_end_matches('=')
            .chars()
            .all(|c| BASE64_ALPHABET.contains(&(c as u8))));
    }
}

/// DOM-touching tests for [`resolve_native_label_associations`] — these
/// exercise it directly (it's private to this module, unlike the
/// `tests/aria_attrs.rs` integration tests, which only see `mikui-web`'s
/// public API) so they can drive the exact detached, marker-carrying DOM
/// shape a real `TextField` render produces, including a case —
/// id-less, wrapped in a plain `<label>` — that no node kind this crate
/// ships can actually produce end-to-end (no `Label` node kind exists),
/// so there's no other way to cover it.
#[cfg(all(test, target_arch = "wasm32"))]
mod native_label_resolution_tests {
    use super::*;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    fn implicit_wrapping_label_is_detected_for_an_input_with_no_id() {
        // Regression (#605 review, third round): an early `continue` on
        // an empty `id` used to skip the wrapping-label check
        // altogether, but the implicit association
        // (`<label>...<input>...</label>`) is defined by nesting alone
        // and needs no `id` at all.
        let document = crate::utils::document();
        let wrapper = document.create_element("div").unwrap();
        let label = document.create_element("label").unwrap();
        let input = document.create_element("input").unwrap();
        input
            .set_attribute("placeholder", "name@example.com")
            .unwrap();
        input
            .set_attribute("aria-label", "name@example.com")
            .unwrap();
        // Only `apply_aria_attributes` ever sets this in production (a
        // real `TextField`'s own placeholder fallback); set by hand here
        // to simulate that without needing a full `render_tree` pass.
        input
            .set_attribute(GENERATED_ARIA_LABEL_MARKER, "")
            .unwrap();
        label.append_child(&input).unwrap();
        wrapper.append_child(&label).unwrap();

        resolve_native_label_associations(&document, &wrapper).expect("resolve");

        assert_eq!(
            input.get_attribute("aria-label"),
            None,
            "a wrapping <label> must suppress the placeholder fallback even with no id"
        );
        assert!(
            !input.has_attribute(GENERATED_ARIA_LABEL_MARKER),
            "the internal marker must never leak into the rendered DOM"
        );
    }

    #[wasm_bindgen_test]
    fn an_unmarked_inputs_aria_label_is_left_alone_even_inside_a_wrapping_label() {
        // Regression (#605 review, third round): matching by attribute
        // *value* (`aria-label == placeholder`) isn't proof this crate
        // generated the label — a renderer this crate doesn't own can
        // set both to the same value on purpose. Only the marker
        // `apply_aria_attributes` itself sets is proof of that, so an
        // input lacking it must be left untouched regardless of what
        // wraps it.
        let document = crate::utils::document();
        let wrapper = document.create_element("div").unwrap();
        let label = document.create_element("label").unwrap();
        let input = document.create_element("input").unwrap();
        input
            .set_attribute("placeholder", "name@example.com")
            .unwrap();
        input
            .set_attribute("aria-label", "name@example.com")
            .unwrap();
        label.append_child(&input).unwrap();
        wrapper.append_child(&label).unwrap();

        resolve_native_label_associations(&document, &wrapper).expect("resolve");

        assert_eq!(
            input.get_attribute("aria-label"),
            Some("name@example.com".to_string()),
            "an aria-label this module never generated must survive, marker or not"
        );
    }
}
