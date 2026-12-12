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
    TableCellKind, TableSectionKind,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element};

/// `window().inner_width()` fallback for #274 review round 8's Table
/// column-width negotiation (see the `NodeKind::Table` branch below) —
/// only reached if the browser's own `innerWidth` is somehow missing or
/// non-finite, which `web_sys` models as `Result`/`JsValue` but never
/// actually happens in a real browser. A typical desktop viewport width,
/// not an attempt to guess the real one.
const FALLBACK_VIEWPORT_WIDTH_PX: f32 = 1280.0;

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
    // #274 review round 10: lets a `Table` anywhere in this tree, however
    // deeply nested, find its own way back to this one element via
    // `closest` — see `mikui_root_available_width_px`'s own doc.
    wrapper.set_attribute(ROOT_MARKER_ATTR, "")?;
    let root = tree
        .get(tree.root())
        .ok_or_else(|| JsValue::from_str("AppTree root is missing"))?;
    for child_id in &root.children {
        let element = render_node(tree, *child_id, document, registry, owner)?;
        wrapper.append_child(&element)?;
    }
    // #267 review follow-up: the root's own `transform` was accepted by
    // `set_rotation`/`set_scale`/`set_opacity` but never rendered — this
    // wrapper is the one DOM element that owns *every* one of the root's
    // children, so it is this backend's own equivalent of `render_node`'s
    // per-node `transform_css` application, below. Always a freshly
    // created element with only `wrapper_class` set so far, so
    // `merge_style`'s "append, don't replace" rule never actually has
    // anything to merge with here — called anyway, for the same reason
    // `render_node` always does: a caller that one day passes an
    // already-styled wrapper must not get silently clobbered.
    if let Some(css) = transform_css(&root.transform) {
        let style = merge_style(wrapper.get_attribute("style").as_deref(), css);
        wrapper.set_attribute("style", &style)?;
        ensure_transformable_box(document, &wrapper, &root.transform)?;
    }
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
        NodeKind::Table(_) => {
            // #274: a real `<table>` — children are `TableSection` nodes,
            // each of which emits its own `<thead>`/`<tbody>`/`<tfoot>`.
            let el = document.create_element("table")?;
            let class = if node.class.raw().is_empty() {
                "table".to_string()
            } else {
                format!("table {}", node.class.raw())
            };
            el.set_class_name(&class);
            // `apply_table_plan` (below) needs the section/row/cell DOM
            // elements to already exist — it zips the tree's own
            // section/row/cell `NodeId`s against `el`'s live DOM children
            // positionally, so those children must be appended first.
            for child_id in &node.children {
                let child = render_node(tree, *child_id, document, registry, owner)?;
                el.append_child(&child)?;
            }
            // #274 review round 8: "Route column width distribution for
            // ALL backends through the shared layout engine (F1)... where
            // the browser's native table algorithm is used on Web, make
            // the DOM use the same computed widths (explicit col
            // widths)". #274 review round 9 found three further gaps in
            // this round-8 fix, all closed by `apply_table_plan`: (1)
            // `styles.css`'s `.table` rule leaves the table's own width at
            // `100%`, so CSS2.2's fixed-table-layout algorithm (§17.5.2.1,
            // <https://www.w3.org/TR/CSS22/tables.html#fixed-table-layout>)
            // redistributes whatever space is left over (the table's own
            // used width minus the `<colgroup>`'s widths) proportionally
            // across every column — silently overriding these very widths
            // whenever the table's box is wider than their sum (reproduced:
            // a 400px container with 40px/80px columns kept redistributing
            // to larger, proportional ones). `apply_table_plan` pins the
            // table's own inline `width` to the exact sum of its columns,
            // leaving nothing for that algorithm to redistribute. (2) a
            // `hidden`/responsive `TableSection`/`TableRow`/`TableCell`
            // (round 8 recorded this as a known, not-yet-exercised
            // limitation, now a real finding) is still emitted into the
            // DOM — `table_column_pixel_widths` excludes it from the
            // column plan the same way every other F1 computation's
            // `visible_children` does, which used to leave the `<colgroup>`
            // one column short of the row's real `<td>` count, shifting
            // every later column's width one to the left. `apply_table_
            // plan` sets `display: none` on exactly the section/row/cell
            // elements F1 itself excludes — a `display: none` element
            // contributes no column to the browser's own table-layout
            // algorithm either, so the two can't desync. (3) none of this
            // re-ran when the table's own available width changed
            // (`render_tree` is only ever called once, at mount, and even
            // that one call had no notion of this table's real container
            // at all — see `apply_table_plan`'s own doc for the adversarial
            // follow-up that found and fixed that). [`observe_table_resize`]
            // installs the correction mechanism: see its own doc for why
            // it watches this table's *parent*, not the table itself.
            apply_table_plan(tree, id, &el, document)?;
            observe_table_resize(owner, id, &el, document);
            el
        }
        NodeKind::TableSection(s) => {
            // `TableSectionKind` is `#[non_exhaustive]` (cross-crate) — a
            // future section kind degrades to `tbody`, the least surprising
            // default (plain rows, no header/footer-specific semantics).
            let tag = match s.kind {
                TableSectionKind::Header => "thead",
                TableSectionKind::Footer => "tfoot",
                _ => "tbody",
            };
            let el = document.create_element(tag)?;
            if !node.class.raw().is_empty() {
                el.set_class_name(node.class.raw());
            }
            for child_id in &node.children {
                let child = render_node(tree, *child_id, document, registry, owner)?;
                el.append_child(&child)?;
            }
            el
        }
        NodeKind::TableRow(_) => {
            let el = document.create_element("tr")?;
            let class = if node.class.raw().is_empty() {
                "table-row".to_string()
            } else {
                format!("table-row {}", node.class.raw())
            };
            el.set_class_name(&class);
            for child_id in &node.children {
                let child = render_node(tree, *child_id, document, registry, owner)?;
                el.append_child(&child)?;
            }
            el
        }
        NodeKind::TableCell(c) => {
            // shadcn's own `TableHead`/`TableCell` split, now three-way
            // (review round 2 — `TableCellKind` replaced a plain `bool`
            // that could only ever produce a column header): a data cell
            // is a `<td>`; either header kind is a `<th>`, distinguished by
            // its `scope` attribute — `"col"` for a column header sitting
            // in the table's own header row, `"row"` for a row header like
            // a leading identifying-label cell in a body/footer row.
            // Decided by the cell itself (see `NodeKind::TableCell`'s own
            // doc comment), not by which section it happens to sit in.
            let (tag, default_class, scope) = match c.kind {
                TableCellKind::Data => ("td", "table-cell", None),
                TableCellKind::ColumnHeader => ("th", "table-head", Some("col")),
                TableCellKind::RowHeader => ("th", "table-head", Some("row")),
                // `TableCellKind` is `#[non_exhaustive]` (cross-crate) — a
                // future kind degrades to a plain data cell, the least
                // surprising default, same posture as `TableSectionKind`'s
                // `_ => "tbody"` arm above.
                _ => ("td", "table-cell", None),
            };
            let el = document.create_element(tag)?;
            let class = if node.class.raw().is_empty() {
                default_class.to_string()
            } else {
                format!("{default_class} {}", node.class.raw())
            };
            el.set_class_name(&class);
            if let Some(scope) = scope {
                el.set_attribute("scope", scope)?;
            }
            for child_id in &node.children {
                let child = render_node(tree, *child_id, document, registry, owner)?;
                el.append_child(&child)?;
            }
            el
        }
        NodeKind::Button(b) => render_button(tree, node, b, document, owner)?,
        NodeKind::TextField(f) => render_text_field(node, f, document, owner)?,
        NodeKind::Image(img) => render_image(node, img, document)?,
        // `"badge"` (#580) is special-cased here, before the registry
        // dispatch below, for the same reason `render_button`/`render_image`
        // are hard-wired rather than going through `WebRendererRegistry`:
        // this closure needs `node` itself (to merge the author's own
        // `class`, matching `.card`/`.scroll-area`'s "preserve user classes"
        // treatment above) which `CustomWebRenderable::render_custom`'s
        // public signature does not carry. It is still a plain
        // `NodeKind::Custom` node on the wire — `mikui_core::components::
        // Badge` lowers to the exact same `"badge"` schema
        // `mikui_wgpu::bridge::builtins::BadgeRenderer` already parses
        // (#192), so this is `mikui-web`'s half of #580, not a new schema.
        NodeKind::Custom { type_name, props } if type_name == "badge" => {
            render_badge(node, props, document)?
        }
        // `"toggle"` (#580) is special-cased for the same reason `"badge"`
        // above is, plus one more: unlike `Badge`, it needs `id` and
        // `owner` to install an `onchange` handler that writes back to
        // *this exact* tree (the same `'static` closure-capture story
        // `render_button`'s own `onclick` doc comment explains in full).
        NodeKind::Custom { type_name, props } if type_name == "toggle" => {
            render_toggle(node, id, props, document, owner)?
        }
        // `"slider"`/`"segmented_select"` (#580/#598) are special-cased for
        // the same `id`/`owner` reason `"toggle"` above is.
        NodeKind::Custom { type_name, props } if type_name == "slider" => {
            render_slider(node, id, props, document, owner)?
        }
        NodeKind::Custom { type_name, props } if type_name == "segmented_select" => {
            render_segmented_select(node, id, props, document, owner)?
        }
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
    // #267: applied uniformly after the `NodeKind` match (every arm's own
    // element, not re-derived per kind) rather than threaded into each arm
    // above — a node's rotation/scale/opacity is independent of what kind
    // of node it is, so there is exactly one place to apply it. `None` for
    // the identity transform every node starts with, so an untransformed
    // node gets no `style` attribute at all — zero behavior change for
    // every tree that never calls `set_rotation`/`set_scale`/`set_opacity`.
    //
    // Review follow-up: appended to, never *replacing*, any `style` the
    // element already carries. Every built-in arm above starts from a
    // freshly created element with no inline style of its own, but
    // `NodeKind::Custom` hands back whatever element a downstream
    // `CustomWebRenderable` built — which may already have its own
    // `style` (e.g. an explicit width/position/background a custom
    // widget needs). Overwriting the whole attribute would silently wipe
    // those declarations out the moment the node's transform went
    // non-identity.
    if let Some(css) = transform_css(&node.transform) {
        let style = merge_style(element.get_attribute("style").as_deref(), css);
        element.set_attribute("style", &style)?;
        ensure_transformable_box(document, &element, &node.transform)?;
    }
    Ok(element)
}

