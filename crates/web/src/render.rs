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

use mikui_style::measured::shadcn_nova::table_cell::{
    CAPTION_FONT_SIZE, CAPTION_LINE_HEIGHT, CAPTION_MARGIN, CAPTION_TEXT_COLOR,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use mikui_runtime::{
    AppTree, ButtonVariant, FieldOrientation, FieldSlot, ImageFit, ImageFormat, ImageSource,
    NodeId, NodeKind, RuntimeSignal, TableCellKind, TableSectionKind, TextVariant,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element, HtmlInputElement, Node};

mod avatar;
mod calendar;
mod chart;
mod combobox;
pub(crate) use combobox::Projection as ComboboxProjection;
mod composed_disclosure;
mod context_menu;
mod conversation;
mod dialog;
pub(crate) mod element_presentation;
pub(crate) mod file_input;
mod hover_card;
pub(crate) mod icon;
mod live_view;
mod menubar;
mod overlay;
mod popover;
mod popup;
mod progress;
mod recipe;
mod rich_context_menu;
pub(crate) mod scroll_area;
mod scroll_projection;
mod select_list;
mod slider;
#[cfg(all(test, target_arch = "wasm32"))]
#[path = "render/switch_tests.rs"]
mod switch_tests;
#[cfg(all(test, target_arch = "wasm32"))]
#[path = "render/table_caption_tests.rs"]
mod table_caption_tests;
mod toggle_group;
mod view_geometry;
mod view_input;
pub(crate) use view_input::SYNC;
mod windowed;
pub(crate) use select_list::refresh as refresh_selects;
pub use windowed::{dispose_windowed_collections, refresh_windowed_collections};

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

type CustomRenderFn = Rc<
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
#[derive(Clone)]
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
            Rc::new(move |document, props, registry, tree| {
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
        self.fallback = Some(Rc::new(f));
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
/// containing all top-level children of the runtime root. To discard a
/// detached wrapper, call [`dispose_windowed_collections`] before dropping it.
///
/// #581 review round 11: a caller that attaches the returned `wrapper`
/// to the live document itself, rather than going through
/// [`crate::high_level::Mikui::run`], must also call
/// [`recheck_tabs_panel_focusability_after_mount`] on it right
/// afterward — see that function's own doc for why: a `Tabs` panel's
/// `tabindex` decided here, before `wrapper` is attached to anything,
/// can only ever see the bundled `.hidden` class convention, never a
/// host's own CSS rule, no matter how carefully it's written.
///
/// The renderer installs capture-phase Tab reconciliation on the document
/// so later host CSS changes are reflected before sequential focus moves.
pub fn render_tree(
    tree: &AppTree,
    document: &Document,
    registry: &WebRendererRegistry,
    wrapper_class: &str,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    windowed::render_scope(|| {
        overlay::capture(tree, owner, || {
            render_tree_inner(tree, document, registry, wrapper_class, owner)
        })
    })
}

/// Synchronize a retained Calendar after a companion input updates its date.
pub fn refresh_retained_calendar(root: &Element, tree: &AppTree) -> Result<(), JsValue> {
    calendar::update(root, tree)
}

fn render_tree_inner(
    tree: &AppTree,
    document: &Document,
    registry: &WebRendererRegistry,
    wrapper_class: &str,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    crate::renderer::connect_reduced_motion(document);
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
    let mut tables = Vec::new();
    for child_id in &root.children {
        let element = render_node(tree, *child_id, document, registry, owner, &mut tables)?;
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
    for (id, table) in tables {
        observe_table_resize(owner, id, &table, document);
    }
    install_tabs_keydown(document, &wrapper)?;
    crate::live_update::record_node(owner, tree.root(), &wrapper);
    Ok(wrapper)
}

fn install_tabs_keydown(document: &Document, root: &Element) -> Result<(), JsValue> {
    if root.query_selector(TABS_PANEL_SELECTOR)?.is_some() {
        TABS_KEYDOWN.with(|listener| {
            // The browser de-duplicates the same callback on this document.
            document.add_event_listener_with_callback_and_bool(
                "keydown",
                listener.as_ref().unchecked_ref(),
                true,
            )
        })?;
    }
    Ok(())
}

fn render_inline_text(
    document: &Document,
    parent: &Element,
    text: &mikui_runtime::rich_text::RichText,
) -> Result<(), JsValue> {
    for (run, style) in text.runs() {
        for (index, line) in run.split('\n').enumerate() {
            if index != 0 {
                let br = document.create_element("br")?;
                parent.append_child(&br)?;
            }
            if line.is_empty() {
                continue;
            }
            let mut element = document.create_element("span")?;
            element.set_text_content(Some(line));
            for (enabled, tag) in [
                (style.small, "small"),
                (style.emphasis, "em"),
                (style.strong, "strong"),
            ] {
                if enabled {
                    let wrapper = document.create_element(tag)?;
                    wrapper.append_child(&element)?;
                    element = wrapper;
                }
            }
            if style.medium {
                let wrapper = document.create_element("span")?;
                wrapper.set_attribute("class", "font-medium")?;
                wrapper.set_attribute("style", "font-weight:500")?;
                wrapper.append_child(&element)?;
                element = wrapper;
            }
            parent.append_child(&element)?;
        }
    }
    Ok(())
}

const HTML_NAMESPACE: &str = "http://www.w3.org/1999/xhtml";

fn create_html_element<T: JsCast>(document: &Document, tag: &str) -> Result<T, JsValue> {
    let element = document.create_element(tag)?;
    if element.namespace_uri().as_deref() != Some(HTML_NAMESPACE) {
        return Err(element.into());
    }
    // The HTML tag determines the interface, even in a different window
    // where instanceof against this window's constructor would fail.
    Ok(element.unchecked_into())
}

// Share the ordinary Text class mapping between creation and retained writes.
pub(crate) fn plain_class_attribute(class: &str) -> Option<&str> {
    (!class.is_empty()).then_some(class)
}

/// Keep a Field's control state and message relations consistent with its
/// current parts. One function serves the first render and live updates.
///
/// `aria-invalid` and `data-invalid` follow `invalid`. The control's
/// `aria-describedby` lists the Field's own description and error ids, in
/// that order, after any other ids already there (a tooltip, a caller). Ids
/// of parts that no longer exist are dropped and an empty list is removed.
pub(crate) fn sync_field_messages(field: &Element, invalid: bool) -> Result<(), JsValue> {
    if invalid {
        field.set_attribute("data-invalid", "true")?;
    } else {
        field.remove_attribute("data-invalid")?;
    }
    let Some(input) = field.query_selector("[data-slot=field-control],[data-field-control]")?
    else {
        return Ok(());
    };
    if invalid {
        input.set_attribute("aria-invalid", "true")?;
    } else {
        input.remove_attribute("aria-invalid")?;
    }
    let mut managed = Vec::new();
    let mut present = Vec::new();
    for part in ["description", "error"] {
        let id = format!("mikui-field-{part}-{}", input.id());
        if let Some(text) = field.query_selector(&format!("[data-slot=field-{part}]"))? {
            text.set_id(&id);
            present.push(id.clone());
        }
        managed.push(id);
    }
    let current = input.get_attribute("aria-describedby").unwrap_or_default();
    let mut tokens: Vec<&str> = current
        .split_whitespace()
        .filter(|token| !managed.iter().any(|id| id == token))
        .collect();
    tokens.extend(present.iter().map(String::as_str));
    if tokens.is_empty() {
        input.remove_attribute("aria-describedby")
    } else {
        input.set_attribute("aria-describedby", &tokens.join(" "))
    }
}

/// A prevalidated ordinary insertion uses exactly the mount-time DOM builder
/// and listener owner, without installing another wrapper or document hooks.
pub(crate) fn render_ordinary_child(
    tree: &AppTree,
    id: NodeId,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    windowed::render_scope(|| {
        render_node(
            tree,
            id,
            document,
            &WebRendererRegistry::new(),
            owner,
            &mut Vec::new(),
        )
    })
}

/// Keep the native editor and buttons (including their listeners and tab
/// order). Only plain add-ons forward clicks. Suppress the default mouse
/// down blur so an already focused editor keeps its selection/composition.
fn wire_input_group(group: &Element) -> Result<(), JsValue> {
    group.set_attribute("role", "group")?;
    group.set_attribute("data-slot", "input-group")?;
    let Some(editor) = group.query_selector(":scope > div > :is(input, textarea)")? else {
        return Ok(());
    };
    if editor.get_attribute("data-slot").as_deref() == Some("field-control") {
        editor.set_attribute("data-field-control", "")?;
    }
    editor.set_attribute("data-slot", "input-group-control")?;
    let editor = editor.dyn_into::<web_sys::HtmlElement>()?;
    let addons = group.query_selector_all(
        ":scope > p, :scope > div > :is(p, .input-group-addon-icon, kbd, [role=status])",
    )?;
    for i in 0..addons.length() {
        let Some(addon) = addons.get(i) else { continue };
        let addon = addon.dyn_into::<Element>()?;
        let inline = addon.closest(".input-group-row")?.is_some();
        let before = addon.compare_document_position(&editor)
            & web_sys::Node::DOCUMENT_POSITION_FOLLOWING
            != 0;
        let align = match (inline, before) {
            (true, true) => "inline-start",
            (true, false) => "inline-end",
            (false, true) => "block-start",
            (false, false) => "block-end",
        };
        // Preserve the inner part when the add-on is itself a named element.
        if addon.has_attribute("data-slot") {
            addon.set_attribute("data-input-group-addon", "")?;
        } else {
            addon.set_attribute("data-slot", "input-group-addon")?;
        }
        addon.set_attribute("data-align", align)?;
        // Status messages can contain independent controls, including
        // controls added after mount. Only passive clicks label the editor.
        fn passive(event: &web_sys::Event) -> bool {
            let Some(target) = event.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
                return false;
            };
            let Some(label) = event
                .current_target()
                .and_then(|t| t.dyn_into::<Element>().ok())
            else {
                return false;
            };
            // Static text also gets tabindex=-1 from the generic ARIA pass.
            let interactive = "button, input, textarea, select, a[href], label, summary, [tabindex]:not([tabindex='-1']), [role=button], [role=link]";
            // Only HTML elements expose the effective inherited editing state.
            // Skip SVG and other foreign elements even if they carry attributes.
            let html = std::iter::successors(Some(target.clone()), |node| node.parent_element())
                .find_map(|element| element.dyn_into::<web_sys::HtmlElement>().ok());
            if html.is_some_and(|element| element.is_content_editable()) {
                return false;
            }
            match target.closest(interactive) {
                Ok(Some(control)) => !label.contains(Some(&control)),
                Ok(None) => true,
                Err(_) => false,
            }
        }
        let down = Closure::wrap(Box::new(|event: web_sys::Event| {
            if passive(&event) {
                event.prevent_default();
            }
        }) as Box<dyn Fn(_)>);
        windowed::listen_for_element(&addon, &addon, "mousedown", false, down)?;
        let target = editor.clone();
        let click = Closure::wrap(Box::new(move |event: web_sys::Event| {
            if passive(&event) {
                let _ = target.focus();
            }
        }) as Box<dyn Fn(_)>);
        windowed::listen_for_element(&addon, &addon, "click", false, click)?;
    }
    Ok(())
}

fn render_node(
    tree: &AppTree,
    id: NodeId,
    document: &Document,
    registry: &WebRendererRegistry,
    owner: &Rc<RefCell<AppTree>>,
    tables: &mut Vec<(NodeId, Element)>,
) -> Result<Element, JsValue> {
    let node = tree
        .get(id)
        .ok_or_else(|| JsValue::from_str("stale NodeId encountered during render"))?;
    use mikui_core::components::view_input::InlineElement;
    let inline_tag = || {
        tree.presentation::<InlineElement>(id)
            .map(|kind| match kind {
                InlineElement::Keyboard => "kbd",
                InlineElement::Span => "span",
            })
    };
    // A real Select draws its trigger and list itself.
    if select_list::parts(tree, id).is_some() {
        return select_list::render(tree, id, document, owner);
    }
    let element = match &node.kind {
        NodeKind::Root => return Err(JsValue::from_str("Root cannot be rendered as a child")),
        NodeKind::View(_) if avatar::is_avatar(node) => avatar::render(tree, node, document)?,
        NodeKind::View(props) => {
            use mikui_core::components::view::Structure;
            let structure = tree.presentation::<Structure>(id).map(|kind| match kind {
                Structure::Navigation => "nav",
                Structure::OrderedList => "ol",
                Structure::ListItem => "li",
                Structure::Span => "span",
            });
            let form_role = mikui_core::headless::form::role(tree, id);
            use mikui_core::headless::button::PressAction;
            let button = tree.binding::<PressAction>(id);
            let link = tree.binding::<mikui_core::headless::link::Link>(id);
            let tag = match tree.field_slot(node.id) {
                _ if button.is_some() => "button",
                _ if link.is_some() => "a",
                _ if matches!(form_role, Some(mikui_core::headless::form::Role::Scope(_))) => {
                    "form"
                }
                _ if mikui_core::components::overlay::is_panel(tree, id) => "dialog",
                Some(FieldSlot::Set { .. }) => "fieldset",
                Some(FieldSlot::Field { .. })
                    if class_has_token(node.class.raw(), "field-option") =>
                {
                    "label"
                }
                Some(FieldSlot::ErrorList) => "ul",
                _ => inline_tag().or(structure).unwrap_or("div"),
            };
            let el = document.create_element(tag)?;
            if button.is_some() {
                el.set_attribute("type", "button")?;
                el.set_attribute("data-mikui-press", "")?;
                if let Some(action) = PressAction::enabled(tree, id) {
                    let owner = Rc::clone(owner);
                    let onclick = Closure::wrap(Box::new(move |_: web_sys::Event| {
                        if owner
                            .try_borrow()
                            .is_ok_and(|tree| PressAction::enabled(&tree, id) == Some(action))
                        {
                            fire_action(&owner, action.index(), action.generation());
                        }
                    }) as Box<dyn Fn(_)>);
                    el.add_event_listener_with_callback("click", onclick.as_ref().unchecked_ref())?;
                    windowed::keep_event_listener(&el, "click", onclick);
                } else {
                    el.set_attribute("disabled", "")?;
                }
            }
            if let Some(link) = link {
                let anchor = el
                    .dyn_ref::<web_sys::HtmlAnchorElement>()
                    .expect("created anchor");
                anchor.set_attribute("aria-label", &link.name)?;
                if tree.inherits_disabled(id) {
                    anchor.set_attribute("aria-disabled", "true")?;
                } else {
                    set_safe_href(anchor, &link.href)?;
                }
                if link.new_tab {
                    anchor.set_target("_blank");
                    anchor.set_rel("noopener noreferrer");
                }
            }
            if let Some(mikui_core::headless::form::Role::Scope(action)) = form_role {
                let owner = Rc::clone(owner);
                let submit = Closure::wrap(Box::new(move |event: web_sys::Event| {
                    event.prevent_default();
                    if event.target() != event.current_target() {
                        return;
                    }
                    if let Some(action) = action {
                        let current = owner.try_borrow().is_ok_and(|tree| {
                            mikui_core::headless::form::role(&tree, id)
                                == Some(mikui_core::headless::form::Role::Scope(Some(action)))
                        });
                        // Submission can synchronously patch or remove this form.
                        if current {
                            fire_action(&owner, action.index(), action.generation());
                        }
                    }
                }) as Box<dyn Fn(_)>);
                windowed::listen_for_element(&el, &el, "submit", false, submit)?;
            }
            if let Some(expanded) = tree.presentation::<mikui_style::element::ExpandedFill>(id) {
                el.set_attribute("data-mikui-expanded-fill", "")?;
                table_element_style(&el)?.set_property(
                    "--mikui-expanded-fill",
                    &element_presentation::paint(expanded.0),
                )?;
            }
            if let Some(hover) = tree.presentation::<mikui_style::element::HoverFill>(id) {
                el.set_attribute("data-mikui-hover-fill", "")?;
                table_element_style(&el)?
                    .set_property("--mikui-hover-fill", &element_presentation::paint(hover.0))?;
            }
            if !slider::styled(tree, id) {
                element_presentation::hover_ring(tree, id, &el)?;
                if let Some(surface) = tree.presentation::<mikui_style::element::Surface>(id) {
                    element_presentation::surface(&el, surface)?;
                }
            }
            match slider::part(tree, id) {
                Some(mikui_core::components::slider::SliderPart::Root) => {
                    slider::ensure_fallback_stylesheet(document)?;
                }
                // Before the Field's part, which names the input it finds.
                Some(mikui_core::components::slider::SliderPart::Thumb) => {
                    slider::add_input(document, &el)?;
                }
                _ => {}
            }
            if let Some(hover) = tree.presentation::<mikui_style::element::HoverForeground>(id) {
                el.set_attribute("data-mikui-hover-foreground", "")?;
                table_element_style(&el)?
                    .set_property("--mikui-hover-color", &element_presentation::paint(hover.0))?;
            }
            element_presentation::foreground(tree, id, &el)?;
            element_presentation::hover_underline(tree, id, &el)?;
            if let Some(radius) = tree.presentation::<mikui_style::element::CornerRadius>(id) {
                table_element_style(&el)?
                    .set_property("border-radius", &format!("{}px", radius.0))?;
            }
            if let Some(border) = tree.presentation::<mikui_style::element::DashedBorder>(id) {
                element_presentation::dashed_border(&el, border)?;
            }
            if let Some(direction) = tree.local_direction(id) {
                el.set_attribute("dir", direction.as_str())?;
            }
            if !node.class.raw().is_empty() {
                el.set_class_name(node.class.raw());
            }
            if tree
                .presentation::<mikui_style::avatar::GroupRecipe>(id)
                .is_some()
            {
                el.class_list().remove_1("-space-x-2")?;
            }
            if props.button_group.is_some() {
                el.set_attribute("data-slot", "button-group")?;
                el.set_attribute(
                    "data-orientation",
                    if node.resolved.flex_column {
                        "vertical"
                    } else {
                        "horizontal"
                    },
                )?;
            }
            let accordion = tree.presentation::<mikui_style::accordion::AccordionRecipe>(id);
            if let Some(recipe) = accordion {
                let style = table_element_style(&el)?;
                for (property, value) in [
                    ("--accordion-border", recipe.border),
                    ("--accordion-inset", recipe.inset),
                    ("--accordion-padding", recipe.padding),
                    ("--accordion-font", recipe.font_size),
                    ("--accordion-line", recipe.line_height),
                ] {
                    style.set_property(property, &format!("{value}px"))?;
                }
            }
            // Review (#672 round 4): `aria-controls` linking a disclosure
            // trigger (`Collapsible`/`AccordionItem`) to its own content
            // `View`. Must happen here, in the parent's own children loop
            // — not inside either side's own render step — because
            // `render_node`'s recursion builds each child's whole subtree
            // independently and returns it fully detached; a trigger and
            // its content `View` (`disclosure::push_disclosure_trigger`'s
            // own fixed-adjacency shape) never see each other's DOM
            // element until a shared parent, here, has both in hand.
            let mut pending_disclosure_trigger: Option<Element> = None;
            let mut pending_accordion_item: Option<Element> = None;
            let mut manages_next_sibling = false;
            let mut manages_command_rows = false;
            for child_id in &node.children {
                let custom_type = match tree.get(*child_id).map(|n| &n.kind) {
                    Some(NodeKind::Custom { type_name, .. }) => type_name.as_str(),
                    _ => "",
                };
                let child = render_node(tree, *child_id, document, registry, owner, tables)?;
                if props.button_group.is_some() && custom_type == "separator" {
                    child.set_attribute("data-slot", "button-group-separator")?;
                }
                // Component-owned visibility must survive the host's layout
                // rules, such as display:flex on a closed menu's content.
                if (manages_next_sibling || manages_command_rows) && child.has_attribute("hidden") {
                    set_hidden_display(&child, true)?;
                }
                manages_next_sibling = matches!(
                    custom_type,
                    "alert_dialog_trigger"
                        | "context_menu_trigger"
                        | "disclosure_trigger"
                        | "hover_card_trigger"
                );
                manages_command_rows |= custom_type == "command_query";
                if let Some(trigger_element) = pending_disclosure_trigger.take() {
                    let content_dom_id = if trigger_element
                        .class_list()
                        .contains("context-menu-trigger")
                    {
                        child.set_attribute("aria-labelledby", &trigger_element.id())?;
                        format!("{}-menu", trigger_element.id())
                    } else {
                        disclosure_content_dom_id(*child_id)
                    };
                    child.set_attribute("id", &content_dom_id)?;
                    trigger_element.set_attribute("aria-controls", &content_dom_id)?;
                    if let Some(item) = pending_accordion_item.take() {
                        let trigger_dom_id = format!("{content_dom_id}-trigger");
                        trigger_element.set_id(&trigger_dom_id);
                        child.set_attribute("data-slot", "accordion-content")?;
                        child.set_attribute("role", "region")?;
                        child.set_attribute("aria-labelledby", &trigger_dom_id)?;
                        item.append_child(&child)?;
                        continue;
                    }
                }
                if custom_type == "disclosure_trigger"
                    || (custom_type == "context_menu_trigger" && !child.id().is_empty())
                {
                    pending_disclosure_trigger = Some(child.clone());
                }
                if accordion.is_some()
                    && child.get_attribute("data-slot").as_deref() == Some("accordion-trigger")
                {
                    let item = accordion_item_element(document, &child)?;
                    el.append_child(&item)?;
                    pending_accordion_item = Some(item);
                } else {
                    el.append_child(&child)?;
                }
            }
            // #581 review round 6: a no-op for every `View` except the
            // one wrapping a `"tabs"` bar plus its panels — see
            // `wire_tabs_panel_aria`'s own doc for why this has to run
            // here, as a separate pass over the now-fully-built `el`,
            // rather than inside `render_tabs` itself.
            wire_tabs_panel_aria(&el);
            dialog::wire(document, tree, owner, node, &el)?;
            scroll_projection::wire(&el, tree, owner, id)?;
            view_input::wire(&el, tree, owner, id)?;
            // With its thumbs in it, and whether or not it takes input.
            if slider::part(tree, id) == Some(mikui_core::components::slider::SliderPart::Control) {
                slider::follow_into_shadow_roots(&el)?;
            }
            if let Some(parts) = node
                .children
                .first()
                .and_then(|&id| mikui_core::components::popover::Parts::for_trigger(tree, id))
            {
                popover::wire(document, &el, parts)?;
            }
            if let Some((_, tooltip_id, props)) =
                mikui_core::components::tooltip::automatic(tree, id)
            {
                if let (Some(anchor), Some(bubble)) =
                    (el.first_element_child(), el.last_element_child())
                {
                    let mut props = props.clone();
                    if props["content_width"].is_null() {
                        let content = mikui_core::components::tooltip::content(&props);
                        props["content_width"] =
                            serde_json::json!((content.chars().count() * 7 + 24).min(320));
                    }
                    if props["content_height"].is_null() {
                        props["content_height"] = serde_json::json!(28);
                    }
                    bubble.set_class_name("mikui-tooltip mikui-tooltip-automatic");
                    windowed::keep_listener(crate::tooltip::TooltipBinding::new(
                        anchor,
                        bubble,
                        props,
                        mikui_core::headless::TooltipState::with_delays(
                            std::time::Duration::from_millis(100),
                            std::time::Duration::ZERO,
                        ),
                        Rc::new(RefCell::new(mikui_core::overlay::OverlayStack::default())),
                        tooltip_id,
                    )?);
                }
            }
            if let Some(ratio) = props.aspect_ratio {
                el.set_attribute("data-radix-aspect-ratio-wrapper", "")?;
                el.set_attribute(
                    "style",
                    &format!(
                        "position:relative;width:100%;padding-bottom:{}%",
                        ratio.height_for_width(100.0),
                    ),
                )?;
                // Inline positioning wins over content layout classes, just
                // like Radix's Primitive.div. The content View retains its
                // ordinary styles, descendants and event ownership.
                for i in 0..el.children().length() {
                    let child = el.children().item(i).expect("child exists");
                    child.set_attribute("data-slot", "aspect-ratio")?;
                    let style = child.get_attribute("style").unwrap_or_default();
                    child.set_attribute("style", &format!("{style};position:absolute;inset:0"))?;
                }
            }
            el
        }
        NodeKind::Text(t) => {
            let pre = tree.presentation::<mikui_style::element::PreformattedText>(id);
            let tag = match tree.field_slot(node.id) {
                _ if pre.is_some() => "pre",
                Some(FieldSlot::Legend { .. }) => "legend",
                Some(FieldSlot::Title) => "div",
                Some(FieldSlot::Label) if t.for_id.is_none() => "span",
                _ if node.parent.and_then(|id| tree.field_slot(id))
                    == Some(FieldSlot::ErrorList) =>
                {
                    "li"
                }
                _ if tree
                    .presentation::<mikui_core::components::view_input::BlockText>(id)
                    .is_some() =>
                {
                    "div"
                }
                _ if inline_tag().is_some() => inline_tag().unwrap(),
                _ => match t.variant {
                    TextVariant::Heading1 => "h1",
                    TextVariant::Heading2 => "h2",
                    TextVariant::Heading3 => "h3",
                    TextVariant::Heading4 => "h4",
                    TextVariant::Label => "label",
                    TextVariant::Code => "code",
                    _ => "p",
                },
            };
            let el = document.create_element(tag)?;
            if let Some(class) = plain_class_attribute(node.class.raw()) {
                el.set_attribute("class", class)?;
            }
            if let Some(line) = tree.presentation::<mikui_style::element::Underline>(id) {
                element_presentation::underline(&el, *line)?;
            }
            element_presentation::hover_underline(tree, id, &el)?;
            if tree
                .presentation::<mikui_style::element::Shimmer>(id)
                .is_some()
            {
                el.set_attribute("data-mikui-shimmer", "")?;
            }
            if let Some(lines) = tree.presentation::<mikui_style::element::LineClamp>(id) {
                let css = table_element_style(&el)?;
                css.set_property("display", "-webkit-box")?;
                css.set_property("-webkit-box-orient", "vertical")?;
                css.set_property("-webkit-line-clamp", &lines.0.to_string())?;
                css.set_property("overflow", "hidden")?;
            }
            if let Some(paragraph) = tree.presentation::<mikui_style::element::Paragraph>(id) {
                let css = table_element_style(&el)?;
                css.set_property("line-height", &paragraph.line_height_em.to_string())?;
                if t.content.contains('\n') {
                    css.set_property("white-space", "pre-wrap")?;
                }
                if paragraph.balance {
                    css.set_property("text-wrap", "balance")?;
                }
            }
            // One with a breakpoint is left to the stylesheet.
            if tree
                .presentation::<mikui_style::element::BalancedText>(id)
                .is_some_and(|balanced| balanced.below_px.is_none())
            {
                table_element_style(&el)?.set_property("text-wrap", "balance")?;
            }
            if let Some(for_id) = &t.for_id {
                el.set_attribute("for", for_id)?;
            }
            if let Some(text) = pre {
                element_presentation::render_text(
                    document,
                    &el,
                    id,
                    Rc::as_ptr(owner) as usize,
                    text,
                )?;
            } else if let Some(text) = tree.rich_text(id) {
                render_inline_text(document, &el, text)?;
            } else {
                el.set_text_content(Some(&t.content));
            }
            crate::live_update::record_plain_text(owner, tree, id, &el);
            // Children of a Text node are unusual but the schema permits
            // them — emit them so the DOM still mirrors the tree.
            for child_id in &node.children {
                let child = render_node(tree, *child_id, document, registry, owner, tables)?;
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
            if let Some(spacing) = tree.presentation::<mikui_style::element::SectionSpacing>(id) {
                let style = table_element_style(&el)?;
                style.set_property("--mikui-card-spacing", &format!("{}px", spacing.0))?;
                style.set_property("gap", "var(--mikui-card-spacing)")?;
                el.set_attribute(
                    "data-card-node",
                    &format!("{}-{}", id.index(), id.generation()),
                )?;
                if let Some(direction) = tree.local_direction(id) {
                    el.set_attribute(
                        "dir",
                        if direction == mikui_runtime::Direction::Rtl {
                            "rtl"
                        } else {
                            "ltr"
                        },
                    )?;
                }
            }

            for child_id in &node.children {
                let child = render_node(tree, *child_id, document, registry, owner, tables)?;
                el.append_child(&child)?;
            }
            el
        }
        NodeKind::ScrollArea(_) => {
            // #328: the browser owns scrolling and its input. A framed area
            // draws its own bars; a `Frameless` one keeps the browser's.
            use mikui_runtime::view_geometry::{Frameless, HorizontalScrollbar};
            let el = document.create_element("div")?;
            let framed = tree.presentation::<Frameless>(id).is_none();
            let holder = if framed {
                scroll_area::build(&el, node.class.raw(), document)?
            } else {
                let class = format!("scroll-area {}", node.class.raw());
                el.set_class_name(class.trim_end());
                el.clone()
            };
            if tree.windowed_rows(id).is_some() {
                windowed::observe(&holder, id, document, registry, owner)?;
            } else {
                for child_id in &node.children {
                    let child = render_node(tree, *child_id, document, registry, owner, tables)?;
                    holder.append_child(&child)?;
                }
            }
            if framed {
                let horizontal = tree.presentation::<HorizontalScrollbar>(id).is_some();
                scroll_area::observe(&el, &holder, horizontal, document)?;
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
                let child = render_node(tree, *child_id, document, registry, owner, tables)?;
                // A browser expects the caption first, wherever the tree has it.
                if is_table_caption(tree, *child_id) {
                    el.insert_before(&child, el.first_child().as_ref())?;
                } else {
                    el.append_child(&child)?;
                }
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
            apply_table_plan(tree, id, &el, document, owner)?;
            tables.push((id, el.clone()));
            el
        }
        NodeKind::TableCaption(_) => {
            let el = document.create_element("caption")?;
            if let Some(class) = plain_class_attribute(node.class.raw()) {
                el.set_attribute("class", class)?;
            }
            el.set_attribute("data-slot", "table-caption")?;
            let style = table_element_style(&el)?;
            let margin = CAPTION_MARGIN;
            style.set_property(
                "--mikui-caption-margin",
                &format!(
                    "{}px {}px {}px {}px",
                    margin.top, margin.right, margin.bottom, margin.left
                ),
            )?;
            style.set_property(
                "--mikui-caption-font-size",
                &format!("{CAPTION_FONT_SIZE}px"),
            )?;
            style.set_property(
                "--mikui-caption-line-height",
                &format!("{CAPTION_LINE_HEIGHT}px"),
            )?;
            style.set_property(
                "--mikui-caption-color",
                &element_presentation::paint(CAPTION_TEXT_COLOR),
            )?;
            for child_id in &node.children {
                let child = render_node(tree, *child_id, document, registry, owner, tables)?;
                el.append_child(&child)?;
            }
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
                let child = render_node(tree, *child_id, document, registry, owner, tables)?;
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
            if mikui_core::components::checkbox::table_row_selected(tree, id) {
                el.set_attribute("data-state", "selected")?;
            }
            for child_id in &node.children {
                let child = render_node(tree, *child_id, document, registry, owner, tables)?;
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
                let child = render_node(tree, *child_id, document, registry, owner, tables)?;
                el.append_child(&child)?;
            }
            el
        }
        NodeKind::Button(b) => {
            let button = render_button(tree, node, b, document, owner)?;
            element_presentation::button_tone(tree, id, &button)?;
            if let Some(icon) = tree.presentation::<mikui_style::element::ButtonIconSize>(id) {
                button.set_attribute("data-icon-size", "")?;
                table_element_style(&button)?
                    .set_property("--button-icon-size", &format!("{}px", icon.0))?;
            }
            if let Some(avatar) = node
                .children
                .first()
                .and_then(|&id| tree.get(id))
                .filter(|node| avatar::is_avatar(node))
            {
                let content = avatar::render(tree, avatar, document)?;
                content.set_attribute("aria-hidden", "true")?;
                if let Some(html) = button.dyn_ref::<web_sys::HtmlElement>() {
                    let side = avatar.resolved.width.unwrap_or(8) * 4;
                    html.style()
                        .set_property("--mikui-button-avatar-size", &format!("{side}px"))?;
                }
                button.append_child(&content)?;
            }
            if let Some(end) =
                tree.presentation::<mikui_runtime::view_geometry::InlineEndContent>(id)
            {
                let content = render_node(tree, end.child, document, registry, owner, tables)?;
                // Keep the action name stable while exposing the passive hint.
                if let Some(name) = tree
                    .presentation::<mikui_runtime::AccessSemantics>(end.child)
                    .and_then(|semantics| semantics.name.clone())
                    .or_else(|| content.text_content())
                    .filter(|s| !s.trim().is_empty())
                {
                    button.set_attribute("aria-description", &name)?;
                }
                content.set_attribute("aria-hidden", "true")?;
                content.set_attribute("data-button-end", "")?;
                let style = button.unchecked_ref::<web_sys::HtmlElement>().style();
                style.set_property("--mikui-button-end-padding", &format!("{}px", end.padding))?;
                button.append_child(&content)?;
            }
            button
        }
        NodeKind::TextField(f) => render_text_field(tree, node, f, document, owner)?,
        NodeKind::Image(img) => render_image(node, img, document)?,
        NodeKind::Icon(icon) => icon::render_icon(tree, node, icon, document)?,
        NodeKind::Custom { type_name, .. }
            if type_name == crate::toast::ToastViewport::TYPE_NAME =>
        {
            let element = crate::toast::render(document, tree, id)?;
            // Renderer.clear() also disposes the scope when another app
            // replaces this one while the old DomMount is still alive.
            if let Some(slot) = crate::live_update::record_toast(owner, id) {
                windowed::keep_listener(slot);
            }
            element
        }
        // `"badge"` (#580) is special-cased here, before the registry
        // dispatch below, for the same reason `render_button`/`render_image`
        // are hard-wired rather than going through `WebRendererRegistry`:
        // this closure needs `node` itself (to merge the author's own
        // `class`, matching `.card`/`.scroll-area`'s "preserve user classes"
        // treatment above) which `CustomWebRenderable::render_custom`'s
        // public signature does not carry. It is still a plain
        // `NodeKind::Custom` node on the wire — `mikui_core::components::
        // Badge` lowers to the exact same `"badge"` schema
        // `mikui_graphics::bridge::builtins::BadgeRenderer` already parses
        // (#192), so this is `mikui-web`'s half of #580, not a new schema.
        NodeKind::Custom { type_name, props } if type_name == "badge" => {
            render_badge(node, props, document)?
        }
        NodeKind::Custom { type_name, props } if type_name == "alert" => {
            let alert = render_alert(node, props, document)?;
            for &child in &node.children {
                let content = render_node(tree, child, document, registry, owner, tables)?;
                alert.append_child(&content)?;
            }
            alert
        }
        NodeKind::Custom { type_name, props } if type_name == "chart" => {
            chart::render(node, props, document, owner)?
        }
        NodeKind::Custom { type_name, props } if type_name == "chart_tooltip" => {
            chart::render_tooltip(document, props)?
        }
        NodeKind::Custom { type_name, props }
            if matches!(type_name.as_str(), "kbd" | "kbd_group") =>
        {
            render_kbd(node, props, type_name == "kbd_group", document)?
        }
        NodeKind::Custom { type_name, props } if type_name == "progress" => {
            progress::render(node, props, document)?
        }
        NodeKind::Custom { type_name, props } if type_name == "skeleton" => {
            render_skeleton(node, props, document)?
        }
        NodeKind::Custom { type_name, .. }
            if type_name == mikui_core::components::Spinner::TYPE_NAME =>
        {
            render_spinner(node, document)?
        }
        // "breadcrumb" also needs `owner` (not just `id`/`node`): its
        // non-current items carry a *fixed* per-item `ActionId` in
        // `item_actions` (Pattern B — see `mikui_core::components::
        // Breadcrumb`'s own doc), fired directly through `fire_action`
        // the same way `render_button`'s `onclick` already does, rather
        // than `render_toggle`/`render_segmented_select`'s self-mutating
        // `activate`-style write-back (there is no tree state for
        // Breadcrumb's click to mutate).
        NodeKind::Custom { type_name, props } if type_name == "breadcrumb" => {
            render_breadcrumb(node, props, document, owner)?
        }
        // `"separator"` (#581) is special-cased for the same reason
        // `"badge"` above is: this closure needs `node` itself to merge
        // the author's own class, and a separator has no children (same
        // leaf shape as Badge), so it never recurses.
        NodeKind::Custom { type_name, props } if type_name == "separator" => {
            render_separator(node, props, document)?
        }
        NodeKind::Custom { type_name, .. }
            if matches!(type_name.as_str(), "toggle_button" | "toggle_group") =>
        {
            toggle_group::render(tree, node, document, owner)?
        }
        // `"toggle"` (#580) is special-cased for the same reason `"badge"`
        // above is, plus one more: unlike `Badge`, it needs `id` and
        // `owner` to install an `onchange` handler that writes back to
        // *this exact* tree (the same `'static` closure-capture story
        // `render_button`'s own `onclick` doc comment explains in full).
        NodeKind::Custom { type_name, props } if type_name == "toggle" => {
            render_toggle(node, id, props, document, owner)?
        }
        NodeKind::Custom { type_name, props } if type_name == "checkbox" => {
            render_checkbox(node, tree, props, document, owner)?
        }
        // `"slider"`/`"segmented_select"` (#580/#598) are special-cased for
        // the same `id`/`owner` reason `"toggle"` above is.
        NodeKind::Custom { type_name, props } if type_name == "slider" => {
            render_slider(node, id, props, document, owner)?
        }
        NodeKind::Custom { type_name, props } if type_name == "segmented_select" => {
            render_segmented_select(node, id, props, document, owner)?
        }
        // `"input_otp"` (#582) is special-cased for the same `id`/`owner`
        // reason `"toggle"`/`"slider"`/`"segmented_select"` above are.
        NodeKind::Custom { type_name, props } if type_name == "input_otp" => {
            render_input_otp(node, id, props, document, owner)?
        }
        // `"command_query"` (#582) is special-cased for the same
        // `id`/`owner` reason `"toggle"`/`"slider"`/`"input_otp"` above
        // are.
        NodeKind::Custom { type_name, props } if type_name == "command_query" => {
            render_command_query(node, id, props, document, owner)?
        }
        // `"context_menu_trigger"` (#582) is special-cased for the same
        // `id`/`owner` reason `"command_query"` above is.
        NodeKind::Custom { type_name, props }
            if type_name == mikui_core::components::context_menu::RICH_CONTEXT_TRIGGER =>
        {
            rich_context_menu::render(
                document,
                props,
                tree.direction(id) == mikui_runtime::Direction::Rtl,
                owner,
                id,
            )?
        }
        NodeKind::Custom { type_name, props } if type_name == "context_menu_trigger" => {
            render_context_menu_trigger(node, id, props, document, owner)?
        }
        // `"hover_card_trigger"` (#582) is special-cased for the same
        // `id`/`owner` reason `"context_menu_trigger"` above is.
        NodeKind::Custom { type_name, props } if type_name == "tooltip" => {
            let bubble = crate::tooltip::render(document, props)?;
            if !node.class.raw().is_empty() {
                bubble.set_class_name(&format!("mikui-tooltip {}", node.class.raw()));
            }
            bubble
        }
        NodeKind::Custom { type_name, props } if type_name == "hover_card_trigger" => {
            hover_card::render(node, props, document, owner)?
        }
        // `"alert_dialog_trigger"` (#672 round 2) is special-cased for
        // the same `id`/`owner` reason `"hover_card_trigger"` above is.
        NodeKind::Custom { type_name, props } if type_name == "alert_dialog_trigger" => {
            render_alert_dialog_trigger(node, id, props, document, owner)?
        }
        // `"disclosure_trigger"` (#672 round 4, finding #1) is special-
        // cased for the same `id`/`owner` reason `"alert_dialog_trigger"`
        // above is.
        NodeKind::Custom { type_name, props } if type_name == "disclosure_trigger" => {
            let button = render_disclosure_trigger(node, id, props, document, owner)?;
            element_presentation::hover_underline(tree, id, &button)?;
            element_presentation::button_tone(tree, id, &button)?;
            button
        }
        NodeKind::Custom { type_name, props } if type_name == "radio_group" => {
            render_radio_group(node, id, props, document, owner)?
        }
        NodeKind::Custom { type_name, props } if type_name == "tabs" => {
            render_tabs(node, id, props, document, owner)?
        }
        NodeKind::Custom { type_name, .. } if type_name == "calendar_state" => {
            let element = document.create_element("div")?;
            element.set_attribute("hidden", "")?;
            element
        }
        NodeKind::Custom { type_name, props } if type_name == "select" => {
            render_select(node, id, props, document, owner)?
        }
        NodeKind::Custom { type_name, props }
            if type_name == mikui_core::components::combobox::TYPE_NAME =>
        {
            let root = combobox::render(document, id, props, node.class.raw(), owner)?;
            element_presentation::action_hover(tree, id, &root)?;
            root
        }
        NodeKind::Custom { type_name, props }
            if type_name == mikui_core::components::popover::TYPE_NAME =>
        {
            let panel = document.create_element("div")?;
            panel.set_attribute("aria-label", props["label"].as_str().unwrap_or_default())?;
            for &child in &node.children {
                let body = render_node(tree, child, document, registry, owner, tables)?;
                panel.append_child(&body)?;
            }
            panel
        }
        NodeKind::Custom { type_name, props }
            if type_name == mikui_core::components::menubar::TYPE_NAME =>
        {
            menubar::render(document, node.class.raw(), id, props, owner)?
        }
        NodeKind::Custom { type_name, props } if type_name == "textarea" => {
            let autosize = tree
                .presentation::<mikui_runtime::view_geometry::TextContentHeight>(id)
                .is_some();
            render_textarea(node, id, props, document, owner, autosize)?
        }
        NodeKind::Custom { type_name, props } => {
            // Custom renderers are responsible for their own children; we
            // do not recurse automatically because a Custom may want to
            // inject DOM around or instead of the children.
            registry.render_custom_node(document, type_name, props, tree)?
        }
    };
    // #581 review round 6: "DOM Tabs show every panel when the host
    // omits the opt-in stylesheet." `Tabs::lower_to_tree` marks every
    // non-selected panel `View` with the bare `"hidden"` class token
    // (see that function's own doc), but that token only ever hides
    // anything via `mikui-web`'s own *opt-in* `DEFAULT_COMPONENT_CSS`
    // (`lib.rs`'s own doc: consumers choose whether to include it at
    // all) — a host that doesn't include it renders every panel visible
    // at once, with every control inside an inactive one still
    // reachable by Tab. The real `hidden` *attribute* (distinct from
    // the class of the same name) has browser-default `display: none`
    // styling from the HTML spec's own UA stylesheet, independent of
    // any author CSS, and also pulls an inactive panel's contents out
    // of the accessibility tree and the Tab order on its own. Mirrored
    // on every later selection change by `apply_tabs_selection`'s own
    // matching `set_attribute`/`remove_attribute` pair.
    //
    // #581 review round 9: "The bundled stylesheet hides the button's
    // ancestor [classed `\"hidden flex-col\"`], but
    // `panel_has_focusable_content` only checks for the `hidden` HTML
    // attribute." The bundled stylesheet's own `:where(.hidden) {
    // display: none }` rule matches *any* element carrying `\"hidden\"`
    // among its space-separated class tokens, compound or not — this
    // used to compare the whole class string for exact equality, so a
    // real-world compound class like `\"hidden flex-col\"` got the CSS
    // hiding but never the real attribute. [`class_has_token`] matches
    // by token membership, the same way the CSS selector itself does.
    //
    // #581 review round 10: "DOM Tabs can skip a panel that contains
    // visible text and a `Button::new(\"More\").class(\"hidden\")` as
    // its only control. The bundled stylesheet hides the button, but
    // only `View` nodes receive the `hidden` HTML attribute." Round 9's
    // fix lived *inside* the `NodeKind::View` arm above, so it only
    // ever reached a hidden `View` — a `Button` (or any other node
    // kind) carrying the same class token directly got the CSS hiding
    // but, just as before round 9's own fix, no real attribute at all.
    // Applied uniformly here instead, after the match, the same way
    // `apply_aria_attributes`/the transform CSS below already are
    // (#267's own precedent for "independent of which `NodeKind` this
    // is" concerns) — every node kind's own element now gets the real
    // attribute whenever its *author* class (`node.class.raw()`, not
    // whatever backend-specific class prefix an arm above composed onto
    // the element, e.g. `render_checkbox`'s `"checkbox {class}"`)
    // carries `"hidden"` as one of its tokens.
    if let Some(inset) = tree.presentation::<mikui_style::element::SectionInset>(id) {
        use mikui_style::element::SectionInset;
        let property = match inset {
            SectionInset::Inline => "padding-inline",
            SectionInset::All => "padding",
        };
        table_element_style(&element)?.set_property(property, "var(--mikui-card-spacing, 1rem)")?;
    }
    if let Some(inset) = tree.presentation::<mikui_style::element::SectionBlockInset>(id) {
        for (follows, property) in [(inset.top, "padding-top"), (inset.bottom, "padding-bottom")] {
            if follows {
                table_element_style(&element)?
                    .set_property(property, "var(--mikui-card-spacing, 1rem)")?;
            }
        }
    }
    if class_has_token(node.class.raw(), "hidden") {
        element.set_attribute("hidden", "")?;
    }
    // #605 review: a `Custom` node whose props carry no explicit `"a11y"`
    // hint is managing its own semantics directly (e.g. a renderer that
    // sets `role="dialog"` itself) — `custom_access_semantics` only has a
    // `Generic`-role/unnamed/non-focusable default to fall back to in
    // that case, and applying that here would silently clobber whatever
    // real role/attributes the renderer already set. Built-in nodes use
    // the shared semantics, except Aspect Ratio's plain layout Views.
    let apply_generic_aria = match &node.kind {
        NodeKind::Custom { type_name, .. }
            if type_name == mikui_core::components::context_menu::RICH_CONTEXT_TRIGGER =>
        {
            false
        }
        // Native accessibility uses the static-text hint. The semantic kbd
        // already exposes its text and must not gain even tabindex="-1".
        NodeKind::Custom { type_name, .. } if matches!(type_name.as_str(), "kbd" | "kbd_group") => {
            false
        }
        // Keep native progress semantics, including no tabindex even on click.
        NodeKind::Custom { type_name, .. } if type_name == "progress" => false,
        // The icon sets its own `role`/`aria-label` or `aria-hidden`: the
        // generic pass would add `tabindex="-1"` to a purely visual node.
        NodeKind::Icon(_) => false,
        // The native file chooser exposes its browser-defined role and name.
        NodeKind::TextField(field) if field.kind == mikui_runtime::TextFieldKind::File => false,
        NodeKind::Custom { props, .. } => mikui_runtime::custom_has_explicit_access_hint(props),
        // Aspect Ratio's outer frame and inner content are plain layout
        // divs, like Radix's wrappers. Do not add a generic role (or
        // overwrite component-authored semantics) on either View. Child
        // controls and Custom nodes still use their own ARIA paths.
        NodeKind::View(props) => {
            props.aspect_ratio.is_none()
                && !node.parent.is_some_and(|parent| {
                    matches!(
                        tree.get(parent).map(|node| &node.kind),
                        Some(NodeKind::View(props)) if props.aspect_ratio.is_some()
                    )
                })
        }
        _ => true,
    };
    if let NodeKind::Custom { type_name, props } = &node.kind {
        if matches!(type_name.as_str(), "select" | "textarea" | "radio_group") {
            if let Some(id) = props["id"].as_str() {
                element.set_id(id);
            }
        }
    }
    // A Slider's thumb speaks through its input, and its control not at all.
    use mikui_core::components::slider::SliderPart;
    if apply_generic_aria
        && !matches!(
            slider::part(tree, id),
            Some(SliderPart::Control | SliderPart::Thumb)
        )
        && tree
            .presentation::<mikui_core::components::view_input::Passive>(id)
            .is_none()
    {
        apply_aria_attributes(tree, &element, node)?;
        scroll_area::move_semantics(&element)?;
    }
    if tree
        .binding::<mikui_core::components::command::ListboxScope>(id)
        .is_some()
    {
        thread_local! {
            static NEXT_COMMAND: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
        }
        let prefix = NEXT_COMMAND.with(|next| {
            let id = next.get() + 1;
            next.set(id);
            format!("mikui-command-{id}")
        });
        if let Some(list) = element.query_selector(":scope > [data-slot=command-list]")? {
            list.set_id(&format!("{prefix}-list"));
            let options = list.query_selector_all("[role=option]")?;
            for index in 0..options.length() {
                if let Some(option) = options
                    .item(index)
                    .and_then(|node| node.dyn_into::<Element>().ok())
                {
                    option.set_id(&format!("{prefix}-item-{index}"));
                }
            }
            if let Some(input) = element.query_selector(":scope > [data-slot=command-input]")? {
                input.set_attribute("aria-controls", &list.id())?;
            }
        }
        element.remove_attribute("tabindex")?;
    }
    calendar::project(tree, node, &element, owner)?;
    composed_disclosure::project(tree, node, &element)?;
    if let Some(slot) = tree.field_slot(node.id) {
        apply_field_part(&element, slot)?;
    }
    if mikui_core::components::input_group::is_group(node) {
        wire_input_group(&element)?;
    }
    if let Some(slot) = node.class.conversation() {
        conversation::attributes(&element, slot)?;
    }
    // Review (#672 round 4): an `AlertDialog`'s content `View` had no
    // dialog semantics at all — a screen reader could announce "Cancel"
    // the moment focus landed there without ever having announced the
    // prompt. Must run *after* `apply_aria_attributes` above, not
    // before: that call owns (and would strip) a bare `View`'s `role`/
    // `aria-labelledby` the moment it runs, since `access_semantics`'
    // `NodeKind::View(_)` arm always derives the `Generic` role (no
    // `role`, no `aria-labelledby` pair at all) — see that function's
    // own `None if element.has_attribute(name) => element.remove_
    // attribute(name)` branch. There is no hook to ask for `Generic`'s
    // own derivation to be overridden here: `access_semantics` only
    // reads a `"a11y"` hint from a `NodeKind::Custom` node's `props`,
    // and this is a plain `View` (`AlertDialog`'s content can't be a
    // `Custom` leaf itself — a `Custom` node's children never get a
    // layout pass of their own, see `Collapsible`'s own doc on exactly
    // this). So this is recognized here instead, directly from tree
    // shape: `AlertDialog::lower_to_tree` always places this content
    // `View` immediately after its own `"alert_dialog_trigger"` node,
    // the same fixed-adjacency assumption [`content_id_of`]/
    // [`alert_dialog_buttons`] already rely on.
    if let Some(trigger_id) = alert_dialog_content_views_own_trigger(tree, node, id) {
        project_alert_dialog_content(tree, document, &element, trigger_id)?;
    }
    // Review (#672 round 4, same-class): a `ContextMenu`'s content has
    // real ArrowUp/ArrowDown/Enter keyboard navigation already (see
    // `render_context_menu_trigger`'s own doc), so `role="menu"`/
    // `role="menuitem"` describes real behavior, same reasoning and
    // same clobber-avoidance placement as the `AlertDialog` fix above
    // — recognized the same way, by tree shape (a content `View`
    // immediately after a `"context_menu_trigger"` node).
    if is_context_menu_content_view(tree, node, id) {
        element.set_attribute("role", "menu")?;
        element.class_list().add_1("mikui-context-popup")?;
    } else if is_context_menu_item_button(tree, node) {
        element.set_attribute("role", "menuitem")?;
        element.set_attribute(
            "data-command",
            &format!("{}-{}", id.index(), id.generation()),
        )?;
        element.set_attribute("tabindex", "-1")?;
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
    let mut transform = node.transform;
    let part = slider::part(tree, id);
    // The stylesheet has the opacity a Slider declares for its control: only
    // the application's is written there.
    if part == Some(SliderPart::Control) {
        transform.opacity = tree.animated_transform(id).map_or(1.0, |own| own.opacity);
    }
    if let Some(mut css) = transform_css(&transform) {
        // Parts inside the control inherit its disabled opacity, which is
        // theirs already.
        if transform.opacity != 1.0
            && !matches!(part, None | Some(SliderPart::Root | SliderPart::Control))
        {
            css.push_str(" --mikui-disabled-opacity:1;");
        }
        let style = merge_style(element.get_attribute("style").as_deref(), css);
        element.set_attribute("style", &style)?;
        ensure_transformable_box(document, &element, &transform)?;
    }
    view_geometry::project(tree, id, &element)?;
    crate::live_update::record_node(owner, id, &element);
    overlay::record(owner, id, &element);
    Ok(element)
}

/// What a Combobox gets besides its own projection, again after a run.
pub(crate) fn project_common(tree: &AppTree, id: NodeId, el: &Element) -> Result<(), JsValue> {
    element_presentation::action_hover(tree, id, el)?;
    view_geometry::project(tree, id, el)
}

/// The viewport of the document containing the Table, with a fallback for
/// documents without a browsing context.
fn viewport_width_px(window: Option<&web_sys::Window>) -> f32 {
    window
        .and_then(|window| window.inner_width().ok())
        .and_then(|v| v.as_f64())
        .map(|v| v as f32)
        .filter(|v| v.is_finite() && *v >= 0.0)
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
fn mikui_root_available_width_px(
    table_el: &Element,
    window: Option<&web_sys::Window>,
) -> Option<f32> {
    let selector = format!("[{ROOT_MARKER_ATTR}]");
    let root = table_el.closest(&selector).ok().flatten()?;
    let client_width = root.client_width() as f32;
    let horizontal_padding = window
        .and_then(|window| window.get_computed_style(&root).ok().flatten())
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

fn is_table_caption(tree: &AppTree, id: NodeId) -> bool {
    tree.get(id)
        .is_some_and(|node| matches!(node.kind, NodeKind::TableCaption(_)))
}

/// A table's section nodes with their elements. The caption and the
/// `<colgroup>` are no sections.
fn table_sections<'a>(
    tree: &'a AppTree,
    id: NodeId,
    table: &Element,
) -> impl Iterator<Item = (&'a NodeId, Element)> {
    tree.get(id)
        .into_iter()
        .flat_map(|node| node.children.iter())
        .filter(|&&child| !is_table_caption(tree, child))
        .zip(
            element_children(table)
                .into_iter()
                .filter(|el| !matches!(el.tag_name().as_str(), "CAPTION" | "COLGROUP")),
        )
}

fn table_element_style(el: &Element) -> Result<web_sys::CssStyleDeclaration, JsValue> {
    if el.namespace_uri().as_deref() != Some(HTML_NAMESPACE) {
        return Err(JsValue::from_str("table element is not an HtmlElement"));
    }
    // The HTML namespace guarantees HTMLElement's style interface across realms.
    Ok(el.unchecked_ref::<web_sys::HtmlElement>().style())
}

/// Synchronizes the DOM visibility markers used by the initial render,
/// the bundled CSS, and the live renderer. Other inline styles and class
/// tokens are preserved.
fn set_hidden_display(el: &Element, hidden: bool) -> Result<(), JsValue> {
    let style = table_element_style(el)?;
    el.class_list().toggle_with_force("hidden", hidden)?;
    if hidden {
        el.set_attribute("hidden", "")?;
        style.set_property("display", "none")
    } else {
        el.remove_attribute("hidden")?;
        style.remove_property("display").map(|_| ())
    }
}

/// The `colspan` of a cell over several columns, and none on any other.
pub(crate) fn set_col_span(cell: &mikui_runtime::Node, el: &Element) -> Result<(), JsValue> {
    match &cell.kind {
        NodeKind::TableCell(props) if props.col_span > 1 => {
            el.set_attribute("colspan", &props.col_span.to_string())
        }
        _ => el.remove_attribute("colspan"),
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
/// A caption added or removed since the last call is rendered or dropped here.
///
/// `table_el` must already have every section/row/cell child appended —
/// this zips the tree's own structure against `table_el`'s live DOM
/// children *positionally* (`element_children`), not by any `NodeId`-to-
/// `Element` lookup, which only works because `render_node`'s own
/// recursive construction makes the two match: one DOM element per
/// section/row/cell node, in the same order (the caption and the
/// `<colgroup>` aside, see [`table_sections`]), always emitted
/// regardless of visibility (visibility is expressed as `display: none`
/// here, never by omitting the element) — so that correspondence survives
/// every later call of this same function unchanged.
fn apply_table_plan(
    tree: &AppTree,
    table_id: NodeId,
    table_el: &Element,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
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
    let window = document.default_view();
    let viewport_width = viewport_width_px(window.as_ref());
    let root_width = mikui_root_available_width_px(table_el, window.as_ref());

    let mut caption_el = table_el.query_selector(":scope > caption")?;
    let caption = table_node
        .children
        .iter()
        .filter(|&&id| is_table_caption(tree, id))
        .find_map(|&id| tree.get(id));
    match caption {
        Some(caption) => {
            let el = match caption_el.take() {
                Some(el) => el,
                None => {
                    let el = render_ordinary_child(tree, caption.id, document, owner)?;
                    table_el.insert_before(&el, table_el.first_child().as_ref())?;
                    el
                }
            };
            match plain_class_attribute(caption.class.raw()) {
                Some(class) => el.set_attribute("class", class)?,
                None => el.remove_attribute("class")?,
            }
            set_hidden_display(&el, caption.resolved.at_viewport(viewport_width).hidden)?;
        }
        None => {
            if let Some(el) = caption_el {
                el.remove();
            }
        }
    }

    for (&section_id, section_el) in table_sections(tree, table_id, table_el) {
        let Some(section_node) = tree.get(section_id) else {
            continue;
        };
        set_hidden_display(
            &section_el,
            section_node.resolved.at_viewport(viewport_width).hidden,
        )?;
        let row_els = element_children(&section_el);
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
                set_col_span(cell_node, cell_el)?;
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
    let root_font_size = document
        .document_element()
        .and_then(|root| window.as_ref()?.get_computed_style(&root).ok().flatten())
        .and_then(|style| style.get_property_value("font-size").ok())
        .and_then(|size| size.trim().strip_suffix("px")?.parse::<f32>().ok())
        .filter(|size| size.is_finite() && *size >= 0.0)
        .unwrap_or(crate::measure::DEFAULT_ROOT_FONT_SIZE_PX);
    let widths = crate::measure::table_column_pixel_widths_for_document(
        tree,
        viewport_width,
        table_id,
        root_width.unwrap_or(viewport_width),
        root_font_size,
    );
    let table_style = table_element_style(table_el)?;
    if widths.is_empty() {
        table_style.remove_property("width")?;
    } else {
        let colgroup = document.create_element("colgroup")?;
        for width in &widths {
            let col = document.create_element("col")?;
            table_element_style(&col)?.set_property("width", &format!("{width}px"))?;
            colgroup.append_child(&col)?;
        }
        // Must be inserted *before* any `TableSection` child — a
        // `<colgroup>` is only a valid direct child of `<table>` in the
        // position before `<thead>`/`<tbody>`/`<tfoot>`, and the browser
        // silently drops it anywhere else.
        let first_section = table_sections(tree, table_id, table_el).next();
        table_el.insert_before(&colgroup, first_section.as_ref().map(|(_, el)| el.as_ref()))?;
        // #274 review round 9: CSS2.2's fixed-table-layout algorithm
        // (§17.5.2.1) redistributes any leftover width — the table's own
        // used width (left at `.table`'s `width: 100%` otherwise) minus
        // the sum of its columns' widths — proportionally across every
        // column, silently overriding the very widths the `<colgroup>`
        // above just set whenever the table's box is wider than their
        // sum. Pinning the table's own width to that exact sum leaves
        // nothing left over to redistribute.
        let total_width: f32 = widths.iter().sum();
        table_style.set_property("width", &format!("{total_width}px"))?;
    }
    Ok(())
}

type ResizeObserverCallback = Closure<dyn FnMut(js_sys::Array, web_sys::ResizeObserver)>;
type WindowResizeCallback = Closure<dyn FnMut(web_sys::Event)>;

struct TableResizeSubscription {
    table: Element,
    observer: Option<(web_sys::ResizeObserver, ResizeObserverCallback)>,
    window_listener: Option<(web_sys::Window, WindowResizeCallback)>,
    frame_observer: Option<(web_sys::MutationObserver, Closure<dyn FnMut()>)>,
}

impl Drop for TableResizeSubscription {
    fn drop(&mut self) {
        if let Some((observer, _callback)) = &self.frame_observer {
            observer.disconnect();
        }
        if let Some((observer, _callback)) = &self.observer {
            observer.disconnect();
        }
        if let Some((window, listener)) = &self.window_listener {
            let _ = window
                .remove_event_listener_with_callback("resize", listener.as_ref().unchecked_ref());
        }
    }
}

thread_local! {
    // The host DOM can outlive a WebRenderer value (including across Mikui::run calls).
    static TABLE_RESIZE_SUBSCRIPTIONS: RefCell<Vec<TableResizeSubscription>> =
        const { RefCell::new(Vec::new()) };
}

pub(crate) fn dispose_table_resize_subscriptions(root: &Element) {
    TABLE_RESIZE_SUBSCRIPTIONS.with_borrow_mut(|subscriptions| {
        subscriptions.retain(|subscription| !shadow_including_contains(root, &subscription.table));
    });
}

pub(crate) fn embedding_frames(document: &Document) -> impl Iterator<Item = (Element, Document)> {
    let mut view = document.default_view();
    std::iter::from_fn(move || {
        // frameElement is absent at the top level and across origin boundaries.
        let frame = view.take()?.frame_element().ok().flatten()?;
        let document = frame.owner_document()?;
        view = document.default_view();
        Some((frame, document))
    })
}

/// Intersect the configured viewport with the window and its same-origin
/// embedding clips. Return coordinates local to the requested origin.
pub(crate) fn clipped_viewport(
    current: Option<web_sys::Window>,
    origin: (f64, f64),
    size: (f64, f64),
) -> mikui_core::geometry::Rect {
    clipped_element_viewport(current, origin, size, None)
}

/// Root overflow is applied to the viewport. An HTML body can supply it
/// when both root overflow axes are visible, unless containment prevents
/// that propagation. These boxes must not clip again in page coordinates.
fn overflow_propagates_to_viewport(
    window: &web_sys::Window,
    element: &Element,
    style: &web_sys::CssStyleDeclaration,
) -> bool {
    let Some(document) = element.owner_document() else {
        return false;
    };
    let Some(root) = document.document_element() else {
        return false;
    };
    if *element == root {
        return true;
    }
    if root.local_name() != "html"
        || element.local_name() != "body"
        || document.body().as_ref().map(AsRef::<Element>::as_ref) != Some(element)
        || element.parent_element().as_ref() != Some(&root)
    {
        return false;
    }
    let Some(root_style) = window.get_computed_style(&root).ok().flatten() else {
        return false;
    };
    [style, &root_style].into_iter().all(|style| {
        style
            .get_property_value("contain")
            .is_ok_and(|value| value == "none")
            && style
                .get_property_value("display")
                .is_ok_and(|value| value != "none")
    }) && ["overflow-x", "overflow-y"].into_iter().all(|property| {
        root_style
            .get_property_value(property)
            .is_ok_and(|value| value == "visible")
    })
}

/// Include clipping ancestors of a surface in its own document before
/// walking the same-origin frame chain.
pub(crate) fn clipped_element_viewport(
    mut current: Option<web_sys::Window>,
    (mut offset_x, mut offset_y): (f64, f64),
    (width, height): (f64, f64),
    element: Option<&Element>,
) -> mikui_core::geometry::Rect {
    use mikui_core::geometry::{Point, Rect, Size};

    let mut visible = (0.0_f64, 0.0_f64, width, height);
    let mut surface = element.cloned();
    // Each same-origin iframe has its own client coordinate system.
    // Intersect its viewport, then the scroll clips surrounding the iframe.
    for _ in 0..16 {
        let Some(window) = current.take() else { break };
        let width = window
            .inner_width()
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or(f64::MAX);
        let height = window
            .inner_height()
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or(f64::MAX);
        visible.0 = visible.0.max(-offset_x);
        visible.1 = visible.1.max(-offset_y);
        visible.2 = visible.2.min(width - offset_x);
        visible.3 = visible.3.min(height - offset_y);
        if let Some(surface) = surface.take() {
            // An out-of-flow box escapes the overflow clips between it
            // and its containing block. The containing block can itself
            // be clipped, so continue the walk from there.
            let mut current = Some(surface.clone());
            while let Some(element) = current {
                let Some(style) = window.get_computed_style(&element).ok().flatten() else {
                    current = element.parent_element();
                    continue;
                };
                current = match style.get_property_value("position").as_deref() {
                    Ok("absolute" | "fixed")
                        if element.is_instance_of::<web_sys::HtmlElement>() =>
                    {
                        element
                            .unchecked_ref::<web_sys::HtmlElement>()
                            .offset_parent()
                    }
                    _ => element.parent_element(),
                };
                if element == surface {
                    continue;
                }
                let clip_x = style.get_property_value("overflow-x").is_ok_and(|value| {
                    matches!(value.as_str(), "auto" | "scroll" | "hidden" | "clip")
                });
                let clip_y = style.get_property_value("overflow-y").is_ok_and(|value| {
                    matches!(value.as_str(), "auto" | "scroll" | "hidden" | "clip")
                });
                if !(clip_x || clip_y) || overflow_propagates_to_viewport(&window, &element, &style)
                {
                    continue;
                }
                let bounds = element.get_bounding_client_rect();
                if clip_x {
                    let x = bounds.left() + f64::from(element.client_left()) - offset_x;
                    visible.0 = visible.0.max(x);
                    visible.2 = visible.2.min(x + f64::from(element.client_width()));
                }
                if clip_y {
                    let y = bounds.top() + f64::from(element.client_top()) - offset_y;
                    visible.1 = visible.1.max(y);
                    visible.3 = visible.3.min(y + f64::from(element.client_height()));
                }
            }
        }
        let Some(frame) = window.frame_element().ok().flatten() else {
            break;
        };
        let outer = frame.owner_document().and_then(|doc| doc.default_view());
        let frame_rect = frame.get_bounding_client_rect();
        offset_x += frame_rect.left() + f64::from(frame.client_left());
        offset_y += frame_rect.top() + f64::from(frame.client_top());
        surface = Some(frame);
        current = outer;
    }
    Rect::new(
        Point::new(visible.0 as f32, visible.1 as f32),
        Size::new(
            (visible.2 - visible.0).max(0.0) as f32,
            (visible.3 - visible.1).max(0.0) as f32,
        ),
    )
}

#[cfg(all(test, target_arch = "wasm32"))]
mod viewport_tests {
    use super::*;
    use wasm_bindgen_futures::JsFuture;
    use wasm_bindgen_test::wasm_bindgen_test;
    use web_sys::HtmlIFrameElement;

    async fn frame(parent: &Element, height: u32, css: &str) -> HtmlIFrameElement {
        let iframe = parent
            .owner_document()
            .unwrap()
            .create_element("iframe")
            .unwrap()
            .unchecked_into::<HtmlIFrameElement>();
        iframe
            .set_attribute(
                "style",
                &format!("display:block;border:0;width:360px;height:{height}px"),
            )
            .unwrap();
        iframe.set_srcdoc(&format!("<!doctype html><style>{css}</style><body></body>"));
        let load = js_sys::Promise::new(&mut |resolve, _| {
            iframe
                .add_event_listener_with_callback("load", &resolve)
                .unwrap();
        });
        parent.append_child(&iframe).unwrap();
        JsFuture::from(load).await.unwrap();
        iframe
    }

    #[wasm_bindgen_test]
    async fn nested_viewports_clip_outer_windows_instead_of_scrolled_document_boxes() {
        let Some(window) = web_sys::window() else {
            return;
        };
        let doc = window.document().unwrap();
        let host = doc.create_element("div").unwrap();
        host.set_attribute("style", "position:fixed;top:0;left:0")
            .unwrap();
        doc.body().unwrap().append_child(&host).unwrap();
        for css in [
            "html{overflow-y:scroll}body{margin:0}",
            "html,body{height:100%}body{margin:0;overflow-x:hidden}",
        ] {
            let outer = frame(&host, 360, css).await;
            let outer_doc = outer.content_document().unwrap();
            let outer_body = outer_doc.body().unwrap();
            let spacer = outer_doc.create_element("div").unwrap();
            spacer.set_attribute("style", "height:400px").unwrap();
            outer_body.append_child(&spacer).unwrap();
            let clipper = outer_doc.create_element("div").unwrap();
            outer_body.append_child(&clipper).unwrap();
            let inner = frame(&clipper, 300, "").await;
            let outer_window = outer_doc.default_view().unwrap();
            outer_window.scroll_to_with_x_and_y(0., 200.);
            assert_eq!(outer_window.scroll_y().unwrap(), 200., "{css}");
            assert_eq!(inner.get_bounding_client_rect().top(), 200., "{css}");

            let viewport = || clipped_viewport(inner.content_window(), (0., 0.), (360., 300.));
            let visible = viewport();
            assert_eq!(visible.origin.y, 0., "{css}");
            assert_eq!(visible.size.height, 160., "{css}");

            clipper
                .set_attribute("style", "height:100px;overflow:hidden")
                .unwrap();
            assert_eq!(viewport().size.height, 100., "{css}");
            outer.remove();
        }
        host.remove();
    }
}

fn shadow_host(root: &Node) -> Option<Node> {
    if root.node_type() != Node::DOCUMENT_FRAGMENT_NODE {
        return None;
    }
    // A shadow root exposes its host even when closed or from another realm.
    // An ordinary document fragment has no host.
    let host = js_sys::Reflect::get(root, &JsValue::from_str("host")).ok()?;
    host.is_object().then(|| host.unchecked_into())
}

fn ancestor_tree_roots(element: &Element) -> impl Iterator<Item = Node> {
    std::iter::successors(Some(element.get_root_node()), |root| {
        shadow_host(root).map(|host| host.get_root_node())
    })
}

// A closed shadow tree exposes only its host at an outer capture listener.
fn closed_shadow_at(element: &Element, origin: Option<&Node>) -> Option<web_sys::ShadowRoot> {
    ancestor_tree_roots(element)
        .filter_map(|root| root.dyn_into::<web_sys::ShadowRoot>().ok())
        .find(|root| {
            root.mode() == web_sys::ShadowRootMode::Closed && root.host().is_same_node(origin)
        })
}

// contains() stops at each shadow boundary. Walk outward from the owned node
// so the same test works before and after the host leaves the document.
fn shadow_including_contains(root: &Element, node: &Node) -> bool {
    let enclosing_host = |node: &Node| shadow_host(&node.get_root_node());
    root.contains(Some(node))
        || std::iter::successors(enclosing_host(node), enclosing_host)
            .any(|host| root.contains(Some(&host)))
}

fn observe_table_frame_removal(
    table: &Element,
    document: &Document,
) -> Option<(web_sys::MutationObserver, Closure<dyn FnMut()>)> {
    let frames: Vec<_> = embedding_frames(document).collect();
    let depth = frames.len();
    if depth == 0 {
        return None;
    }

    // One observer can watch the roots of every accessible embedding frame. Rediscover
    // the chain on delivery to avoid keeping ancestor windows or frames alive.
    let table = js_sys::WeakRef::new(table);
    let document = js_sys::WeakRef::new(document);
    let callback = Closure::new(move || {
        if let (Some(table), Some(document)) = (table.deref(), document.deref()) {
            let connected_depth = embedding_frames(&document)
                .take(depth)
                .take_while(|(frame, _)| frame.is_connected())
                .count();
            if connected_depth < depth {
                dispose_table_resize_subscriptions(&table);
            }
        }
    });
    let observer = web_sys::MutationObserver::new(callback.as_ref().unchecked_ref()).ok()?;
    let options = web_sys::MutationObserverInit::new();
    options.set_child_list(true);
    options.set_subtree(true);
    let registered = frames
        .into_iter()
        .try_for_each(|(frame, embedding_document)| {
            observer.observe_with_options(&embedding_document, &options)?;
            // Subtree observers stop at shadow boundaries, so watch each enclosing root.
            for root in ancestor_tree_roots(&frame)
                .take_while(|root| !root.is_same_node(Some(&embedding_document)))
            {
                observer.observe_with_options(&root, &options)?;
            }
            Ok::<(), JsValue>(())
        });
    if registered.is_err() {
        observer.disconnect();
        return None;
    }
    Some((observer, callback))
}

fn observe_table_resize(
    owner: &Rc<RefCell<AppTree>>,
    table_id: NodeId,
    table_el: &Element,
    document: &Document,
) {
    let on_resize: ResizeObserverCallback = Closure::new({
        let owner = Rc::clone(owner);
        let table = table_el.clone();
        let document = document.clone();
        let mut observed_parent: Option<Element> = None;
        move |_entries: js_sys::Array, observer: web_sys::ResizeObserver| {
            if !table.is_connected() {
                // Raw render_tree callers may remove the wrapper directly.
                if observed_parent.is_some() {
                    dispose_table_resize_subscriptions(&table);
                }
                return;
            }

            // Keep watching the table for attachment and detachment. Its fixed
            // width can stay constant when the available width changes, so
            // also observe its parent once it is in the document.
            let parent = table.parent_element();
            if parent != observed_parent {
                if let Some(previous) = &observed_parent {
                    observer.unobserve(previous);
                }
                if let Some(parent) = &parent {
                    observer.observe(parent);
                }
                observed_parent = parent;
            }
            let _ = apply_table_plan(&owner.borrow(), table_id, &table, &document, &owner);
        }
    });
    let observer = match web_sys::ResizeObserver::new(on_resize.as_ref().unchecked_ref()) {
        Ok(observer) => {
            observer.observe(table_el);
            Some((observer, on_resize))
        }
        Err(err) => {
            web_sys::console::warn_1(
                &format!("mikui-web: ResizeObserver unavailable for Table: {err:?}").into(),
            );
            None
        }
    };

    // Viewport breakpoints can change while the table's parent has a fixed width.
    let window_listener = document.default_view().and_then(|window| {
        let on_window_resize = WindowResizeCallback::new({
            let owner = Rc::clone(owner);
            let table = table_el.clone();
            let document = document.clone();
            move |_event: web_sys::Event| {
                if table.is_connected() {
                    let _ = apply_table_plan(&owner.borrow(), table_id, &table, &document, &owner);
                }
            }
        });
        match window
            .add_event_listener_with_callback("resize", on_window_resize.as_ref().unchecked_ref())
        {
            Ok(()) => Some((window, on_window_resize)),
            Err(err) => {
                web_sys::console::warn_1(
                    &format!("mikui-web: window resize listener unavailable for Table: {err:?}")
                        .into(),
                );
                None
            }
        }
    });

    if observer.is_some() || window_listener.is_some() {
        let frame_observer = observe_table_frame_removal(table_el, document);
        TABLE_RESIZE_SUBSCRIPTIONS.with_borrow_mut(|subscriptions| {
            subscriptions.push(TableResizeSubscription {
                table: table_el.clone(),
                observer,
                window_listener,
                frame_observer,
            });
        });
    }
}

/// Set the ARIA attributes [`mikui_a11y::aria_attributes_for_semantics`]
/// derives for `node` onto the element just rendered for it — #605's
/// `mikui-web` half of issue #68's web adapter (the `mikui-graphics`/native
/// `AccessKit` half stays separately tracked, blocked on #56).
///
/// It never reads or clears an attribute a node's own render path set
/// that isn't one of the six this function owns (`aria-invalid` on
/// `TextField`, the native `disabled`/`src` et al.), since none of those
/// overlap with `role`/`aria-level`/`aria-label`/`aria-labelledby`/`aria-disabled`/
/// `tabindex`. Those six it *fully reconciles* — set when the derived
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
fn apply_aria_attributes(
    tree: &AppTree,
    element: &Element,
    node: &mikui_runtime::Node,
) -> Result<(), JsValue> {
    // Native heading tags already expose level and name. An aria-label
    // would mask inline content and go stale on retained text updates.
    if matches!(&node.kind, NodeKind::Text(t) if t.variant.heading_level().is_some()) {
        return Ok(());
    }
    if element.tag_name() == "A"
        && (matches!(&node.kind, NodeKind::Button(_))
            || tree
                .binding::<mikui_core::headless::link::Link>(node.id)
                .is_some())
    {
        // Keep the native link role and Tab behavior of the anchor.
        if let NodeKind::Button(button) = &node.kind {
            if let Some(name) = button
                .details
                .as_ref()
                .and_then(|d| d.accessible_name.as_deref())
            {
                element.set_attribute("aria-label", name)?;
            }
            if button.disabled {
                element.set_attribute("aria-disabled", "true")?;
            }
        }
        return Ok(());
    }
    let mut semantics = mikui_runtime::tree_access_semantics(tree, node);
    // The <caption> element names its table, and follows its text.
    if matches!(node.kind, NodeKind::Table(_)) {
        semantics.name = mikui_runtime::explicit_accessible_name(tree, node.id).map(str::to_owned);
    }
    let aria = mikui_a11y::aria_attributes_for_semantics(&semantics);
    let is_text_field = matches!(node.kind, NodeKind::TextField(_));
    // Passive Avatar content should not gain programmatic focus via tabindex=-1.
    let passive_avatar = match &node.kind {
        NodeKind::View(_) => class_has_token(node.class.raw(), "avatar") || avatar::is_avatar(node),
        NodeKind::Text(_) => node.class.raw() == "avatar-fallback",
        NodeKind::Image(image) => image.alt.is_some(),
        _ => false,
    };
    let pairs: Vec<(&str, String)> = aria
        .attribute_pairs_for_role(semantics.role)
        .into_iter()
        // tabindex=-1 would still allow programmatic focus on a status SVG.
        .filter(|(name, _)| {
            *name != "tabindex"
                || (!passive_avatar && semantics.role != mikui_runtime::AccessRole::Status)
        })
        .filter(|(name, _)| *name != "aria-label" || !is_text_field)
        .collect();
    for name in [
        "role",
        "aria-level",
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

/// Children are already rendered, so associations can use the actual input
/// and its existing id. No synthetic click handlers or extra tab stops.
fn apply_field_part(element: &Element, slot: FieldSlot) -> Result<(), JsValue> {
    let name = match slot {
        FieldSlot::Set { disabled } => {
            if disabled {
                element.set_attribute("disabled", "")?;
            }
            "field-set"
        }
        FieldSlot::Legend { compact } => {
            element.set_attribute("data-variant", if compact { "label" } else { "legend" })?;
            "field-legend"
        }
        FieldSlot::Group => "field-group",
        FieldSlot::Field {
            orientation,
            automatic_id,
            disabled,
            invalid,
            required,
            ..
        } => {
            let wraps_label = element.tag_name() == "LABEL";
            if !wraps_label {
                element.set_attribute("role", "group")?;
            }
            element.set_attribute(
                "data-orientation",
                match orientation {
                    FieldOrientation::Vertical => "vertical",
                    FieldOrientation::Horizontal => "horizontal",
                    FieldOrientation::Responsive => "responsive",
                },
            )?;
            if disabled {
                element.set_attribute("data-disabled", "true")?;
            }
            if invalid {
                element.set_attribute("data-invalid", "true")?;
            }
            if required {
                element.set_attribute("data-required", "true")?;
            }
            if let Some(input) =
                element.query_selector("[data-slot=field-control],[data-field-control]")?
            {
                if required {
                    input.set_attribute("aria-required", "true")?;
                }
                if automatic_id {
                    // Independent mounts share a document, but snapshots stay tree-local.
                    thread_local! {
                        static NEXT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
                    }
                    let id = NEXT.with(|next| {
                        next.set(next.get() + 1);
                        format!("mikui-field-dom-{}", next.get())
                    });
                    input.set_id(&id);
                    if let Some(label) = element.query_selector("label[data-slot=field-label]")? {
                        label.set_attribute("for", &id)?;
                    }
                }
                if wraps_label {
                    element.set_attribute("for", &input.id())?;
                }
                // The caption alone names the control. A `<label>` around it,
                // the card or the control's own, would add its text to the
                // name. A radiogroup has no native label target, and its
                // option labels stay as they are.
                // A button, such as a Select's trigger, is named by its value
                // unless it is told otherwise.
                if input.closest("label")?.is_some()
                    || input.get_attribute("data-slot").as_deref() == Some("select-trigger")
                    || input.get_attribute("role").as_deref() == Some("radiogroup")
                {
                    if let Some(caption) = element.query_selector("[data-slot=field-label]")? {
                        let id = format!("mikui-field-label-{}", input.id());
                        caption.set_id(&id);
                        input.set_attribute("aria-labelledby", &id)?;
                    }
                }
            }
            sync_field_messages(element, invalid)?;
            "field"
        }
        FieldSlot::Content => "field-content",
        FieldSlot::Label | FieldSlot::Title => "field-label",
        FieldSlot::Description => "field-description",
        FieldSlot::Error => {
            element.set_attribute("role", "alert")?;
            "field-error"
        }
        FieldSlot::Separator => "field-separator",
        FieldSlot::Control => {
            // Preserve a wrapped control's own slots. Its label and
            // validation attributes must target the native input.
            if let Some(control) =
                element.query_selector(":scope > input, :scope > select, :scope > textarea")?
            {
                if !element.id().is_empty() {
                    control.set_id(&element.id());
                    element.remove_attribute("id")?;
                }
                if control.has_attribute("data-slot") {
                    return control.set_attribute("data-field-control", "");
                }
                return control.set_attribute("data-slot", "field-control");
            }
            "field-control"
        }
        FieldSlot::ErrorList | FieldSlot::Message => return Ok(()),
    };
    element.set_attribute("data-slot", name)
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
///
/// `--mikui-node-opacity` repeats the value for a CSS animation of the
/// opacity, which wins over an inline `opacity`: its keyframes multiply with it.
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
        let [(opacity, scaled), (node, own)] = opacity_declarations(transform.opacity);
        css.push_str(&format!("{opacity}:{scaled}; {node}:{own};"));
    }
    // `is_identity()` already returned early unless at least one field
    // differs from the default, so one of the two blocks above always ran.
    debug_assert!(!css.is_empty());
    Some(css)
}

/// The two declarations that say a node's opacity, as [`transform_css`] tells.
fn opacity_declarations(opacity: f32) -> [(&'static str, String); 2] {
    [
        (
            "opacity",
            format!("calc(var(--mikui-disabled-opacity, 1) * {opacity})"),
        ),
        ("--mikui-node-opacity", opacity.to_string()),
    ]
}

/// Write a node's opacity on an element whose style is already there. At 1
/// the element's own rules apply again.
fn set_node_opacity(style: &web_sys::CssStyleDeclaration, opacity: f32) -> Result<(), JsValue> {
    for (property, value) in opacity_declarations(opacity) {
        if opacity == 1.0 {
            style.remove_property(property)?;
        } else {
            style.set_property(property, &value)?;
        }
    }
    Ok(())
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
            Some(
                "opacity:calc(var(--mikui-disabled-opacity, 1) * 0.5); --mikui-node-opacity:0.5;"
                    .to_string()
            )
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
                "transform: rotate(1rad) scale(2); opacity:calc(var(--mikui-disabled-opacity, 1) * 0.25); --mikui-node-opacity:0.25;"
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

fn render_kbd(
    node: &mikui_runtime::Node,
    props: &serde_json::Value,
    group: bool,
    document: &Document,
) -> Result<Element, JsValue> {
    use mikui_core::components::kbd;
    let slot = if group { "kbd-group" } else { "kbd" };
    let el = document.create_element("kbd")?;
    el.set_attribute("data-slot", slot)?;
    el.set_class_name(format!("{slot} {}", node.class.raw()).trim_end());
    if !group {
        el.set_text_content(kbd::labels(props).next());
        return Ok(el);
    }
    for (index, label) in kbd::labels(props).enumerate() {
        if index > 0 {
            if let Some(separator) = kbd::separator(props) {
                let span = document.create_element("span")?;
                span.set_text_content(Some(separator));
                el.append_child(&span)?;
            }
        }
        let cap = document.create_element("kbd")?;
        cap.set_attribute("data-slot", "kbd")?;
        cap.set_class_name("kbd");
        cap.set_text_content(Some(label));
        el.append_child(&cap)?;
    }
    Ok(el)
}

/// Render a `"badge"` `NodeKind::Custom` node (#580) as a `<span>` carrying
/// semantic class names — `badge badge-{variant}[ badge-sm]`, mirroring the
/// `.btn`/`.btn-{variant}` convention [`render_button`] already
/// establishes. Like `Button`'s own variant colors, the actual chrome is an
/// application-level CSS concern (see `examples/shadcn-parity/mikui.css`'s
/// `.btn-primary` etc.) rather than something `DEFAULT_COMPONENT_CSS`
/// ships — `crates/web/styles.css` only carries *structural* opt-in
/// defaults (`.card`, `.text-field`, …), never per-variant color recipes.
/// A badge has no children (same leaf shape as `mikui_graphics::components::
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
        // `mikui_graphics::bridge::builtins::badge_variant`'s own fallback.
        _ => "badge-default",
    };

    if props["nova"] == true {
        use mikui_runtime::ButtonIconPosition::{End, Start};

        let mut class = "badge-nova".to_owned();
        if !node.class.raw().is_empty() {
            class.push(' ');
            class.push_str(node.class.raw());
        }
        let el = if let Some(href) = props["href"].as_str() {
            let anchor = document
                .create_element("a")?
                .dyn_into::<web_sys::HtmlAnchorElement>()?;
            set_safe_href(&anchor, href)?;
            anchor.into()
        } else {
            document.create_element("span")?
        };
        el.set_class_name(&class);
        el.set_attribute("data-slot", "badge")?;
        el.set_attribute("data-variant", variant_class.trim_start_matches("badge-"))?;
        let palette =
            serde_json::from_value::<mikui_style::badge::BadgePalette>(props["palette"].clone())
                .ok();
        let metrics = mikui_style::badge::badge();
        let variant = variant_class.trim_start_matches("badge-");
        let linked = props["href"].is_string();
        let details =
            serde_json::from_value::<mikui_runtime::ButtonDetails>(props["details"].clone())
                .unwrap_or_default();
        let style = el.unchecked_ref::<web_sys::HtmlElement>().style();
        for (name, value) in [
            ("height", metrics.height),
            ("gap", metrics.gap),
            ("border-width", metrics.border),
            ("pad-start", metrics.padding_for(details.has_start())),
            ("pad-end", metrics.padding_for(details.has_end())),
            ("font-size", metrics.font_size),
            ("line-height", metrics.line_height),
            ("icon-size", metrics.icon),
            ("focus-width", metrics.focus_width),
            ("underline-offset", metrics.underline_offset),
        ] {
            style.set_property(&format!("--badge-{name}"), &format!("{value}px"))?;
        }
        for (scheme, dark) in [("light", false), ("dark", true)] {
            let paint = metrics.paint(variant, dark, linked, false, palette);
            let hover = metrics.paint(variant, dark, linked, true, palette);
            for (name, color) in [
                ("background", paint.fill),
                ("foreground", paint.text),
                ("border", paint.border),
                ("hover-background", hover.fill),
                ("hover-foreground", hover.text),
                ("ring", paint.ring),
            ] {
                recipe::set_color(&style, &format!("--badge-{scheme}-{name}"), color, dark)?;
            }
            style.set_property(
                "--badge-hover-decoration",
                if hover.underline { "underline" } else { "none" },
            )?;
        }
        add_button_adornment(document, &el, &details, Start, metrics.icon)?;
        el.append_child(&document.create_text_node(label))?;
        add_button_adornment(document, &el, &details, End, metrics.icon)?;
        return Ok(el);
    }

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

/// Render the outer Alert and support leaf data produced by older hosts.
fn render_alert(
    node: &mikui_runtime::Node,
    props: &serde_json::Value,
    document: &Document,
) -> Result<Element, JsValue> {
    let variant_class = match props.get("variant").and_then(|v| v.as_str()) {
        Some("destructive") => "alert-destructive",
        Some("warning") => "alert-warning",
        _ => "alert-default",
    };
    let el = document.create_element("div")?;
    el.set_class_name(&format!("alert {variant_class} {}", node.class.raw()));
    el.set_attribute("data-slot", "alert")?;
    el.set_attribute("role", "alert")?;

    let palette =
        serde_json::from_value::<mikui_style::alert::AlertPalette>(props["palette"].clone()).ok();
    let variant = variant_class.trim_start_matches("alert-");
    let style = el.unchecked_ref::<web_sys::HtmlElement>().style();
    let metrics = mikui_style::alert::alert(variant, false, palette);
    for (name, value) in [
        ("padding-x", metrics.padding_x),
        ("padding-y", metrics.padding_y),
        ("border-width", metrics.border),
        ("row-gap", metrics.row_gap),
        ("copy-gap", metrics.copy_gap),
        ("font-size", metrics.font_size),
        ("line-height", metrics.line_height),
        ("icon-offset", metrics.icon_offset_y),
    ] {
        style.set_property(&format!("--alert-{name}"), &format!("{value}px"))?;
    }
    style.set_property("--alert-title-weight", &metrics.title_weight.to_string())?;
    style.set_property(
        "--alert-description-opacity",
        &metrics.description_opacity.to_string(),
    )?;
    for (scheme, dark) in [("light", false), ("dark", true)] {
        let colors = mikui_style::alert::alert(variant, dark, palette);
        let description_property = format!("--alert-{scheme}-description-color");
        if let Some(color) = colors.description_color {
            recipe::set_color(&style, &description_property, color, dark)?;
        } else {
            style.set_property(&description_property, "currentColor")?;
        }
        for (name, color) in [
            ("background", colors.fill),
            ("foreground", colors.text),
            ("border", colors.stroke),
        ] {
            recipe::set_color(&style, &format!("--alert-{scheme}-{name}"), color, dark)?;
        }
    }

    if node.children.is_empty() {
        let title_el = document.create_element("div")?;
        title_el.set_class_name("alert-title");
        title_el.set_text_content(props.get("title").and_then(|v| v.as_str()));
        el.append_child(&title_el)?;
        if let Some(description) = props
            .get("description")
            .and_then(|v| v.as_str())
            .filter(|text| !text.is_empty())
        {
            let description_el = document.create_element("div")?;
            description_el.set_class_name("alert-description");
            description_el.set_text_content(Some(description));
            el.append_child(&description_el)?;
        }
    }

    Ok(el)
}

// Animate only the arc, leaving the node's own transform and accessible
// name stable. The common ARIA pass supplies role and label from the tree.
fn render_spinner(node: &mikui_runtime::Node, document: &Document) -> Result<Element, JsValue> {
    spinner_element(
        document,
        node.class.raw(),
        mikui_core::components::Spinner::SIZE,
    )
}

fn spinner_element(document: &Document, class: &str, size: f32) -> Result<Element, JsValue> {
    use mikui_core::components::Spinner;
    const SVG: &str = "http://www.w3.org/2000/svg";
    let icon = document.create_element_ns(Some(SVG), "svg")?;
    icon.set_attribute("class", format!("mikui-spinner {class}").trim_end())?;
    icon.set_attribute("focusable", "false")?;
    icon.set_attribute("viewBox", "0 0 24 24")?;
    for dimension in ["width", "height"] {
        icon.set_attribute(dimension, &size.to_string())?;
    }
    let arc = document.create_element_ns(Some(SVG), "path")?;
    arc.set_attribute("d", "M21 12a9 9 0 1 1-6.219-8.56")?;
    arc.set_attribute("fill", "none")?;
    arc.set_attribute("stroke", "currentColor")?;
    arc.set_attribute("stroke-width", "2")?;
    arc.set_attribute("stroke-linecap", "round")?;
    arc.set_attribute(
        "style",
        &format!(
            "animation-duration: {}ms",
            Spinner::animation().duration.as_millis()
        ),
    )?;
    icon.append_child(&arc)?;
    Ok(icon)
}

/// Render a `"skeleton"` `NodeKind::Custom` node (#582) as a `<div>`
/// carrying the `skeleton` class. Fill, corners and pulse are the generated
/// rules of `styles.css`.
fn render_skeleton(
    node: &mikui_runtime::Node,
    props: &serde_json::Value,
    document: &Document,
) -> Result<Element, JsValue> {
    let mut class = "skeleton".to_string();
    if !node.class.raw().is_empty() {
        class.push(' ');
        class.push_str(node.class.raw());
    }

    let el = document.create_element("div")?;
    el.set_class_name(&class);

    let mut style = String::new();
    if let Some(width) = props.get("width").and_then(|v| v.as_f64()) {
        style.push_str(&format!("width: {width}px; "));
    }
    if let Some(height) = props.get("height").and_then(|v| v.as_f64()) {
        style.push_str(&format!("height: {height}px; "));
    }
    if !style.is_empty() {
        el.set_attribute("style", style.trim())?;
    }

    Ok(el)
}

/// Render a `"breadcrumb"` `NodeKind::Custom` node (#582) as a `<nav
/// aria-label="breadcrumb">` wrapping an `<ol>` of items, the last one
/// `aria-current="page"` (not a link) — mirrors shadcn's `breadcrumb.tsx`.
fn render_breadcrumb(
    node: &mikui_runtime::Node,
    props: &serde_json::Value,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let items: Vec<String> = props
        .get("items")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let current_index = props
        .get("current_index")
        .and_then(|v| v.as_u64())
        .map(|v| v as usize)
        .unwrap_or_else(|| items.len().saturating_sub(1));
    let item_actions: Vec<Option<mikui_runtime::ActionId>> = props
        .get("item_actions")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    let mut class = "breadcrumb".to_string();
    if !node.class.raw().is_empty() {
        class.push(' ');
        class.push_str(node.class.raw());
    }

    let nav = document.create_element("nav")?;
    nav.set_class_name(&class);
    nav.set_attribute("aria-label", "breadcrumb")?;

    let list = document.create_element("ol")?;
    list.set_class_name("breadcrumb-list");

    for (index, item) in items.iter().enumerate() {
        let li = document.create_element("li")?;
        li.set_class_name("breadcrumb-item");
        if index == current_index {
            let span = document.create_element("span")?;
            span.set_class_name("breadcrumb-page");
            span.set_attribute("aria-current", "page")?;
            span.set_text_content(Some(item));
            li.append_child(&span)?;
        } else {
            let link = document
                .create_element("a")?
                .dyn_into::<web_sys::HtmlAnchorElement>()?;
            link.set_class_name("breadcrumb-link");
            link.set_text_content(Some(item));
            // #582 review follow-up: an `<a>` with no `href` at all is
            // not in the page's Tab order (it's just styled text that
            // happens to have an `onclick`) — `href="#"` makes it a real,
            // keyboard-reachable link, same as any other in-page anchor;
            // `preventDefault` stops the browser from actually following
            // it (scrolling to the top / pushing a `#` history entry),
            // since the real navigation this item performs is firing its
            // own `ActionId`, not following a URL.
            link.set_href("#");
            if let Some(action_id) = item_actions.get(index).copied().flatten() {
                let action_idx = action_id.index();
                let action_gen = action_id.generation();
                let owner = Rc::clone(owner);
                let onclick = Closure::wrap(Box::new(move |event: web_sys::Event| {
                    event.prevent_default();
                    fire_action(&owner, action_idx, action_gen);
                }) as Box<dyn FnMut(_)>);
                link.set_onclick(Some(onclick.as_ref().unchecked_ref()));
                windowed::keep_listener(onclick);
            }
            li.append_child(&link)?;
        }
        list.append_child(&li)?;

        if index + 1 < items.len() {
            let separator = document.create_element("li")?;
            separator.set_class_name("breadcrumb-separator");
            separator.set_attribute("aria-hidden", "true")?;
            separator.set_text_content(Some("/"));
            list.append_child(&separator)?;
        }
    }

    nav.append_child(&list)?;
    Ok(nav)
}

/// Render a `"separator"` `NodeKind::Custom` node (#581) as a
/// `<div class="separator separator-{orientation}">` carrying `role`/
/// `aria-orientation` directly — the chrome (a 1px `border-top`/
/// `border-left` line) is an application-level CSS concern, same posture
/// `render_badge`'s own doc takes for `.badge-{variant}`.
///
/// `decorative` (Radix's own default: `true`) maps to `role="none"` —
/// ARIA's own way to say "present but carries no semantic information" —
/// rather than `role="separator"`, which is reserved for a divider that is
/// itself the only cue marking a genuine thematic break.
fn render_separator(
    node: &mikui_runtime::Node,
    props: &serde_json::Value,
    document: &Document,
) -> Result<Element, JsValue> {
    let orientation = props
        .get("orientation")
        .and_then(|v| v.as_str())
        .unwrap_or("horizontal");
    let decorative = props
        .get("decorative")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let orientation_class = if orientation == "vertical" {
        "separator-vertical"
    } else {
        "separator-horizontal"
    };
    let mut class = format!("separator {orientation_class}");
    if !node.class.raw().is_empty() {
        class.push(' ');
        class.push_str(node.class.raw());
    }

    let el = document.create_element("div")?;
    el.set_class_name(&class);
    el.set_attribute("role", if decorative { "none" } else { "separator" })?;
    if !decorative {
        el.set_attribute("aria-orientation", orientation)?;
    }
    Ok(el)
}

/// Render a `"toggle"` `NodeKind::Custom` node (#580) as a real
/// `<input type="checkbox" role="switch" class="switch">`, which the generated
/// rules of the stylesheet draw. With a label text it sits in a
/// `<label class="toggle">` that carries the node's class; without one it is
/// the node's element, so that a clickable card, itself a label, can hold it.
///
/// Unlike every other backend's activation path (console Space/Enter,
/// `mikui-graphics`'s click dispatch), this one leans on the *browser's own*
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
    let text = |key: &str| props[key].as_str().filter(|value| !value.is_empty());
    let label = text("label");

    let input = document
        .create_element("input")?
        .dyn_into::<web_sys::HtmlInputElement>()?;
    input.set_type("checkbox");
    // Semantically a switch, not a plain checkbox.
    input.set_attribute("role", "switch")?;
    let class = match label {
        None if !node.class.raw().is_empty() => format!("switch {}", node.class.raw()),
        _ => "switch".to_string(),
    };
    input.set_class_name(&class);
    let size = if props["size"] == "sm" {
        "sm"
    } else {
        "default"
    };
    input.set_attribute("data-size", size)?;
    if props["invalid"] == true {
        input.set_attribute("aria-invalid", "true")?;
    }
    if let Some(id) = text("id") {
        input.set_id(id);
    }
    // In a Field the caption names it, as in the tree's own semantics, and an
    // `aria-label` would win over that.
    if let (None, Some(name)) = (text("name"), text("aria_label")) {
        input.set_attribute("aria-label", name)?;
    }
    input.set_checked(props["checked"] == true);
    input.set_disabled(props["disabled"] == true);

    // Same "no handler installed on a disabled control" choice
    // `render_button` makes — native `disabled` already suppresses the
    // click/change event entirely.
    if !input.disabled() {
        let owner = Rc::clone(owner);
        let node_index = id.index();
        let node_generation = id.generation();
        let onchange = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            sync_toggle(&owner, node_index, node_generation);
        }) as Box<dyn FnMut(_)>);
        input.set_onchange(Some(onchange.as_ref().unchecked_ref()));
        windowed::keep_listener(onchange);
    }

    let Some(label) = label else {
        return Ok(input.into());
    };
    let wrapper = document.create_element("label")?;
    let class = if node.class.raw().is_empty() {
        "toggle".to_string()
    } else {
        format!("toggle {}", node.class.raw())
    };
    wrapper.set_class_name(&class);
    wrapper.append_child(&input)?;
    let text = document.create_element("span")?;
    text.set_class_name("toggle-label");
    text.set_text_content(Some(label));
    wrapper.append_child(&text)?;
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

/// Render a `"checkbox"` `NodeKind::Custom` node (#581) as a real
/// `<input type="checkbox">` with no wrapper `<label>` — unlike
/// [`render_toggle`], a checkbox is normally paired with a *separate*
/// [`mikui_core::components::Label`] rather than carrying its own inline
/// label text (see [`mikui_core::components::Checkbox`]'s own doc).
///
/// Leans on the browser's own native checkbox click-to-flip semantics,
/// same choice [`render_toggle`] makes, with one addition: the native
/// `indeterminate` property has no HTML *attribute* form (it only exists
/// as a DOM property, unlike `checked`), so it is set imperatively via
/// `set_indeterminate` right after construction. The `onchange` handler
/// still calls [`mikui_core::components::checkbox::activate`] (via
/// [`sync_checkbox`]) so the tree's own `checked`/`indeterminate` props
/// and `on_change` firing go through the same single write-back path
/// every other backend uses.
fn render_checkbox(
    node: &mikui_runtime::Node,
    tree: &AppTree,
    props: &serde_json::Value,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let input = document
        .create_element("input")?
        .dyn_into::<web_sys::HtmlInputElement>()?;
    input.set_type("checkbox");
    let class = if node.class.raw().is_empty() {
        "checkbox".to_string()
    } else {
        format!("checkbox {}", node.class.raw())
    };
    input.set_class_name(&class);
    let [checked, indeterminate, disabled] = checkbox_state(props);
    input.set_checked(checked);
    input.set_indeterminate(indeterminate);
    input.set_disabled(disabled);
    // Pair with a sibling Label::for_id for native label activation and naming.
    if let Some(html_id) = props.get("id").and_then(|v| v.as_str()) {
        input.set_id(html_id);
    }

    if props["invalid"] == true {
        input.set_attribute("aria-invalid", "true")?;
    }
    if props["table_selection"].is_string() {
        let id = node.id;
        input.set_attribute(
            "data-mikui-checkbox-node",
            &format!("{}-{}", id.index(), id.generation()),
        )?;
    }
    let id = node.id;
    if let Some(binding) = crate::live_update::record_checkbox(owner, tree, node, props, &input)? {
        // A retained update can enable an initially disabled checkbox.
        let owner = Rc::clone(owner);
        let target = input.clone();
        let dispatching = std::cell::Cell::new(false);
        let nested_change = std::cell::Cell::new(false);
        let listener = Closure::wrap(Box::new(move |event: web_sys::Event| {
            // Ignore bubbled events from an injected child. An immutable
            // closure lets us handle recursive dispatch before borrowing Rust.
            if event.target() != event.current_target() {
                return;
            }
            if dispatching.replace(true) {
                nested_change.set(true);
                return;
            }
            sync_retained_checkbox(&owner, id, &binding, &target);
            if nested_change.replace(false) {
                // A recursive click may have changed native state even though
                // its event was ignored. Keep the callback's final model state.
                if let Ok(tree) = owner.try_borrow() {
                    if let Some(native) = binding.native_binding(&tree, id, &target) {
                        sync_checkbox_input(&tree, id, &target, &native);
                    }
                }
                nested_change.set(false);
            }
            dispatching.set(false);
        }) as Box<dyn Fn(_)>);
        // Scoped listener disposal removes the JS binding as well as the closure.
        input.add_event_listener_with_callback("change", listener.as_ref().unchecked_ref())?;
        windowed::keep_event_listener(&input, "change", listener);
    } else if !disabled {
        let owner = Rc::clone(owner);
        let target = input.clone();
        let onchange = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            sync_checkbox(&owner, id);
            let tree = owner.borrow();
            // The browser has flipped the input by itself, also when the
            // application decides the value.
            if let Some(NodeKind::Custom { props, .. }) = tree.get(id).map(|node| &node.kind) {
                let [checked, indeterminate, _] = checkbox_state(props);
                target.set_checked(checked);
                target.set_indeterminate(indeterminate);
            }
            sync_table_checkboxes(&tree, id, &target);
        }) as Box<dyn FnMut(_)>);
        input.set_onchange(Some(onchange.as_ref().unchecked_ref()));
        windowed::keep_listener(onchange);
    }

    Ok(input.into())
}

fn checkbox_state(props: &serde_json::Value) -> [bool; 3] {
    crate::live_update::CHECKBOX_STATE
        .map(|key| props.get(key).and_then(|v| v.as_bool()).unwrap_or(false))
}

/// Accessors captured from the newly created input's prototype. Later host
/// overrides remain in the write path, while verification and rollback use
/// the same native state that the browser uses for activation.
pub(crate) struct NativeCheckbox([CheckboxProperty; 3]);

struct CheckboxProperty {
    name: &'static str,
    get: js_sys::Function,
    set: js_sys::Function,
}

impl CheckboxProperty {
    fn read(&self, input: &web_sys::HtmlInputElement) -> Result<bool, JsValue> {
        self.get
            .call0(input)?
            .as_bool()
            .ok_or_else(|| JsValue::from_str("Checkbox property is not boolean"))
    }
}

impl NativeCheckbox {
    pub(crate) fn new(input: &web_sys::HtmlInputElement) -> Result<Self, JsValue> {
        let prototype = js_sys::Reflect::get_prototype_of(input)?;
        let [checked, indeterminate, disabled] = crate::live_update::CHECKBOX_STATE.map(|name| {
            let descriptor =
                js_sys::Reflect::get_own_property_descriptor(&prototype, &name.into())?;
            Ok::<_, JsValue>(CheckboxProperty {
                name,
                get: js_sys::Reflect::get(&descriptor, &"get".into())?.dyn_into()?,
                set: js_sys::Reflect::get(&descriptor, &"set".into())?.dyn_into()?,
            })
        });
        Ok(Self([checked?, indeterminate?, disabled?]))
    }

    pub(crate) fn apply_checkbox_props(
        &self,
        input: &web_sys::HtmlInputElement,
        props: &serde_json::Value,
    ) -> Result<(), JsValue> {
        let [checked, indeterminate, disabled] =
            self.0.each_ref().map(|property| property.read(input));
        let old = [checked?, indeterminate?, disabled?];
        let desired = checkbox_state(props);
        let rejected = |property: &CheckboxProperty| {
            JsValue::from_str(&format!("Checkbox {} write rejected", property.name))
        };
        let result = (|| {
            for ((property, previous), next) in self.0.iter().zip(old).zip(desired) {
                if previous != next
                    && !js_sys::Reflect::set(input, &property.name.into(), &next.into())?
                {
                    return Err(rejected(property));
                }
            }
            // A setter can ignore the write or change a different property.
            for (property, expected) in self.0.iter().zip(desired) {
                if property.read(input)? != expected {
                    return Err(rejected(property));
                }
            }
            Ok(())
        })();
        if result.is_err() {
            self.write_native_state(input, old);
        }
        result
    }

    fn write_native_state(&self, input: &web_sys::HtmlInputElement, state: [bool; 3]) {
        // Disabled can dispatch blur, so apply it before the other properties.
        for (property, value) in self.0.iter().zip(state).rev() {
            if property.read(input) != Ok(value) {
                let _ = property.set.call1(input, &value.into());
            }
        }
    }
}

/// Ordinary renders retain their native change handler and write-back path.
fn sync_checkbox(owner: &Rc<RefCell<AppTree>>, id: NodeId) {
    let action = mikui_core::components::checkbox::activate(&mut owner.borrow_mut(), id);
    let Some(action_id) = action else {
        return;
    };
    let mut ctx = owner.borrow().actions().fire(action_id);
    if ctx.is_dirty() {
        owner.borrow_mut().mark_dirty();
    }
    ctx.drain_emitted();
}

fn sync_table_checkboxes(tree: &AppTree, source: NodeId, input: &web_sys::HtmlInputElement) {
    use mikui_core::components::checkbox::selection_table;
    let Some(table) = selection_table(tree, source) else {
        return;
    };
    let Ok(Some(table_element)) = input.closest("table") else {
        return;
    };
    sync_selection_inputs(tree, table, &table_element);
}

fn sync_selection_inputs(tree: &AppTree, table: NodeId, table_element: &Element) {
    use mikui_core::components::checkbox::selection_table;
    let Ok(inputs) = table_element.query_selector_all("input[data-mikui-checkbox-node]") else {
        return;
    };
    for index in 0..inputs.length() {
        let Some(input) = inputs
            .item(index)
            .and_then(|node| node.dyn_into::<web_sys::HtmlInputElement>().ok())
        else {
            continue;
        };
        let Some(key) = input.get_attribute("data-mikui-checkbox-node") else {
            continue;
        };
        let Some((index, generation)) = key.split_once('-') else {
            continue;
        };
        let (Ok(index), Ok(generation)) = (index.parse(), generation.parse()) else {
            continue;
        };
        let id = NodeId::from_raw(index, generation);
        if selection_table(tree, id) != Some(table) {
            continue;
        }
        let Some(NodeKind::Custom { props, .. }) = tree.get(id).map(|node| &node.kind) else {
            continue;
        };
        input.set_checked(props["checked"] == true);
        input.set_indeterminate(props["indeterminate"] == true);
        if props["table_selection"] == "row" {
            if let Ok(Some(row)) = input.closest("tr") {
                if props["checked"] == true {
                    let _ = row.set_attribute("data-state", "selected");
                } else {
                    let _ = row.remove_attribute("data-state");
                }
            }
        }
    }
}

fn sync_retained_checkbox(
    owner: &Rc<RefCell<AppTree>>,
    id: NodeId,
    binding: &crate::live_update::CheckboxOwner,
    input: &web_sys::HtmlInputElement,
) {
    let action = {
        let Ok(mut tree) = owner.try_borrow_mut() else {
            return;
        };
        let Some(native) = binding.native_binding(&tree, id, input) else {
            return;
        };
        let [_, _, disabled] = &native.0;
        if disabled.read(input) != Ok(false) {
            return;
        }
        let action_id = mikui_core::components::checkbox::activate(&mut tree, id);
        // Native activation has already set these values. Also keep a manual
        // change event coherent with the shared model activation semantics.
        sync_checkbox_input(&tree, id, input, &native);
        sync_table_checkboxes(&tree, id, input);
        action_id.and_then(|id| tree.actions().get(id).cloned())
    };
    let Some(action) = action else {
        return;
    };
    // No tree or registry borrow crosses dispatch. A callback can patch or
    // dispose its mount synchronously.
    let mut ctx = mikui_runtime::RuntimeCtx::default();
    if let Ok(mut handler) = action.try_borrow_mut() {
        handler(&mut ctx);
    }
    if ctx.is_dirty() {
        if let Ok(mut tree) = owner.try_borrow_mut() {
            tree.mark_dirty();
        }
    }
    ctx.drain_emitted();
}

fn sync_checkbox_input(
    tree: &AppTree,
    id: NodeId,
    input: &web_sys::HtmlInputElement,
    native: &NativeCheckbox,
) {
    if let Some(mikui_runtime::Node {
        kind: NodeKind::Custom { props, .. },
        ..
    }) = tree.get(id)
    {
        native.write_native_state(input, checkbox_state(props));
    }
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
        windowed::keep_listener(oninput);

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
        windowed::keep_listener(onkeydown);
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
/// `aria-checked` directly using weak references to the original buttons.
/// The clicked index is already in range, so it matches the value written
/// by `segmented_select::select`.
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
        let button: web_sys::HtmlButtonElement = create_html_element(document, "button")?;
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
        // The forgotten handlers must not keep the buttons or their document alive.
        let option_refs = Rc::new(buttons.iter().map(js_sys::WeakRef::new).collect::<Vec<_>>());
        for (option_index, button) in buttons.iter().enumerate() {
            let owner = Rc::clone(owner);
            let option_refs = Rc::clone(&option_refs);
            let node_index = id.index();
            let node_generation = id.generation();
            let onclick = Closure::wrap(Box::new(move |_event: web_sys::Event| {
                sync_segmented_select(&owner, node_index, node_generation, option_index);
                for (i, sibling) in option_refs.iter().enumerate() {
                    if let Some(sibling) = sibling.deref() {
                        let checked = if i == option_index { "true" } else { "false" };
                        let _ = sibling.set_attribute("aria-checked", checked);
                    }
                }
            }) as Box<dyn FnMut(_)>);
            button.set_onclick(Some(onclick.as_ref().unchecked_ref()));
            windowed::keep_listener(onclick);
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

/// Render a `"radio_group"` `NodeKind::Custom` node (#581) as a group of
/// real `<input type="radio">` elements sharing one generated `name` (so
/// the browser itself enforces "exactly one checked," unlike
/// [`render_segmented_select`]'s hand-rolled `aria-checked` bookkeeping
/// across its own button group — a native radio input already *is* the
/// W3C APG radio-group pattern, so there is no `role="radio"` to fake).
/// Each option is wrapped in its own `<label>` so clicking the option
/// text also selects it, same "lean on a native primitive" choice
/// [`render_toggle`]/[`render_checkbox`] make.
///
/// Review follow-up: the generated `name` used to be keyed only on this
/// node's own tree-local `NodeId` (`index`/`generation`) — two
/// independent `Mikui`/`WebApp` mounts on the same page (each with its
/// own separate `AppTree`) can and do allocate the same `NodeId` for
/// their own first radio group, since node-id allocation is scoped to
/// one tree. The browser's own radio-grouping is purely `name`-based and
/// document-wide, not scoped to either mount's own DOM subtree, so two
/// unrelated groups sharing a generated name collided: checking an
/// option in one mount silently unchecked the other mount's own
/// selection without ever touching its tree. `owner`'s own heap address
/// (`Rc::as_ptr`) is distinct for every currently-mounted `AppTree` —
/// stable for this mount's whole lifetime and never shared with another
/// live mount — so folding it into the name makes it unique per mount,
/// not just per node.
fn render_radio_group(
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
    let selected = props
        .get("selected")
        .and_then(|v| v.as_u64())
        .map(|v| v as usize);
    let disabled = props
        .get("disabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let group = document.create_element("div")?;
    let class = if node.class.raw().is_empty() {
        "radio-group".to_string()
    } else {
        format!("radio-group {}", node.class.raw())
    };
    group.set_class_name(&class);
    group.set_attribute("role", "radiogroup")?;
    if disabled {
        group.set_attribute("aria-disabled", "true")?;
    }

    let mount_id = Rc::as_ptr(owner) as usize;
    let group_name = format!(
        "radio-group-{}-{}-{}",
        mount_id,
        id.index(),
        id.generation()
    );
    for (option_index, option) in options.iter().enumerate() {
        let label = document.create_element("label")?;
        label.set_class_name("radio-group-option");

        let input = document
            .create_element("input")?
            .dyn_into::<web_sys::HtmlInputElement>()?;
        input.set_type("radio");
        input.set_name(&group_name);
        input.set_checked(selected == Some(option_index));
        input.set_disabled(disabled);

        if !disabled {
            let owner = Rc::clone(owner);
            let node_index = id.index();
            let node_generation = id.generation();
            let onchange = Closure::wrap(Box::new(move |_event: web_sys::Event| {
                sync_radio_group(&owner, node_index, node_generation, option_index);
            }) as Box<dyn FnMut(_)>);
            input.set_onchange(Some(onchange.as_ref().unchecked_ref()));
            windowed::keep_listener(onchange);
        }

        label.append_child(&input)?;
        let text = document.create_element("span")?;
        text.set_text_content(Some(option));
        label.append_child(&text)?;
        group.append_child(&label)?;
    }

    Ok(group)
}

/// Drive `mikui_core::components::radio_group::select` for the
/// `"radio_group"` node at `(index, generation)` in `owner`, then fire
/// whichever action it returns — the `onchange` half of
/// [`render_radio_group`]'s write-back, mirroring [`sync_segmented_select`].
/// Unlike that function, there is no sibling `aria-checked` bookkeeping to
/// do here — the native radio inputs' own `checked` state already updated
/// before this handler ran.
fn sync_radio_group(
    owner: &Rc<RefCell<AppTree>>,
    index: u32,
    generation: u32,
    option_index: usize,
) {
    let id = NodeId::from_raw(index, generation);
    let action =
        mikui_core::components::radio_group::select(&mut owner.borrow_mut(), id, option_index);
    let Some(action_id) = action else {
        return;
    };
    let mut ctx = owner.borrow().actions().fire(action_id);
    if ctx.is_dirty() {
        owner.borrow_mut().mark_dirty();
    }
    ctx.drain_emitted();
}

/// Render a `"tabs"` `NodeKind::Custom` node (#581) as a row of real
/// `<button role="tab">` triggers (`role="tablist"` on the row itself) —
/// same "lean on a native primitive where real ARIA semantics exist,
/// hand-roll the rest" choice [`render_segmented_select`] makes, since
/// there is no native HTML tab-strip element to delegate to.
///
/// The panels this bar switches between are **not** this element's
/// children — see [`mikui_core::components::Tabs`]'s own doc for why
/// `Tabs` lowers to a wrapper `View` containing this bar as one child and
/// one panel `View` per tab as its siblings, not a single node owning
/// them directly. That means this function cannot capture the panel
/// elements at construction time (the wrapper's own children loop that
/// calls this function for the bar hasn't built the panel siblings yet
/// when it does — they come later in the same loop). [`apply_tabs_
/// selection`] below resolves them fresh from the live DOM instead, every
/// time a trigger fires, by walking from this bar's own `group` element
/// (captured directly, not re-derived from the event) up to its parent
/// (the wrapper) and reading that parent's later children. This is
/// `mikui-web`'s one genuinely new wiring requirement for #581 — every
/// other backend keeps its own "toggle panel visibility" logic entirely
/// inside `mikui_core::components::tabs::activate_with`'s single write
/// path — because there is still no general tree-dirty-triggers-a-full-
/// DOM-rerender mechanism in this crate for *any* interactive node
/// (`high_level::Mikui::run`'s own doc: "full re-render is a Sprint 5+
/// follow-up"), so every write-back here, like every other one in this
/// file, must patch its own already-rendered DOM by hand.
fn render_tabs(
    node: &mikui_runtime::Node,
    id: NodeId,
    props: &serde_json::Value,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let labels: Vec<String> = props
        .get("labels")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let selected = props.get("selected").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let disabled = props
        .get("disabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let group = document.create_element("div")?;
    let class = if node.class.raw().is_empty() {
        "tabs-list".to_string()
    } else {
        format!("tabs-list {}", node.class.raw())
    };
    group.set_class_name(&class);
    group.set_attribute("role", "tablist")?;

    // #581 review round 6: "DOM Tabs expose `tab`/`tablist` roles, but
    // their panels are plain `div`s with no accessible relationship to
    // the triggers." Each trigger/panel pair gets a stable, unique `id`
    // pair derived from this `"tabs"` node's own `NodeId` plus its tab
    // index — set here on the trigger (`id` + `aria-controls`), and read
    // back from the trigger by [`wire_tabs_panel_aria`] once the panel
    // siblings exist to apply the matching half (`id` + `role="tabpanel"`
    // + `aria-labelledby`) — see that function's own doc for why it has
    // to run as a separate, later pass.
    //
    // Review round 7: a `NodeId` alone is only unique *within* one
    // mounted `AppTree` — two independent `Mikui`/`WebApp` mounts on the
    // same page can and do allocate the same `(index, generation)` for
    // their own first `Tabs`, exactly the same collision
    // `render_radio_group`'s own `mount_id` fix already documents for
    // `name`. A second mount's `aria-controls`/`aria-labelledby` would
    // then resolve into the *first* mount's DOM subtree. Folding in
    // `owner`'s own heap address, stable for this mount's whole lifetime
    // and never shared with another live mount, makes the id unique per
    // mount, not just per node — see [`tabs_trigger_id`]'s own doc.
    let mount_id = Rc::as_ptr(owner) as usize;
    let node_index = id.index();
    let node_generation = id.generation();

    let mut buttons = Vec::with_capacity(labels.len());
    for (tab_index, label) in labels.iter().enumerate() {
        let button = document
            .create_element("button")?
            .dyn_into::<web_sys::HtmlButtonElement>()?;
        button.set_type("button");
        button.set_class_name(tabs_trigger_class(tab_index == selected));
        button.set_text_content(Some(label));
        button.set_attribute("role", "tab")?;
        button.set_attribute(
            "aria-selected",
            if tab_index == selected {
                "true"
            } else {
                "false"
            },
        )?;
        button.set_id(&tabs_trigger_id(
            mount_id,
            node_index,
            node_generation,
            tab_index,
        ));
        button.set_attribute(
            "aria-controls",
            &tabs_panel_id(mount_id, node_index, node_generation, tab_index),
        )?;
        // Review follow-up: roving `tabindex` (W3C APG "Tabs" pattern)
        // — only the active trigger is reachable via a plain Tab
        // keystroke (`"0"`); every other trigger is `"-1"`, still
        // focusable programmatically (`onkeydown`'s own `.focus()` call
        // below relies on that) but skipped by the browser's normal tab
        // sequence. Without this, every trigger stayed in the Tab
        // sequence, so tabbing from a selected A onto B and pressing
        // Right re-selected B (B was never actually focused by Tab in
        // the first place) instead of advancing to C.
        button.set_attribute("tabindex", if tab_index == selected { "0" } else { "-1" })?;
        button.set_disabled(disabled);
        group.append_child(&button)?;
        buttons.push(button);
    }

    if !disabled {
        let buttons = Rc::new(buttons);
        for (tab_index, button) in buttons.iter().enumerate() {
            let owner_click = Rc::clone(owner);
            let buttons_click = Rc::clone(&buttons);
            let group_click = group.clone();
            let onclick = Closure::wrap(Box::new(move |_event: web_sys::Event| {
                let new_selected = sync_tabs(
                    &owner_click,
                    node_index,
                    node_generation,
                    TabsAction::Select(tab_index),
                );
                apply_tabs_selection(&group_click, &buttons_click, new_selected);
            }) as Box<dyn FnMut(_)>);
            button.set_onclick(Some(onclick.as_ref().unchecked_ref()));
            windowed::keep_listener(onclick);

            let owner_key = Rc::clone(owner);
            let buttons_key = Rc::clone(&buttons);
            let group_key = group.clone();
            let onkeydown = Closure::wrap(Box::new(move |event: web_sys::KeyboardEvent| {
                let action = match event.key().as_str() {
                    "ArrowRight" | "ArrowDown" => TabsAction::Next,
                    "ArrowLeft" | "ArrowUp" => TabsAction::Previous,
                    "Home" => TabsAction::First,
                    "End" => TabsAction::Last,
                    _ => return,
                };
                event.prevent_default();
                let new_selected = sync_tabs(&owner_key, node_index, node_generation, action);
                apply_tabs_selection(&group_key, &buttons_key, new_selected);
                // #581: Radix/shadcn Tabs defaults to "automatic"
                // activation — moving focus with an arrow key both
                // selects *and* moves the real DOM focus onto the newly
                // active trigger, matching the W3C APG "Tabs" pattern
                // (unlike `render_slider`'s keydown, which keeps focus on
                // the control the user is already on).
                if let Some(next_button) = buttons_key.get(new_selected) {
                    let _ = next_button.focus();
                }
            }) as Box<dyn FnMut(_)>);
            button.set_onkeydown(Some(onkeydown.as_ref().unchecked_ref()));
            windowed::keep_listener(onkeydown);
        }
    }

    Ok(group)
}

fn tabs_trigger_class(active: bool) -> &'static str {
    if active {
        "tabs-trigger tabs-trigger-active"
    } else {
        "tabs-trigger"
    }
}

/// Stable DOM `id` for a `"tabs"` node's trigger at `tab_index` (#581
/// review round 6; mount-scoped in round 7) — derived from `mount_id`
/// (the owning `AppTree`'s own heap address, [`render_radio_group`]'s
/// own `mount_id` fix) plus the node's own `(index, generation)`, the
/// same scoping [`sync_tabs`]'s own `node_index`/`node_generation`
/// parameters already use. Unique across every `Tabs` instance in every
/// currently-mounted tree on the page, not just within one tree — round
/// 6 originally scoped this to `(index, generation)` alone, which two
/// independent mounts can and do collide on for their own first `Tabs`.
/// [`render_tabs`] sets this directly; it's also embedded (indirectly,
/// via [`tabs_panel_id`]) in that same trigger's own `aria-controls`,
/// read back from the live DOM by [`wire_tabs_panel_aria`].
fn tabs_trigger_id(
    mount_id: usize,
    node_index: u32,
    node_generation: u32,
    tab_index: usize,
) -> String {
    format!("mikui-tabs-{mount_id}-{node_index}-{node_generation}-trigger-{tab_index}")
}

/// Stable DOM `id` for a `"tabs"` node's panel at `tab_index` (#581
/// review round 6; mount-scoped in round 7) — see [`tabs_trigger_id`]'s
/// own doc for the scoping this mirrors.
fn tabs_panel_id(
    mount_id: usize,
    node_index: u32,
    node_generation: u32,
    tab_index: usize,
) -> String {
    format!("mikui-tabs-{mount_id}-{node_index}-{node_generation}-panel-{tab_index}")
}

const TABS_PANEL_SELECTOR: &str = "[data-mikui-tabpanel]";

thread_local! {
    static TABS_KEYDOWN: Closure<dyn FnMut(web_sys::KeyboardEvent)> =
        Closure::new(|event: web_sys::KeyboardEvent| {
            if event.key() != "Tab" {
                return;
            }
            // Query the live document on both Tab and Shift+Tab. The listener
            // holds no references to mounted trees or to removed panels.
            let Some(document) = event.current_target().and_then(|target| target.dyn_into::<Document>().ok()) else {
                return;
            };
            let (Some(window), Ok(panels)) = (
                document.default_view(),
                document.query_selector_all(TABS_PANEL_SELECTOR),
            ) else {
                return;
            };
            reconcile_tabpanels(&window, &panels);
        });
}

/// Applies `role="tabpanel"` + `id` + `aria-labelledby` to every panel
/// sibling of a `"tabs"` bar just mounted inside `wrapper` (#581 review
/// round 6: "DOM Tabs expose `tab`/`tablist` roles, but their panels are
/// plain `div`s with no accessible relationship to the triggers"). Must
/// run as a pass *separate* from [`render_tabs`] itself, after `wrapper`'s
/// full child list exists — [`render_tabs`]'s own doc explains why: the
/// generic [`render_node`] loop that calls it for the bar hasn't built
/// the panel siblings yet when it does. Reads each panel's matching
/// trigger id straight back off the already-rendered `<button>` (via its
/// `aria-controls`, which [`render_tabs`] already set to exactly this
/// panel's own id) instead of recomputing `(node_index, node_generation)`
/// here — `wrapper`'s caller has no NodeId of its own for the "tabs" node
/// to recompute from at this point, only the live DOM.
///
/// No-op (not even a DOM query) unless `wrapper`'s first child is a real
/// `"tabs"` bar (`role="tablist"`) — every other `View` this same generic
/// caller mounts stays untouched.
fn wire_tabs_panel_aria(wrapper: &Element) {
    let children = wrapper.children();
    let Some(group) = children.item(0) else {
        return;
    };
    if group.get_attribute("role").as_deref() != Some("tablist") {
        return;
    }
    let triggers = group.children();
    for panel_index in 1..children.length() {
        let Some(panel) = children.item(panel_index) else {
            continue;
        };
        let tab_index = panel_index - 1;
        let Some(trigger) = triggers.item(tab_index) else {
            continue;
        };
        let Some(panel_id) = trigger.get_attribute("aria-controls") else {
            continue;
        };
        let _ = panel.set_attribute("role", "tabpanel");
        let _ = panel.set_attribute("data-mikui-tabpanel", "");
        let _ = panel.set_attribute("id", &panel_id);
        if let Some(trigger_id) = trigger.get_attribute("id") {
            let _ = panel.set_attribute("aria-labelledby", &trigger_id);
        }
        // #581 review round 7: "Pressing Tab from a DOM tab trigger
        // skips panels whose content is plain text." A `role="tabpanel"`
        // this function just applied is still invisible to sequential
        // Tab navigation unless *something* inside it (or the panel
        // itself) is in the tab order — a panel whose content is e.g. a
        // bare `Text` (no button/field/link of its own) left a keyboard
        // user with no way to ever read it after landing on its trigger.
        // W3C APG's own "Tabs" pattern: give the tabpanel itself
        // `tabindex="0"` whenever it has no focusable content of its
        // own. A panel that *does* contain a focusable control (a
        // `TextField`, `Button`, etc.) is left alone — that control is
        // already the panel's own Tab stop.
        if !panel_has_focusable_content(&panel) {
            let _ = panel.set_attribute("tabindex", "0");
        }
    }
}

/// The candidate selector [`panel_has_focusable_content`] and
/// [`panel_has_focusable_content_after_mount`] both query against — one
/// shared `const` so neither can drift from the other's idea of what
/// counts as a real focusable candidate (#581 review round 11
/// adversarial self-review: an earlier draft of the post-mount version
/// duplicated this string by hand).
///
/// Mirrors the standard native-focusable-element list (anchors with an
/// `href`, un-disabled form controls) plus anything this crate itself
/// ever puts a non-negative `tabindex` on (e.g. a `Tabs` bar's own
/// active trigger, nested inside a panel) — the bare `[tabindex]:not
/// ([tabindex="-1"])` arm alone would also match `tabindex="0"`, so
/// it's written as `:not` rather than `[tabindex="0"]` to still catch
/// any explicit non-`-1`, non-`0` value.
///
/// Round 11 adversarial self-review: every other arm now *also*
/// excludes `[tabindex="-1"]`, not just the bare-`[tabindex]` one — a
/// `Button` with no `on_press` handler (`mikui_runtime::access_
/// semantics`'s own `focusable: !button.disabled && button.on_press.
/// is_some()`) is `focusable: false`, so `apply_aria_attributes` gives
/// its real `<button>` element `tabindex="-1"` on purpose: it has
/// nothing a Press action could ever fire, so it's correctly removed
/// from the Tab sequence. A plain `button:not([disabled])` arm doesn't
/// know that — it matches *any* enabled `<button>` regardless of its
/// own `tabindex`, so a panel whose only candidate is one of these
/// intentionally-inert buttons was wrongly read as "already has a real
/// Tab stop," leaving the panel at its `"-1"` baseline with nothing
/// inside it the user could ever actually reach — the exact same
/// "focusability check misses a real reachability signal" class as
/// this round's own two named findings, just triggered by an
/// intentionally non-interactive control instead of CSS.
///
/// The disabled check also applies to controls with an explicit tabindex,
/// such as the active trigger of a disabled nested Tabs.
const FOCUSABLE_CANDIDATE_SELECTOR: &str = r#":is(a[href], button, input, select, textarea, [tabindex]):not(:disabled):not([tabindex="-1"])"#;

/// Whether `panel` contains at least one element a plain Tab keystroke
/// can actually land on — used by [`wire_tabs_panel_aria`] (#581 review
/// round 7) to decide whether the panel itself needs `tabindex="0"`.
/// See [`FOCUSABLE_CANDIDATE_SELECTOR`]'s own doc for the selector
/// itself and why every arm excludes an explicit `tabindex="-1"`.
///
/// Review round 8: "A panel with visible text and a button inside a
/// hidden View matches `panel_has_focusable_content`, so the panel
/// gets no Tab stop even though the browser skips the hidden button."
/// `query_selector` alone matches by DOM structure, blind to whether a
/// match is actually reachable — a candidate nested inside a `View`
/// carrying the real `hidden` attribute (round 6's own fix, which
/// applies to *any* `View` whose class is exactly `"hidden"`, not just
/// a `Tabs` panel's own) is never really focusable, since the browser
/// drops it (and everything inside it) from the tab order along with
/// the hidden subtree. [`candidate_is_reachable`] walks each match's
/// own ancestor chain back up to (but *not* past) `panel` itself,
/// checking for a `hidden` attribute at each step — deliberately
/// stopping at `panel`'s own boundary rather than checking `panel`
/// too, since an inactive `Tabs` panel is *itself* `hidden` at the
/// point this runs (mount time, before any tab has ever been
/// switched), which would otherwise make every panel but the active
/// one report "nothing focusable" regardless of its real content —
/// moot in practice (an already-`hidden` panel is already out of the
/// tab order wholesale), but wrong on its own terms regardless.
///
/// (Round 11 update: this decision *is* now revisited — not here, but
/// by `apply_tabs_selection`, every time a selection change actually
/// attaches a panel to the live, reachable document; see its own doc.
/// This detached, mount-time pass is still exactly as blind to a
/// `hidden` ancestor's real reachability as it always was, since
/// nothing here can read live CSS at all.)
///
/// Review round 9: "Put visible text in the active panel and its only
/// button inside `View::new().class("hidden flex-col")`. The bundled
/// stylesheet hides the button's ancestor, but
/// `panel_has_focusable_content` only checks for the `hidden` HTML
/// attribute." That attribute itself used to only ever get set for a
/// class string that was *exactly* `"hidden"` — a compound class like
/// `"hidden flex-col"` matches the bundled stylesheet's `:where(.hidden)
/// { display: none }` rule (CSS class selectors match by *token
/// membership*, not exact string equality) but never got the real
/// attribute at all, leaving nothing for [`candidate_is_reachable`] to
/// see. Fixed at the root — `render_node` sets the attribute whenever
/// `"hidden"` is *any* one of the class's whitespace-separated tokens
/// ([`class_has_token`]), matching the CSS selector's own semantics —
/// rather than trying to read the resolved `getComputedStyle` here: this
/// whole subtree is still detached from the live document at the point
/// this runs (every `render_node`/`render_tree` call builds bottom-up
/// before the caller ever attaches the result), so a computed style
/// read here would not reliably see any author CSS rule matched against
/// it regardless of whether the attribute fix existed.
///
/// Review round 10: "DOM Tabs can skip a panel that contains visible
/// text and a `Button::new("More").class("hidden")` as its only
/// control... only `View` nodes receive the `hidden` HTML attribute."
/// Round 9's own fix lived *inside* `render_node`'s `NodeKind::View`
/// arm, so a hidden `Button` (or any other node kind) still got no real
/// attribute — the review's exact repro. `render_node` now applies the
/// same [`class_has_token`] check once, uniformly, after its whole
/// `NodeKind` match, independent of which kind produced the element.
fn panel_has_focusable_content(panel: &Element) -> bool {
    let Ok(matches) = panel.query_selector_all(FOCUSABLE_CANDIDATE_SELECTOR) else {
        return false;
    };
    (0..matches.length()).any(|i| {
        matches
            .item(i)
            .and_then(|node| node.dyn_into::<Element>().ok())
            .is_some_and(|candidate| candidate_is_reachable(&candidate, panel))
    })
}

/// Walks from `candidate` up to (but not past) `boundary`, returning
/// `false` the moment any element strictly between them — `candidate`
/// itself included, `boundary` itself excluded — carries the real
/// `hidden` attribute. See [`panel_has_focusable_content`]'s own doc
/// for why the walk stops *at* `boundary` rather than checking it too.
fn candidate_is_reachable(candidate: &Element, boundary: &Element) -> bool {
    let mut current = candidate.clone();
    loop {
        if current.is_same_node(Some(boundary.as_ref())) {
            return true;
        }
        if current.has_attribute("hidden") {
            return false;
        }
        let Some(parent) = current.parent_element() else {
            // Walked off the top without ever reaching `boundary` --
            // `candidate` wasn't actually inside it after all (should
            // not happen for a `query_selector_all` match, but there's
            // nothing left to check either way).
            return true;
        };
        current = parent;
    }
}

/// Whether `token` is one of `class`'s whitespace-separated tokens —
/// the same membership test a CSS class selector (`.hidden`) itself
/// uses, unlike a plain string-equality check against the whole class
/// attribute (round 9 review: `render_node`'s own `NodeKind::View`
/// arm used to compare the whole string, missing a compound class like
/// `"hidden flex-col"` entirely).
pub(crate) fn class_has_token(class: &str, token: &str) -> bool {
    class.split_whitespace().any(|t| t == token)
}

/// #581 review round 11: "A panel with visible text and a button
/// hidden by a host `display: none` rule has no reachable descendant,
/// but `candidate_is_reachable` checks only the HTML `hidden`
/// attribute... The focusability check needs to account for visibility
/// after mount." `panel_has_focusable_content`'s own doc already
/// explains why a `getComputedStyle` read can't run reliably during
/// `render_tree`'s detached build — the whole subtree isn't attached to
/// the live document yet, so no author CSS (bundled *or* a host's own)
/// resolves against it there. `wire_tabs_panel_aria`'s attribute-only
/// check stays exactly as it was for that reason; this is a *second*,
/// post-mount pass over the identical decision, run once real CSS can
/// finally answer it — a host's own arbitrary class (one this crate has
/// never heard of, so `class_has_token`'s bundled-`"hidden"`-only
/// convention can never catch it) hiding a candidate leaves no trace in
/// the DOM at all for an attribute-based check to see, no matter how
/// it's written.
///
/// Called once, by [`crate::high_level::Mikui::run`], right after the
/// whole tree is actually appended to the live document — the one point
/// `getComputedStyle` is guaranteed to resolve every author rule
/// correctly. Mirrors `wire_tabs_panel_aria`'s own
/// `if !panel_has_focusable_content(&panel) { set tabindex="0" }` shape,
/// but *two-way* (via `reconcile_tabpanel_tabindex`) rather than
/// "only ever add" — the detached pass can also be too *strict*, not
/// just too lenient: a `View::new().class("hidden sm:block")` wrapping
/// a real `Button` gets the real `hidden` attribute (`class_has_token`
/// matches "hidden" regardless of the compound class), which
/// `candidate_is_reachable`'s detached, attribute-only walk treats as
/// unreachable — even though author CSS can and does override the UA's
/// own `[hidden] { display: none }` default (that's the entire point of
/// a breakpoint-conditional `sm:block` token) once a real stylesheet is
/// actually in play, which only happens once this is attached. Setting
/// only `"0"` here, as an earlier draft of this fix did, would leave a
/// double Tab stop behind in exactly that case (a real button stop,
/// plus a redundant panel-level one) for as long as the panel stays
/// active without ever being switched away from and back — unlike
/// `apply_tabs_selection`'s own identical reconcile call, this one does
/// run for the initially active panel, so there would be no later
/// correction to rely on either.
///
/// Deliberately does not skip an *inactive* panel either (one still
/// carrying round 6's own real `hidden` attribute at mount) — review-
/// advised fix: an inactive panel does get `apply_tabs_selection`'s own
/// identical reconcile call eventually, but only once the user actually
/// switches to it; skipping it here in the meantime would leave the
/// stale, detached-pass decision in place until then, reintroducing
/// this exact review finding for however long that is.
pub fn recheck_tabs_panel_focusability_after_mount(wrapper: &Element) {
    let window = crate::utils::window();
    let Ok(panels) = wrapper.query_selector_all("[role=\"tabpanel\"]") else {
        return;
    };
    reconcile_tabpanels(&window, &panels);
}

fn reconcile_tabpanels(window: &web_sys::Window, panels: &web_sys::NodeList) {
    // Settle nested panels first so an enclosing panel sees their current
    // fallback tab stops.
    for i in (0..panels.length()).rev() {
        let Some(panel) = panels
            .item(i)
            .and_then(|node| node.dyn_into::<Element>().ok())
        else {
            continue;
        };
        reconcile_tabpanel_tabindex(window, &panel);
    }
}

/// Sets `panel`'s own `tabindex` from its *live* focusable content —
/// `"-1"` (the same baseline [`apply_aria_attributes`]'s generic `View`
/// semantics give every node) once something inside is really
/// reachable, `"0"` (a real Tab stop of its own) once nothing is.
/// Shared, two-way counterpart to [`wire_tabs_panel_aria`]'s own
/// one-way, detached, mount-time decision — called both by
/// [`recheck_tabs_panel_focusability_after_mount`] (every panel, right
/// after the whole tree attaches) and by [`apply_tabs_selection`] (the
/// one panel a real selection change just attached/un-hid), so neither
/// site can drift from the other's idea of what "reachable" means.
fn reconcile_tabpanel_tabindex(window: &web_sys::Window, panel: &Element) {
    let tabindex = if panel_has_focusable_content_after_mount(window, panel) {
        "-1"
    } else {
        "0"
    };
    if panel.get_attribute("tabindex").as_deref() != Some(tabindex) {
        let _ = panel.set_attribute("tabindex", tabindex);
    }
}

/// Post-mount counterpart to [`panel_has_focusable_content`] (#581
/// review round 11) — identical candidate selector,
/// [`candidate_is_reachable_after_mount`]'s real `getComputedStyle`
/// walk in place of the detached pass's attribute-only one.
fn panel_has_focusable_content_after_mount(window: &web_sys::Window, panel: &Element) -> bool {
    let Ok(matches) = panel.query_selector_all(FOCUSABLE_CANDIDATE_SELECTOR) else {
        return false;
    };
    (0..matches.length()).any(|i| {
        matches
            .item(i)
            .and_then(|node| node.dyn_into::<Element>().ok())
            .is_some_and(|candidate| candidate_is_reachable_after_mount(window, &candidate, panel))
    })
}

/// Check the candidate's computed visibility so descendants can override
/// inherited visibility. When `content-visibility: hidden` applies to an
/// ancestor's box, it skips the contents while the ancestor can still receive focus.
/// Boxless and non-atomic inline wrappers cannot skip their contents.
fn candidate_is_reachable_after_mount(
    window: &web_sys::Window,
    candidate: &Element,
    boundary: &Element,
) -> bool {
    let mut current = candidate.clone();
    loop {
        let is_boundary = current.is_same_node(Some(boundary.as_ref()));
        if let Ok(Some(style)) = window.get_computed_style(&current) {
            let display = style.get_property_value("display").ok();
            // Measure the panel's contents even when the inactive panel has display: none.
            if !is_boundary && display.as_deref() == Some("none") {
                return false;
            }
            if current.is_same_node(Some(candidate.as_ref())) {
                if matches!(
                    style.get_property_value("visibility").as_deref(),
                    Ok("hidden" | "collapse")
                ) {
                    return false;
                }
            } else if !matches!(display.as_deref(), Some("contents" | "inline"))
                && style
                    .get_property_value("content-visibility")
                    .is_ok_and(|value| value == "hidden")
            {
                return false;
            }
        }
        if is_boundary {
            return true;
        }
        let Some(parent) = current.parent_element() else {
            return true;
        };
        current = parent;
    }
}

/// What a `Tabs` trigger's `onclick`/`onkeydown` handler asks
/// [`sync_tabs`] to do — one `mikui_core::components::tabs` entry point
/// per variant.
enum TabsAction {
    Select(usize),
    Next,
    Previous,
    First,
    Last,
}

/// Drive the matching `mikui_core::components::tabs` entry point for the
/// `"tabs"` node at `(index, generation)` in `owner`, fire whichever
/// action it returns, and report the tab actually ending up selected —
/// the write-back half of [`render_tabs`]'s wiring, mirroring
/// [`sync_segmented_select`]/[`sync_radio_group`]. Unlike those two, the
/// caller still needs the *resulting* index back (not just whether an
/// action fired) to patch sibling buttons/panels correctly, since
/// `Next`/`Previous`/`First`/`Last` wrap/clamp inside
/// `mikui_core::headless::Tabs` itself — the JS-side handler has no way
/// to compute the post-move index on its own.
fn sync_tabs(
    owner: &Rc<RefCell<AppTree>>,
    index: u32,
    generation: u32,
    action: TabsAction,
) -> usize {
    let id = NodeId::from_raw(index, generation);
    let fired = {
        let mut tree = owner.borrow_mut();
        match action {
            TabsAction::Select(tab_index) => {
                mikui_core::components::tabs::select(&mut tree, id, tab_index)
            }
            TabsAction::Next => mikui_core::components::tabs::select_next(&mut tree, id),
            TabsAction::Previous => mikui_core::components::tabs::select_previous(&mut tree, id),
            TabsAction::First => mikui_core::components::tabs::select_first(&mut tree, id),
            TabsAction::Last => mikui_core::components::tabs::select_last(&mut tree, id),
        }
    };
    if let Some(action_id) = fired {
        let mut ctx = owner.borrow().actions().fire(action_id);
        if ctx.is_dirty() {
            owner.borrow_mut().mark_dirty();
        }
        ctx.drain_emitted();
    }
    let tree = owner.borrow();
    let Some(node) = tree.get(id) else {
        return 0;
    };
    let mikui_runtime::NodeKind::Custom { props, .. } = &node.kind else {
        return 0;
    };
    props.get("selected").and_then(|v| v.as_u64()).unwrap_or(0) as usize
}

/// Patches every trigger's `aria-selected`/class and every panel's
/// `"hidden"` class so only `new_selected` reads as active — the DOM-side
/// half of [`sync_tabs`]'s write-back. `group` is the `"tabs-list"` bar
/// element itself; its panels are its *parent's* later children (see
/// [`render_tabs`]'s own doc for why they can't be captured up front).
fn apply_tabs_selection(
    group: &Element,
    buttons: &[web_sys::HtmlButtonElement],
    new_selected: usize,
) {
    for (index, button) in buttons.iter().enumerate() {
        let active = index == new_selected;
        button.set_class_name(tabs_trigger_class(active));
        let _ = button.set_attribute("aria-selected", if active { "true" } else { "false" });
        // Keep roving `tabindex` (see `render_tabs`'s own doc) in sync
        // with the new selection — the active trigger alone stays in
        // the Tab sequence.
        let _ = button.set_attribute("tabindex", if active { "0" } else { "-1" });
    }
    let Some(wrapper) = group.parent_element() else {
        return;
    };
    let panels = wrapper.children();
    // Index 0 is `group` itself (the bar) — every panel is one of
    // `wrapper`'s later children, in tab order (`Tabs::lower_to_tree`'s
    // own push order).
    for panel_index in 1..panels.length() {
        let Some(panel) = panels.item(panel_index) else {
            continue;
        };
        let active = (panel_index - 1) as usize == new_selected;
        // `""`/`"hidden"` — matches `Tabs::lower_to_tree`'s own panel
        // class exactly (see that function's doc for why there is no
        // `"tabs-panel"` marker token: nothing reads one, and
        // `mikui_runtime::style`'s parser would flag it as unrecognized
        // on every lower *and* every later switch).
        let class = if active { "" } else { "hidden" };
        panel.set_class_name(class);
        // Clear all visibility markers before checking focusable descendants.
        let _ = set_hidden_display(&panel, !active);
        if active {
            // #581 review round 11 adversarial self-review of its own
            // second finding: "visibility after mount" is exactly what
            // a *later* selection change can break just as easily as
            // the first mount — a host stylesheet that finishes
            // loading after `run()`, or a class/media-query change made
            // before the user ever switches to this tab, both leave the
            // wrong `tabindex` in place until now. `panel` is
            // definitely attached to the live document by the time a
            // real click/keydown gets here, so the same
            // `reconcile_tabpanel_tabindex` the mount-time pass uses is
            // exactly as reliable here, and keeps this call site from
            // drifting from that one's idea of what "reachable" means.
            reconcile_tabpanel_tabindex(&crate::utils::window(), &panel);
        }
    }
}

/// Render a `"select"` `NodeKind::Custom` node (#581) as a real
/// `<select>`/`<option>` pair — same "lean on a native primitive" choice
/// [`render_text_field`]/[`render_radio_group`] make, and the strongest
/// case for it of any #581 component: the browser's own `<select>`
/// already *is* the W3C APG "Listbox" combo-box this component's headless
/// state machine (`mikui_core::headless::Select`) models by hand for
/// `mikui-graphics`/`mikui-console` — open/close, highlight navigation,
/// type-ahead, and outside-dismissal all come free, so this function
/// never reads or writes the tree's `open`/`highlighted` props at all
/// (unlike every other backend's `"select"` renderer). `onchange` only
/// ever fires with the browser's own already-committed value, so this
/// drives `mikui_core::components::select::select` directly — the same
/// single-step "commit an index" entry point `render_radio_group`'s own
/// `onchange` uses, not the open/highlight/confirm dance `mikui-graphics`/
/// `mikui-console`'s keyboard paths replay.
///
/// The browser handles the popup's placement and dismissal.
fn render_select(
    node: &mikui_runtime::Node,
    id: NodeId,
    props: &serde_json::Value,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    use mikui_core::components::select::{self, Row};
    let native = select::is_native(props);
    let selected = select::selected_index(props);
    let default = if native {
        props["default_selected"].as_u64().map(|i| i as usize)
    } else {
        selected
    };
    let disabled = props["disabled"] == true;
    let placeholder = props["placeholder"].as_str();

    let select = document
        .create_element("select")?
        .dyn_into::<web_sys::HtmlSelectElement>()?;
    let class = if node.class.raw().is_empty() {
        "select".to_string()
    } else {
        format!("select {}", node.class.raw())
    };
    select.set_class_name(&class);
    select.set_disabled(disabled);

    select.set_required(props["required"] == true);
    if let Some(name) = props["name"].as_str() {
        select.set_name(name);
    }
    if let Some(label) = props["label"].as_str() {
        select.set_attribute("aria-label", label)?;
    }
    if let Some(prompt) = placeholder {
        let option = document
            .create_element("option")?
            .dyn_into::<web_sys::HtmlOptionElement>()?;
        option.set_attribute("data-slot", "native-select-option")?;
        option.set_value("");
        option.set_text(prompt);
        option.set_disabled(true);
        option.set_default_selected(default.is_none());
        option.set_selected(selected.is_none());
        select.append_child(&option)?;
    }

    let mut group = None;
    let mut next_option = 0;
    for row in select::rows(props) {
        match row {
            Row::Group(label) => {
                let element = document.create_element("optgroup")?;
                element.set_attribute("label", label)?;
                element.set_attribute("data-slot", "native-select-optgroup")?;
                if select::is_group_disabled(&owner.borrow(), id, next_option) {
                    element.set_attribute("disabled", "")?;
                }
                select.append_child(&element)?;
                group = Some(element);
            }
            Row::Option {
                index,
                label,
                disabled,
            } => {
                let option = document
                    .create_element("option")?
                    .dyn_into::<web_sys::HtmlOptionElement>()?;
                next_option = index + 1;
                let meta = &props["option_meta"][index];
                if native {
                    option.set_attribute("data-slot", "native-select-option")?;
                }
                if meta["group"].is_null() {
                    group = None;
                }
                if let Some(value) = meta["value"].as_str() {
                    option.set_value(value);
                } else {
                    option.set_value(&index.to_string());
                }
                option.set_text(label);
                option.set_disabled(disabled);
                option.set_default_selected(default == Some(index));
                option.set_selected(selected == Some(index));
                group
                    .as_ref()
                    .unwrap_or(select.as_ref())
                    .append_child(&option)?;
            }
        }
    }

    if !disabled {
        let owner = Rc::clone(owner);
        let offset = i32::from(placeholder.is_some());
        if native {
            listen_for_select_reset(&owner, id, document, &select)?;
        }
        let onchange = Closure::wrap(Box::new(move |event: web_sys::Event| {
            let Some(target) = event
                .target()
                .and_then(|el| el.dyn_into::<web_sys::HtmlSelectElement>().ok())
            else {
                return;
            };
            if target.disabled() {
                return;
            }
            // selectedIndex counts options (including the prompt), never
            // optgroups. Form values are opaque, even when they look numeric.
            let action = {
                let Ok(mut tree) = owner.try_borrow_mut() else {
                    return;
                };
                let Some(NodeKind::Custom { props, .. }) = tree.get(id).map(|node| &node.kind)
                else {
                    return;
                };
                let index = usize::try_from(target.selected_index() - offset).ok();
                let Some(index) = index.filter(|&i| {
                    props["options"].get(i).is_some() && props["option_meta"][i]["disabled"] != true
                }) else {
                    target.set_selected_index(
                        select::selected_index(props).map_or(offset - 1, |i| i as i32 + offset),
                    );
                    return;
                };
                select::select(&mut tree, id, index)
            };
            if let Some(action) = action {
                fire_action(&owner, action.index(), action.generation());
            }
        }) as Box<dyn FnMut(_)>);
        windowed::listen_for_element(&select, &select, "change", false, onchange)?;
    }

    if select::is_invalid(&owner.borrow(), id) {
        select.set_attribute("aria-invalid", "true")?;
    }
    if !native {
        return Ok(select.into());
    }
    select.set_attribute("data-slot", "native-select")?;
    select.set_attribute(
        "data-size",
        if props["small"] == true {
            "sm"
        } else {
            "default"
        },
    )?;
    let wrapper = document.create_element("div")?;
    wrapper.set_attribute("data-slot", "native-select-wrapper")?;
    wrapper.set_attribute(
        "data-size",
        if props["small"] == true {
            "sm"
        } else {
            "default"
        },
    )?;
    if let Some(recipe) = owner
        .borrow()
        .presentation::<mikui_style::element::ChoiceField>(id)
    {
        let style = table_element_style(&wrapper)?;
        use element_presentation::paint;
        for (name, px) in [
            ("--control-height", recipe.height),
            ("--control-radius", recipe.radius),
            ("--control-pad-start", recipe.padding_start),
            ("--control-pad-end", recipe.padding_end),
            ("--control-font-size", recipe.font_size),
            ("--control-leading", recipe.line_height),
            ("--control-icon-size", recipe.icon_size),
            ("--control-icon-inset", recipe.icon_inset),
            ("--control-stroke", recipe.border_width),
            ("--control-ring-width", recipe.focus_ring_width),
        ] {
            style.set_property(name, &format!("{px}px"))?;
        }
        for (name, color) in [
            ("--control-dark", recipe.dark_fill),
            ("--control-dark-hover", recipe.dark_hover_fill),
            ("--control-border", recipe.border),
            ("--control-text", recipe.text),
            ("--control-icon", recipe.icon),
        ] {
            style.set_property(name, &paint(color))?;
        }
        style.set_property("--control-disabled", &recipe.disabled_opacity.to_string())?;
        style.set_property(
            "--control-ring-alpha",
            &format!("{}%", recipe.focus_ring_opacity * 100.),
        )?;
        if let Some(ring) = recipe.invalid_ring {
            style.set_property("--control-error", &paint(ring.color))?;
        }
    }
    wrapper.append_child(&select)?;
    let svg = Some("http://www.w3.org/2000/svg");
    let icon = document.create_element_ns(svg, "svg")?;
    icon.set_attribute("viewBox", "0 0 24 24")?;
    icon.set_attribute("fill", "none")?;
    icon.set_attribute("stroke", "currentColor")?;
    icon.set_attribute("stroke-width", "2")?;
    icon.set_attribute("stroke-linecap", "round")?;
    icon.set_attribute("stroke-linejoin", "round")?;
    let chevron = document.create_element_ns(svg, "path")?;
    chevron.set_attribute("d", "m6 9 6 6 6-6")?;
    icon.append_child(&chevron)?;
    icon.set_attribute("data-slot", "native-select-icon")?;
    icon.set_attribute("aria-hidden", "true")?;
    wrapper.append_child(&icon)?;
    Ok(wrapper)
}

// A form can acquire or lose this control without a change event, even
// outside its subtree via the form attribute. Resolve ownership at reset.
fn listen_for_select_reset(
    owner: &Rc<RefCell<AppTree>>,
    id: NodeId,
    document: &Document,
    select: &web_sys::HtmlSelectElement,
) -> Result<(), JsValue> {
    let owner = Rc::downgrade(owner);
    let control = Rc::new(select.clone());
    let reset = Closure::wrap(Box::new(move |event: web_sys::Event| {
        let Some(form) = control.form() else {
            return;
        };
        if event.target().as_ref() != Some(form.as_ref()) {
            return;
        }
        let owner = owner.clone();
        let control = Rc::downgrade(&control);
        // Defer with a task, not a microtask: for a browser-dispatched reset
        // (a real reset button) the microtask checkpoint runs right after this
        // capture listener, before the form's own listeners can cancel it.
        // Also ignore a disposed or reassociated control.
        let restore = Closure::once_into_js(move || {
            let (Some(control), Some(tree)) = (control.upgrade(), owner.upgrade()) else {
                return;
            };
            if !event.default_prevented() && control.form().as_ref() == Some(&form) {
                mikui_core::components::select::reset(&mut tree.borrow_mut(), id);
            }
        });
        let _ = crate::utils::window()
            .set_timeout_with_callback_and_timeout_and_arguments_0(restore.unchecked_ref(), 0);
    }) as Box<dyn FnMut(_)>);
    windowed::listen_for_element(select, document, "reset", true, reset)
}

/// Render a `"textarea"` `NodeKind::Custom` node (#581) as a real
/// `<textarea>`.
///
/// Unlike `mikui-graphics`/`mikui-console`, which drive every keystroke
/// through [`mikui_core::headless::TextareaEditState`] by hand (no native
/// multi-line widget to lean on), this leans on the *browser's own*
/// native `<textarea>` — typing, caret movement, visual word-wrap, and
/// even arrow-key line navigation all come for free, the same choice
/// [`render_text_field`] already makes for single-line fields. The
/// `oninput`/`onfocus`/`onblur`/`selectionchange`/`keyup`/`mouseup`
/// listeners (and the UTF-16↔byte conversion) mirror
/// [`render_text_field`]'s own set exactly — see that function's doc for
/// the full #329 reasoning on why `selectionchange` is needed alongside
/// `input`/`blur`. Reuses the same singleton
/// [`mikui_runtime::AppTree::focus_text_field`]/[`AppTree::blur_text_field`]
/// `render_text_field` does — that method deliberately does not check the
/// focused node's actual kind (see its own doc), so one slot already
/// tracks "whichever field currently owns the caret," textarea included;
/// `mikui-graphics`/`mikui-console`'s own keyboard-dispatch loop reads the
/// node's `NodeKind` back out of the tree to decide which editing path to
/// drive, rather than this crate needing a second singleton.
fn render_textarea(
    node: &mikui_runtime::Node,
    id: NodeId,
    props: &serde_json::Value,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
    autosize: bool,
) -> Result<Element, JsValue> {
    let value = props.get("value").and_then(|v| v.as_str()).unwrap_or("");
    let placeholder = props
        .get("placeholder")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let rows = props.get("rows").and_then(|v| v.as_u64()).unwrap_or(3) as u32;
    let disabled = props
        .get("disabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let caret = props.get("caret").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let anchor = props
        .get("anchor")
        .and_then(|v| v.as_u64())
        .map(|v| v as usize);

    let textarea = document
        .create_element("textarea")?
        .dyn_into::<web_sys::HtmlTextAreaElement>()?;
    textarea.set_value(value);
    textarea.set_placeholder(placeholder);
    textarea.set_rows(rows);
    textarea.set_disabled(disabled);
    textarea.set_read_only(class_has_token(node.class.raw(), "readonly"));

    // Restore the supplied `caret`/`anchor` — see `render_text_field`'s
    // own comment on why `set_value` alone isn't enough.
    let caret_utf16 = byte_offset_to_utf16_offset(value, caret) as u32;
    match anchor {
        Some(anchor) => {
            let anchor_utf16 = byte_offset_to_utf16_offset(value, anchor) as u32;
            let (start, end, direction) = if caret <= anchor {
                (caret_utf16, anchor_utf16, "backward")
            } else {
                (anchor_utf16, caret_utf16, "forward")
            };
            textarea.set_selection_range_with_direction(start, end, direction)?;
        }
        None => textarea.set_selection_range(caret_utf16, caret_utf16)?,
    }

    let class = if node.class.raw().is_empty() {
        "textarea".to_string()
    } else {
        format!("textarea {}", node.class.raw())
    };
    textarea.set_class_name(&class);
    // An `h-*` class is an explicit height; the grouped recipe's intrinsic
    // minimum must not floor it (see `.input-group-row > textarea`).
    if let Some(height) = mikui_layout::explicit_height_px(&node.resolved) {
        textarea.set_attribute("data-explicit-height", "")?;
        textarea
            .style()
            .set_property("--textarea-height", &format!("{height}px"))?;
    } else if !autosize {
        // The configured rows set an intrinsic minimum that always shows
        // every row, under the same 4rem floor.
        textarea.set_attribute("data-rows", "")?;
        textarea.style().set_property("--rows", &rows.to_string())?;
    }

    if !disabled {
        let node_idx = id.index();
        let node_gen = id.generation();

        let area = ComposingArea {
            element: textarea.clone(),
            start: Rc::default(),
        };

        let owner_for_input = Rc::clone(owner);
        let textarea_for_input = area.clone();
        let oninput = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            sync_textarea(&owner_for_input, id, &textarea_for_input);
        }) as Box<dyn FnMut(_)>);
        textarea.set_oninput(Some(oninput.as_ref().unchecked_ref()));
        windowed::keep_listener(oninput);

        for (name, active) in [("compositionstart", true), ("compositionend", false)] {
            let owner = Rc::clone(owner);
            let area = area.clone();
            let listener = Closure::wrap(Box::new(move |_event: web_sys::Event| {
                if active {
                    area.remember_start(&owner, id);
                    update_text_field(&owner, id, [TextFieldChange::BeginComposition]);
                } else {
                    end_textarea_composition(&owner, id, &area, []);
                }
            }) as Box<dyn FnMut(_)>);
            textarea.add_event_listener_with_callback(name, listener.as_ref().unchecked_ref())?;
            windowed::keep_event_listener(&textarea, name, listener);
        }

        let owner_for_focus = Rc::clone(owner);
        let onfocus = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            focus_text_field(&owner_for_focus, node_idx, node_gen);
        }) as Box<dyn FnMut(_)>);
        textarea.set_onfocus(Some(onfocus.as_ref().unchecked_ref()));
        windowed::keep_listener(onfocus);

        let owner_for_blur = Rc::clone(owner);
        let textarea_for_blur = area.clone();
        let onblur = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            // Browsers may send no `compositionend` to a field losing focus.
            end_textarea_composition(
                &owner_for_blur,
                id,
                &textarea_for_blur,
                [TextFieldChange::Blur],
            );
        }) as Box<dyn FnMut(_)>);
        textarea.set_onblur(Some(onblur.as_ref().unchecked_ref()));
        windowed::keep_listener(onblur);

        let owner_for_selection = Rc::clone(owner);
        let textarea_for_selection = area.clone();
        let onselectionchange = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            sync_textarea(&owner_for_selection, id, &textarea_for_selection);
        }) as Box<dyn FnMut(_)>);
        textarea.add_event_listener_with_callback(
            "selectionchange",
            onselectionchange.as_ref().unchecked_ref(),
        )?;
        windowed::keep_listener(onselectionchange);

        let owner_for_keyup = Rc::clone(owner);
        let textarea_for_keyup = area.clone();
        let onkeyup = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            sync_textarea(&owner_for_keyup, id, &textarea_for_keyup);
        }) as Box<dyn FnMut(_)>);
        textarea.set_onkeyup(Some(onkeyup.as_ref().unchecked_ref()));
        windowed::keep_listener(onkeyup);

        let owner_for_mouseup = Rc::clone(owner);
        let textarea_for_mouseup = area.clone();
        let onmouseup = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            sync_textarea(&owner_for_mouseup, id, &textarea_for_mouseup);
        }) as Box<dyn FnMut(_)>);
        textarea.set_onmouseup(Some(onmouseup.as_ref().unchecked_ref()));
        windowed::keep_listener(onmouseup);
    }

    Ok(textarea.into())
}