/// `window().inner_width()`, with the same fallback [`FALLBACK_VIEWPORT_
/// WIDTH_PX`]'s own doc explains — the one place this is computed, so a
/// `Table`'s initial render and its later `resize`-triggered [`apply_
/// table_plan`] call can't drift onto two different notions of "the
/// viewport."
fn viewport_width_px() -> f32 {
    crate::utils::window()
        .inner_width()
        .ok()
        .and_then(|v| v.as_f64())
        .map(|v| v as f32)
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(FALLBACK_VIEWPORT_WIDTH_PX)
}

/// The `data-*` attribute [`render_tree`] stamps on the one element it
/// creates (its own `wrapper`) that owns every node the `AppTree` has —
/// kept as a `const`, same precedent as [`TRANSFORM_MARKER_ATTR`], so
/// [`mikui_root_available_width_px`]'s `closest` lookup can never drift
/// from the attribute `render_tree` actually sets.
const ROOT_MARKER_ATTR: &str = "data-mikui-root";

/// `table_el`'s whole `AppTree`'s own real, already-rendered available
/// width — the width `render_tree`'s own `wrapper` element (found by
/// walking up from `table_el` to the nearest [`ROOT_MARKER_ATTR`]
/// ancestor, since a `Table` may be nested arbitrarily deep) is actually
/// given by whatever real host-page layout surrounds it, with `wrapper`'s
/// own computed horizontal padding subtracted (`client_width` includes
/// an element's own padding; what the `AppTree`'s root children are
/// actually offered is `wrapper`'s *content* box).
///
/// This is the one thing the `AppTree` genuinely cannot see for itself —
/// everything *inside* the tree (a `View`'s own `px-8`, `max-w-40`, …) is
/// already resolved correctly by [`crate::measure::table_column_pixel_
/// widths_with_root_width`]'s own `compute_layout` walk from the root,
/// exactly once; feeding in anything measured *inside* that walk (a
/// `Table`'s own immediate DOM parent, say) would resolve the same
/// ancestor a second time (#274 review round 10's finding — see [`apply_
/// table_plan`]'s own doc for the reproduction).
///
/// Returns `None` before `wrapper` has been attached to the document at
/// all (no `closest` match yet) or if `wrapper`'s measured content width
/// isn't positive — callers fall back to a whole-viewport guess either
/// way, same as before this table had anything real to measure.
fn mikui_root_available_width_px(table_el: &Element) -> Option<f32> {
    let selector = format!("[{ROOT_MARKER_ATTR}]");
    let root = table_el.closest(&selector).ok().flatten()?;
    let client_width = root.client_width() as f32;
    let horizontal_padding = crate::utils::window()
        .get_computed_style(&root)
        .ok()
        .flatten()
        .map(|style| computed_px(&style, "padding-left") + computed_px(&style, "padding-right"))
        .unwrap_or(0.0);
    let available = client_width - horizontal_padding;
    (available > 0.0).then_some(available)
}

/// `style.get_property_value(property)`, parsed as a CSS pixel length —
/// every computed `CssStyleDeclaration` padding/margin value is always
/// returned already resolved to a `"<number>px"` string, never a
/// percentage or other unit, so a plain `f32::parse` after stripping the
/// suffix is exact, not a heuristic.
fn computed_px(style: &web_sys::CssStyleDeclaration, property: &str) -> f32 {
    style
        .get_property_value(property)
        .ok()
        .and_then(|v| v.trim_end_matches("px").parse::<f32>().ok())
        .unwrap_or(0.0)
}

/// `el`'s direct child elements, in document order — a thin adapter over
/// `web_sys::HtmlCollection`'s index-based access, used by [`apply_table_
/// plan`] to zip a `Table`'s own section/row/cell DOM structure against
/// the `AppTree` nodes that produced it.
fn element_children(el: &Element) -> Vec<Element> {
    let collection = el.children();
    (0..collection.length())
        .filter_map(|i| collection.item(i))
        .collect()
}

/// Toggles `display: none` on `el` without disturbing any other inline
/// style it may carry (same "append/reconcile, never replace wholesale"
/// posture as [`merge_style`]'s own callers) — [`apply_table_plan`]'s own
/// visibility half.
fn set_hidden_display(el: &Element, hidden: bool) -> Result<(), JsValue> {
    let style = el
        .dyn_ref::<web_sys::HtmlElement>()
        .ok_or_else(|| JsValue::from_str("table descendant is not an HtmlElement"))?
        .style();
    if hidden {
        style.set_property("display", "none")
    } else {
        style.remove_property("display").map(|_| ())
    }
}

/// Recomputes and reapplies `table_id`'s F1 column plan against the
/// *current* `tree` and `table_el`'s current real available width (its
/// parent's `client_width`, falling back to [`viewport_width_px`] only
/// before this table has a parent at all — see the "available width"
/// local variable's own doc, below, for why) — see the `NodeKind::Table`
/// arm's own doc comment (above, in [`render_node`]) for why this exists
/// and what each of its three jobs fixes (#274 review round 9). Called
/// once, right after `table_el`'s section/row/cell children are all
/// appended, and again from [`observe_table_resize`]'s `ResizeObserver`.
///
/// `table_el` must already have every section/row/cell child appended —
/// this zips the tree's own structure against `table_el`'s live DOM
/// children *positionally* (`element_children`), not by any `NodeId`-to-
/// `Element` lookup, which only works because `render_node`'s own
/// recursive construction makes the two exactly isomorphic: one DOM
/// element per section/row/cell node, in the same order, always emitted
/// regardless of visibility (visibility is expressed as `display: none`
/// here, never by omitting the element) — so that correspondence survives
/// every later call of this same function unchanged.
fn apply_table_plan(
    tree: &AppTree,
    table_id: NodeId,
    table_el: &Element,
    document: &Document,
) -> Result<(), JsValue> {
    let Some(table_node) = tree.get(table_id) else {
        return Ok(());
    };
    // #274 review round 10 found that review round 9's own fix (using
    // the table's real parent `client_width` here in place of the
    // browser window's width) was itself wrong, in two ways that share
    // one root cause: this value's two jobs — breakpoint (`hidden`/
    // `md:*`) resolution, and the "available width" fed to the
    // whole-tree `compute_layout` run inside `table_column_pixel_widths`
    // — need *different* inputs, not one shared one.
    //
    // Breakpoints are real CSS media queries (`md:` is Tailwind's own
    // `@media (min-width: 768px)`), always resolved against the
    // *viewport*, never a local container — reproduced directly: a
    // `hidden md:block` cell inside a container narrower than 768px
    // stayed hidden even on a 1024px-wide page, exactly backwards from
    // what a real `@media` rule would do. `viewport_width` below is
    // restored to always being the real window width for this reason.
    //
    // Sizing is different: `table_column_pixel_widths` resolves the
    // table's own box width by walking the *whole tree* from its root
    // with `compute_layout`, picking up every tree-internal ancestor's
    // own padding/`w-*`/`max-w-*` class along the way (the only way to
    // do that before this table is ever attached to the real DOM, when
    // there is nothing yet to measure). An earlier version of this round
    // substituted the table's own real DOM *parent*'s `client_width` in
    // as if it were that *whole tree's* own root budget — wrong whenever
    // that parent is itself inside the tree (not the tree's own outer
    // boundary), because a tree-internal ancestor's padding/`max-width`
    // class would then get applied twice: once by the real DOM producing
    // that measurement, and again by `compute_layout`'s own walk from
    // the root (reproduced: two `flex-1` cells inside a `px-8`-padded
    // 400px outer container and an unpadded inner wrapper settled on
    // 136px columns, not the correct ~168px — `336 - 64` from applying
    // `px-8` twice). [`mikui_root_available_width_px`] instead measures
    // at the whole *tree's* own outer boundary (the `render_tree`
    // wrapper's real DOM parent, stamped `data-mikui-root` — see that
    // function's own doc) — the one thing the tree genuinely cannot see
    // itself — so `compute_layout`'s walk still resolves every
    // tree-internal ancestor exactly once, same as the pre-attachment
    // case, just against a real number instead of a guess.
    let viewport_width = viewport_width_px();
    let root_width = mikui_root_available_width_px(table_el);

    let section_els: Vec<Element> = element_children(table_el)
        .into_iter()
        .filter(|el| el.tag_name().to_lowercase() != "colgroup")
        .collect();
    for (&section_id, section_el) in table_node.children.iter().zip(section_els.iter()) {
        let Some(section_node) = tree.get(section_id) else {
            continue;
        };
        set_hidden_display(
            section_el,
            section_node.resolved.at_viewport(viewport_width).hidden,
        )?;
        let row_els = element_children(section_el);
        for (&row_id, row_el) in section_node.children.iter().zip(row_els.iter()) {
            let Some(row_node) = tree.get(row_id) else {
                continue;
            };
            set_hidden_display(row_el, row_node.resolved.at_viewport(viewport_width).hidden)?;
            let cell_els = element_children(row_el);
            for (&cell_id, cell_el) in row_node.children.iter().zip(cell_els.iter()) {
                let Some(cell_node) = tree.get(cell_id) else {
                    continue;
                };
                set_hidden_display(
                    cell_el,
                    cell_node.resolved.at_viewport(viewport_width).hidden,
                )?;
            }
        }
    }

    // Rebuilt wholesale rather than having each `<col>`'s own width
    // updated in place — the column *count* itself can change between
    // calls (a responsive cell crossing its breakpoint changes how many
    // columns `table_column_pixel_widths` reports), which an in-place
    // update of a fixed-size `<col>` list can't express.
    if let Some(existing) = table_el.query_selector(":scope > colgroup").ok().flatten() {
        table_el.remove_child(&existing)?;
    }
    let widths = match root_width {
        Some(root_width) => crate::measure::table_column_pixel_widths_with_root_width(
            tree,
            viewport_width,
            table_id,
            root_width,
        ),
        None => crate::measure::table_column_pixel_widths(tree, viewport_width, table_id),
    };
    let table_html_el = table_el
        .dyn_ref::<web_sys::HtmlElement>()
        .ok_or_else(|| JsValue::from_str("table element is not an HtmlElement"))?;
    if widths.is_empty() {
        table_html_el.style().remove_property("width").map(|_| ())?;
    } else {
        let colgroup = document.create_element("colgroup")?;
        for width in &widths {
            let col = document.create_element("col")?;
            col.dyn_ref::<web_sys::HtmlElement>()
                .ok_or_else(|| JsValue::from_str("col is not an HtmlElement"))?
                .style()
                .set_property("width", &format!("{width}px"))?;
            colgroup.append_child(&col)?;
        }
        // Must be inserted *before* any `TableSection` child — a
        // `<colgroup>` is only a valid direct child of `<table>` in the
        // position before `<thead>`/`<tbody>`/`<tfoot>`, and the browser
        // silently drops it anywhere else.
        table_el.insert_before(&colgroup, table_el.first_child().as_ref())?;
        // #274 review round 9: CSS2.2's fixed-table-layout algorithm
        // (§17.5.2.1) redistributes any leftover width — the table's own
        // used width (left at `.table`'s `width: 100%` otherwise) minus
        // the sum of its columns' widths — proportionally across every
        // column, silently overriding the very widths the `<colgroup>`
        // above just set whenever the table's box is wider than their
        // sum. Pinning the table's own width to that exact sum leaves
        // nothing left over to redistribute.
        let total_width: f32 = widths.iter().sum();
        table_html_el
            .style()
            .set_property("width", &format!("{total_width}px"))?;
    }
    Ok(())
}

/// Installs the `ResizeObserver` that keeps `table_el`'s [`apply_table_
/// plan`] correct as its available space changes (#274 review round 9).
///
/// Two phases, each its own observer, so a mounted table ever has
/// exactly *one* live subscription, not one more per resize:
///
/// 1. **Attachment detection.** `table_el` has no parent yet the first
///    time this runs — it is called from inside [`render_node`], before
///    this table has been attached to the document at all (see the
///    `NodeKind::Table` arm above) — so [`install_attachment_observer`]
///    watches `table_el` itself, purely to detect *that* attachment (a
///    detached-to-attached transition is itself a resize, of the only
///    element available to watch at that point).
/// 2. **Steady state.** Once that first notification fires, this table
///    has a real parent — the attachment observer `disconnect()`s
///    *itself* (review round 10: an earlier version instead called back
///    into this function unconditionally, which re-installed a brand
///    new parent observer on every single firing of *any* existing
///    observer, compounding without bound) and [`install_steady_state_
///    observer`] takes over, watching the parent exactly once for the
///    rest of the table's life.
///
/// The parent, not `table_el` itself, is what the steady-state observer
/// watches — `apply_table_plan` pins `table_el`'s own inline `width` to
/// F1's exact column-width sum, so once that pin is in place the table's
/// own box no longer passively tracks its container's size the way
/// `.table`'s `width: 100%` would have; a later widening of the real
/// container would never resize `table_el` itself, so an observer
/// watching `table_el` post-attachment would never fire again. The
/// parent is what actually determines "how much space is on offer,"
/// which is exactly the quantity `apply_table_plan`'s own `client_width`
/// read needs to stay current — and reacts to *any* cause of the
/// parent's own size changing (a sidebar opening, …), not just the
/// window, unlike a plain `resize` listener.
fn observe_table_resize(
    owner: &Rc<RefCell<AppTree>>,
    table_id: NodeId,
    table_el: &Element,
    document: &Document,
) {
    match table_el.parent_element() {
        Some(parent) => install_steady_state_observer(owner, table_id, table_el, document, &parent),
        None => install_attachment_observer(owner, table_id, table_el, document),
    }
}