pub(crate) fn read_textarea_selection(
    textarea: &web_sys::HtmlTextAreaElement,
) -> Result<InputSelection, JsValue> {
    let start = textarea.selection_start()?.unwrap_or(0);
    Ok(InputSelection {
        start,
        end: textarea.selection_end()?.unwrap_or(start),
        direction: textarea.selection_direction()?.unwrap_or_default(),
    })
}

/// A textarea with the text that its composition began with.
#[derive(Clone)]
struct ComposingArea {
    element: web_sys::HtmlTextAreaElement,
    start: Rc<RefCell<Option<String>>>,
}

impl ComposingArea {
    fn remember_start(&self, owner: &Rc<RefCell<AppTree>>, id: NodeId) {
        let Ok(tree) = owner.try_borrow() else {
            return;
        };
        if tree.is_composing(id) {
            return;
        }
        *self.start.borrow_mut() = match tree.get(id).map(|node| &node.kind) {
            Some(NodeKind::Custom { props, .. }) => props["value"].as_str().map(str::to_owned),
            _ => None,
        };
    }
}

/// Read `textarea`'s current value and selection, as a change of the tree.
/// The browser's native `<textarea>` already performed the edit (typing,
/// backspace, visual-wrap-aware arrow keys, …), so there is no headless
/// operation to replay. A browser-driven change always resets
/// `preferred_column`: the sticky column only matters to the hand-rolled
/// vertical navigation of `mikui-graphics`/`mikui-console`.
fn read_textarea_event(area: &ComposingArea) -> Option<TextFieldChange> {
    let value = area.element.value();
    let selection = read_textarea_selection(&area.element).ok()?;
    let (caret, anchor) = selection.byte_offsets(&value);
    Some(TextFieldChange::AreaValue {
        value,
        caret,
        anchor,
        start: area.start.borrow().clone(),
    })
}

/// Write one native event of a textarea into the tree, through the same
/// guarded path as a `TextField`.
fn sync_textarea(owner: &Rc<RefCell<AppTree>>, id: NodeId, area: &ComposingArea) {
    if !area.element.disabled() {
        update_text_field(owner, id, read_textarea_event(area));
    }
}

/// The final text first, so that the one report carries it.
fn end_textarea_composition<const N: usize>(
    owner: &Rc<RefCell<AppTree>>,
    id: NodeId,
    area: &ComposingArea,
    then: [TextFieldChange; N],
) {
    let value = read_textarea_event(area).map(|value| value.last(!area.element.disabled()));
    let end = TextFieldChange::EndComposition(Some(NativeEditor::Area(area.element.clone())));
    update_text_field(owner, id, value.into_iter().chain([end]).chain(then));
}

/// Render a `"input_otp"` `NodeKind::Custom` node (#582) as shadcn's own
/// `input-otp` library shape: one real, typed-over `<input>` plus N
/// painted, non-interactive slot `<span>`s that mirror it — the browser
/// gets focus/caret/paste/SMS-autofill on the one real control for free
/// (the same "native primitive" choice [`render_text_field`] makes),
/// while the slots give the fixed-box-per-character look shadcn's own
/// component has. `mikui-web`'s DOM mode has no tree-driven re-render yet
/// (`render_segmented_select`'s own doc explains why, in full) — so
/// `oninput` updates the slots directly, by index, into the captured
/// `slots` list, the same imperative-sibling-update pattern
/// `render_segmented_select`'s `onclick` already establishes, rather
/// than waiting on a redraw that doesn't happen.
/// Move the `.input-otp-slot-active` class to the slot at
/// `filled_count` (clamped to the last slot once full) and off every
/// other one — `mikui.css`'s `.input-otp:focus-within .input-otp-slot-
/// active` selector is what actually rings it; this just keeps the
/// *class* on the right element as the value grows/shrinks, since CSS
/// alone has no way to count "the `n`th sibling where `n` is however
/// many came before it have text" (`:nth-child` is positional, not
/// content-aware).
fn set_active_input_otp_slot(slots: &[Element], filled_count: usize) {
    if slots.is_empty() {
        return;
    }
    let active_index = filled_count.min(slots.len() - 1);
    for (i, slot) in slots.iter().enumerate() {
        let class_list = slot.class_list();
        if i == active_index {
            let _ = class_list.add_1("input-otp-slot-active");
        } else {
            let _ = class_list.remove_1("input-otp-slot-active");
        }
    }
}