fn install_steady_state_observer(
    owner: &Rc<RefCell<AppTree>>,
    table_id: NodeId,
    table_el: &Element,
    document: &Document,
    parent: &Element,
) {
    let on_resize = Closure::wrap(Box::new({
        let owner = Rc::clone(owner);
        let table_el = table_el.clone();
        let document = document.clone();
        move |_entries: js_sys::Array, _observer: web_sys::ResizeObserver| {
            let tree = owner.borrow();
            let _ = apply_table_plan(&tree, table_id, &table_el, &document);
        }
    })
        as Box<dyn FnMut(js_sys::Array, web_sys::ResizeObserver)>);
    install_resize_observer(parent, &on_resize);
    on_resize.forget();

    // #274 review round 10 adversarial follow-up: the `ResizeObserver`
    // above only fires when `parent`'s own box changes — a real *window*
    // resize that crosses a `sm:`/`md:` breakpoint without `parent`
    // itself changing size (an explicitly fixed-width container, say)
    // would otherwise never be noticed, now that breakpoint resolution
    // and sizing use two different inputs (see `apply_table_plan`'s own
    // doc). One listener per table, installed exactly once here — same
    // "exactly one" bound as the `ResizeObserver` handoff above — via
    // `add_event_listener_with_callback`, not a `window().set_onresize`
    // assignment, which a second mounted `Table` would silently clobber
    // (only one IDL property, last writer wins).
    let on_window_resize = Closure::wrap(Box::new({
        let owner = Rc::clone(owner);
        let table_el = table_el.clone();
        let document = document.clone();
        move |_event: web_sys::Event| {
            let tree = owner.borrow();
            let _ = apply_table_plan(&tree, table_id, &table_el, &document);
        }
    }) as Box<dyn FnMut(web_sys::Event)>);
    if let Err(err) = crate::utils::window()
        .add_event_listener_with_callback("resize", on_window_resize.as_ref().unchecked_ref())
    {
        web_sys::console::warn_1(
            &format!("mikui-web: window resize listener unavailable for Table: {err:?}").into(),
        );
    }
    on_window_resize.forget();
}

fn install_attachment_observer(
    owner: &Rc<RefCell<AppTree>>,
    table_id: NodeId,
    table_el: &Element,
    document: &Document,
) {
    let owner = Rc::clone(owner);
    let table_el_for_closure = table_el.clone();
    let document = document.clone();
    let on_resize = Closure::wrap(Box::new(
        move |_entries: js_sys::Array, observer: web_sys::ResizeObserver| {
            let tree = owner.borrow();
            let _ = apply_table_plan(&tree, table_id, &table_el_for_closure, &document);
            // Still detached (shouldn't happen — a `ResizeObserver`
            // notification implies a real box, which implies
            // attachment — but left as a no-op retry rather than an
            // assumption): keep this same observer watching `table_el`
            // for a later attempt.
            if let Some(parent) = table_el_for_closure.parent_element() {
                observer.disconnect();
                install_steady_state_observer(
                    &owner,
                    table_id,
                    &table_el_for_closure,
                    &document,
                    &parent,
                );
            }
        },
    )
        as Box<dyn FnMut(js_sys::Array, web_sys::ResizeObserver)>);
    install_resize_observer(table_el, &on_resize);
    on_resize.forget();
}

fn install_resize_observer(
    target: &Element,
    on_resize: &Closure<dyn FnMut(js_sys::Array, web_sys::ResizeObserver)>,
) {
    match web_sys::ResizeObserver::new(on_resize.as_ref().unchecked_ref()) {
        Ok(observer) => observer.observe(target),
        // Mirrors `canvas.rs`'s own `ResizeObserver::new` call (#277): a
        // browser old enough to lack it still gets this table's
        // mount-time plan, just never a later correction/re-application
        // — degrading, not failing to render at all.
        Err(err) => web_sys::console::warn_1(
            &format!("mikui-web: ResizeObserver unavailable for Table: {err:?}").into(),
        ),
    }
}

/// Set the ARIA attributes [`mikui_a11y::aria_attributes_for_semantics`]
/// derives for `node` onto the element just rendered for it — #605's
/// `mikui-web` half of issue #68's web adapter (the `mikui-wgpu`/native
/// `AccessKit` half stays separately tracked, blocked on #56).
///
/// It never reads or clears an attribute a node's own render path set
/// that isn't one of the five this function owns (`aria-invalid` on
/// `TextField`, the native `disabled`/`src` et al.), since none of those
/// overlap with `role`/`aria-label`/`aria-labelledby`/`aria-disabled`/
/// `tabindex`. Those five it *fully reconciles* — set when the derived
/// [`mikui_a11y::AriaAttributes`] carries a value, removed when it
/// doesn't — rather than only ever adding (#605 review): a
/// `NodeKind::Custom` renderer that opted into the generated semantics
/// (`apply_generic_aria` above, gated on
/// [`mikui_runtime::custom_has_explicit_access_hint`]) may have already
/// set one of these itself, e.g. `aria-disabled="true"` on its own
/// element before this function ever sees it. A hint saying
/// `disabled: false` resolves to `AriaAttributes::disabled == None`
/// (`attribute_pairs()` omits a `false` value as redundant-with-absence
/// noise — see that field's own doc comment), which previously meant
/// *no attribute pair to set*, not *clear the stale one* — the fully
/// opted-in node still read as disabled. Same bug, same fix, for `role`
/// turning `generic` (`AriaAttributes::label` is `None` there — ARIA 1.2
/// prohibits naming the `generic` role,
/// <https://www.w3.org/TR/wai-aria-1.2/#generic>): a previously-named
/// custom element's old `aria-label` — or `aria-labelledby`, the other
/// name source that same prohibition covers and that `AriaAttributes`
/// never emits at all, so it is always cleared on an opted-in node —
/// used to survive the role change untouched, which is exactly the
/// prohibited state the role change was supposed to produce. Note what
/// this deliberately does *not* reconcile: a renderer's own native
/// `disabled` attribute (as opposed to `aria-disabled`) is left alone
/// even when a hint contradicts it, since flipping it would change real
/// interactive behavior (click/focus suppression), not just what
/// assistive tech announces — out of scope for an *accessibility*
/// attributes pass. A node this module creates fresh every render
/// (every built-in `NodeKind`) never has a stale value of its own to
/// clear, so this is a no-op difference for every caller except an
/// opted-in `Custom` — which is also the only case
/// [`mikui_runtime::custom_has_explicit_access_hint`] lets reach this
/// function with pre-existing attributes at all; an unhinted `Custom`
/// never calls this function and stays untouched exactly as before.
///
/// **Deliberately skips `aria-label` for `NodeKind::TextField`** (#605
/// review, fourth round, replacing three earlier rounds' worth of
/// resolve-and-remove machinery — `resolve_native_label_associations`
/// and friends, all deleted): `semantics.rs` derives a `TextField`'s
/// only name source today from its own `placeholder`, which
/// `render_text_field` already sets as a real HTML attribute. Per
/// HTML-AAM's accessible-name computation for a text input
/// (<https://www.w3.org/TR/html-aam-1.0/#input-type-text-input-type-password-input-type-search-input-type-tel-input-type-url-accessible-name-computation>),
/// the browser *already* falls back to `placeholder` itself — below
/// `aria-label`/`aria-labelledby`, any associated `<label>`, and
/// `title` — and does so live, recomputed by the browser's own
/// accessibility tree on every DOM change. Setting `aria-label` to that
/// same value here would only duplicate that native fallback while also
/// permanently outranking a real native label per the accname
/// computation order
/// (<https://www.w3.org/TR/accname-1.2/#computation-steps>) — including
/// one that doesn't exist yet when this function runs, which no
/// synchronous resolve-and-remove pass can ever see no matter how it's
/// timed (the fourth review round's actual finding: a host mounting
/// this tree's `wrapper` underneath its own existing `<label>`, or
/// adding a `<label for="...">` to the document sometime after render,
/// both left the generated `aria-label` in place and winning). Omitting
/// the attribute entirely gets every one of those cases right for free,
/// with no code here at all.
fn apply_aria_attributes(element: &Element, node: &mikui_runtime::Node) -> Result<(), JsValue> {
    let semantics = mikui_runtime::access_semantics(node);
    let aria = mikui_a11y::aria_attributes_for_semantics(&semantics);
    let is_text_field = matches!(node.kind, NodeKind::TextField(_));
    let pairs: Vec<(&str, String)> = aria
        .attribute_pairs()
        .into_iter()
        .filter(|(name, _)| *name != "aria-label" || !is_text_field)
        .collect();
    for name in [
        "role",
        "aria-label",
        "aria-labelledby",
        "aria-disabled",
        "tabindex",
    ] {
        match pairs.iter().find(|(n, _)| *n == name) {
            Some((_, value)) => element.set_attribute(name, value)?,
            None if element.has_attribute(name) => element.remove_attribute(name)?,
            None => {}
        }
    }
    Ok(())
}