/// Reflect the retained Command list's visibility and highlighted option.
fn sync_command_visibility(tree: &AppTree, leaf_id: NodeId, leaf_element: &Element, focused: bool) {
    use mikui_core::components::command;
    let Some(list_id) = command::list_for_query(tree, leaf_id) else {
        return;
    };
    let Some(list) = tree.get(list_id) else {
        return;
    };
    let Some(wrapper_element) = leaf_element
        .closest("[data-slot=command-panel]")
        .ok()
        .flatten()
        .or_else(|| leaf_element.parent_element())
    else {
        return;
    };
    let dom_list = if matches!(list.kind, NodeKind::ScrollArea(_)) {
        let Ok(Some(element)) = wrapper_element.query_selector("[data-slot=command-list]") else {
            return;
        };
        element
    } else {
        wrapper_element
    };
    let highlighted = focused
        .then(|| command::highlighted_button_id(tree, leaf_id))
        .flatten();
    if highlighted.is_none() {
        let _ = leaf_element.remove_attribute("aria-activedescendant");
    }
    let elements = dom_list.children();
    for (index, id) in list.children.iter().copied().enumerate() {
        if id == leaf_id {
            continue;
        }
        let Some(node) = tree.get(id) else { continue };
        let Some(element) = elements
            .item(index as u32)
            .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
        else {
            continue;
        };
        set_content_display(&element, !node.resolved.hidden);
        let selected = highlighted == Some(id);
        let _ = element
            .class_list()
            .toggle_with_force("command-item-highlighted", selected);
        if element.get_attribute("role").as_deref() == Some("option") {
            let _ = element.set_attribute("aria-selected", if selected { "true" } else { "false" });
            if selected {
                let _ = leaf_element.set_attribute("aria-activedescendant", &element.id());
                let bounds = dom_list.get_bounding_client_rect();
                let item = element.get_bounding_client_rect();
                if item.top() < bounds.top() {
                    dom_list.set_scroll_top(
                        dom_list.scroll_top() + (item.top() - bounds.top()).floor() as i32,
                    );
                } else if item.bottom() > bounds.bottom() {
                    dom_list.set_scroll_top(
                        dom_list.scroll_top() + (item.bottom() - bounds.bottom()).ceil() as i32,
                    );
                }
            }
        }
    }
}