/// Append `css` to `existing`'s own `style` attribute value rather than
/// replacing it outright (#267 review follow-up) — both `render_node`
/// (above) and `render_tree`'s own root-transform application share this,
/// since each can hand back an element that already carries a `style`
/// attribute the new declaration must not clobber. Extracted as pure Rust,
/// with no `Document`/`Element` of its own, specifically so this merge rule
/// can be unit tested natively — unlike the DOM-touching call sites around
/// it (see `tests::` module doc for why those need `tests/web_smoke.rs`'s
/// `wasm_bindgen_test` harness instead).
fn merge_style(existing: Option<&str>, css: String) -> String {
    match existing {
        Some(existing) if !existing.is_empty() => {
            let separator = if existing.trim_end().ends_with(';') {
                " "
            } else {
                "; "
            };
            format!("{existing}{separator}{css}")
        }
        _ => css,
    }
}

/// The `data-*` attribute [`ensure_transformable_box`] stamps on an element
/// that needs the CSS fallback [`ensure_transform_fallback_stylesheet`]
/// injects — kept as a `const` so the Rust-side marking and the CSS
/// attribute-selector that reads it back can never drift apart.
const TRANSFORM_MARKER_ATTR: &str = "data-mikui-transform";

/// `id` of the single `<style>` [`ensure_transform_fallback_stylesheet`]
/// injects into `<head>` — used only to make that injection idempotent.
const TRANSFORM_FALLBACK_STYLE_ID: &str = "mikui-transform-fallback-style";

/// Review follow-up (#267): CSS `transform` (`rotate()`/`scale()`) is a
/// documented no-op on a non-replaced *inline* box — the spec's own
/// wording, not a browser quirk — so a `rotation`/`scale` applied to an
/// element whose resolved `display` is plain `inline` (the built-in
/// `"badge"` `<span>`'s own browser default, since neither this crate's
/// opt-in `DEFAULT_COMPONENT_CSS` nor the UA stylesheet gives it one) was
/// silently swallowed: `set_scale(badge, 0.0)` left it fully visible.
/// `opacity` has no such restriction (it applies to inline boxes fine), so
/// this only triggers for an active rotation/scale.
///
/// **Round 2 of this fix (review follow-up):** round 1 checked the
/// element's resolved `display` via `getComputedStyle` right here, inline.
/// That check could never fire — `render_node`/`render_tree` build every
/// element bottom-up while fully detached from `document` (the caller only
/// attaches the finished subtree *after* `render_tree` returns, e.g.
/// `high_level::Mikui::run`'s own `renderer().append_child(&wrapper)`), and
/// per the CSSOM spec `getComputedStyle` on an element that "is not being
/// rendered" returns an empty `CSSStyleDeclaration` — every property,
/// `display` included, reads back `""`, never `"inline"`. The round-1 fix
/// shipped untested against a real browser and silently never applied.
///
/// Fixed by moving the decision to pure, connection-independent
/// information — the element's own tag name, checked via
/// [`is_naturally_inline_tag`] — and the actual *application* to a single
/// CSS rule ([`ensure_transform_fallback_stylesheet`]) built to lose to
/// *any* other author rule touching `display`, regardless of load order.
///
/// Two attempts at that rule failed empirically against
/// `transformed_toggle_keeps_its_own_inline_flex_display`
/// (`tests/transform_attrs.rs`, run for real in headless Chrome each time,
/// not just compiled) before landing on the one below:
///
/// 1. **Wrapped in `@layer mikui-transform-fallback { ... }`, appended to
///    `<head>`.** Lost: `styles.css` wraps `DEFAULT_COMPONENT_CSS` *itself*
///    in `@layer mikui-defaults { ... }`, so `.toggle`'s own
///    `:where(.toggle) { display: inline-flex; }` is a named-layer rule
///    too — and for two named layers, cross-layer priority for
///    normal-weight declarations goes to whichever layer's name was
///    declared **later** in the document. Appending means ours loads
///    after `DEFAULT_COMPONENT_CSS` has typically already loaded, so ours
///    was the later-declared layer, and ours won.
/// 2. **Unwrapped `:where([data-mikui-transform]) { ... }`, prepended as
///    `<head>`'s first child.** Lost the same way, for the opposite
///    reason: an element with no `@layer` at all is unconditionally
///    treated as being in the cascade's implicit *final* layer, which
///    always outranks every named layer regardless of specificity or
///    source order — so being unlayered alone made ours win over
///    `.toggle`'s layered rule, no matter where in `<head>` it sat.
///
/// The fix needs *both* properties attempt 1 and attempt 2 each got half
/// right: it must be inside a **named layer** (unlike attempt 2), so an
/// unlayered host rule — no `@layer` at all, e.g. a plain example
/// stylesheet's `.badge.parity-badge { display: inline-flex; }` — always
/// outranks it regardless of order; and that layer's name must be
/// **prepended**, not appended (unlike attempt 1), so it is always the
/// *first*-declared layer in the document. Layer order is fixed by each
/// name's first appearance, not by when its content happens to run or
/// load, so forcing our own layer's declaration to the very front of
/// `<head>` — regardless of whether this function runs before or after a
/// host loads its own CSS — guarantees `mikui-transform-fallback` is
/// always the earliest-declared (hence lowest-priority) layer, and
/// `mikui-defaults`, or any other named layer a host later declares,
/// always outranks it. A plain `<span>` with no competing rule at all
/// still beats the UA stylesheet's own `display: inline` default, since
/// any author-origin rule, layered or not, outranks the separate,
/// lower-priority UA origin.
fn ensure_transformable_box(
    document: &Document,
    element: &Element,
    transform: &mikui_runtime::Transform,
) -> Result<(), JsValue> {
    if transform.rotation == 0.0 && transform.scale == 1.0 {
        return Ok(());
    }
    if !is_naturally_inline_tag(&element.tag_name()) {
        return Ok(());
    }
    ensure_transform_fallback_stylesheet(document)?;
    element.set_attribute(TRANSFORM_MARKER_ATTR, "")?;
    Ok(())
}

/// HTML tags whose UA-default `display` is a non-replaced *inline* box —
/// exactly the box CSS `transform` is a documented no-op on (see
/// [`ensure_transformable_box`]'s own doc). Checked by tag name rather than
/// `getComputedStyle`, which needs a connected element to resolve anything
/// at all. Not exhaustive over every inline HTML element, just the ones a
/// built-in renderer in this module — `"badge"`'s `<span>`, `"toggle"`'s
/// `<label>` wrapper — or a plausible downstream `NodeKind::Custom` one
/// actually produces; `Element::tag_name()` is always upper-case for an
/// HTML-namespace element, so the comparison is too.
fn is_naturally_inline_tag(tag_name: &str) -> bool {
    matches!(
        tag_name,
        "SPAN"
            | "A"
            | "LABEL"
            | "B"
            | "I"
            | "EM"
            | "STRONG"
            | "SMALL"
            | "U"
            | "SUB"
            | "SUP"
            | "ABBR"
            | "CITE"
            | "CODE"
            | "MARK"
            | "Q"
            | "TIME"
            | "VAR"
            | "KBD"
            | "SAMP"
    )
}