fn render_command_query(
    node: &mikui_runtime::Node,
    id: NodeId,
    props: &serde_json::Value,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let query = props.get("query").and_then(|v| v.as_str()).unwrap_or("");
    let placeholder = props
        .get("placeholder")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let disabled = props
        .get("disabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let input = document
        .create_element("input")?
        .dyn_into::<web_sys::HtmlInputElement>()?;
    input.set_type("text");
    input.set_value(query);
    input.set_placeholder(placeholder);
    input.set_disabled(disabled);
    if !node.class.raw().is_empty() {
        input.set_class_name(node.class.raw());
    }

    if props["nova"] == true {
        input.set_attribute("role", "combobox")?;
        input.set_attribute("aria-autocomplete", "list")?;
        input.set_attribute("aria-expanded", "true")?;
        input.set_attribute("aria-label", placeholder)?;
        input.set_attribute("data-slot", "command-input")?;
        if let Ok(list) = serde_json::from_value::<NodeId>(props["list"].clone()) {
            input.set_attribute(
                "aria-controls",
                &format!("mikui-command-list-{}-{}", list.index(), list.generation()),
            )?;
        }
    }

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
            let id = NodeId::from_raw(node_index, node_generation);
            let raw_query = input.value();
            if !mikui_core::components::command::set_query(
                &mut owner_for_input.borrow_mut(),
                id,
                &raw_query,
            ) {
                return;
            }
            sync_command_visibility(&owner_for_input.borrow(), id, &input, true);
        }) as Box<dyn FnMut(_)>);
        input.set_oninput(Some(oninput.as_ref().unchecked_ref()));
        windowed::keep_listener(oninput);

        // `ArrowUp`/`ArrowDown` move the highlighted item instead of the
        // native caret (same `preventDefault` convention `render_slider`'s
        // own `onkeydown` uses); `Enter` confirms it — neither has a
        // browser-native `<input>` behavior worth keeping, unlike every
        // other key (`Left`/`Right`/`Home`/`End`/`Backspace`/typing),
        // which the real `<input>` already handles for free.
        let owner_for_keydown = Rc::clone(owner);
        let onkeydown = Closure::wrap(Box::new(move |event: web_sys::KeyboardEvent| {
            let id = NodeId::from_raw(node_index, node_generation);
            match event.key().as_str() {
                "ArrowUp" => {
                    mikui_core::components::command::move_highlight(
                        &mut owner_for_keydown.borrow_mut(),
                        id,
                        -1,
                    );
                    if let Some(target) = event.target() {
                        if let Ok(input) = target.dyn_into::<web_sys::HtmlInputElement>() {
                            sync_command_visibility(&owner_for_keydown.borrow(), id, &input, true);
                        }
                    }
                }
                "ArrowDown" => {
                    mikui_core::components::command::move_highlight(
                        &mut owner_for_keydown.borrow_mut(),
                        id,
                        1,
                    );
                    if let Some(target) = event.target() {
                        if let Ok(input) = target.dyn_into::<web_sys::HtmlInputElement>() {
                            sync_command_visibility(&owner_for_keydown.borrow(), id, &input, true);
                        }
                    }
                }
                "Enter" => {
                    let action = {
                        let tree = owner_for_keydown.borrow();
                        mikui_core::components::command::confirm_highlighted(&tree, id)
                    };
                    if let Some(Some(action)) = action {
                        let mut ctx = owner_for_keydown.borrow().actions().fire(action);
                        if ctx.is_dirty() {
                            owner_for_keydown.borrow_mut().mark_dirty();
                        }
                        ctx.drain_emitted();
                    }
                }
                _ => return,
            }
            event.prevent_default();
        }) as Box<dyn FnMut(_)>);
        input.set_onkeydown(Some(onkeydown.as_ref().unchecked_ref()));
        windowed::keep_listener(onkeydown);

        // #582 review: `wgpu`/`console` show the highlight the instant
        // the query box is focused/edited (`ctx.focused_node == Some(..)`,
        // `self.editing`) and drop it the instant that ends — DOM mode had
        // no equivalent, so typing or arrowing was the *only* way the
        // highlight ever appeared, and it never went away on blur. Enter
        // on a freshly-focused, never-touched box would silently confirm
        // an item the user had no visible cue was selected.
        let owner_for_focus = Rc::clone(owner);
        let onfocus = Closure::wrap(Box::new(move |event: web_sys::Event| {
            let Some(target) = event.target() else {
                return;
            };
            let Ok(input) = target.dyn_into::<web_sys::HtmlInputElement>() else {
                return;
            };
            let id = NodeId::from_raw(node_index, node_generation);
            sync_command_visibility(&owner_for_focus.borrow(), id, &input, true);
        }) as Box<dyn FnMut(_)>);
        input.set_onfocus(Some(onfocus.as_ref().unchecked_ref()));
        windowed::keep_listener(onfocus);

        let owner_for_blur = Rc::clone(owner);
        let onblur = Closure::wrap(Box::new(move |event: web_sys::Event| {
            let Some(target) = event.target() else {
                return;
            };
            let Ok(input) = target.dyn_into::<web_sys::HtmlInputElement>() else {
                return;
            };
            let id = NodeId::from_raw(node_index, node_generation);
            sync_command_visibility(&owner_for_blur.borrow(), id, &input, false);
        }) as Box<dyn FnMut(_)>);
        input.set_onblur(Some(onblur.as_ref().unchecked_ref()));
        windowed::keep_listener(onblur);
    }

    Ok(input.into())
}