/// Idempotently injects the one CSS rule [`ensure_transformable_box`]'s
/// `data-mikui-transform` marker needs to actually take effect — see that
/// function's own doc for why a runtime `getComputedStyle` check can't do
/// this job instead, and for why the rule is unlayered, zero-specificity,
/// and *prepended* rather than appended. Guarded by
/// [`TRANSFORM_FALLBACK_STYLE_ID`] so calling this once per transformed
/// node (the common case) only ever creates and inserts the `<style>`
/// element the first time, regardless of how many times
/// `render_node`/`render_tree` call it across however many trees share one
/// `document`.
fn ensure_transform_fallback_stylesheet(document: &Document) -> Result<(), JsValue> {
    if document
        .get_element_by_id(TRANSFORM_FALLBACK_STYLE_ID)
        .is_some()
    {
        return Ok(());
    }
    let style = document.create_element("style")?;
    style.set_id(TRANSFORM_FALLBACK_STYLE_ID);
    style.set_text_content(Some(&format!(
        "@layer mikui-transform-fallback {{ :where([{TRANSFORM_MARKER_ATTR}]) {{ display: inline-block; }} }}"
    )));
    let head = document.head().ok_or_else(|| {
        JsValue::from_str("document has no <head> to inject the transform fallback stylesheet into")
    })?;
    head.insert_before(&style, head.first_child().as_ref())?;
    Ok(())
}

/// Build `id`'s inline `style` attribute value for its `#267`
/// rotation/scale/opacity (`None` for the identity transform every node
/// starts with) — the one deliberate exception to this module's "styling
/// flows through CSS classes, not inline `style`" convention (ADR 0015).
/// That convention holds for `padding`/`color`/etc., which are each a
/// finite, themeable set of utility classes (`p-4`, `bg-primary`, …); a
/// rotation/scale/opacity set from live host state every frame (a
/// needle-style indicator with no animation curve, just a value) has no
/// such finite set to route through — a `rotate-23deg` class generated on
/// the fly for every distinct angle a host ever sets would just be a less
/// direct way of writing the same inline style this function builds.
///
/// CSS's `rotate()`/`scale()` both default `transform-origin` to the
/// element's own box center (`50% 50%`), which is exactly the "node's own
/// laid-out rect center" pivot [`mikui_runtime::Transform`]'s own doc
/// comment specifies — so this never sets `transform-origin` explicitly;
/// the browser's default already matches the contract. `rotation` is
/// already radians (same unit the contract stores), and CSS's `rad` angle
/// unit takes that value verbatim — no degree conversion needed.
///
/// `opacity` is emitted as `calc(var(--mikui-disabled-opacity, 1) * …)`,
/// not a plain number (#267 review follow-up): an inline `style` always
/// outranks a class/pseudo-class rule in specificity, so a disabled
/// `Button`/`TextField`'s own CSS dim (`styles.css`'s `button.btn:disabled`/
/// `.text-field:disabled`, which set that same custom property rather than
/// `opacity` directly for exactly this reason) would otherwise be replaced
/// outright by this inline value instead of multiplying with it — e.g.
/// nudging a disabled control's `set_opacity` from `1.0` to `0.99` would
/// make it read back *more* opaque than its disabled dim alone, not
/// slightly less. `var(..., 1)`'s fallback keeps this a no-op multiply on
/// every element that carries no such custom property.
fn transform_css(transform: &mikui_runtime::Transform) -> Option<String> {
    if transform.is_identity() {
        return None;
    }
    let mut css = String::new();
    if transform.rotation != 0.0 || transform.scale != 1.0 {
        css.push_str("transform:");
        if transform.rotation != 0.0 {
            css.push_str(&format!(" rotate({}rad)", transform.rotation));
        }
        if transform.scale != 1.0 {
            css.push_str(&format!(" scale({})", transform.scale));
        }
        css.push(';');
    }
    if transform.opacity != 1.0 {
        if !css.is_empty() {
            css.push(' ');
        }
        css.push_str(&format!(
            "opacity:calc(var(--mikui-disabled-opacity, 1) * {});",
            transform.opacity
        ));
    }
    // `is_identity()` already returned early unless at least one field
    // differs from the default, so one of the two blocks above always ran.
    debug_assert!(!css.is_empty());
    Some(css)
}

#[cfg(test)]
mod transform_css_tests {
    use super::transform_css;
    use mikui_runtime::Transform;

    #[test]
    fn identity_produces_no_style() {
        assert_eq!(transform_css(&Transform::default()), None);
    }

    #[test]
    fn rotation_only() {
        let t = Transform {
            rotation: 1.5,
            ..Transform::default()
        };
        assert_eq!(
            transform_css(&t),
            Some("transform: rotate(1.5rad);".to_string())
        );
    }

    #[test]
    fn scale_only() {
        let t = Transform {
            scale: 2.0,
            ..Transform::default()
        };
        assert_eq!(transform_css(&t), Some("transform: scale(2);".to_string()));
    }

    #[test]
    fn opacity_only() {
        let t = Transform {
            opacity: 0.5,
            ..Transform::default()
        };
        assert_eq!(
            transform_css(&t),
            Some("opacity:calc(var(--mikui-disabled-opacity, 1) * 0.5);".to_string())
        );
    }

    #[test]
    fn rotation_and_scale_combine_in_one_transform_declaration() {
        let t = Transform {
            rotation: 1.0,
            scale: 0.5,
            ..Transform::default()
        };
        assert_eq!(
            transform_css(&t),
            Some("transform: rotate(1rad) scale(0.5);".to_string())
        );
    }

    #[test]
    fn rotation_scale_and_opacity_all_combine() {
        let t = Transform {
            rotation: 1.0,
            scale: 2.0,
            opacity: 0.25,
        };
        assert_eq!(
            transform_css(&t),
            Some(
                "transform: rotate(1rad) scale(2); opacity:calc(var(--mikui-disabled-opacity, 1) * 0.25);"
                    .to_string()
            )
        );
    }

    #[test]
    fn negative_rotation_is_preserved() {
        let t = Transform {
            rotation: -0.5,
            ..Transform::default()
        };
        assert_eq!(
            transform_css(&t),
            Some("transform: rotate(-0.5rad);".to_string())
        );
    }
}

#[cfg(test)]
mod merge_style_tests {
    use super::merge_style;

    #[test]
    fn no_existing_style_returns_the_new_css_verbatim() {
        assert_eq!(
            merge_style(None, "opacity:0.5;".to_string()),
            "opacity:0.5;"
        );
    }

    #[test]
    fn empty_existing_style_returns_the_new_css_verbatim() {
        assert_eq!(
            merge_style(Some(""), "opacity:0.5;".to_string()),
            "opacity:0.5;"
        );
    }

    #[test]
    fn existing_style_without_a_trailing_semicolon_gets_a_separating_semicolon() {
        assert_eq!(
            merge_style(Some("color: red"), "opacity:0.5;".to_string()),
            "color: red; opacity:0.5;"
        );
    }

    #[test]
    fn existing_style_with_a_trailing_semicolon_gets_only_a_space() {
        assert_eq!(
            merge_style(Some("color: red;"), "opacity:0.5;".to_string()),
            "color: red; opacity:0.5;"
        );
    }

    #[test]
    fn existing_style_with_trailing_whitespace_after_the_semicolon_is_still_detected() {
        assert_eq!(
            merge_style(Some("color: red;  "), "opacity:0.5;".to_string()),
            "color: red;   opacity:0.5;"
        );
    }
}

/// Render a `"badge"` `NodeKind::Custom` node (#580) as a `<span>` carrying
/// semantic class names — `badge badge-{variant}[ badge-sm]`, mirroring the
/// `.btn`/`.btn-{variant}` convention [`render_button`] already
/// establishes. Like `Button`'s own variant colors, the actual chrome is an
/// application-level CSS concern (see `examples/shadcn-parity/mikui.css`'s
/// `.btn-primary` etc.) rather than something `DEFAULT_COMPONENT_CSS`
/// ships — `crates/web/styles.css` only carries *structural* opt-in
/// defaults (`.card`, `.text-field`, …), never per-variant color recipes.
/// A badge has no children (same leaf shape as `mikui_wgpu::components::
/// badge`), so this never recurses.
fn render_badge(
    node: &mikui_runtime::Node,
    props: &serde_json::Value,
    document: &Document,
) -> Result<Element, JsValue> {
    let label = props
        .get("label")
        .and_then(|v| v.as_str())
        .unwrap_or("badge");
    let variant = props
        .get("variant")
        .and_then(|v| v.as_str())
        .unwrap_or("default");
    let size = props
        .get("size")
        .and_then(|v| v.as_str())
        .unwrap_or("default");

    let variant_class = match variant {
        "destructive" => "badge-destructive",
        "outline" => "badge-outline",
        "secondary" => "badge-secondary",
        "ghost" => "badge-ghost",
        "link" => "badge-link",
        // Unknown variant strings fall back to "default", mirroring
        // `mikui_wgpu::bridge::builtins::badge_variant`'s own fallback.
        _ => "badge-default",
    };

    let mut class = format!("badge {variant_class}");
    if size == "sm" {
        class.push_str(" badge-sm");
    }
    if !node.class.raw().is_empty() {
        class.push(' ');
        class.push_str(node.class.raw());
    }

    let el = document.create_element("span")?;
    el.set_class_name(&class);
    el.set_text_content(Some(label));
    Ok(el)
}

/// Render a `"toggle"` `NodeKind::Custom` node (#580) as a real
/// `<input type="checkbox" role="switch">`, labeled `<label>` wrapper.
///
/// Unlike every other backend's activation path (console Space/Enter,
/// `mikui-wgpu`'s click dispatch), this one leans on the *browser's own*
/// native checkbox click-to-flip semantics — the same choice this crate
/// already makes for `TextField`'s typing and `ScrollArea`'s scrolling —
/// rather than replaying the click through `mikui_core::headless::Toggle`
/// by hand. The `onchange` handler still calls `mikui_core::components::
/// toggle::activate` (via [`sync_toggle`]) so the tree's own `checked` prop
/// and `on_change` firing go through the *same* single write-back path
/// every other backend uses — it's how the native click gets reflected
/// back into the tree, not a second implementation of the flip itself
/// (`activate`'s flip and the browser's native toggle agree by
/// construction: both start from the same `checked` value).
fn render_toggle(
    node: &mikui_runtime::Node,
    id: NodeId,
    props: &serde_json::Value,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let label = props.get("label").and_then(|v| v.as_str()).unwrap_or("");
    let checked = props
        .get("checked")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let disabled = props
        .get("disabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let wrapper = document.create_element("label")?;
    let class = if node.class.raw().is_empty() {
        "toggle".to_string()
    } else {
        format!("toggle {}", node.class.raw())
    };
    wrapper.set_class_name(&class);

    let input = document
        .create_element("input")?
        .dyn_into::<web_sys::HtmlInputElement>()?;
    input.set_type("checkbox");
    input.set_class_name("toggle-input");
    input.set_checked(checked);
    input.set_disabled(disabled);
    // shadcn's `Switch` is semantically a switch, not a plain checkbox.
    input.set_attribute("role", "switch")?;

    // Same "no handler installed on a disabled control" choice
    // `render_button` makes — native `disabled` already suppresses the
    // click/change event entirely.
    if !disabled {
        let owner = Rc::clone(owner);
        let node_index = id.index();
        let node_generation = id.generation();
        let onchange = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            sync_toggle(&owner, node_index, node_generation);
        }) as Box<dyn FnMut(_)>);
        input.set_onchange(Some(onchange.as_ref().unchecked_ref()));
        onchange.forget();
    }

    wrapper.append_child(&input)?;
    if !label.is_empty() {
        let text = document.create_element("span")?;
        text.set_class_name("toggle-label");
        text.set_text_content(Some(label));
        wrapper.append_child(&text)?;
    }
    Ok(wrapper)
}

/// Drive `mikui_core::components::toggle::activate` for the `"toggle"`
/// node at `(index, generation)` in `owner`, then fire whichever action it
/// returns — the `onchange` half of [`render_toggle`]'s write-back,
/// mirroring [`fire_action`]'s own per-mount `owner` clone and the same
/// `'static` closure-capture reason (#305) [`sync_text_field`] documents.
fn sync_toggle(owner: &Rc<RefCell<AppTree>>, index: u32, generation: u32) {
    let id = NodeId::from_raw(index, generation);
    let action = mikui_core::components::toggle::activate(&mut owner.borrow_mut(), id);
    let Some(action_id) = action else {
        return;
    };
    let mut ctx = owner.borrow().actions().fire(action_id);
    if ctx.is_dirty() {
        owner.borrow_mut().mark_dirty();
    }
    ctx.drain_emitted();
}