/// Apply live open/closed state to component content, including the
/// `hidden` attribute set at mount and the class used by host CSS.
fn set_content_display(content_element: &Element, open: bool) {
    let _ = set_hidden_display(content_element, !open);
}

/// Installs a document-level listener that silently detaches itself —
/// dropping its own `Closure` and releasing whatever it captured, in
/// particular the `Rc<RefCell<AppTree>>` every one of these listeners
/// holds — the first time its event fires after `anchor` has left the
/// document.
///
/// Review (#672): this backend renders a tree exactly once per
/// `Mikui::run()` call and has no node-level unmount hook of its own
/// (see that fn's own doc), but `render_context_menu_trigger`'s
/// document-level `click` listener was a plain `add_event_listener_
/// with_callback` + `.forget()`, never paired with a `remove_event_
/// listener_with_callback` — fine for a page that mounts once and never
/// unmounts, but a host that mounts a fresh `Mikui` repeatedly (a test
/// harness cycling fixtures, or any SPA-style re-mount) leaked one
/// forgotten `Closure`, and the whole `AppTree` it kept alive, per
/// Context Menu/Hover Card trigger ever rendered, for the rest of the
/// page's lifetime — `document` itself never goes away, so nothing
/// else ever freed it either. `Element::is_connected()` is the
/// standard self-cleaning signal for exactly this: once `anchor` is no
/// longer in the document, the next time this event fires anywhere,
/// the listener removes itself instead of running `handler`. (Plain
/// eager button-local listeners retain their existing page lifetime).
/// Lazy rows additionally register immediate removal with their owned
/// cleanup: disposal must release the captured tree without waiting for
/// another document event. Local control closures use `keep_listener`
/// for the same row lifetime, since forgotten Rust closures can retain
/// their element and tree even after the DOM has been detached.
fn add_self_detaching_document_listener<E, F>(
    document: &Document,
    event_name: &'static str,
    anchor: Element,
    handler: F,
) -> Result<(), JsValue>
where
    E: JsCast,
    F: FnMut(&E) + 'static,
{
    add_self_detaching_document_listener_with_capture(document, event_name, anchor, false, handler)
}

/// Capture-phase twin of [`add_self_detaching_document_listener`], used
/// when handling an event before it reaches its target.
fn add_self_detaching_capturing_document_listener<E, F>(
    document: &Document,
    event_name: &'static str,
    anchor: Element,
    handler: F,
) -> Result<(), JsValue>
where
    E: JsCast,
    F: FnMut(&E) + 'static,
{
    add_self_detaching_document_listener_with_capture(document, event_name, anchor, true, handler)
}

fn add_self_detaching_document_listener_with_capture<E, F>(
    document: &Document,
    event_name: &'static str,
    anchor: Element,
    capture: bool,
    mut handler: F,
) -> Result<(), JsValue>
where
    E: JsCast,
    F: FnMut(&E) + 'static,
{
    type EventClosureSlot = Rc<RefCell<Option<Closure<dyn FnMut(web_sys::Event)>>>>;
    let slot: EventClosureSlot = Rc::new(RefCell::new(None));
    let slot_for_closure = Rc::clone(&slot);
    let document_for_closure = document.clone();
    let closure = Closure::wrap(Box::new(move |raw_event: web_sys::Event| {
        if !anchor.is_connected() {
            if let Some(closure) = slot_for_closure.borrow_mut().take() {
                let _ = document_for_closure.remove_event_listener_with_callback_and_bool(
                    event_name,
                    closure.as_ref().unchecked_ref(),
                    capture,
                );
            }
            return;
        }
        if let Ok(typed_event) = raw_event.dyn_into::<E>() {
            handler(&typed_event);
        }
    }) as Box<dyn FnMut(_)>);
    document.add_event_listener_with_callback_and_bool(
        event_name,
        closure.as_ref().unchecked_ref(),
        capture,
    )?;
    *slot.borrow_mut() = Some(closure);
    let document = document.clone();
    windowed::on_row_dispose(move || {
        if let Some(closure) = slot.borrow_mut().take() {
            let _ = document.remove_event_listener_with_callback_and_bool(
                event_name,
                closure.as_ref().unchecked_ref(),
                capture,
            );
        }
    });
    Ok(())
}

/// Keep the native button's ordinary primary focus behavior. The popup
/// handles its own context gestures and command activation.
fn render_context_menu_trigger(
    node: &mikui_runtime::Node,
    id: NodeId,
    props: &serde_json::Value,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let label = props.get("label").and_then(|v| v.as_str()).unwrap_or("");
    let disabled = props
        .get("disabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let button = document
        .create_element("button")?
        .dyn_into::<web_sys::HtmlButtonElement>()?;
    button.set_type("button");
    button.set_text_content(Some(label));
    button.set_disabled(disabled);
    // `btn btn-ghost` — same look `mikui-graphics`'s own
    // `ContextMenuTriggerRenderer` paints it with (see that renderer's
    // own doc), merged with the author's class the same way
    // `render_button` merges its own variant class above.
    let class = if node.class.raw().is_empty() {
        "btn btn-ghost context-menu-trigger".to_string()
    } else {
        format!("btn btn-ghost context-menu-trigger {}", node.class.raw())
    };
    button.set_class_name(&class);
    button.set_attribute("aria-haspopup", "menu")?;
    button.set_attribute("aria-expanded", "false")?;
    if !disabled {
        context_menu::install(&button, id, owner)?;
    }
    Ok(button.into())
}

/// If `node` (at `id`) is an `AlertDialog`'s content `View`, its own
/// trigger's `NodeId` — otherwise `None`. Recognized by tree shape, not
/// node kind: a content `View` is indistinguishable from any other
/// `View` except by checking whether its immediately preceding sibling
/// is an `"alert_dialog_trigger"` node, the exact fixed-adjacency
/// `AlertDialog::lower_to_tree` always builds. Called from [`render_
/// node`]'s shared post-match step for *every* `View` it renders, so
/// this is deliberately a single, cheap position lookup — no tree-wide
/// search — rather than something that could cost more the deeper a
/// real page nests unrelated `View`s.
fn alert_dialog_content_views_own_trigger(
    tree: &AppTree,
    node: &mikui_runtime::Node,
    id: NodeId,
) -> Option<NodeId> {
    if !matches!(node.kind, NodeKind::View(_)) {
        return None;
    }
    let parent = tree.get(node.parent?)?;
    let position = parent.children.iter().position(|&child| child == id)?;
    let trigger_id = *parent.children.get(position.checked_sub(1)?)?;
    matches!(
        tree.get(trigger_id).map(|n| &n.kind),
        Some(NodeKind::Custom { type_name, .. }) if type_name == "alert_dialog_trigger"
    )
    .then_some(trigger_id)
}

/// Whether `node` (at `id`) is a `ContextMenu`'s content `View` —
/// review (#672 round 4), recognized the same way [`alert_dialog_
/// content_views_own_trigger`] recognizes `AlertDialog`'s own content:
/// by tree shape (the fixed-adjacency `ContextMenu::lower_to_tree`
/// always builds), not node kind.
fn is_context_menu_content_view(tree: &AppTree, node: &mikui_runtime::Node, id: NodeId) -> bool {
    matches!(node.kind, NodeKind::View(_))
        && preceding_sibling_is_context_menu_trigger(tree, node.parent, id)
}

/// Whether `node` (at `id`) is one of a `ContextMenu`'s own item
/// `Button`s — review (#672 round 4): its parent must be that
/// `ContextMenu`'s content `View` per [`is_context_menu_content_view`]
/// above, exactly the fixed shape `ContextMenu::lower_to_tree` builds
/// (every content child is one of its own `items`, lowered straight
/// through `registry.lower_boxed`, nothing else).
fn is_context_menu_item_button(tree: &AppTree, node: &mikui_runtime::Node) -> bool {
    if !matches!(node.kind, NodeKind::Button(_)) {
        return false;
    }
    let Some(parent_id) = node.parent else {
        return false;
    };
    let Some(parent) = tree.get(parent_id) else {
        return false;
    };
    is_context_menu_content_view(tree, parent, parent_id)
}

fn preceding_sibling_is_context_menu_trigger(
    tree: &AppTree,
    parent: Option<NodeId>,
    id: NodeId,
) -> bool {
    let Some(parent) = parent.and_then(|p| tree.get(p)) else {
        return false;
    };
    let Some(position) = parent.children.iter().position(|&child| child == id) else {
        return false;
    };
    let Some(&prev_id) = position.checked_sub(1).and_then(|i| parent.children.get(i)) else {
        return false;
    };
    matches!(
        tree.get(prev_id).map(|n| &n.kind),
        Some(NodeKind::Custom { type_name, .. }) if type_name == "context_menu_trigger"
    )
}

/// Gives `content`'s element proper modal-dialog semantics (review,
/// #672 round 4) — `role="alertdialog"`, `aria-modal`, and an
/// `aria-labelledby`/`aria-describedby` association with its own fixed
/// `[title, description, …]` children (`AlertDialog`'s own doc on the
/// fixed child order [`alert_dialog_buttons`] already relies on).
/// Stamps an `id` on each of those two children rather than assuming
/// one already exists — neither `Text` node this backend renders ever
/// gets one. `aria-modal`/`aria-describedby` aren't attributes `apply_
/// aria_attributes` manages (only `role`/`aria-label`/`aria-labelledby`/
/// `aria-disabled`/`tabindex` are, see that function's own fixed list),
/// so only `role`/`aria-labelledby` strictly needed to run after it;
/// kept together here for one place that owns this whole association.
/// Derives each `id` from `trigger_id` (not a counter or a fixed
/// string) so two `AlertDialog`s on the same page never collide.
fn apply_alert_dialog_content_aria(content: &Element, trigger_id: NodeId) -> Result<(), JsValue> {
    content.set_attribute("role", "alertdialog")?;
    content.set_attribute("aria-modal", "true")?;
    // Deriving the id from `trigger_id` alone (its tree-local index +
    // generation) isn't actually globally unique: every `AppTree` hands
    // out indices starting back at 0, so two *separate* trees mounted
    // on the same page (not just two dialogs in the same tree — the
    // common single-tree case `trigger_id` alone would cover fine) can
    // collide on the exact same id, and `get_element_by_id` would then
    // silently resolve to whichever one happens to come first in the
    // document. A page-wide monotonic counter has no such collision,
    // regardless of how many independent trees end up sharing a page.
    let unique = next_alert_dialog_aria_id();
    let children = content.children();
    if let Some(title) = children.item(0) {
        let title_id = format!(
            "alert-dialog-title-{}-{}-{}",
            trigger_id.index(),
            trigger_id.generation(),
            unique
        );
        title.set_attribute("id", &title_id)?;
        content.set_attribute("aria-labelledby", &title_id)?;
    }
    if let Some(description) = children.item(1) {
        let description_id = format!(
            "alert-dialog-description-{}-{}-{}",
            trigger_id.index(),
            trigger_id.generation(),
            unique
        );
        description.set_attribute("id", &description_id)?;
        content.set_attribute("aria-describedby", &description_id)?;
    }
    Ok(())
}

/// Project a sized dialog's retained children into a backdrop, panel, header
/// and footer. The regular tree keeps its stable child order for other hosts.
fn project_alert_dialog_content(
    tree: &AppTree,
    document: &Document,
    content: &Element,
    trigger_id: NodeId,
) -> Result<(), JsValue> {
    let Some(NodeKind::Custom { props, .. }) = tree.get(trigger_id).map(|node| &node.kind) else {
        return Ok(());
    };
    if props["dialog"] == true {
        return Ok(());
    }
    let children = content.children();
    let Some(description) = children.item(1) else {
        return apply_alert_dialog_content_aria(content, trigger_id);
    };
    if let Some(link_control) = content.query_selector(":scope > .alert-dialog-description-link")? {
        link_control.remove();
    }
    if let Some(DialogDescriptionLink {
        before,
        label,
        href,
        after,
    }) = dialog_description_link(props)
    {
        let anchor = document
            .create_element("a")?
            .dyn_into::<web_sys::HtmlAnchorElement>()?;
        set_safe_href(&anchor, href)?;
        anchor.set_text_content(Some(label));
        anchor.set_attribute("data-slot", "alert-dialog-description-link")?;
        description.set_text_content(None);
        description.append_child(&document.create_text_node(before))?;
        description.append_child(&anchor)?;
        description.append_child(&document.create_text_node(after))?;
    }
    let Some(size) = props["panel_size"].as_str() else {
        return apply_alert_dialog_content_aria(content, trigger_id);
    };
    let (Some(title), Some(cancel), Some(action)) =
        (children.item(0), children.item(2), children.item(3))
    else {
        return apply_alert_dialog_content_aria(content, trigger_id);
    };
    let media = children
        .item(4)
        .filter(|child| class_has_token(&child.class_name(), "alert-dialog-media"));
    let panel = document.create_element("div")?;
    panel.set_attribute("data-slot", "alert-dialog-content")?;
    panel.set_attribute("data-size", size)?;
    panel.set_attribute("tabindex", "-1")?;
    // Assign the accessible names while title and description are the first
    // two children; their IDs remain valid after they move into the header.
    panel.append_child(&title)?;
    panel.append_child(&description)?;
    apply_alert_dialog_content_aria(&panel, trigger_id)?;
    title.set_attribute("data-slot", "alert-dialog-title")?;
    description.set_attribute("data-slot", "alert-dialog-description")?;
    title.class_list().remove_1("text-center")?;
    description.class_list().remove_1("text-center")?;
    let header = document.create_element("div")?;
    header.set_attribute("data-slot", "alert-dialog-header")?;
    if let Some(media) = media {
        media.set_attribute("data-slot", "alert-dialog-media")?;
        if class_has_token(&media.class_name(), "alert-dialog-media-destructive") {
            media.set_attribute("data-variant", "destructive")?;
        }
        header.append_child(&media)?;
    }
    header.append_child(&title)?;
    header.append_child(&description)?;
    panel.append_child(&header)?;
    let footer = document.create_element("div")?;
    footer.set_attribute("data-slot", "alert-dialog-footer")?;
    cancel.set_attribute("data-slot", "alert-dialog-cancel")?;
    action.set_attribute("data-slot", "alert-dialog-action")?;
    footer.append_child(&cancel)?;
    footer.append_child(&action)?;
    panel.append_child(&footer)?;
    content.set_attribute("data-slot", "alert-dialog-overlay")?;
    content.append_child(&panel)?;
    Ok(())
}

struct DialogDescriptionLink<'a> {
    before: &'a str,
    label: &'a str,
    href: &'a str,
    after: &'a str,
}

fn dialog_description_link(props: &serde_json::Value) -> Option<DialogDescriptionLink<'_>> {
    let link = &props["description_link"];
    Some(DialogDescriptionLink {
        before: link["before"].as_str()?,
        label: link["label"].as_str()?,
        href: link["href"].as_str()?,
        after: link["after"].as_str()?,
    })
}

/// A page-wide counter backing [`apply_alert_dialog_content_aria`]'s own
/// id uniqueness — see that function's doc for why `trigger_id` alone
/// isn't enough. wasm is single-threaded, so a plain `Cell` is enough;
/// no atomics needed.
fn next_alert_dialog_aria_id() -> u64 {
    thread_local! {
        static NEXT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }
    NEXT.with(|next| {
        let id = next.get();
        next.set(id + 1);
        id
    })
}

/// Toggles `trigger_element`'s next sibling (the content `View`
/// `AlertDialog::lower_to_tree` always pushes right after the trigger)
/// between `display: none` and shown — same mechanism
/// used by the Context Menu and Hover Card renderers.
/// Also keeps the trigger's own `aria-expanded` in sync (review, #672
/// round 4, same "dialog semantics" finding — cheap alongside the
/// content's own `role`/`aria-modal`, since this function already reads
/// `is_open` and already has the trigger element in hand) — not managed
/// by `apply_aria_attributes`, so safe to set directly here same as
/// [`apply_alert_dialog_content_aria`]'s own attributes are.
fn sync_alert_dialog_visibility(tree: &AppTree, trigger_id: NodeId, trigger_element: &Element) {
    let is_open = mikui_core::components::alert_dialog::is_alert_dialog_open(tree, trigger_id);
    let _ = trigger_element.set_attribute("aria-expanded", if is_open { "true" } else { "false" });
    if let Some(content_element) = trigger_element.next_element_sibling() {
        set_content_display(&content_element, is_open);
    }
}

/// Finds an open `AlertDialog`'s own Cancel/Action `<button>` elements
/// — the content `View`'s only two `<button>` children (title/
/// description render as something else; see `AlertDialog`'s own doc
/// for the fixed `[title, description, Cancel, Action]` child order) —
/// by querying `trigger_element`'s next sibling directly rather than
/// adding a `web-sys` `NodeList`/`query_selector_all` feature just for
/// this: `Element::children()` (an `HtmlCollection`, already enabled
/// for `HoverCard`'s own DOM lookups) is enough.
fn alert_dialog_buttons(
    trigger_element: &Element,
) -> Option<(web_sys::HtmlElement, web_sys::HtmlElement)> {
    let content = trigger_element.next_element_sibling()?;
    if content.get_attribute("data-slot").as_deref() == Some("alert-dialog-overlay") {
        let button = |selector| {
            content
                .query_selector(selector)
                .ok()
                .flatten()?
                .dyn_into::<web_sys::HtmlElement>()
                .ok()
        };
        return Some((
            button("[data-slot=alert-dialog-cancel]")?,
            button("[data-slot=alert-dialog-action]")?,
        ));
    }
    let children = content.children();
    let mut buttons = Vec::new();
    for i in 0..children.length() {
        let child = children.item(i)?;
        if child.tag_name().eq_ignore_ascii_case("button") {
            buttons.push(child.dyn_into::<web_sys::HtmlElement>().ok()?);
        }
    }
    if buttons.len() != 2 {
        return None;
    }
    let action = buttons.pop()?;
    let cancel = buttons.pop()?;
    Some((cancel, action))
}

fn alert_dialog_description_anchor(trigger: &Element) -> Option<web_sys::HtmlElement> {
    trigger
        .next_element_sibling()?
        .query_selector("[data-slot=alert-dialog-description-link][href]")
        .ok()??
        .dyn_into()
        .ok()
}

/// Whether `target` falls outside `trigger`'s own trigger-plus-content
/// subtree — the one containment check both of [`render_alert_dialog_
/// trigger`]'s capture-phase listeners need (review, PR #672 round 3:
/// previously duplicated inline in the `click` one alone). Shared here
/// rather than reimplemented per event, so the `mousedown` listener this
/// round adds can't silently drift from the `click` one's own notion of
/// "inside."
fn is_outside_alert_dialog_subtree(
    trigger: &web_sys::HtmlButtonElement,
    target: &web_sys::Node,
) -> bool {
    let trigger_node: &web_sys::Node = trigger;
    if trigger_node.is_same_node(Some(target)) {
        return false;
    }
    if let Some(content) = trigger.next_element_sibling() {
        let surface =
            if content.get_attribute("data-slot").as_deref() == Some("alert-dialog-overlay") {
                content.first_element_child()
            } else {
                Some(content)
            };
        if surface.is_some_and(|panel| panel.contains(Some(target))) {
            return false;
        }
    }
    true
}

/// Renders an `AlertDialog`'s trigger — the `"alert_dialog_trigger"`
/// `NodeKind::Custom` node (#672 round 2, review finding #1: the
/// component didn't exist on any backend). A plain `<button>` opened by
/// an ordinary `click` (unlike [`render_context_menu_trigger`]'s
/// secondary-click `contextmenu` affordance — an alert dialog trigger
/// is a normal button, not a context menu), with its own modality
/// enforced by six document-level listeners, all self-detaching the
/// same way [`render_context_menu_trigger`]'s own document listeners
/// are:
///
/// - a **capture**-phase `mousedown`
///   ([`add_self_detaching_capturing_document_listener`]): review (PR
///   #672 round 3) — a real `<input>`/other focusable element behind
///   the dialog grabs DOM focus on `mousedown` itself, as part of the
///   browser's own default action for that event, well before the
///   matching `click` ever fires. The capture-phase `click` swallow
///   below runs too late to stop that: by the time it sees the event,
///   focus has already moved, and the user could then type into that
///   background field while the dialog still reads as open. Calling
///   `prevent_default()` here cancels the browser's default
///   focus-shift action for `mousedown` specifically (the standard
///   fix for this whole class of bug — the same reason native dialog
///   primitives swallow pointer-down, not click, to stay truly modal),
///   so the background element never gains focus at all. Shares
///   [`is_outside_alert_dialog_subtree`]'s containment check with the
///   `click` listener below — same notion of "inside," just triggered
///   a step earlier in the gesture.
/// - a **capture**-phase `click`
///   ([`add_self_detaching_capturing_document_listener`]): while open,
///   any click whose target lands outside the trigger-plus-content
///   subtree is `stop_propagation`/`prevent_default`'d before it ever
///   reaches that outside target's own listener — true swallowing, the
///   DOM equivalent of `mikui-graphics`'s own
///   `WgpuApp::mouse_input_allowed_given_open_alert_dialog`. Unlike
///   `ContextMenu` (a dismissible popup, correctly closed by any
///   outside click), an alert dialog is *interruptive*: the user must
///   choose Cancel or Action, so background content must stay
///   unreachable while it's open, same as every other backend. Kept
///   alongside the `mousedown` listener above, not replaced by it: a
///   `mousedown` swallow alone stops focus-stealing but not an outside
///   target's own `click` handler (a background `<button>`'s
///   `on_press`, say), since `click` still fires independently of
///   whatever `mousedown`'s `prevent_default()` already cancelled.
/// - a **capture**-phase `contextmenu` (review, same round's
///   adversarial self-review): a background [`render_context_menu_
///   trigger`]'s own right-click open is a *separate* event from
///   `mousedown`/`click` — right-clicking it fires `mousedown` (which
///   the listener above already swallows) and `contextmenu`, but never
///   `click`, so without this listener a background `ContextMenu`
///   still opened via right-click while this dialog was modally open.
/// - a bubble-phase `click` that closes **only** when the target is
///   Cancel or Action (found fresh via [`alert_dialog_buttons`]) —
///   narrower than [`render_context_menu_trigger`]'s own "outside click
///   closes" document listener for the reason just above: nothing else
///   should ever close this dialog by being clicked. Refocuses the
///   trigger afterward (review: this round's own finding — it closed
///   the dialog but left focus wherever Cancel/Action's own click had
///   left it, instead of restoring it to the trigger the way Escape's
///   own `keydown` handler below already does).
/// - `keydown` `Escape`: closes without firing anything, refocuses the
///   trigger — same shape the Context Menu/Hover Card review round 2
///   fixes already use.
/// - `keydown` `Tab`/`Shift+Tab`: traps focus between Cancel and
///   Action and an optional description link, in DOM order.
fn render_alert_dialog_trigger(
    node: &mikui_runtime::Node,
    id: NodeId,
    props: &serde_json::Value,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let label = props.get("label").and_then(|v| v.as_str()).unwrap_or("");
    let disabled = props
        .get("disabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let open = props.get("open").and_then(|v| v.as_bool()).unwrap_or(false);

    let button = document
        .create_element("button")?
        .dyn_into::<web_sys::HtmlButtonElement>()?;
    button.set_type("button");
    button.set_disabled(disabled);
    let variant = serde_json::from_value(props["variant"].clone()).unwrap_or(ButtonVariant::Ghost);
    let details = props["panel_size"].is_string().then(|| {
        Box::new(mikui_runtime::ButtonDetails {
            size: Some(mikui_runtime::ButtonSize::Default),
            ..Default::default()
        })
    });
    paint_button_content(
        document,
        &button,
        node,
        &mikui_runtime::ButtonProps {
            label: label.to_owned(),
            variant,
            disabled,
            details,
            on_press: None,
        },
    )?;
    button.class_list().add_1("alert-dialog-trigger")?;
    // Review (#672 round 4, same "dialog semantics" finding): a real
    // dialog trigger advertises what it opens and whether it already
    // has, same convention a real `<button aria-haspopup="dialog">`
    // uses. `sync_alert_dialog_visibility` keeps `aria-expanded` current
    // from here on; this is only this element's own starting value.
    button.set_attribute("aria-haspopup", "dialog")?;
    button.set_attribute("aria-expanded", if open { "true" } else { "false" })?;

    if props["dialog"] == true {
        button.set_attribute("data-slot", "dialog-trigger")?;
        return Ok(button.into());
    }
    if !disabled {
        let node_index = id.index();
        let node_generation = id.generation();

        let owner_for_click = Rc::clone(owner);
        let button_for_click = button.clone();
        let onclick = Closure::wrap(Box::new(move |event: web_sys::MouseEvent| {
            let id = NodeId::from_raw(node_index, node_generation);
            if mikui_core::components::alert_dialog::is_alert_dialog_open(
                &owner_for_click.borrow(),
                id,
            ) {
                return;
            }
            mikui_core::components::alert_dialog::open_alert_dialog(
                &mut owner_for_click.borrow_mut(),
                id,
            );
            sync_alert_dialog_visibility(&owner_for_click.borrow(), id, &button_for_click);
            let touch = event
                .dyn_ref::<web_sys::PointerEvent>()
                .is_some_and(|event| event.pointer_type() == "touch");
            let panel = touch
                .then(|| button_for_click.next_element_sibling())
                .flatten()
                .and_then(|overlay| {
                    overlay
                        .query_selector("[data-slot=alert-dialog-content]")
                        .ok()
                        .flatten()
                })
                .and_then(|panel| panel.dyn_into::<web_sys::HtmlElement>().ok());
            let target = panel
                .or_else(|| alert_dialog_description_anchor(&button_for_click))
                .or_else(|| alert_dialog_buttons(&button_for_click).map(|(cancel, _)| cancel));
            if let Some(target) = target {
                let _ = target.focus();
            }
        }) as Box<dyn FnMut(_)>);
        button.set_onclick(Some(onclick.as_ref().unchecked_ref()));
        windowed::keep_listener(onclick);

        // Swallows an outside press before the browser's own default
        // mousedown action (shifting DOM focus to the target) ever
        // runs — see this fn's own doc for why this has to be
        // `mousedown`, not the `click` capture below, to actually stop
        // a background `<input>` from gaining focus.
        let owner_for_mousedown_capture = Rc::clone(owner);
        let button_for_mousedown_capture = button.clone();
        add_self_detaching_capturing_document_listener::<web_sys::MouseEvent, _>(
            document,
            "mousedown",
            button.clone().into(),
            move |event| {
                let id = NodeId::from_raw(node_index, node_generation);
                if !mikui_core::components::alert_dialog::is_alert_dialog_open(
                    &owner_for_mousedown_capture.borrow(),
                    id,
                ) {
                    return;
                }
                let Some(target_node) = event
                    .target()
                    .and_then(|t| t.dyn_into::<web_sys::Node>().ok())
                else {
                    return;
                };
                if !is_outside_alert_dialog_subtree(&button_for_mousedown_capture, &target_node) {
                    return;
                }
                event.stop_propagation();
                event.prevent_default();
            },
        )?;

        // Review (PR #672 round 3 adversarial self-review, same class
        // as finding #3): a background `ContextMenu` trigger's own
        // `"contextmenu"` listener (see `render_context_menu_trigger`)
        // is a *separate* event from `mousedown`/`click` — right-
        // clicking it fires `mousedown` (which the listener above
        // already swallows) and `contextmenu`, but never `click` at
        // all, so neither of this function's other two listeners ever
        // sees it. Without this, a right-click on a background
        // `ContextMenu` trigger still opened that menu while this
        // dialog was modally open, the exact same "background stays
        // interactive" class of bug finding #3 named for a left click.
        let owner_for_contextmenu_capture = Rc::clone(owner);
        let button_for_contextmenu_capture = button.clone();
        add_self_detaching_capturing_document_listener::<web_sys::MouseEvent, _>(
            document,
            "contextmenu",
            button.clone().into(),
            move |event| {
                let id = NodeId::from_raw(node_index, node_generation);
                if !mikui_core::components::alert_dialog::is_alert_dialog_open(
                    &owner_for_contextmenu_capture.borrow(),
                    id,
                ) {
                    return;
                }
                let Some(target_node) = event
                    .target()
                    .and_then(|t| t.dyn_into::<web_sys::Node>().ok())
                else {
                    return;
                };
                if !is_outside_alert_dialog_subtree(&button_for_contextmenu_capture, &target_node) {
                    return;
                }
                event.stop_propagation();
                event.prevent_default();
            },
        )?;

        // Swallows an outside click before it ever reaches its real
        // target — see this fn's own doc for why a capture-phase
        // listener, not the bubble-phase one below, is what makes this
        // a true modal block rather than `ContextMenu`'s own looser
        // "closes but the outside target still fires too" fidelity.
        let owner_for_capture = Rc::clone(owner);
        let button_for_capture = button.clone();
        add_self_detaching_capturing_document_listener::<web_sys::MouseEvent, _>(
            document,
            "click",
            button.clone().into(),
            move |event| {
                let id = NodeId::from_raw(node_index, node_generation);
                if !mikui_core::components::alert_dialog::is_alert_dialog_open(
                    &owner_for_capture.borrow(),
                    id,
                ) {
                    return;
                }
                let Some(target_node) = event
                    .target()
                    .and_then(|t| t.dyn_into::<web_sys::Node>().ok())
                else {
                    return;
                };
                if !is_outside_alert_dialog_subtree(&button_for_capture, &target_node) {
                    return;
                }
                event.stop_propagation();
                event.prevent_default();
            },
        )?;

        // Closes only when the click landed on Cancel or Action — see
        // this fn's own doc for why this is narrower than
        // `render_context_menu_trigger`'s own "outside click closes".
        let owner_for_doc_click = Rc::clone(owner);
        let button_for_doc_click = button.clone();
        add_self_detaching_document_listener::<web_sys::MouseEvent, _>(
            document,
            "click",
            button.clone().into(),
            move |event| {
                let id = NodeId::from_raw(node_index, node_generation);
                if !mikui_core::components::alert_dialog::is_alert_dialog_open(
                    &owner_for_doc_click.borrow(),
                    id,
                ) {
                    return;
                }
                let Some((cancel, action)) = alert_dialog_buttons(&button_for_doc_click) else {
                    return;
                };
                let Some(target_node) = event
                    .target()
                    .and_then(|t| t.dyn_into::<web_sys::Node>().ok())
                else {
                    return;
                };
                let cancel_node: &web_sys::Node = &cancel;
                let action_node: &web_sys::Node = &action;
                let close_for_action = if action_node.contains(Some(&target_node)) {
                    let tree = owner_for_doc_click.borrow();
                    mikui_core::components::alert_dialog::action_button_id(&tree, id).is_some_and(
                        |button_id| {
                            mikui_core::components::alert_dialog::should_close_after_button(
                                &tree, id, button_id,
                            )
                        },
                    )
                } else {
                    false
                };
                if !cancel_node.contains(Some(&target_node)) && !close_for_action {
                    return;
                }
                mikui_core::components::alert_dialog::close_alert_dialog(
                    &mut owner_for_doc_click.borrow_mut(),
                    id,
                );
                sync_alert_dialog_visibility(
                    &owner_for_doc_click.borrow(),
                    id,
                    &button_for_doc_click,
                );
                // Review (PR #672 round 3): restores focus to the
                // trigger, same as Escape's own `keydown` handler
                // below already does — without this, focus was left
                // wherever Cancel/Action's own click left it (the
                // button itself, about to be hidden again).
                let _ = button_for_doc_click.focus();
            },
        )?;

        let owner_for_doc_keydown = Rc::clone(owner);
        let button_for_doc_keydown = button.clone();
        let document_for_keydown = document.clone();
        add_self_detaching_capturing_document_listener::<web_sys::KeyboardEvent, _>(
            document,
            "keydown",
            button.clone().into(),
            move |event| {
                let id = NodeId::from_raw(node_index, node_generation);
                if !mikui_core::components::alert_dialog::is_alert_dialog_open(
                    &owner_for_doc_keydown.borrow(),
                    id,
                ) {
                    return;
                }
                match event.key().as_str() {
                    "Escape" => {
                        event.prevent_default();
                        event.stop_propagation();
                        mikui_core::components::alert_dialog::close_alert_dialog(
                            &mut owner_for_doc_keydown.borrow_mut(),
                            id,
                        );
                        sync_alert_dialog_visibility(
                            &owner_for_doc_keydown.borrow(),
                            id,
                            &button_for_doc_keydown,
                        );
                        let _ = button_for_doc_keydown.focus();
                    }
                    "Tab" => {
                        if let Some((cancel, action)) =
                            alert_dialog_buttons(&button_for_doc_keydown)
                        {
                            event.prevent_default();
                            event.stop_propagation();
                            let link = alert_dialog_description_anchor(&button_for_doc_keydown);
                            let stops: Vec<_> = link.into_iter().chain([cancel, action]).collect();
                            let active = document_for_keydown.active_element();
                            let index = stops
                                .iter()
                                .position(|element| active.as_ref() == Some(element.as_ref()));
                            let next = match (event.shift_key(), index) {
                                (true, Some(index)) => (index + stops.len() - 1) % stops.len(),
                                (true, None) => stops.len() - 1,
                                (false, Some(index)) => (index + 1) % stops.len(),
                                (false, None) => 0,
                            };
                            let _ = stops[next].focus();
                        }
                    }
                    _ => {}
                }
            },
        )?;
    }

    Ok(button.into())
}

/// Globally unique `id` for a disclosure content `View`'s own DOM
/// element — review (#672 round 4): deriving it from `content_id` alone
/// (its tree-local index + generation) isn't actually globally unique,
/// the same reason [`next_alert_dialog_aria_id`] exists — two separate
/// trees mounted on the same page can otherwise collide. Called from
/// `render_node`'s own `NodeKind::View(_)` children loop (see that
/// loop's own doc for why the id/aria-controls handoff happens there,
/// not inside either side's own render step).
fn disclosure_content_dom_id(content_id: NodeId) -> String {
    thread_local! {
        static NEXT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }
    let unique = NEXT.with(|next| {
        let id = next.get();
        next.set(id + 1);
        id
    });
    format!(
        "disclosure-content-{}-{}-{}",
        content_id.index(),
        content_id.generation(),
        unique
    )
}

/// Project the retained trigger and panel pair into a semantic Accordion item.
fn accordion_item_element(document: &Document, trigger: &Element) -> Result<Element, JsValue> {
    let item = document.create_element("div")?;
    item.set_attribute("data-slot", "accordion-item")?;
    if class_has_token(&trigger.class_name(), "accordion-divider") {
        item.set_attribute("data-divider", "")?;
    }
    let heading = document.create_element("h3")?;
    heading.set_attribute("data-slot", "accordion-header")?;
    heading.append_child(trigger)?;
    item.append_child(&heading)?;
    Ok(item)
}

fn disclosure_dom_pair(
    wrapper_element: &Element,
    index: u32,
    accordion: bool,
) -> Option<(Element, Element)> {
    let children = wrapper_element.children();
    if accordion {
        let item = children.item(index / 2)?;
        let heading = item.first_element_child()?;
        let trigger = heading.first_element_child()?;
        let content = heading.next_element_sibling()?;
        Some((trigger, content))
    } else {
        Some((children.item(index)?, children.item(index + 1)?))
    }
}

/// A single-mode Accordion can close a sibling item. Update the whole
/// group by pairing tree children with DOM children in render order.
fn sync_disclosure_group(tree: &AppTree, trigger_id: NodeId, trigger_element: &Element) {
    if composed_disclosure::sync(tree, trigger_id, trigger_element).unwrap_or(false) {
        return;
    }
    let Some(wrapper_id) = tree.get(trigger_id).and_then(|n| n.parent) else {
        return;
    };
    let accordion =
        trigger_element.get_attribute("data-slot").as_deref() == Some("accordion-trigger");
    let wrapper = if accordion {
        trigger_element
            .closest("[data-slot=accordion]")
            .ok()
            .flatten()
    } else {
        trigger_element.parent_element()
    };
    let Some(wrapper_element) = wrapper else {
        return;
    };
    let Some(children) = tree.get(wrapper_id).map(|n| n.children.clone()) else {
        return;
    };
    for (index, &child_id) in children.iter().enumerate() {
        let is_trigger = matches!(
            tree.get(child_id).map(|n| &n.kind),
            Some(NodeKind::Custom { type_name, .. }) if type_name == "disclosure_trigger"
        );
        if !is_trigger {
            continue;
        }
        let open = mikui_core::components::disclosure::is_disclosure_open(tree, child_id);
        let Some((dom_trigger, dom_content)) =
            disclosure_dom_pair(&wrapper_element, index as u32, accordion)
        else {
            continue;
        };
        let _ = dom_trigger.set_attribute("aria-expanded", if open { "true" } else { "false" });
        if let Some(glyph_span) = dom_trigger
            .query_selector(".disclosure-trigger-glyph")
            .ok()
            .flatten()
        {
            glyph_span.set_text_content(Some(if open { "v" } else { ">" }));
        }
        if let Ok(Some(path)) =
            dom_trigger.query_selector("[data-slot=accordion-trigger-icon] > path")
        {
            let _ = path.set_attribute("d", accordion_chevron_path(open));
        }
        if let Some(NodeKind::Custom { props, .. }) = tree.get(child_id).map(|node| &node.kind) {
            use mikui_core::components::disclosure;
            if let Some(text) = disclosure::preview_text(props) {
                if let Some(preview) = dom_trigger.previous_element_sibling() {
                    preview.set_text_content(Some(text));
                }
                if let Ok(Some(label)) = dom_trigger.query_selector("[data-disclosure-label]") {
                    label.set_text_content(Some(disclosure::active_label(props)));
                }
                if let Ok(Some(path)) = dom_trigger.query_selector("svg > path") {
                    let _ = path.set_attribute("d", accordion_chevron_path(open));
                }
            }
        }
        set_content_display(&dom_content, open);
    }
}

fn accordion_chevron_path(open: bool) -> &'static str {
    if open {
        "m6 15 6-6 6 6"
    } else {
        "m6 9 6 6 6-6"
    }
}