/// Render a `"slider"` `NodeKind::Custom` node (#580/#598) as a real
/// `<input type="range">`.
///
/// Leans on the browser's own native range-slider click/drag pointer
/// handling — the same "native primitive" choice [`render_toggle`] makes
/// for `checkbox`/`switch` — rather than replaying pointer events through
/// `mikui_core::headless::Slider` by hand. Listens on `oninput` (fires on
/// every drag tick), not `onchange` (fires once on release): `Slider` has
/// no `on_change`/action to fire at all (see `mikui_core::components::
/// Slider`'s own doc), so there is nothing a release-only listener would
/// buy over a live one — a live `oninput` keeps the tree's own `value`
/// prop (what a sibling reading the `NodeId` back would see) from lagging
/// a whole drag behind what the user is already looking at on screen.
/// Keyboard handling is *not* left to the browser (see the `onkeydown`
/// listener below) — `step="any"` always being in effect leaves the
/// browser with no real grid to step by on its own, so every keypress is
/// replayed through core's own entry points instead.
fn render_slider(
    node: &mikui_runtime::Node,
    id: NodeId,
    props: &serde_json::Value,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    // `mikui_core::headless::Slider` stores everything as `f32` — read
    // back and cast to `f32` *before* formatting for the native element,
    // not just `.as_f64()`: `serde_json::json!(f32_value)` widens to
    // `f64` with that `f32`'s own binary noise along for the ride (e.g.
    // `0.1_f32` widens to `0.10000000149011612_f64`), and formatting that
    // noisy `f64` directly into `min`/`max`/`value` would carry it into
    // the DOM. `f32`'s `Display` always produces the shortest decimal that
    // round-trips back to the same `f32` (`0.1_f32.to_string()` is exactly
    // `"0.1"`), which is what the native element needs to agree with
    // core's. `step` itself is never read here any more — see the
    // `input.set_step("any")` call below for why.
    let min = props.get("min").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let max = props.get("max").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
    let value = props.get("value").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let disabled = props
        .get("disabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let input = document
        .create_element("input")?
        .dyn_into::<web_sys::HtmlInputElement>()?;
    input.set_type("range");
    let class = if node.class.raw().is_empty() {
        "slider".to_string()
    } else {
        format!("slider {}", node.class.raw())
    };
    input.set_class_name(&class);
    input.set_min(&min.to_string());
    input.set_max(&max.to_string());
    // Always `"any"`, never the real `step` — see this function's own doc
    // above the (now unconditional) `onkeydown` handler below for why: the
    // alternative (classifying a grid as "even" and trusting the native
    // `step` only then) was a tolerance heuristic over `f32` arithmetic,
    // and #598 review round 2 found a real `min`/`max`/`step` triple it
    // misclassified (min=0, max=10.0005, step=1 — gap 0.0005 under the
    // 1e-3 tolerance, so wrongly "aligned"). Driving every interaction
    // through `mikui_core::headless::Slider`'s own snapping unconditionally
    // (this input's `step` never constrains anything; `oninput`/
    // `onkeydown` below do all the real discretization) has no
    // classification to get wrong.
    input.set_step("any");
    input.set_value(&value.to_string());
    input.set_disabled(disabled);

    // Same "no handler installed on a disabled control" choice
    // `render_toggle` makes.
    if !disabled {
        let node_index = id.index();
        let node_generation = id.generation();
        let owner_for_input = Rc::clone(owner);
        let oninput = Closure::wrap(Box::new(move |event: web_sys::Event| {
            let Some(target) = event.target() else {
                return;
            };
            let Ok(input) = target.dyn_into::<web_sys::HtmlInputElement>() else {
                return;
            };
            let Ok(dragged_value) = input.value().parse::<f64>() else {
                return;
            };
            sync_slider(
                &owner_for_input,
                node_index,
                node_generation,
                &input,
                dragged_value,
            );
        }) as Box<dyn FnMut(_)>);
        input.set_oninput(Some(oninput.as_ref().unchecked_ref()));
        oninput.forget();

        // With `step="any"` always in effect now (see above), the
        // browser's own arrow/Home/End/PageUp/PageDown handling no longer
        // agrees with `mikui_core::headless::Slider`'s real step — its
        // fallback granularity for an unstepped range is an
        // implementation-defined guess, not `step`, so left alone it can
        // get keyboard users stuck re-landing on the same snapped value
        // every press. Replay the same keys through core's own entry
        // points instead, exactly as every other backend's keyboard path
        // already does, and reflect the result back into the control
        // ourselves — installed unconditionally (not gated on whether the
        // grid happens to already line up evenly), the same reasoning
        // `step="any"` above is now set unconditionally for.
        let owner = Rc::clone(owner);
        let onkeydown = Closure::wrap(Box::new(move |event: web_sys::KeyboardEvent| {
            let id = NodeId::from_raw(node_index, node_generation);
            let mut tree = owner.borrow_mut();
            match event.key().as_str() {
                "ArrowRight" | "ArrowUp" => {
                    mikui_core::components::slider::increment(&mut tree, id)
                }
                "ArrowLeft" | "ArrowDown" => {
                    mikui_core::components::slider::decrement(&mut tree, id)
                }
                "PageUp" => mikui_core::components::slider::page_increment(&mut tree, id),
                "PageDown" => mikui_core::components::slider::page_decrement(&mut tree, id),
                "Home" => mikui_core::components::slider::jump_to_min(&mut tree, id),
                "End" => mikui_core::components::slider::jump_to_max(&mut tree, id),
                _ => return,
            }
            event.prevent_default();
            let Some(node) = tree.get(id) else {
                return;
            };
            let mikui_runtime::NodeKind::Custom { props, .. } = &node.kind else {
                return;
            };
            let Some(new_value) = props
                .get("value")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
            else {
                return;
            };
            let Some(target) = event.target() else {
                return;
            };
            let Ok(input) = target.dyn_into::<web_sys::HtmlInputElement>() else {
                return;
            };
            input.set_value(&new_value.to_string());
        }) as Box<dyn FnMut(_)>);
        input.set_onkeydown(Some(onkeydown.as_ref().unchecked_ref()));
        onkeydown.forget();
    }

    Ok(input.into())
}

/// Drive `mikui_core::components::slider::set_value` for the `"slider"`
/// node at `(index, generation)` in `owner` — the `oninput` half of
/// [`render_slider`]'s write-back. No action to fire (unlike
/// [`sync_toggle`]/[`sync_segmented_select`]): `Slider` has no
/// `on_change` at all.
fn sync_slider(
    owner: &Rc<RefCell<AppTree>>,
    index: u32,
    generation: u32,
    input: &web_sys::HtmlInputElement,
    dragged_value: f64,
) {
    let id = NodeId::from_raw(index, generation);
    mikui_core::components::slider::set_value(&mut owner.borrow_mut(), id, dragged_value as f32);

    // `set_value` just snapped `dragged_value` through `mikui_core::
    // headless::Slider::snap` and wrote the *authoritative* result back
    // into the tree's own `value` prop — not necessarily `dragged_value`
    // itself (every value this headless type ever stores is already
    // grid-aligned except possibly `min`/`max`, by that function's own
    // design). Read it back and reflect it into the native control: with
    // `step="any"` always in effect now (see `render_slider`'s own doc),
    // `input.value()` is otherwise the *raw*, continuous position the
    // pointer landed on, not the discretized one the rest of the
    // application now considers this slider's value — e.g. one real-world
    // drag tick can land between two step points, which `oninput` must
    // still visibly snap to one of them, the same as a native
    // step-constrained input would (just computed by us, not the browser,
    // now that the native `step` never does any grid-snapping at all).
    let tree = owner.borrow();
    let Some(node) = tree.get(id) else {
        return;
    };
    let mikui_runtime::NodeKind::Custom { props, .. } = &node.kind else {
        return;
    };
    let authoritative_value = props.get("value").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    input.set_value(&authoritative_value.to_string());
}

/// Render a `"segmented_select"` `NodeKind::Custom` node (#580/#598) as a
/// `role="radiogroup"` of `role="radio"` buttons — one per option,
/// `aria-checked` on the selected one — the W3C APG single-select
/// "radio group" pattern, matching the exactly-one-selected semantics
/// `mikui_core::headless::SegmentedSelect` already enforces (unlike a
/// multi-select `aria-pressed` toggle-button group). Click-driven only
/// (no arrow-key roving tabindex yet), same scope `render_toggle`'s
/// click-only web wiring keeps.
///
/// `mikui-web`'s DOM mode has no tree-driven re-render yet (`Mikui::run`'s
/// own module doc: "full re-render is a Sprint 5+ follow-up") — unlike
/// `render_toggle`'s native checkbox, which flips its own `checked` state
/// without any help, a `role="radio"` button has no native checked state
/// of its own. So each option's `onclick` updates every sibling's
/// `aria-checked` directly (via the shared `buttons` list below) rather
/// than relying on a redraw that doesn't happen yet — the new value is
/// always just the clicked option's own index, since `segmented_select::
/// select` always writes the exact index it's given (clamped, but every
/// index here is already in range).
fn render_segmented_select(
    node: &mikui_runtime::Node,
    id: NodeId,
    props: &serde_json::Value,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let options: Vec<String> = props
        .get("options")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let selected = props.get("selected").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let disabled = props
        .get("disabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let group = document.create_element("div")?;
    let class = if node.class.raw().is_empty() {
        "segmented-select".to_string()
    } else {
        format!("segmented-select {}", node.class.raw())
    };
    group.set_class_name(&class);
    group.set_attribute("role", "radiogroup")?;

    let mut buttons = Vec::with_capacity(options.len());
    for (option_index, option) in options.iter().enumerate() {
        let button = document
            .create_element("button")?
            .dyn_into::<web_sys::HtmlButtonElement>()?;
        button.set_type("button");
        button.set_class_name("segmented-select-option");
        button.set_text_content(Some(option));
        button.set_attribute("role", "radio")?;
        button.set_attribute(
            "aria-checked",
            if option_index == selected {
                "true"
            } else {
                "false"
            },
        )?;
        button.set_disabled(disabled);
        group.append_child(&button)?;
        buttons.push(button);
    }

    if !disabled {
        let buttons = Rc::new(buttons);
        for (option_index, button) in buttons.iter().enumerate() {
            let owner = Rc::clone(owner);
            let buttons = Rc::clone(&buttons);
            let node_index = id.index();
            let node_generation = id.generation();
            let onclick = Closure::wrap(Box::new(move |_event: web_sys::Event| {
                sync_segmented_select(&owner, node_index, node_generation, option_index);
                for (i, sibling) in buttons.iter().enumerate() {
                    let checked = if i == option_index { "true" } else { "false" };
                    let _ = sibling.set_attribute("aria-checked", checked);
                }
            }) as Box<dyn FnMut(_)>);
            button.set_onclick(Some(onclick.as_ref().unchecked_ref()));
            onclick.forget();
        }
    }

    Ok(group)
}

/// Drive `mikui_core::components::segmented_select::select` for the
/// `"segmented_select"` node at `(index, generation)` in `owner`, then
/// fire whichever action it returns — the `onclick` half of
/// [`render_segmented_select`]'s write-back, mirroring [`sync_toggle`].
/// The visual `aria-checked` update is the caller's own responsibility
/// (see [`render_segmented_select`]'s doc for why) — this only drives the
/// tree write-back and action firing.
fn sync_segmented_select(
    owner: &Rc<RefCell<AppTree>>,
    index: u32,
    generation: u32,
    option_index: usize,
) {
    let id = NodeId::from_raw(index, generation);
    let action =
        mikui_core::components::segmented_select::select(&mut owner.borrow_mut(), id, option_index);
    let Some(action_id) = action else {
        return;
    };
    let mut ctx = owner.borrow().actions().fire(action_id);
    if ctx.is_dirty() {
        owner.borrow_mut().mark_dirty();
    }
    ctx.drain_emitted();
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