fn accordion_trigger_icon(document: &Document, open: bool) -> Result<Element, JsValue> {
    const SVG_NS: &str = "http://www.w3.org/2000/svg";
    let size = mikui_style::accordion::accordion(false).icon.to_string();
    let icon = document.create_element_ns(Some(SVG_NS), "svg")?;
    for (name, value) in [
        ("data-slot", "accordion-trigger-icon"),
        ("aria-hidden", "true"),
        ("focusable", "false"),
        ("width", size.as_str()),
        ("height", size.as_str()),
        ("viewBox", "0 0 24 24"),
        ("fill", "none"),
        ("stroke", "currentColor"),
        ("stroke-width", "2"),
        ("stroke-linecap", "round"),
        ("stroke-linejoin", "round"),
    ] {
        icon.set_attribute(name, value)?;
    }
    let path = document.create_element_ns(Some(SVG_NS), "path")?;
    path.set_attribute("d", accordion_chevron_path(open))?;
    icon.append_child(&path)?;
    Ok(icon)
}

/// Renders a `Collapsible`/`AccordionItem`'s trigger — the
/// `"disclosure_trigger"` `NodeKind::Custom` node (#672 round 4, finding
/// #1: closed Accordion/Collapsible content used to be structurally
/// absent from the tree, with no default-component-API path that could
/// ever re-open it). A plain `<button>`: native `click`/Enter/Space
/// activation needs no explicit keyboard handling at all here, unlike
/// [`render_context_menu_trigger`]'s own Enter-confirms-highlighted
/// gesture — this trigger's only gesture *is* an ordinary click, which a
/// `<button>` already turns Enter/Space into for free.
///
/// The Collapsible glyph (`>`/`v`) renders inside its own `<span aria-hidden="true">`
/// (review, same class as round 4's own DOM AlertDialog finding: setting
/// the whole button's `textContent` would fold the glyph into the
/// button's accessible name, e.g. `"v Section"`, which is redundant
/// noise once `aria-expanded` already states the open/closed fact) —
/// [`sync_disclosure_group`] only ever rewrites this span's own text,
/// never the trigger's label. Accordion uses a decorative trailing SVG
/// chevron and a heading supplied by its parent group.
fn render_disclosure_trigger(
    node: &mikui_runtime::Node,
    id: NodeId,
    props: &serde_json::Value,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let label = mikui_core::components::disclosure::active_label(props);
    let open = props.get("open").and_then(|v| v.as_bool()).unwrap_or(false);
    let disabled = props
        .get("disabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let button = document
        .create_element("button")?
        .dyn_into::<web_sys::HtmlButtonElement>()?;
    let accordion = props["accordion"] == true;
    button.set_type("button");
    button.set_disabled(disabled && !accordion);
    button.set_attribute("aria-expanded", if open { "true" } else { "false" })?;
    if accordion {
        button.set_class_name(node.class.raw());
        button.set_attribute("data-slot", "accordion-trigger")?;
        if disabled {
            button.set_attribute("aria-disabled", "true")?;
        }
        button.append_child(&document.create_text_node(label))?;
        let icon = accordion_trigger_icon(document, open)?;
        button.append_child(&icon)?;
    } else if props["composed"] == true {
        composed_disclosure::paint_button(document, &button, node, props)?;
    } else if props["preview"].is_object() {
        button.set_class_name(node.class.raw());
        let text = document.create_element("span")?;
        text.set_attribute("data-disclosure-label", "")?;
        text.set_text_content(Some(label));
        button.append_child(&text)?;
        let icon = accordion_trigger_icon(document, open)?;
        button.append_child(&icon)?;
    } else {
        let class = if node.class.raw().is_empty() {
            "btn btn-ghost disclosure-trigger".to_string()
        } else {
            format!("btn btn-ghost disclosure-trigger {}", node.class.raw())
        };
        button.set_class_name(&class);
        let glyph_span = document.create_element("span")?;
        glyph_span.set_class_name("disclosure-trigger-glyph");
        glyph_span.set_attribute("aria-hidden", "true")?;
        glyph_span.set_text_content(Some(if open { "v" } else { ">" }));
        button.append_child(&glyph_span)?;
        button.append_child(&document.create_text_node(&format!(" {label}")))?;
    }

    if !disabled {
        let node_index = id.index();
        let node_generation = id.generation();
        let owner_for_click = Rc::clone(owner);
        let button_for_click: Element = button.clone().into();
        let onclick = Closure::wrap(Box::new(move |_event: web_sys::MouseEvent| {
            let id = NodeId::from_raw(node_index, node_generation);
            let Some(action) = mikui_core::components::disclosure::toggle_disclosure(
                &mut owner_for_click.borrow_mut(),
                id,
            ) else {
                return;
            };
            if let Some(action) = action {
                let mut ctx = owner_for_click.borrow().actions().fire(action);
                if ctx.is_dirty() {
                    owner_for_click.borrow_mut().mark_dirty();
                }
                ctx.drain_emitted();
            }
            sync_disclosure_group(&owner_for_click.borrow(), id, &button_for_click);
        }) as Box<dyn FnMut(_)>);
        button.set_onclick(Some(onclick.as_ref().unchecked_ref()));
        windowed::keep_listener(onclick);
    }

    Ok(button.into())
}

fn render_input_otp(
    node: &mikui_runtime::Node,
    id: NodeId,
    props: &serde_json::Value,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let value = props.get("value").and_then(|v| v.as_str()).unwrap_or("");
    let length = props.get("length").and_then(|v| v.as_u64()).unwrap_or(6) as usize;
    let disabled = props
        .get("disabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    // A `<label>` wrapper, same as `render_toggle`'s own, so clicking any
    // painted slot focuses the real `<input>` with no JS of our own and
    // no CSS required for it to work (styling the slots to visually
    // overlap/overlay the input is still `mikui.css`'s job — this is
    // just why a *bare*, unstyled click already lands on the input).
    let wrapper = document.create_element("label")?;
    let class = if node.class.raw().is_empty() {
        "input-otp".to_string()
    } else {
        format!("input-otp {}", node.class.raw())
    };
    wrapper.set_class_name(&class);

    // `<span>`, not `<div>`: a `<label>`'s content model is phrasing
    // content only, and a `<div>` (flow content) directly inside one is
    // invalid HTML, even though most browsers render it anyway.
    let slot_row = document.create_element("span")?;
    slot_row.set_class_name("input-otp-slots");
    let chars: Vec<char> = value.chars().collect();
    let mut slots = Vec::with_capacity(length);
    for i in 0..length {
        let slot = document.create_element("span")?;
        slot.set_class_name("input-otp-slot");
        if let Some(ch) = chars.get(i) {
            slot.set_text_content(Some(&ch.to_string()));
        }
        slot_row.append_child(&slot)?;
        slots.push(slot);
    }
    set_active_input_otp_slot(&slots, chars.len());
    wrapper.append_child(&slot_row)?;

    let input = document
        .create_element("input")?
        .dyn_into::<web_sys::HtmlInputElement>()?;
    input.set_type("text");
    input.set_value(value);
    input.set_class_name("input-otp-input");
    // No `maxlength` here, deliberately: the browser truncates a *paste*
    // to `maxlength` before `oninput` ever fires — a paste of `"123-456"`
    // against `length=6` would arrive as `"123-45"` (cut before the
    // trailing digit, not after filtering the dash out), so
    // `replace_value`'s own filter-then-truncate pass would only ever
    // see `"12345"` and never complete. `replace_value` already does
    // the real truncation (and the digit filtering `maxlength` can't do
    // at all), so nothing here needs to cap length a second time, wrongly.
    input.set_attribute("inputmode", "numeric")?;
    input.set_attribute("autocomplete", "one-time-code")?;
    input.set_disabled(disabled);

    // Same "no handler installed on a disabled control" choice
    // `render_toggle` makes.
    if !disabled {
        let code = Rc::new(NativeCode {
            owner: Rc::clone(owner),
            id,
            input: input.clone(),
            native: Rc::new(NativeTextField::new(document)?),
            slots,
            composing: RefCell::default(),
            ending: Cell::new(false),
        });
        let composer: Rc<dyn Composer> = code.clone();
        crate::live_update::record_composer(owner, id, &composer);
        for name in ["input", "compositionstart", "compositionend", "blur"] {
            let code = Rc::clone(&code);
            let listener = Closure::wrap(Box::new(move |_: web_sys::Event| {
                if code.ending.get() {
                    return;
                }
                let start = match name {
                    "compositionstart" => {
                        code.start_composition();
                        return;
                    }
                    "input" if code.composing.borrow().is_some() => return,
                    "input" => None,
                    _ => match code.composing.borrow_mut().take() {
                        Some((start, _)) => Some(start),
                        None => return,
                    },
                };
                code.take_value(start);
            }) as Box<dyn FnMut(_)>);
            input.add_event_listener_with_callback(name, listener.as_ref().unchecked_ref())?;
            windowed::keep_event_listener(&input, name, listener);
        }
    }

    wrapper.append_child(&input)?;
    Ok(wrapper)
}

/// The single input of a one-time code without projected slots.
struct NativeCode {
    owner: Rc<RefCell<AppTree>>,
    id: NodeId,
    input: HtmlInputElement,
    native: Rc<NativeTextField>,
    slots: Vec<Element>,
    /// The text and selection at the start of a composition. Until it ends,
    /// nothing is filtered or written back.
    composing: RefCell<Option<(String, InputSelection)>>,
    ending: Cell<bool>,
}

impl NativeCode {
    fn start_composition(&self) {
        if self.composing.borrow().is_some() {
            return;
        }
        match self.native.read_selection(&self.input) {
            Ok(selection) => {
                *self.composing.borrow_mut() = Some((self.input.value(), selection));
            }
            Err(error) => web_sys::console::error_1(&error),
        }
    }

    /// Give the tree what the input holds, and show what the tree then holds.
    /// `start` is the text that a composition began with.
    fn take_value(&self, start: Option<String>) {
        let raw_value = self.input.value();
        // A cancelled composition shows the model, which the program may have
        // changed meanwhile.
        let value = if start.as_ref() == Some(&raw_value) {
            input_otp_value(&self.owner, self.id)
        } else {
            sync_input_otp(&self.owner, self.id, &raw_value, start.as_deref())
        };
        let Some(value) = value else {
            return;
        };
        self.input.set_value(&value);
        let chars: Vec<char> = value.chars().collect();
        for (i, slot) in self.slots.iter().enumerate() {
            slot.set_text_content(chars.get(i).map(|ch| ch.to_string()).as_deref());
        }
        set_active_input_otp_slot(&self.slots, chars.len());
    }
}

impl Composer for NativeCode {
    fn is_composing(&self) -> bool {
        !self.ending.get() && self.composing.borrow().is_some()
    }

    fn close(&self, confirm: bool) -> Result<bool, JsValue> {
        if !self.is_composing() {
            return Ok(false);
        }
        // Read before the browser may commit something on its way out.
        let shown = (self.input.value(), self.native.read_selection(&self.input)?);
        let (_, ended) = end_projected_composition(&self.input, &self.native, &self.ending);
        let Some(start) = self.composing.borrow_mut().take() else {
            return ended.map(|()| false);
        };
        let from = start.0.clone();
        let (text, selection) = if confirm { shown } else { start };
        self.input.set_value(&text);
        self.take_value(Some(from));
        if self.input.value() == text {
            self.native.write_selection(&self.input, &selection)?;
        }
        ended.map(|()| true)
    }
}

/// Drive `mikui_core::components::input_otp::replace_value` for the
/// `"input_otp"` node at `(index, generation)` in `owner` with the native
/// `<input>`'s own post-edit value, then fire whichever action it
/// returns — the `oninput` half of [`render_input_otp`]'s write-back,
/// mirroring [`sync_toggle`]. Returns the tree's own, now-sanitized
/// `value` prop (`None` only if `id` somehow isn't an `"input_otp"` node
/// any more), the same "read the authoritative result back" step
/// [`sync_slider`] takes for the same reason: `raw_value` may contain
/// characters `set_value` rejected (a plain `<input type="text">` has no
/// real enforcement of `inputmode="numeric"`), so what the tree actually
/// now holds can differ from what the native control's own `value` still
/// shows until the caller writes this back into it.
fn sync_input_otp(
    owner: &Rc<RefCell<AppTree>>,
    id: NodeId,
    raw_value: &str,
    start: Option<&str>,
) -> Option<String> {
    use mikui_core::components::input_otp::{replace_composed_value, replace_value};
    // Removing a focused input can blur it while the tree is being changed.
    let action = {
        let mut tree = owner.try_borrow_mut().ok()?;
        match start {
            Some(start) => replace_composed_value(&mut tree, id, raw_value, start),
            None => replace_value(&mut tree, id, raw_value),
        }
    };
    action?;
    if let Some(action_id) = action.flatten() {
        let mut ctx = owner.borrow().actions().fire(action_id);
        if ctx.is_dirty() {
            owner.borrow_mut().mark_dirty();
        }
        ctx.drain_emitted();
    }
    input_otp_value(owner, id)
}

/// The value that the tree holds for an `"input_otp"` node.
fn input_otp_value(owner: &Rc<RefCell<AppTree>>, id: NodeId) -> Option<String> {
    let tree = owner.try_borrow().ok()?;
    let node = tree.get(id)?;
    let mikui_runtime::NodeKind::Custom { props, .. } = &node.kind else {
        return None;
    };
    props
        .get("value")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

fn set_safe_href(anchor: &web_sys::HtmlAnchorElement, href: &str) -> Result<(), JsValue> {
    anchor.set_href(href);
    // Read the browser's resolved URL scheme before making the link live.
    if !matches!(
        anchor.protocol().as_str(),
        "http:" | "https:" | "file:" | "mailto:" | "tel:"
    ) {
        anchor.remove_attribute("href")?;
    }
    Ok(())
}

fn render_button(
    tree: &AppTree,
    node: &mikui_runtime::Node,
    b: &mikui_runtime::ButtonProps,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let details = b.details.as_deref();
    if let Some(href) = details.and_then(|d| d.href.as_deref()) {
        let link = document
            .create_element("a")?
            .dyn_into::<web_sys::HtmlAnchorElement>()?;
        if !b.disabled {
            set_safe_href(&link, href)?;
        }
        if details.is_some_and(|details| details.link_new_tab) {
            link.set_target("_blank");
            link.set_rel("noopener noreferrer");
        }
        paint_button_content(document, &link, node, b)?;
        return Ok(link.into());
    }
    let button = document
        .create_element("button")?
        .dyn_into::<web_sys::HtmlButtonElement>()?;
    button.set_type(button_type(tree, node.id));

    // Native disabled semantics suppress user activation. The public recipe
    // keeps pointer-events enabled so the button blocks controls beneath it.
    button.set_disabled(b.disabled);

    // The popup owns command styling and resolves the live action on selection.
    // A detached, closed or disabled item must never fire a stale action.
    if is_context_menu_item_button(tree, node) {
        button.set_text_content(Some(&b.label));
        button.set_class_name(node.class.raw());
        if b.disabled {
            button.set_attribute("aria-disabled", "true")?;
        }
        return Ok(button.into());
    }

    paint_button_content(document, &button, node, b)?;
    element_presentation::button_state(&button, tree, node.id, Rc::as_ptr(owner) as usize)?;

    let retained = crate::live_update::record_button(owner, tree, node)
        || live_view::managed_output(tree, node);
    // An owned Button can be enabled later, so install its listener once.
    // Ordinary rendering continues to skip listeners on disabled Buttons.
    if retained || !b.disabled {
        if let Some(action_id) = b.on_press {
            // Capture the action ID with an owned reference to its tree.
            // Different mounts can reuse the same raw ActionId (#305).
            let action_idx = action_id.index();
            let action_gen = action_id.generation();
            let owner = Rc::clone(owner);
            let id = node.id;
            // A callback can synchronously blur this button, and a blur
            // handler can dispatch another click to the same listener.
            // An immutable closure lets that click reach the guards below.
            let onclick = Closure::wrap(Box::new(move |event: web_sys::Event| {
                if retained {
                    // Explicit event dispatch can bypass native disabled
                    // activation. A click during a host update is also inert.
                    let enabled = owner.try_borrow().is_ok_and(|tree| {
                        matches!(tree.get(id).map(|node| &node.kind),
                            Some(NodeKind::Button(props)) if !props.disabled)
                    });
                    if !enabled
                        || event.current_target().is_none_or(|target| {
                            target
                                .unchecked_ref::<web_sys::HtmlButtonElement>()
                                .disabled()
                        })
                    {
                        return;
                    }
                }
                fire_action(&owner, action_idx, action_gen);
                if let Some(button) = event
                    .current_target()
                    .and_then(|target| target.dyn_into::<Element>().ok())
                {
                    if let Err(error) = element_presentation::dispatch(owner.clone(), id, &button) {
                        web_sys::console::error_1(&error);
                    }
                }
            }) as Box<dyn Fn(_)>);
            button.add_event_listener_with_callback("click", onclick.as_ref().unchecked_ref())?;
            windowed::keep_event_listener(&button, "click", onclick);
        }
    }

    Ok(button.into())
}

fn paint_button_content(
    document: &Document,
    element: &Element,
    node: &mikui_runtime::Node,
    b: &mikui_runtime::ButtonProps,
) -> Result<(), JsValue> {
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
    element.set_class_name(&class);

    let Some(details) = &b.details else {
        element.set_text_content(Some(&b.label));
        return Ok(());
    };
    if details.rounded {
        element.set_attribute("data-rounded", "true")?;
    }
    if details.loading.is_some() {
        element.set_attribute("aria-busy", "true")?;
    }
    let explicit_size = details.size.map(mikui_runtime::ButtonSize::as_str);
    let link = details.href.is_some();
    let metrics = mikui_style::button::sized(explicit_size, details.has_adornments(), link);
    if let Some(metrics) = metrics {
        let size = explicit_size.unwrap_or("default");
        element.set_attribute("data-size", size)?;
        apply_inline_button_style(element, b.variant, size, metrics, details)?;
    }
    // Adornments select a sized recipe even without an explicit size.
    let icon_size = metrics.map_or(0, |metrics| metrics.icon);
    if details.has_start() {
        add_button_adornment(
            document,
            element,
            details,
            mikui_runtime::ButtonIconPosition::Start,
            icon_size,
        )?;
    }
    if !b.label.is_empty() {
        element.append_child(&document.create_text_node(&b.label))?;
    }
    if let Some(text) = &details.end_text {
        let end = document.create_element("span")?;
        end.set_attribute("data-slot", "button-end-text")?;
        end.set_attribute("aria-hidden", "true")?;
        end.set_text_content(Some(text));
        element.append_child(&end)?;
    }
    if details.has_end() {
        add_button_adornment(
            document,
            element,
            details,
            mikui_runtime::ButtonIconPosition::End,
            icon_size,
        )?;
    }
    Ok(())
}

/// The measured sizes take their look from the stylesheet. `inline` is not
/// measured, so its element carries the values; another size has none of them.
fn apply_inline_button_style(
    element: &Element,
    variant: ButtonVariant,
    size: &str,
    metrics: mikui_style::button::ButtonMetrics,
    details: &mikui_runtime::ButtonDetails,
) -> Result<(), JsValue> {
    use mikui_style::button;

    let style = element.unchecked_ref::<web_sys::HtmlElement>().style();
    if size != "inline" {
        for index in (0..style.length()).rev() {
            let property = style.item(index);
            if property.starts_with("--button-") && property != "--button-icon-size" {
                style.remove_property(&property)?;
            }
        }
        return Ok(());
    }
    for (name, value) in [
        ("height", metrics.height as f32),
        ("font-size", metrics.font_size),
        ("gap", metrics.gap as f32),
        (
            "pad-start",
            metrics.padding_for(details.tightens_start()) as f32,
        ),
        (
            "pad-end",
            metrics.padding_for(details.tightens_end()) as f32,
        ),
        ("border-width", metrics.border as f32),
        ("pressed-offset", button::ACTIVE_OFFSET as f32),
        ("focus-width", button::FOCUS_WIDTH as f32),
        ("underline-offset", button::UNDERLINE_OFFSET as f32),
    ] {
        style.set_property(&format!("--button-{name}"), &format!("{value}px"))?;
    }
    // Without the property the rule's `line-height` is the surrounding one.
    if let mikui_style::element::Inheritable::Own(height) = metrics.line_height {
        style.set_property("--button-line-height", &format!("{height}px"))?;
    } else {
        style.remove_property("--button-line-height")?;
    }
    style.set_property("--button-font-weight", &metrics.font_weight.to_string())?;
    style.set_property(
        "--button-disabled-opacity",
        &button::DISABLED_OPACITY.to_string(),
    )?;
    let link = details.href.is_some();
    let decoration = if button::colors(variant.as_str(), false, true, link).underline_on_hover {
        "underline"
    } else {
        "none"
    };
    style.set_property("--button-hover-decoration", decoration)?;
    for (scheme, dark) in [("light", false), ("dark", true)] {
        let colors = button::colors(variant.as_str(), dark, true, link);
        // These variables name the page's foreground where the colour is
        // inherited.
        let own = |paint: button::ButtonPaint| {
            let text = match paint.text {
                mikui_style::element::Inheritable::Own(color) => color,
                mikui_style::element::Inheritable::Inherited => {
                    mikui_style::recipe::Token::Foreground.into()
                }
            };
            (paint.fill, text, paint.border)
        };
        let [idle, hover, expanded, expanded_hover] = [
            colors.idle,
            colors.hover,
            colors.expanded,
            colors.expanded_hover,
        ]
        .map(own);
        for (name, color) in [
            ("fill", idle.0),
            ("text", idle.1),
            ("border", idle.2),
            ("hover-fill", hover.0),
            ("hover-text", hover.1),
            ("focus-border", colors.focus_border),
            ("focus-ring", colors.focus_ring),
        ] {
            recipe::set_color(&style, &format!("--button-{scheme}-{name}"), color, dark)?;
        }
        // The stylesheet falls back to the idle and hover paint, so an open
        // button says its own only where one of the two differs. It has one
        // paint for both: the one at rest.
        let differs = expanded != idle || expanded_hover != hover;
        for (name, color) in [("expanded-fill", expanded.0), ("expanded-text", expanded.1)] {
            let property = format!("--button-{scheme}-{name}");
            if differs {
                recipe::set_color(&style, &property, color, dark)?;
            } else {
                style.remove_property(&property)?;
            }
        }
    }
    Ok(())
}

fn add_button_adornment(
    document: &Document,
    element: &Element,
    details: &mikui_runtime::ButtonDetails,
    position: mikui_runtime::ButtonIconPosition,
    size: u32,
) -> Result<(), JsValue> {
    use mikui_runtime::ButtonIconPosition::{End, Start};
    let (placement, glyph) = match position {
        Start => ("inline-start", &details.leading_icon),
        End => ("inline-end", &details.trailing_icon),
    };
    let adornment = if details.loading == Some(position) {
        spinner_element(document, "", size as f32)?
    } else if let Some(glyph) = glyph {
        icon::build_svg(document, size, glyph.document())?
    } else {
        return Ok(());
    };
    adornment.set_attribute("aria-hidden", "true")?;
    // `data-icon` is what makes a side's padding smaller.
    let attribute = if details.keep_text_padding && details.loading != Some(position) {
        "data-button-icon"
    } else {
        "data-icon"
    };
    adornment.set_attribute(attribute, placement)?;
    element.append_child(&adornment)?;
    Ok(())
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
/// Ordinary handlers are disposed with their mount's render scope;
/// `run()` keeps that scope alive for the page lifetime. Windowed buttons
/// release their handlers with their row.
/// The `ActionId` can go stale independently of the closure. Its
/// generation stops matching the tree's slot once the action has been
/// removed (`ActionRegistry::remove`, e.g. via `AppTree::remove_node`) —
/// expected when a button's DOM node outlives its tree-side removal because
/// only bounded ordinary removal is reconciled (#296). Registry
/// lookup treats a generation mismatch as "nothing to fire", leaving a
/// non-dirty `RuntimeCtx` with no emitted signals, so a stale click is a
/// silent no-op rather than firing a recycled slot's unrelated callback.
fn fire_action(owner: &Rc<RefCell<AppTree>>, index: u32, generation: u32) -> bool {
    let id = mikui_runtime::ActionId::from_raw(index, generation);
    // Clone the creation-time action before calling application code. A
    // callback may reorder/patch its mount or drop it during dispatch.
    let Ok(tree) = owner.try_borrow() else {
        return false;
    };
    let Some(action) = tree.actions().get(id).cloned() else {
        return false;
    };
    drop(tree);
    let mut ctx = mikui_runtime::RuntimeCtx::default();
    {
        // A nested click can reach the same action while its callback runs.
        // Guard the action itself so other actions and mounts can still fire.
        let Ok(mut handler) = action.try_borrow_mut() else {
            return false;
        };
        handler(&mut ctx);
    }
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
pub(crate) fn utf16_offset_to_byte_offset(s: &str, utf16_offset: usize) -> usize {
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
/// mirror image of [`InputSelection::byte_offsets`] reading them back out.
pub(crate) fn byte_offset_to_utf16_offset(s: &str, byte_offset: usize) -> usize {
    let mut utf16_count = 0usize;
    for (byte_idx, ch) in s.char_indices() {
        if byte_idx >= byte_offset {
            return utf16_count;
        }
        utf16_count += ch.len_utf16();
    }
    utf16_count
}

/// A control that a component projects, so that the mount cannot close its
/// composition through the tree alone.
pub(crate) trait Composer {
    /// `false` once a close has begun: the host's `blur` handler runs inside
    /// it, and a close from there does nothing.
    fn is_composing(&self) -> bool;
    /// Keep the composing text, or go back to the start. `false` when nothing
    /// composes. Called with the tree not borrowed.
    fn close(&self, confirm: bool) -> Result<bool, JsValue>;
}

/// End the browser's composition in a projected input, while `ending` tells
/// the control's own listeners to stand by. Returns whether focus left the
/// input for good, which those listeners did not see, and whether the browser
/// reported an error. The caller closes its composition either way.
fn end_projected_composition(
    input: &HtmlInputElement,
    native: &Rc<NativeTextField>,
    ending: &Cell<bool>,
) -> (bool, Result<(), JsValue>) {
    let focused =
        || crate::live_update::focused_element(input).as_ref() == Some(input.unchecked_ref());
    if !focused() {
        return (false, Ok(()));
    }
    ending.set(true);
    let ended = NativeEditor::Input(input.clone(), Rc::clone(native)).end_native_composition();
    ending.set(false);
    (!focused(), ended)
}

/// Focus without moving what the user looks at.
pub(crate) fn in_place() -> web_sys::FocusOptions {
    let options = web_sys::FocusOptions::new();
    options.set_prevent_scroll(true);
    options
}

/// A native editor that must show what the tree holds after a composition.
#[derive(Clone)]
pub(crate) enum NativeEditor {
    Input(HtmlInputElement, Rc<NativeTextField>),
    Area(web_sys::HtmlTextAreaElement),
}

impl NativeEditor {
    pub(crate) fn element(&self) -> &Element {
        match self {
            Self::Input(input, _) => input,
            Self::Area(area) => area,
        }
    }

    /// Make the browser end its own composition in the focused element, which
    /// only a loss of focus does reliably. It may commit text on the way.
    /// Focus comes back unless a blur handler gave it to something else.
    pub(crate) fn end_native_composition(&self) -> Result<(), JsValue> {
        match self {
            Self::Input(input, native) => native.blur(input)?,
            Self::Area(area) => area.blur()?,
        }
        if !crate::live_update::focus_is_free(self.element()) {
            return Ok(());
        }
        match self {
            Self::Input(input, native) => native.focus_in_place(input),
            Self::Area(area) => area.focus_with_options(&in_place()),
        }
    }

    /// Give the element this text and selection, with offsets in bytes of it.
    #[cfg(feature = "webgpu")]
    pub(crate) fn write(
        &self,
        value: &str,
        caret: usize,
        anchor: Option<usize>,
    ) -> Result<(), JsValue> {
        let selection = InputSelection::from_offsets(value, caret, anchor);
        match self {
            Self::Input(input, native) => {
                native.write_value(input, value)?;
                native.write_selection(input, &selection)
            }
            Self::Area(area) => {
                area.set_value(value);
                area.set_selection_range_with_direction(
                    selection.start,
                    selection.end,
                    &selection.direction,
                )
            }
        }
    }

    /// Whether the element's selection is the one [`Self::show`] gives it.
    #[cfg(feature = "webgpu")]
    pub(crate) fn shows_selection(&self, tree: &AppTree, id: NodeId) -> Result<bool, JsValue> {
        Ok(match (self, tree.get(id).map(|node| &node.kind)) {
            (Self::Input(input, native), Some(NodeKind::TextField(field))) => {
                let selection =
                    InputSelection::from_offsets(&field.value, field.caret, field.anchor);
                native.read_selection(input)?.matches(&selection)
            }
            (Self::Area(area), Some(NodeKind::Custom { props, .. })) => {
                let value = props["value"].as_str().unwrap_or("");
                let selection = area_selection(props, value, &normalize_newlines(value));
                read_textarea_selection(area)?.matches(&selection)
            }
            _ => true,
        })
    }

    /// Write the tree's text and selection where the element differs, so
    /// that a later `input` event does not report old text as the user's.
    pub(crate) fn show(&self, tree: &AppTree, id: NodeId) -> Result<(), JsValue> {
        let Some(node) = tree.get(id) else {
            return Ok(());
        };
        match (self, &node.kind) {
            (Self::Input(input, native), NodeKind::TextField(field)) => {
                // Keep a text that is no number yet: a write would erase it.
                let unfinished = native.is_number(input)? && input.validity().bad_input();
                if !unfinished && native.read_value(input)? != field.value {
                    native.write_value(input, &field.value)?;
                }
                let selection =
                    InputSelection::from_offsets(&field.value, field.caret, field.anchor);
                if !native.read_selection(input)?.matches(&selection) {
                    native.write_selection(input, &selection)?;
                }
            }
            (Self::Area(area), NodeKind::Custom { props, .. }) => {
                let value = props["value"].as_str().unwrap_or("");
                let shown = normalize_newlines(value);
                if area.value() != shown {
                    area.set_value(value);
                }
                let selection = area_selection(props, value, &shown);
                if !read_textarea_selection(area)?.matches(&selection) {
                    area.set_selection_range_with_direction(
                        selection.start,
                        selection.end,
                        &selection.direction,
                    )?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// The selection a `<textarea>` showing `shown`, the normalized `value`, has
/// for the offsets of `props`: it counts each line break once.
fn area_selection(props: &serde_json::Value, value: &str, shown: &str) -> InputSelection {
    let offset = |key: &str| {
        props[key].as_u64().map(|at| {
            let at = (at as usize).min(value.len());
            value
                .get(..at)
                .map_or(at, |before| normalize_newlines(before).len())
        })
    };
    InputSelection::from_offsets(shown, offset("caret").unwrap_or(0), offset("anchor"))
}

/// Line breaks as a `<textarea>` gives them back.
pub(crate) fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// The byte offset in `raw` of the byte offset `at` in its normalized text.
pub(crate) fn raw_offset(raw: &str, at: usize) -> usize {
    let bytes = raw.as_bytes();
    let mut offset = 0;
    for _ in 0..at {
        if offset >= bytes.len() {
            break;
        }
        offset += if bytes[offset..].starts_with(b"\r\n") {
            2
        } else {
            1
        };
    }
    offset
}

/// The user's edit of a textarea, as the element reports it. `start` is the
/// text that the composition began with.
pub(crate) fn edit_native_textarea(
    tree: &mut AppTree,
    id: NodeId,
    value: String,
    caret: usize,
    anchor: Option<usize>,
    start: Option<String>,
) -> bool {
    let start = start.filter(|_| tree.is_composing(id));
    mikui_core::components::textarea::edit(tree, id, |state| {
        // Line breaks that only the element rewrote are not the user's change.
        // Composing text replaced them in the tree, so a return to the start
        // is checked against the start.
        let unchanged = start
            .as_deref()
            .into_iter()
            .chain([state.text()])
            .find(|text| normalize_newlines(text) == value)
            .map(str::to_owned);
        *state = if let Some(text) = unchanged {
            let caret = raw_offset(&text, caret);
            let anchor = anchor.map(|at| raw_offset(&text, at));
            mikui_core::headless::TextareaEditState::from_parts(text, caret, anchor)
        } else {
            mikui_core::headless::TextareaEditState::from_parts(value, caret, anchor)
        };
    })
}

enum TextFieldChange {
    Value(String, usize, Option<usize>),
    AreaValue {
        value: String,
        caret: usize,
        anchor: Option<usize>,
        start: Option<String>,
    },
    /// The last value of an element that is disabled: only an open composition
    /// takes it.
    IfComposing(Box<TextFieldChange>),
    BeginComposition,
    EndComposition(Option<NativeEditor>),
    Focus,
    Blur,
}

impl TextFieldChange {
    /// The value read when a composition ends or the element loses focus.
    fn last(self, enabled: bool) -> Self {
        if enabled {
            self
        } else {
            Self::IfComposing(Box::new(self))
        }
    }

    fn apply(self, tree: &mut AppTree, id: NodeId) -> bool {
        match self {
            Self::Value(value, caret, anchor) => tree.edit_text_field(id, &value, caret, anchor),
            Self::AreaValue {
                value,
                caret,
                anchor,
                start,
            } => edit_native_textarea(tree, id, value, caret, anchor, start),
            Self::IfComposing(change) => tree.is_composing(id) && change.apply(tree, id),
            Self::BeginComposition => {
                tree.begin_text_composition(id);
                false
            }
            Self::EndComposition(editor) => {
                // Without an open composition the element is already right.
                if tree.is_composing(id) {
                    tree.end_text_composition(id);
                    if let Some(Err(error)) = editor.map(|editor| editor.show(tree, id)) {
                        web_sys::console::error_1(&error);
                    }
                }
                false
            }
            Self::Focus => tree.focus_text_field(id),
            Self::Blur => tree.focused_text_field() == Some(id) && tree.blur_text_field(),
        }
    }
}

struct PendingTextFieldEvents {
    owner: Rc<RefCell<AppTree>>,
    events: RefCell<Vec<(NodeId, TextFieldChange)>>,
}

thread_local! {
    static PENDING_TEXT_FIELD_EVENTS: RefCell<Vec<Rc<PendingTextFieldEvents>>> = const { RefCell::new(Vec::new()) };
}

/// Capture synchronous native events without releasing a retained edit's tree guard.
/// Each operation has its own owner and queue so nested independent mounts
/// cannot drain or overwrite one another's events, even with equal node IDs.
pub(crate) struct TextFieldEventGuard(Rc<PendingTextFieldEvents>);

impl TextFieldEventGuard {
    pub(crate) fn new(owner: &Rc<RefCell<AppTree>>) -> Self {
        let pending = Rc::new(PendingTextFieldEvents {
            owner: owner.clone(),
            events: RefCell::new(Vec::new()),
        });
        PENDING_TEXT_FIELD_EVENTS.with_borrow_mut(|queues| queues.push(pending.clone()));
        Self(pending)
    }

    pub(crate) fn has_events(&self) -> bool {
        !self.0.events.borrow().is_empty()
    }

    pub(crate) fn discard_value(&self, id: NodeId) {
        self.0.events.borrow_mut().retain(|(target, change)| {
            *target != id
                || !matches!(
                    change,
                    TextFieldChange::Value(..) | TextFieldChange::AreaValue { .. }
                )
        });
    }

    pub(crate) fn commit(self, tree: &mut AppTree) {
        for (id, change) in self.0.events.take() {
            // Removed generations are inert, including the departing blur.
            if tree.get(id).is_some() {
                change.apply(tree, id);
            }
        }
    }
}

impl Drop for TextFieldEventGuard {
    fn drop(&mut self) {
        // A failed native edit discards its events without runtime writes.
        // No queue or owner survives the operation, including on early return.
        PENDING_TEXT_FIELD_EVENTS.with_borrow_mut(|queues| {
            queues.retain(|pending| !Rc::ptr_eq(pending, &self.0));
        });
    }
}

/// Apply one native event's changes together, then fire what they queued, so a
/// handler sees the settled tree.
fn update_text_field(
    owner: &Rc<RefCell<AppTree>>,
    id: NodeId,
    changes: impl IntoIterator<Item = TextFieldChange>,
) -> bool {
    if let Ok(mut tree) = owner.try_borrow_mut() {
        let mut changed = false;
        for change in changes {
            changed |= change.apply(&mut tree, id);
        }
        drop(tree);
        fire_action_reports(owner);
        return changed;
    }
    PENDING_TEXT_FIELD_EVENTS.with_borrow(|queues| {
        if let Some(pending) = queues
            .iter()
            .rev()
            .find(|pending| Rc::ptr_eq(&pending.owner, owner))
        {
            let changes = changes.into_iter().map(|change| (id, change));
            pending.events.borrow_mut().extend(changes);
        }
    });
    false
}

/// Fire the change handlers that user edits queued, holding no borrow of the
/// tree while one runs. A handler can cause further edits of the same field;
/// the loop already running picks them up, after that handler returns.
pub(crate) fn fire_action_reports(owner: &Rc<RefCell<AppTree>>) {
    thread_local! {
        static FIRING: RefCell<Vec<*const RefCell<AppTree>>> = const { RefCell::new(Vec::new()) };
    }
    let key = Rc::as_ptr(owner);
    if FIRING.with_borrow(|firing| firing.contains(&key)) {
        return;
    }
    FIRING.with_borrow_mut(|firing| firing.push(key));
    loop {
        let next = owner
            .try_borrow_mut()
            .ok()
            .and_then(|mut tree| tree.take_action_report());
        let Some((id, value)) = next else {
            break;
        };
        let action = owner
            .try_borrow()
            .ok()
            .and_then(|tree| tree.actions().get(id).cloned());
        let mut ctx = mikui_runtime::RuntimeCtx::with_value(value);
        if let Some(action) = action {
            if let Ok(mut handler) = action.try_borrow_mut() {
                handler(&mut ctx);
            }
        }
        if ctx.is_dirty() {
            if let Ok(mut tree) = owner.try_borrow_mut() {
                tree.mark_dirty();
            }
        }
    }
    FIRING.with_borrow_mut(|firing| firing.retain(|&other| other != key));
}

/// HTMLInputElement operations from the input's realm. Listeners capture
/// these functions at render time and use the event's current target as the
/// receiver, so they neither retain a DOM node nor resolve descriptors per event.
pub(crate) struct NativeTextField {
    input_type: js_sys::Function,
    get_attribute: js_sys::Function,
    set_attribute: js_sys::Function,
    remove_attribute: js_sys::Function,
    set_attribute_ns: js_sys::Function,
    remove_attribute_ns: js_sys::Function,
    focus: js_sys::Function,
    blur: js_sys::Function,
    value_getter: js_sys::Function,
    value_setter: js_sys::Function,
    selection_start: js_sys::Function,
    selection_end: js_sys::Function,
    selection_direction: js_sys::Function,
    set_selection_start: js_sys::Function,
    set_selection_end: js_sys::Function,
    set_selection_direction: js_sys::Function,
    set_selection_range: js_sys::Function,
    set_range_text: js_sys::Function,
}

impl NativeTextField {
    pub(crate) fn new(document: &Document) -> Result<Self, JsValue> {
        let missing = || JsValue::from_str("Native TextField operations unavailable");
        // Documents without a browsing context can use the current window's
        // prototype. Web IDL receiver checks accept inputs across realms.
        let window = document
            .default_view()
            .or_else(web_sys::window)
            .ok_or_else(missing)?;
        let prototype = |name: &str| {
            let constructor = js_sys::Reflect::get(&window, &name.into())?;
            let prototype = js_sys::Reflect::get(&constructor, &"prototype".into())?;
            js_sys::Object::try_from(&prototype)
                .cloned()
                .ok_or_else(missing)
        };
        let input = prototype("HTMLInputElement")?;
        let element = prototype("Element")?;
        let html_element = prototype("HTMLElement")?;
        let function = |object: &JsValue, name: &str| {
            js_sys::Reflect::get(object, &name.into())?
                .dyn_into::<js_sys::Function>()
                .map_err(|_| missing())
        };
        let accessor = |property: &str, name: &str| {
            let descriptor =
                js_sys::Reflect::get_own_property_descriptor(&input, &property.into())?;
            function(&descriptor, name)
        };
        Ok(Self {
            input_type: accessor("type", "get")?,
            get_attribute: function(&element, "getAttribute")?,
            set_attribute: function(&element, "setAttribute")?,
            remove_attribute: function(&element, "removeAttribute")?,
            set_attribute_ns: function(&element, "setAttributeNS")?,
            remove_attribute_ns: function(&element, "removeAttributeNS")?,
            focus: function(&html_element, "focus")?,
            blur: function(&html_element, "blur")?,
            value_getter: accessor("value", "get")?,
            value_setter: accessor("value", "set")?,
            selection_start: accessor("selectionStart", "get")?,
            selection_end: accessor("selectionEnd", "get")?,
            selection_direction: accessor("selectionDirection", "get")?,
            set_selection_start: accessor("selectionStart", "set")?,
            set_selection_end: accessor("selectionEnd", "set")?,
            set_selection_direction: accessor("selectionDirection", "set")?,
            set_selection_range: function(&input, "setSelectionRange")?,
            set_range_text: function(&input, "setRangeText")?,
        })
    }

    fn lacks_selection_api(&self, input: &HtmlInputElement) -> Result<bool, JsValue> {
        Ok(matches!(
            self.input_type.call0(input)?.as_string().as_deref(),
            Some("email" | "number" | "time")
        ))
    }

    fn is_number(&self, input: &HtmlInputElement) -> Result<bool, JsValue> {
        Ok(self.input_type.call0(input)?.as_string().as_deref() == Some("number"))
    }

    pub(crate) fn is_text(&self, input: &HtmlInputElement) -> Result<bool, JsValue> {
        Ok(self.input_type.call0(input)?.as_string().as_deref() == Some("text"))
    }

    pub(crate) fn read_attribute(
        &self,
        input: &HtmlInputElement,
        name: &str,
    ) -> Result<Option<String>, JsValue> {
        let value = self.get_attribute.call1(input, &name.into())?;
        if value.is_null() {
            Ok(None)
        } else {
            value
                .as_string()
                .map(Some)
                .ok_or_else(|| JsValue::from_str("Invalid native TextField attribute"))
        }
    }

    pub(crate) fn is_enabled(&self, input: &HtmlInputElement) -> bool {
        matches!(self.read_attribute(input, "disabled"), Ok(None))
    }

    pub(crate) fn write_attribute(
        &self,
        input: &HtmlInputElement,
        name: &str,
        value: Option<&str>,
    ) -> Result<(), JsValue> {
        match value {
            Some(value) => self.set_attribute.call2(input, &name.into(), &value.into()),
            None => self.remove_attribute.call1(input, &name.into()),
        }
        .map(|_| ())
    }

    // Keep an independent captured path for rollback if an attribute write
    // throws after mutating the element.
    pub(crate) fn restore_attribute(
        &self,
        input: &HtmlInputElement,
        name: &str,
        value: Option<&str>,
    ) {
        if self
            .read_attribute(input, name)
            .as_ref()
            .map(|attribute| attribute.as_deref())
            != Ok(value)
        {
            let _ = match value {
                Some(value) => {
                    self.set_attribute_ns
                        .call3(input, &JsValue::NULL, &name.into(), &value.into())
                }
                None => self
                    .remove_attribute_ns
                    .call2(input, &JsValue::NULL, &name.into()),
            };
        }
    }

    pub(crate) fn focus(&self, target: &Element) -> Result<(), JsValue> {
        self.focus.call0(target).map(|_| ())
    }

    fn focus_in_place(&self, target: &Element) -> Result<(), JsValue> {
        self.focus.call1(target, in_place().as_ref()).map(|_| ())
    }

    pub(crate) fn blur(&self, target: &Element) -> Result<(), JsValue> {
        self.blur.call0(target).map(|_| ())
    }

    pub(crate) fn read_value(&self, input: &HtmlInputElement) -> Result<String, JsValue> {
        self.value_getter
            .call0(input)?
            .as_string()
            .ok_or_else(|| JsValue::from_str("Invalid native TextField value"))
    }

    pub(crate) fn write_value(&self, input: &HtmlInputElement, value: &str) -> Result<(), JsValue> {
        self.value_setter.call1(input, &value.into()).map(|_| ())
    }

    pub(crate) fn restore_value(
        &self,
        input: &HtmlInputElement,
        value: &str,
    ) -> Result<(), JsValue> {
        // The value setter may have thrown after changing the value.
        self.set_range_text
            .call3(input, &value.into(), &0.into(), &u32::MAX.into())
            .map(|_| ())
    }

    pub(crate) fn read_selection(
        &self,
        input: &HtmlInputElement,
    ) -> Result<InputSelection, JsValue> {
        if self.lacks_selection_api(input)? {
            let end = self.read_value(input)?.encode_utf16().count() as u32;
            return Ok(InputSelection {
                start: end,
                end,
                direction: "none".into(),
            });
        }
        let start = self.selection_start.call0(input)?.as_f64();
        let end = self.selection_end.call0(input)?.as_f64();
        let direction = self.selection_direction.call0(input)?.as_string();
        let (Some(start), Some(end), Some(direction)) = (start, end, direction) else {
            return Err(JsValue::from_str("Invalid native TextField selection"));
        };
        Ok(InputSelection {
            start: start as u32,
            end: end as u32,
            direction,
        })
    }

    pub(crate) fn write_selection(
        &self,
        input: &HtmlInputElement,
        selection: &InputSelection,
    ) -> Result<(), JsValue> {
        if self.lacks_selection_api(input)? {
            return Ok(());
        }
        self.set_selection_range
            .call3(
                input,
                &selection.start.into(),
                &selection.end.into(),
                &selection.direction.as_str().into(),
            )
            .map(|_| ())
    }

    pub(crate) fn restore_selection(
        &self,
        input: &HtmlInputElement,
        selection: &InputSelection,
    ) -> Result<(), JsValue> {
        // Restore through independent accessors if the range method was the
        // operation that failed. Set the end first so start is clamped
        // against the restored end.
        self.set_selection_end.call1(input, &selection.end.into())?;
        self.set_selection_start
            .call1(input, &selection.start.into())?;
        self.set_selection_direction
            .call1(input, &selection.direction.as_str().into())
            .map(|_| ())
    }
}

#[derive(Clone)]
pub(crate) struct InputSelection {
    start: u32,
    end: u32,
    direction: String,
}

impl InputSelection {
    /// The selection for the tree's byte offsets into `value`.
    fn from_offsets(value: &str, caret: usize, anchor: Option<usize>) -> Self {
        let caret_utf16 = byte_offset_to_utf16_offset(value, caret) as u32;
        let (start, end, direction) = match anchor {
            Some(anchor) => {
                let anchor_utf16 = byte_offset_to_utf16_offset(value, anchor) as u32;
                if caret <= anchor {
                    (caret_utf16, anchor_utf16, "backward")
                } else {
                    (anchor_utf16, caret_utf16, "forward")
                }
            }
            None => (caret_utf16, caret_utf16, "none"),
        };
        Self {
            start,
            end,
            direction: direction.into(),
        }
    }

    pub(crate) fn matches(&self, other: &Self) -> bool {
        // Browsers may normalize direction when the selection is collapsed.
        self.start == other.start
            && self.end == other.end
            && (self.start == self.end || self.direction == other.direction)
    }

    pub(crate) fn clamped_to(&self, value: &str) -> Self {
        let normalize = |offset| {
            let byte = utf16_offset_to_byte_offset(value, offset as usize);
            byte_offset_to_utf16_offset(value, byte) as u32
        };
        Self {
            start: normalize(self.start),
            end: normalize(self.end),
            direction: self.direction.clone(),
        }
    }

    /// A browser takes an offset inside a surrogate pair, and `byte_offsets`
    /// moves it up. Move a start down first, so that a range takes the whole
    /// character and a caret goes to its start.
    #[cfg(feature = "webgpu")]
    pub(crate) fn whole_characters(mut self, value: &str) -> Self {
        let unit = value.encode_utf16().nth(self.start as usize);
        if unit.is_some_and(|unit| (0xDC00..0xE000).contains(&unit)) {
            if self.end == self.start {
                self.end -= 1;
            }
            self.start -= 1;
        }
        self
    }

    pub(crate) fn byte_offsets(&self, value: &str) -> (usize, Option<usize>) {
        let start = utf16_offset_to_byte_offset(value, self.start as usize);
        let end = utf16_offset_to_byte_offset(value, self.end as usize);
        match self.direction.as_str() {
            _ if start == end => (start, None),
            "backward" => (start, Some(end)),
            _ => (end, Some(start)),
        }
    }
}

/// Read the native value and directional selection, as a change of the tree.
/// Browsers may accept a UTF-16 offset inside a surrogate pair. Move those
/// endpoints to the same character boundary used for the tree's byte offsets.
fn read_text_field_event(
    owner: &Rc<RefCell<AppTree>>,
    event: &web_sys::Event,
    composing: bool,
    native: &NativeTextField,
) -> Option<TextFieldChange> {
    let target = event.current_target()?;
    if !native.is_enabled(target.unchecked_ref()) {
        return None;
    }
    read_text_field(owner, event, composing, native)
}

/// As [`read_text_field_event`], for an event that ends a composition: one
/// that is still open takes the text of a disabled input too.
fn read_last_text_field_event(
    owner: &Rc<RefCell<AppTree>>,
    event: &web_sys::Event,
    composing: bool,
    native: &NativeTextField,
) -> Option<TextFieldChange> {
    let target = event.current_target()?;
    let enabled = native.is_enabled(target.unchecked_ref());
    read_text_field(owner, event, composing, native).map(|value| value.last(enabled))
}

fn read_text_field(
    owner: &Rc<RefCell<AppTree>>,
    event: &web_sys::Event,
    composing: bool,
    native: &NativeTextField,
) -> Option<TextFieldChange> {
    let target = event.current_target()?;
    // These listeners run on the input they were installed on, including
    // inputs from another realm where an instanceof check would fail.
    let input: &HtmlInputElement = target.unchecked_ref();
    // A number input gives "" for a text that is no number, and for a value of
    // the application that is none. Only the user's edit to a number, or to an
    // empty input, is a change.
    if native.is_number(input).unwrap_or(false)
        && (event.type_() != "input" || input.validity().bad_input())
    {
        return None;
    }
    let (Ok(value), Ok(selection)) = (native.read_value(input), native.read_selection(input))
    else {
        return None;
    };
    // A retained transaction owns the native state until it commits or rolls
    // back. Its synchronous events can queue model changes without DOM writes.
    if !composing && owner.try_borrow().is_ok() {
        let normalized = selection.clamped_to(&value);
        if !normalized.matches(&selection) {
            let _ = native.write_selection(input, &normalized);
        }
    }
    let (caret, anchor) = selection.byte_offsets(&value);
    Some(TextFieldChange::Value(value, caret, anchor))
}

/// The input a listener runs on, to write the tree's text back to it.
fn input_editor(event: &web_sys::Event, native: &Rc<NativeTextField>) -> Option<NativeEditor> {
    let input = event.current_target()?.unchecked_into();
    Some(NativeEditor::Input(input, Rc::clone(native)))
}

/// Focus the `TextField` node at `(index, generation)` as `owner`'s one
/// live [`mikui_runtime::AppTree::focused_text_field`] (#312). Called from
/// a `TextField`'s `onfocus` closure installed in [`render_text_field`].
fn focus_text_field(owner: &Rc<RefCell<AppTree>>, index: u32, generation: u32) -> bool {
    let id = NodeId::from_raw(index, generation);
    update_text_field(owner, id, [TextFieldChange::Focus])
}

pub(crate) fn configure_text_input(
    input: &HtmlInputElement,
    field: &mikui_runtime::TextFieldProps,
) {
    use mikui_runtime::TextFieldKind;
    input.set_type(match field.kind {
        TextFieldKind::Text => "text",
        TextFieldKind::Email => "email",
        TextFieldKind::Password => "password",
        TextFieldKind::Time => "time",
        TextFieldKind::Search => "search",
        TextFieldKind::Url => "url",
        TextFieldKind::Tel => "tel",
        TextFieldKind::Number => "number",
        TextFieldKind::File => "file",
    });
    if field.kind == TextFieldKind::Time {
        input.set_step("1");
    }
    input.set_required(field.required);
}

pub(crate) fn button_type(tree: &AppTree, id: NodeId) -> &'static str {
    if mikui_core::headless::form::role(tree, id) == Some(mikui_core::headless::form::Role::Submit)
    {
        "submit"
    } else {
        "button"
    }
}

fn write_text_field_selection(
    native: &NativeTextField,
    input: &HtmlInputElement,
    field: &mikui_runtime::TextFieldProps,
) -> Result<(), JsValue> {
    // #329: restore the supplied `caret`/`anchor`, not just `value` —
    // `set_value` alone always leaves the native caret at the end.
    // `caret`/`anchor` mirror `InputSelection::byte_offsets`: equal (or no
    // `anchor`) is a collapsed caret; otherwise the smaller of the two is
    // `selectionStart` and `selectionDirection` says which end `caret`
    // actually is.
    native.write_selection(
        input,
        &InputSelection::from_offsets(&field.value, field.caret, field.anchor),
    )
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
    tree: &AppTree,
    node: &mikui_runtime::Node,
    field: &mikui_runtime::TextFieldProps,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    use mikui_runtime::TextFieldKind;
    if field.kind == TextFieldKind::File {
        return file_input::render(document, node, field).map(Into::into);
    }
    let input: HtmlInputElement = create_html_element(document, "input")?;
    configure_text_input(&input, field);
    let native = Rc::new(NativeTextField::new(document)?);
    native.write_value(&input, &field.value)?;
    input.set_placeholder(&field.placeholder);
    input.set_disabled(field.disabled);
    input.set_read_only(class_has_token(node.class.raw(), "readonly"));

    // #405: `id` is how a `<label for="...">` associates with this field
    // and how autofill/test automation targets it — no-op (attribute left
    // unset) when absent, matching every other optional field above.
    if let Some(id) = &field.id {
        input.set_id(id);
    }

    write_text_field_selection(&native, &input, field)?;

    let class = if node.class.raw().is_empty() {
        "text-field".to_string()
    } else {
        format!("text-field {}", node.class.raw())
    };
    input.set_class_name(&class);

    if field.invalid {
        input.set_attribute("aria-invalid", "true")?;
    } else {
        input.remove_attribute("aria-invalid")?;
    }

    // Retained inputs install their listeners once, including when mounted
    // disabled, so enabling one does not replace the input or its owner.
    let retained = crate::live_update::record_text_field(owner, tree, node, &native);
    if retained || !field.disabled {
        let node_idx = node.id.index();
        let node_gen = node.id.generation();

        let composing = Rc::new(Cell::new(false));
        // Track the composition across selection and keyboard events, which
        // may arrive while the browser is still editing the composition range.
        for (name, active) in [("compositionstart", true), ("compositionend", false)] {
            let owner = Rc::clone(owner);
            let native = Rc::clone(&native);
            let composing = Rc::clone(&composing);
            let id = node.id;
            let listener = Closure::wrap(Box::new(move |event: web_sys::Event| {
                composing.set(active);
                if active {
                    update_text_field(&owner, id, [TextFieldChange::BeginComposition]);
                } else {
                    // The final text first, so the one report carries it.
                    let value = read_last_text_field_event(&owner, &event, false, &native);
                    let end = TextFieldChange::EndComposition(input_editor(&event, &native));
                    let changes = value.into_iter().chain([end]);
                    update_text_field(&owner, id, changes);
                }
            }) as Box<dyn FnMut(_)>);
            input.add_event_listener_with_callback(name, listener.as_ref().unchecked_ref())?;
            windowed::keep_event_listener(&input, name, listener);
        }

        let owner_for_focus = Rc::clone(owner);
        let native_on_focus = Rc::clone(&native);
        let onfocus = Closure::wrap(Box::new(move |event: web_sys::Event| {
            if event
                .current_target()
                .is_some_and(|target| native_on_focus.is_enabled(target.unchecked_ref()))
            {
                focus_text_field(&owner_for_focus, node_idx, node_gen);
            }
        }) as Box<dyn FnMut(_)>);
        input.add_event_listener_with_callback("focus", onfocus.as_ref().unchecked_ref())?;
        windowed::keep_event_listener(&input, "focus", onfocus);

        let owner_for_blur = Rc::clone(owner);
        let native_on_blur = Rc::clone(&native);
        let composing_on_blur = Rc::clone(&composing);
        let id = node.id;
        let onblur = Closure::wrap(Box::new(move |event: web_sys::Event| {
            let value = read_last_text_field_event(
                &owner_for_blur,
                &event,
                composing_on_blur.get(),
                &native_on_blur,
            );
            // Browsers may send no `compositionend` to a field losing focus.
            let end = TextFieldChange::EndComposition(input_editor(&event, &native_on_blur));
            let changes = value.into_iter().chain([end, TextFieldChange::Blur]);
            update_text_field(&owner_for_blur, id, changes);
        }) as Box<dyn FnMut(_)>);
        input.add_event_listener_with_callback("blur", onblur.as_ref().unchecked_ref())?;
        windowed::keep_event_listener(&input, "blur", onblur);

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
        for name in ["input", "selectionchange", "keyup", "mouseup"] {
            let owner = Rc::clone(owner);
            let native = Rc::clone(&native);
            let composing = Rc::clone(&composing);
            let listener = Closure::wrap(Box::new(move |event: web_sys::Event| {
                if let Some(change) =
                    read_text_field_event(&owner, &event, composing.get(), &native)
                {
                    update_text_field(&owner, id, [change]);
                }
            }) as Box<dyn FnMut(_)>);
            input.add_event_listener_with_callback(name, listener.as_ref().unchecked_ref())?;
            windowed::keep_event_listener(&input, name, listener);
        }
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
            if let Some(alt) = &img.alt {
                el.set_attribute("alt", alt)?;
            }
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

    // #582: `sync_input_otp` takes a plain `&str`, never a DOM element
    // (unlike `sync_slider`/`sync_segmented_select`, which need a real
    // `web_sys::HtmlInputElement`/button list to read back from or
    // update) — it's just as pure-Rust as `utf16_offset_to_byte_offset`
    // below, so it can be unit-tested the same way, natively, rather
    // than needing `tests/web_smoke.rs`'s DOM harness.
    #[test]
    fn sync_input_otp_filters_a_pasted_dash_and_fires_on_complete_exactly_once() {
        use mikui_core::components::{InputOtp, Mikui as CoreMikui};
        use std::cell::Cell;

        let fired = Rc::new(Cell::new(0u32));
        let fired_in = Rc::clone(&fired);
        let core = CoreMikui::new().child(InputOtp::new(4).on_complete(move || {
            fired_in.set(fired_in.get() + 1);
        }));
        let (tree, _registry) = core.into_parts();
        let owner = Rc::new(RefCell::new(tree));
        let id = {
            let tree = owner.borrow();
            let root = tree.get(tree.root()).unwrap();
            root.children[0]
        };

        // "12-34" against length 4 — the real-world SMS-autofill shape
        // `HeadlessInputOtp::paste`'s own doc names — proves this goes
        // through `replace_value`'s filter pass, not a naive truncate
        // (which `maxlength` alone, if it were still set, would only
        // ever hand this function `"12-3"`).
        let result = sync_input_otp(&owner, id, "12-34", None);
        assert_eq!(result, Some("1234".to_string()));
        assert_eq!(fired.get(), 1, "on_complete must fire once the value fills");

        // Re-reporting the same already-complete value is a no-op, not
        // a refire — the native `<input>`'s `oninput` can fire again
        // with an unchanged value.
        let unchanged = sync_input_otp(&owner, id, "1234", None);
        assert_eq!(unchanged, Some("1234".to_string()));
        assert_eq!(fired.get(), 1);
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

#[cfg(all(test, target_arch = "wasm32"))]
#[path = "render/button_style_tests.rs"]
mod button_style_tests;
