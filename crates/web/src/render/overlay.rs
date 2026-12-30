//! Browser projection for ordinary floating Views. Core owns the open stack,
//! geometry, dismissal and focus targets. The browser owns its top layer,
//! sequential focus and the native controls inside each View.

use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
    time::Duration,
};

use js_sys::WeakMap;
use mikui_core::components::overlay::{self, Bounds, Edge, Input, Layer};
use mikui_runtime::{
    view_geometry::{ElementAttributes, Frameless, Spacing},
    AppTree, NodeId, NodeKind,
};
use mikui_style::element::{BalancedText, PanelRecipe, Surface};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{
    Document, Element, Event, EventTarget, FocusEvent, HtmlDialogElement, HtmlElement,
    HtmlInputElement, KeyboardEvent, MouseEvent, PointerEvent, Window,
};

use super::windowed::{keep_listener, listen_for_element, AttachedListener};
use crate::{
    dialog::{modal_in_path, pointer_point, popup_modal},
    live_update::focused_element,
    modal_focus::{focusable, tabbable},
};

const MARKER: &str = "data-mikui-floating-view";
const HANDLE: &str = "[data-overlay-swipe-handle]";

#[cfg(all(test, target_arch = "wasm32"))]
#[path = "overlay_scroll_tests.rs"]
mod scroll_tests;

thread_local! {
    static CAPTURE: RefCell<Option<Capture>> = const { RefCell::new(None) };
    static ROUTERS: RefCell<Vec<Weak<Router>>> = const { RefCell::new(Vec::new()) };
    /// How many times the parts of a panel have been walked.
    #[cfg(test)]
    static WALKS: Cell<u32> = const { Cell::new(0) };
}

/// Reconcile a stack changed by a retained input before returning focus.
pub(super) fn refresh_after_input(owner: &Rc<RefCell<AppTree>>) -> Result<(), JsValue> {
    let routers =
        ROUTERS.with_borrow(|routers| routers.iter().filter_map(Weak::upgrade).collect::<Vec<_>>());
    for router in routers {
        router.refresh_owner(owner, false)?;
    }
    Ok(())
}

struct Capture {
    owner: Rc<RefCell<AppTree>>,
    elements: HashMap<NodeId, Element>,
}

pub(super) fn capture(
    tree: &AppTree,
    owner: &Rc<RefCell<AppTree>>,
    render: impl FnOnce() -> Result<Element, JsValue>,
) -> Result<Element, JsValue> {
    capture_subtree(tree, owner, tree.root(), render)
}

/// A windowed row gets the same projection as an ordinary mount. Scan only
/// its subtree and keep the projection inside the row's listener capture.
pub(super) fn capture_subtree(
    tree: &AppTree,
    owner: &Rc<RefCell<AppTree>>,
    root: NodeId,
    render: impl FnOnce() -> Result<Element, JsValue>,
) -> Result<Element, JsValue> {
    let mut parts = Vec::new();
    let mut pending = vec![root];
    while let Some(id) = pending.pop() {
        if let Some(node) = tree.get(id) {
            // A Select's list has a host of its own.
            parts.extend(
                overlay::parts(tree, id).filter(|_| super::select_list::parts(tree, id).is_none()),
            );
            pending.extend(&node.children);
        }
    }
    if parts.is_empty() {
        return render();
    }

    let previous = CAPTURE.with_borrow_mut(|capture| {
        capture.replace(Capture {
            owner: owner.clone(),
            elements: HashMap::new(),
        })
    });
    let result = render();
    let captured = CAPTURE.with_borrow_mut(|capture| std::mem::replace(capture, previous));
    let root = result?;
    if let Some(captured) = captured {
        Mount::install(root.clone(), owner.clone(), &parts, captured.elements)?;
    }
    Ok(root)
}

pub(super) fn record(owner: &Rc<RefCell<AppTree>>, id: NodeId, element: &Element) {
    CAPTURE.with_borrow_mut(|capture| {
        if let Some(capture) = capture
            .as_mut()
            .filter(|capture| Rc::ptr_eq(&capture.owner, owner))
        {
            capture.elements.insert(id, element.clone());
        }
    });
}

fn overlay_style(document: &Document) -> Result<Element, JsValue> {
    // Reset only the native top-layer chrome. The panel retains its View
    // classes, style values, direction, form ownership and descendants.
    let style = document.create_element("style")?;
    style.set_text_content(Some(concat!(
        "@layer mikui-defaults{",
        ":where(dialog[data-mikui-floating-view]){",
        "position:fixed;inset:auto;margin:0;padding:0;border:0;",
        "box-sizing:border-box;min-width:0;min-height:0;max-width:none;max-height:none;",
        "background:var(--popover,var(--card,var(--background,Canvas)));color:var(--popover-foreground,var(--card-foreground,var(--foreground,CanvasText)));",
        "overflow:auto;overscroll-behavior:contain;",
        "}",
        ":where(dialog[data-mikui-fixed-popup]){z-index:1}",
        ":where(dialog[data-mikui-floating-view])::backdrop{",
        "background:rgb(0 0 0 / var(--mikui-overlay-backdrop,0));",
        "backdrop-filter:var(--mikui-overlay-filter,none);",
        "}",
        ":where(dialog[data-mikui-floating-view]:popover-open)::backdrop{pointer-events:none}",
        ":where(dialog[data-mikui-floating-view] [data-mikui-overlay-title]){margin:0}",
        ":where(dialog[data-mikui-can-swipe] [data-overlay-swipe-handle]){touch-action:none}",
        "}",
    )));
    Ok(style)
}

/// A panel, its sections and what each section holds. The body of a panel with
/// content is a scroll area, whose children are the application's; so is what
/// a part of the footer holds.
fn drawer_parts(tree: &AppTree, panel: NodeId) -> Vec<NodeId> {
    let children = |id| tree.get(id).map_or(&[][..], |node| &node.children);
    let mut parts = vec![panel];
    for &section in children(panel) {
        parts.push(section);
        if tree.presentation::<Frameless>(section).is_none() {
            parts.extend_from_slice(children(section));
        }
    }
    parts
}

/// Keep the width the page's media queries see, which a classic scrollbar does
/// not take from, so that the geometry switches where the stylesheet would.
fn record_media_width(tree: &mut AppTree, document: &Document) {
    let width = super::viewport_width_px(document.default_view().as_ref());
    overlay::set_media_width(tree, width);
}

pub(super) fn viewport(document: &Document) -> Bounds {
    let size = document.document_element().map_or((0.0, 0.0), |root| {
        (
            f64::from(root.client_width()),
            f64::from(root.client_height()),
        )
    });
    let rect = super::clipped_viewport(document.default_view(), (0.0, 0.0), size);
    Bounds {
        x: rect.origin.x,
        y: rect.origin.y,
        width: rect.size.width,
        height: rect.size.height,
    }
}

fn visible_anchor(element: &Element, frame: Bounds) -> Option<Bounds> {
    let window = element.owner_document()?.default_view()?;
    if !element.is_connected() {
        return None;
    }
    let rect = element.get_bounding_client_rect();
    let mut left = rect.left().max(f64::from(frame.x));
    let mut top = rect.top().max(f64::from(frame.y));
    let mut right = rect.right().min(f64::from(frame.x + frame.width));
    let mut bottom = rect.bottom().min(f64::from(frame.y + frame.height));
    let mut current = element.clone();
    // Account for scrollports inside the panel. A native top layer or
    // viewport-fixed popup escapes overflow on its in-flow ancestors.
    while right > left
        && bottom > top
        && !current.has_attribute("data-mikui-fixed-popup")
        && !current.matches(":popover-open").unwrap_or(false)
        && !current.matches(":modal").unwrap_or(false)
    {
        let parent = current.parent_element().or_else(|| {
            current
                .get_root_node()
                .dyn_into::<web_sys::ShadowRoot>()
                .ok()
                .map(|root| root.host())
        });
        let Some(parent) = parent else { break };
        let style = window.get_computed_style(&parent).ok()??;
        let clip_x = style.get_property_value("overflow-x").ok()? != "visible";
        let clip_y = style.get_property_value("overflow-y").ok()? != "visible";
        if (clip_x || clip_y) && !super::overflow_propagates_to_viewport(&window, &parent, &style) {
            let rect = parent.get_bounding_client_rect();
            let scale = |extent: f64, layout| {
                if layout > 0 {
                    extent / f64::from(layout)
                } else {
                    1.
                }
            };
            let (sx, sy) = parent.dyn_ref::<HtmlElement>().map_or((1., 1.), |html| {
                (
                    scale(rect.width(), html.offset_width()),
                    scale(rect.height(), html.offset_height()),
                )
            });
            if clip_x {
                let edge = rect.left() + f64::from(parent.client_left()) * sx;
                left = left.max(edge);
                right = right.min(edge + f64::from(parent.client_width()) * sx);
            }
            if clip_y {
                let edge = rect.top() + f64::from(parent.client_top()) * sy;
                top = top.max(edge);
                bottom = bottom.min(edge + f64::from(parent.client_height()) * sy);
            }
        }
        current = parent;
    }
    (right > left && bottom > top).then_some(Bounds {
        x: left as f32,
        y: top as f32,
        width: (right - left) as f32,
        height: (bottom - top) as f32,
    })
}

/// Keeps the previously projected properties so an update can remove a
/// property from Core without overwriting DOM attributes owned elsewhere.
struct Output {
    id: NodeId,
    element: Element,
    classes: RefCell<String>,
    button_label: Option<RefCell<String>>,
    attributes: RefCell<Vec<&'static str>>,
    surface: Cell<bool>,
}

impl Output {
    fn new(tree: &AppTree, id: NodeId, element: &Element) -> Option<Self> {
        let node = tree.get(id)?;
        Some(Self {
            id,
            element: element.clone(),
            classes: RefCell::new(node.class.raw().to_owned()),
            button_label: match &node.kind {
                NodeKind::Button(b) => Some(RefCell::new(b.label.clone())),
                _ => None,
            },
            attributes: RefCell::new(attribute_names(tree, id)),
            surface: Cell::new(tree.presentation::<Surface>(id).is_some()),
        })
    }

    fn sync(&self, tree: &AppTree) -> Result<(), JsValue> {
        let Some(node) = tree.get(self.id) else {
            return Ok(());
        };
        if let (Some(previous), NodeKind::Button(button)) = (&self.button_label, &node.kind) {
            let mut label = previous.borrow_mut();
            if *label != button.label {
                // A label is a direct text node between any icon children.
                // Keep the existing SVGs and the trigger's accessible name.
                let mut child = self.element.first_child();
                while let Some(node) = child {
                    if node.node_type() == web_sys::Node::TEXT_NODE {
                        node.set_node_value(Some(&button.label));
                        label.clone_from(&button.label);
                        break;
                    }
                    child = node.next_sibling();
                }
            }
        }
        let mut previous = self.classes.borrow_mut();
        let next = node.class.raw();
        if *previous != next {
            if !super::scroll_area::change_class(&self.element, &previous, next)? {
                let classes = self.element.class_list();
                for class in previous.split_whitespace() {
                    if !next.split_whitespace().any(|token| token == class) {
                        classes.remove_1(class)?;
                    }
                }
                for class in next.split_whitespace() {
                    classes.add_1(class)?;
                }
            }
            next.clone_into(&mut previous);
        }
        if self.element.has_attribute("hidden") != node.resolved.hidden {
            super::set_hidden_display(&self.element, node.resolved.hidden)?;
        }
        let names = attribute_names(tree, self.id);
        for &name in self.attributes.borrow().iter() {
            if !names.contains(&name) {
                self.element.remove_attribute(name)?;
            }
        }
        self.attributes.replace(names);
        if let Some(surface) = tree.presentation::<Surface>(self.id) {
            super::element_presentation::surface(&self.element, surface)?;
            self.surface.set(true);
        } else if self.surface.replace(false) {
            let style = super::table_element_style(&self.element)?;
            for property in [
                "background",
                "box-shadow",
                "border-radius",
                "overflow",
                "min-width",
            ] {
                style.remove_property(property)?;
            }
        }
        super::view_geometry::project(tree, self.id, &self.element)
    }
}

fn attribute_names(tree: &AppTree, id: NodeId) -> Vec<&'static str> {
    tree.presentation::<ElementAttributes>(id)
        .map_or_else(Vec::new, |attributes| {
            attributes.0.iter().map(|(name, _)| *name).collect()
        })
}

struct Panel {
    trigger: HtmlElement,
    element: HtmlDialogElement,
    hover: Option<TimedAnchor>,
    /// What an edge panel's parts were last given.
    styled: Cell<Option<Styled>>,
}

/// The parts change only with their tree or the edge they are on.
#[derive(Clone, Copy, PartialEq)]
struct Styled {
    revision: Option<u64>,
    epoch: u64,
    edge: Edge,
    past: bool,
}

struct TimedAnchor {
    trigger: NodeId,
    window: Window,
    over_trigger: Cell<bool>,
    over_panel: Cell<bool>,
    focused: Cell<bool>,
    timeout: Cell<Option<i32>>,
    tick: OnceCell<Closure<dyn FnMut()>>,
}

impl TimedAnchor {
    fn new(trigger: NodeId, window: Window) -> Self {
        Self {
            trigger,
            window,
            over_trigger: Cell::new(false),
            over_panel: Cell::new(false),
            focused: Cell::new(false),
            timeout: Cell::new(None),
            tick: OnceCell::new(),
        }
    }

    fn active(&self) -> bool {
        self.over_trigger.get() || self.over_panel.get() || self.focused.get()
    }

    fn schedule(&self, delay: Option<Duration>) -> Result<(), JsValue> {
        if let Some(timeout) = self.timeout.take() {
            self.window.clear_timeout_with_handle(timeout);
        }
        if let Some((delay, tick)) = delay.zip(self.tick.get()) {
            let milliseconds = (delay.as_secs_f64() * 1000.0).ceil() as i32;
            self.timeout.set(Some(
                self.window
                    .set_timeout_with_callback_and_timeout_and_arguments_0(
                        tick.as_ref().unchecked_ref(),
                        milliseconds,
                    )?,
            ));
        }
        Ok(())
    }
}

impl Drop for TimedAnchor {
    fn drop(&mut self) {
        if let Some(timeout) = self.timeout.take() {
            self.window.clear_timeout_with_handle(timeout);
        }
    }
}

impl Panel {
    fn new(
        trigger: Element,
        element: Element,
        name: String,
        hover: Option<TimedAnchor>,
    ) -> Result<Self, JsValue> {
        let trigger: HtmlElement = trigger.unchecked_into();
        let element: HtmlDialogElement = element.unchecked_into();
        if element.id().is_empty() {
            element.set_id(&name);
        }
        let panel: &Element = element.as_ref();
        for (part, relation) in [
            ("title", "aria-labelledby"),
            ("description", "aria-describedby"),
        ] {
            if element.has_attribute(relation) {
                continue;
            }
            let candidates = panel.query_selector_all(&format!("[data-mikui-overlay-{part}]"))?;
            for index in 0..candidates.length() {
                let Some(candidate) = candidates
                    .item(index)
                    .and_then(|node| node.dyn_into::<Element>().ok())
                else {
                    continue;
                };
                // A nested floating panel names itself independently.
                if candidate.closest("dialog")?.as_ref() != Some(panel) {
                    continue;
                }
                if candidate.id().is_empty() {
                    candidate.set_id(&format!("{name}-{part}"));
                }
                element.set_attribute(relation, &candidate.id())?;
                break;
            }
        }
        let description = element.get_attribute("role").as_deref() == Some("tooltip");
        trigger.set_attribute(
            if description {
                "aria-describedby"
            } else {
                "aria-controls"
            },
            &element.id(),
        )?;
        if hover.is_none() && !trigger.has_attribute("aria-haspopup") {
            trigger.set_attribute("aria-haspopup", "dialog")?;
        }
        if !description {
            trigger.set_attribute("aria-expanded", "false")?;
        }
        element.set_attribute(MARKER, "")?;
        if !element.has_attribute("tabindex") {
            element.set_attribute("tabindex", "-1")?;
        }
        super::set_hidden_display(element.as_ref(), true)?;
        Ok(Self {
            trigger,
            element,
            hover,
            styled: Cell::default(),
        })
    }

    fn reveal(&self, tree: &AppTree, id: NodeId) -> Result<(), JsValue> {
        let element: &Element = self.element.as_ref();
        if self.element.has_attribute("hidden") {
            super::set_hidden_display(element, false)?;
            super::view_geometry::project(tree, id, element)?;
        }
        Ok(())
    }

    fn measure_height(
        &self,
        tree: &AppTree,
        layer: &mut Layer,
    ) -> Result<Option<(Element, i32)>, JsValue> {
        let style = self.element.style();
        // Expanding a constrained scroll viewport to measure its contents
        // clamps its scroll offset back to zero. A frameless viewport with
        // one body can report that body's height without expanding at all.
        let body = tree.get(layer.panel).and_then(|node| {
            let [id] = node.children.as_slice() else {
                return None;
            };
            tree.presentation::<mikui_runtime::view_geometry::Frameless>(*id)?;
            let [_] = tree.get(*id)?.children.as_slice() else {
                return None;
            };
            let viewport = self.element.first_element_child()?;
            let body = viewport.first_element_child()?;
            Some((viewport, body))
        });
        // Widening can make the body fit the old height for one layout pass.
        // Save its position before changing width, then let the final box
        // clamp that position to the actual scroll range.
        let saved = body
            .as_ref()
            .map(|(viewport, _)| (viewport.clone(), viewport.scroll_top()));
        style.set_property("width", &format!("{}px", layer.rect.width))?;
        let height = if let Some((viewport, body)) = body {
            let panel_height = self.element.get_bounding_client_rect().height();
            let viewport_height = viewport.get_bounding_client_rect().height();
            body.get_bounding_client_rect().height() + (panel_height - viewport_height).max(0.0)
        } else {
            style.set_property("height", "auto")?;
            self.element.get_bounding_client_rect().height()
        };
        layer.rect.height = layer.rect.height.min(height as f32);
        Ok(saved)
    }

    /// The height of a shown panel's content, leaving its box and the scroll
    /// offsets of its parts as they were.
    fn content_height(&self, width: f32) -> Result<f32, JsValue> {
        let element: &Element = self.element.as_ref();
        let parts = element.children();
        let scrolled: Vec<_> = (0..parts.length())
            .filter_map(|index| parts.item(index))
            .map(|part| super::scroll_area::children_holder(&part))
            .map(|part| (part.scroll_top(), part))
            .collect();
        let style = self.element.style();
        let height = style.get_property_value("height")?;
        style.set_property("width", &format!("{width}px"))?;
        style.set_property("height", "auto")?;
        let content = element.get_bounding_client_rect().height();
        style.set_property("height", &height)?;
        for (top, part) in scrolled {
            if part.scroll_top() != top {
                part.set_scroll_top(top);
            }
        }
        Ok(content as f32)
    }

    fn set_layer(&self, tree: &AppTree, layer: Layer) -> Result<(), JsValue> {
        self.reveal(tree, layer.panel)?;
        let style = self.element.style();
        for (name, value) in [
            ("left", layer.rect.x),
            ("top", layer.rect.y),
            ("width", layer.rect.width),
            ("height", layer.rect.height),
            ("border-radius", layer.radius),
        ] {
            style.set_property(name, &format!("{value}px"))?;
        }
        style.set_property(
            "--mikui-overlay-backdrop",
            &layer.scrim.alpha.clamp(0.0, 1.0).to_string(),
        )?;
        let filter = if layer.scrim.blur > 0.0 {
            format!("blur({}px)", layer.scrim.blur)
        } else {
            "none".into()
        };
        style.set_property("--mikui-overlay-filter", &filter)?;
        if let Some(elevation) = tree.presentation::<mikui_style::element::Elevation>(layer.panel) {
            let mut shadows = format!(
                "0 0 0 {}px color-mix(in srgb, var(--foreground, currentColor) {}%, transparent)",
                elevation.ring_width,
                elevation.ring_alpha * 100.
            );
            for layer in elevation.shadows {
                let [r, g, b, a] = layer.color;
                shadows.push_str(&format!(
                    ", {}px {}px {}px {}px rgba({}, {}, {}, {})",
                    layer.offset_x,
                    layer.offset_y,
                    layer.blur,
                    layer.spread,
                    r * 255.,
                    g * 255.,
                    b * 255.,
                    a
                ));
            }
            style.set_property("box-shadow", &shadows)?;
        }
        let swipes = layer.swipe.is_some();
        if self.element.has_attribute("data-mikui-can-swipe") != swipes {
            self.element
                .toggle_attribute_with_force("data-mikui-can-swipe", swipes)?;
        }
        if self
            .trigger
            .get_attribute("aria-expanded")
            .is_some_and(|expanded| expanded != "true")
        {
            self.trigger.set_attribute("aria-expanded", "true")?;
        }
        Ok(())
    }

    fn show(&self, modal: bool) -> Result<(), JsValue> {
        if modal {
            self.element.show_modal()
        } else {
            // Older browsers can still position non-modal dialogs. Set open
            // directly so the host retains the same explicit focus policy.
            if !js_sys::Reflect::get(self.element.as_ref(), &"showPopover".into())
                .is_ok_and(|method| method.is_function())
            {
                self.element.set_attribute("data-mikui-fixed-popup", "")?;
                return self.element.set_attribute("open", "");
            }
            self.element.set_attribute("popover", "manual")?;
            // A dialog shown as a popover still runs native autofocus.
            // Timed panels must leave the current focus alone on opening.
            let restore_interaction = self.hover.is_some() && !self.element.has_attribute("inert");
            if restore_interaction {
                self.element.set_attribute("inert", "")?;
            }
            let shown = self.element.show_popover();
            if restore_interaction {
                self.element.remove_attribute("inert")?;
            }
            shown
        }
    }

    fn hide(&self) -> Result<(), JsValue> {
        if let Some(hover) = &self.hover {
            hover.over_panel.set(false);
        }
        super::set_hidden_display(self.element.as_ref(), true)?;
        if self.element.has_attribute("data-mikui-fixed-popup") {
            self.element.remove_attribute("open")?;
            self.element.remove_attribute("data-mikui-fixed-popup")?;
        } else if self.element.open() {
            self.element.close();
        } else if self.element.matches(":popover-open").unwrap_or(false) {
            self.element.hide_popover()?;
        }
        self.element.style().remove_property("translate")?;
        if self.trigger.has_attribute("aria-expanded") {
            self.trigger.set_attribute("aria-expanded", "false")?;
        }
        Ok(())
    }
}

struct Mount {
    root: Element,
    owner: Rc<RefCell<AppTree>>,
    router: Rc<Router>,
    elements: HashMap<NodeId, Element>,
    controls: WeakMap,
    outputs: Vec<Output>,
    hovered: Cell<Option<NodeId>>,
    panels: HashMap<NodeId, Panel>,
    shown: RefCell<Vec<NodeId>>,
    projecting: Cell<bool>,
    shadow_style: RefCell<Option<Element>>,
}

impl Mount {
    fn install(
        root: Element,
        owner: Rc<RefCell<AppTree>>,
        parts: &[(NodeId, NodeId)],
        elements: HashMap<NodeId, Element>,
    ) -> Result<(), JsValue> {
        let document = root
            .owner_document()
            .ok_or_else(|| JsValue::from_str("Overlay mount has no document"))?;
        let router = Router::new(&document)?;
        let mut panels = HashMap::new();
        let owner_id = Rc::as_ptr(&owner) as usize;
        for &(trigger, panel) in parts {
            let Some(trigger_el) = elements.get(&trigger) else {
                continue;
            };
            let Some(panel_el) = elements.get(&panel) else {
                continue;
            };
            let name = format!(
                "mikui-overlay-{owner_id}-{}-{}",
                panel.index(),
                panel.generation()
            );
            let hover = owner
                .try_borrow()
                .is_ok_and(|tree| overlay::hover_anchor(&tree, trigger))
                .then(|| {
                    document
                        .default_view()
                        .map(|window| TimedAnchor::new(trigger, window))
                })
                .flatten();
            panels.insert(
                panel,
                Panel::new(trigger_el.clone(), panel_el.clone(), name, hover)?,
            );
        }
        if panels.is_empty() {
            return Ok(());
        }

        let controls = WeakMap::new();
        let mut outputs = Vec::new();
        if let Ok(tree) = owner.try_borrow() {
            for (&id, element) in &elements {
                if matches!(
                    tree.get(id).map(|node| &node.kind),
                    Some(NodeKind::Button(_))
                ) || overlay::routed(&tree, id)
                {
                    let identity = js_sys::Array::of2(&id.index().into(), &id.generation().into());
                    controls.set(element.unchecked_ref(), identity.as_ref());
                }
            }
            let mut seen = std::collections::HashSet::new();
            for &(trigger, _) in parts {
                let Some(root) = tree.get(trigger).and_then(|trigger| trigger.parent) else {
                    continue;
                };
                for &id in overlay::outputs(&tree, root) {
                    if seen.insert(id) && !overlay::is_panel(&tree, id) {
                        if let Some(output) = elements
                            .get(&id)
                            .and_then(|element| Output::new(&tree, id, element))
                        {
                            outputs.push(output);
                        }
                    }
                }
            }
        }
        let mount = Rc::new(Self {
            root,
            owner,
            router,
            elements,
            controls,
            outputs,
            hovered: Cell::new(None),
            panels,
            shown: RefCell::default(),
            projecting: Cell::new(false),
            shadow_style: RefCell::default(),
        });
        let weak = Rc::downgrade(&mount);
        listen_for_element(
            &mount.root,
            mount.root.as_ref(),
            "click",
            false,
            Closure::<dyn Fn(Event)>::new(move |event: Event| {
                if let Some(mount) = weak.upgrade() {
                    log_error(mount.input(&event, Input::Activate).map(|_| ()));
                }
            }),
        )?;
        if !mount.outputs.is_empty() {
            // A disabled routed element can still be programmatically focusable
            // (tabindex=-1). Don't let a press steal the current keyboard target.
            let weak = Rc::downgrade(&mount);
            listen_for_element(
                &mount.root,
                mount.root.as_ref(),
                "mousedown",
                true,
                Closure::<dyn Fn(Event)>::new(move |event: Event| {
                    let Some(mount) = weak.upgrade() else { return };
                    if mount
                        .control(&event)
                        .and_then(|id| mount.elements.get(&id))
                        .is_some_and(|el| {
                            el.get_attribute("aria-disabled").as_deref() == Some("true")
                        })
                    {
                        event.prevent_default();
                    }
                }),
            )?;
            let weak = Rc::downgrade(&mount);
            listen_for_element(
                &mount.root,
                mount.root.as_ref(),
                "keydown",
                false,
                Closure::<dyn Fn(KeyboardEvent)>::new(move |event: KeyboardEvent| {
                    let Some(mount) = weak.upgrade() else { return };
                    if event.is_composing()
                        || event.ctrl_key()
                        || event.alt_key()
                        || event.meta_key()
                    {
                        return;
                    }
                    let key = event.key();
                    // Enter can open the layer and move focus before the next
                    // keydown. Suppress repeating activation and native clicks
                    // on its trigger/rows, while preserving repeated navigation.
                    if event.repeat() && matches!(key.as_str(), "Enter" | " ") {
                        if let Some(control) = mount.control(event.as_ref()) {
                            if mount
                                .owner
                                .try_borrow()
                                .is_ok_and(|tree| overlay::routed(&tree, control))
                            {
                                event.prevent_default();
                                return;
                            }
                        }
                    }
                    // Tab dismisses the routed layer. Keep native sequential
                    // navigation so the next stop follows the restored trigger.
                    if key == "Escape" && (event.repeat() || event.shift_key()) {
                        return;
                    }
                    match mount.input(event.as_ref(), Input::Key(&key)) {
                        Ok(true) if key != "Tab" => event.prevent_default(),
                        Ok(_) => {}
                        Err(error) => web_sys::console::error_1(&error),
                    }
                }),
            )?;
            for name in ["pointerover", "pointerleave"] {
                let weak = Rc::downgrade(&mount);
                listen_for_element(
                    &mount.root,
                    mount.root.as_ref(),
                    name,
                    false,
                    Closure::<dyn Fn(PointerEvent)>::new(move |event: PointerEvent| {
                        let Some(mount) = weak.upgrade() else { return };
                        if name == "pointerleave" {
                            mount.hovered.set(None);
                            return;
                        }
                        if event.pointer_type() == "mouse" {
                            let next = mount.control(event.as_ref());
                            if mount.hovered.replace(next) != next && next.is_some() {
                                log_error(mount.input(event.as_ref(), Input::Hover).map(|_| ()));
                            }
                        }
                    }),
                )?;
            }
        }

        for (&id, panel) in &mount.panels {
            if panel.hover.is_some() {
                mount.wire_hover(id, panel)?;
            }
            for name in ["cancel", "close"] {
                let weak = Rc::downgrade(&mount);
                listen_for_element(
                    &mount.root,
                    panel.element.as_ref(),
                    name,
                    false,
                    Closure::<dyn Fn(Event)>::new(move |event: Event| {
                        let Some(mount) = weak.upgrade() else { return };
                        if name == "cancel" {
                            event.prevent_default();
                        } else if mount.panels[&id].element.open() {
                            return;
                        }
                        if !mount.projecting.get() && mount.router.is_top(&mount, id) {
                            log_error(mount.dismiss(false, true));
                        }
                    }),
                )?;
            }
            let element = panel.element.clone();
            listen_for_element(
                &mount.root,
                panel.element.as_ref(),
                "wheel",
                false,
                Closure::<dyn Fn(Event)>::new(move |event: Event| {
                    let Some(mouse) = event.dyn_ref::<MouseEvent>() else {
                        return;
                    };
                    if element.open()
                        && !inside_rect(
                            element.as_ref(),
                            mouse.client_x() as f32,
                            mouse.client_y() as f32,
                        )
                    {
                        event.prevent_default();
                    }
                }),
            )?;
        }

        {
            let mut mounts = mount.router.mounts.borrow_mut();
            mounts.retain(|entry| entry.strong_count() > 0);
            mounts.push(Rc::downgrade(&mount));
        }
        if let Some(window) = document.default_view() {
            let weak = Rc::downgrade(&mount);
            let initialize = Closure::once_into_js(move || {
                if let Some(mount) = weak.upgrade() {
                    log_error(mount.router.refresh_owner(&mount.owner, true));
                }
            });
            window.request_animation_frame(initialize.unchecked_ref())?;
        }
        keep_listener(mount);
        Ok(())
    }

    fn wire_hover(self: &Rc<Self>, id: NodeId, panel: &Panel) -> Result<(), JsValue> {
        let Some(hover) = &panel.hover else {
            return Ok(());
        };
        let weak = Rc::downgrade(self);
        let preview_on_focus = self
            .owner
            .try_borrow()
            .is_ok_and(|tree| overlay::preview_on_focus(&tree, hover.trigger));
        let _ = hover.tick.set(Closure::new(move || {
            if let Some(mount) = weak.upgrade() {
                log_error(mount.update_hover(id));
            }
        }));
        if self
            .owner
            .try_borrow()
            .is_ok_and(|tree| overlay::dismiss_on_press(&tree, hover.trigger))
        {
            let weak = Rc::downgrade(self);
            listen_for_element(
                &self.root,
                panel.trigger.as_ref(),
                "click",
                false,
                Closure::<dyn Fn(MouseEvent)>::new(move |event: MouseEvent| {
                    if let Some(mount) = weak.upgrade() {
                        // Clicking an already focused trigger need not fire blur.
                        // A pointer press ends the keyboard activation in that case.
                        if event.detail() > 0 {
                            if let Some(hover) = &mount.panels[&id].hover {
                                hover.focused.set(false);
                            }
                        }
                        log_error(mount.dismiss_hover(id));
                    }
                }),
            )?;
        }
        for (element, is_panel) in [
            (panel.trigger.as_ref(), false),
            (panel.element.as_ref(), true),
        ] {
            for name in ["pointerenter", "pointerleave"] {
                let weak = Rc::downgrade(self);
                listen_for_element(
                    &self.root,
                    element,
                    name,
                    false,
                    Closure::<dyn Fn(PointerEvent)>::new(move |event: PointerEvent| {
                        if event.pointer_type() != "mouse" {
                            return;
                        }
                        let Some(mount) = weak.upgrade() else { return };
                        let Some(hover) = &mount.panels[&id].hover else {
                            return;
                        };
                        let over = if is_panel {
                            &hover.over_panel
                        } else {
                            &hover.over_trigger
                        };
                        let entered = name == "pointerenter";
                        if over.replace(entered) != entered {
                            log_error(mount.update_hover(id));
                        }
                    }),
                )?;
            }
            for name in ["focusin", "focusout"] {
                let weak = Rc::downgrade(self);
                listen_for_element(
                    &self.root,
                    element,
                    name,
                    false,
                    Closure::<dyn Fn(FocusEvent)>::new(move |event: FocusEvent| {
                        let Some(mount) = weak.upgrade() else { return };
                        let panel = &mount.panels[&id];
                        let Some(hover) = &panel.hover else { return };
                        let focused = if name == "focusin" {
                            is_panel
                                || (preview_on_focus
                                    && panel.trigger.matches(":focus-visible").unwrap_or(false))
                        } else {
                            hover.focused.get()
                                && event
                                    .related_target()
                                    .and_then(|target| target.dyn_into::<Element>().ok())
                                    .is_some_and(|target| {
                                        super::shadow_including_contains(&panel.trigger, &target)
                                            || super::shadow_including_contains(
                                                &panel.element,
                                                &target,
                                            )
                                    })
                        };
                        if hover.focused.replace(focused) != focused {
                            log_error(mount.update_hover(id));
                        }
                    }),
                )?;
            }
        }
        Ok(())
    }

    fn update_hover(self: &Rc<Self>, id: NodeId) -> Result<(), JsValue> {
        if self.projecting.get() || !self.root.is_connected() {
            return Ok(());
        }
        let panel = &self.panels[&id];
        let Some(hover) = &panel.hover else {
            return Ok(());
        };
        let Some(performance) = hover.window.performance() else {
            return Ok(());
        };
        let frame = viewport(&self.router.document);
        let active = hover.active()
            && focusable(&panel.trigger)
            && visible_anchor(&panel.trigger, frame).is_some()
            && self
                .router
                .top_matching(|layer| layer.modal)
                .is_none_or(|(mount, layer)| {
                    super::shadow_including_contains(
                        &mount.panels[&layer.panel].element,
                        &panel.trigger,
                    )
                });
        let (changed, delay) = {
            let Ok(mut tree) = self.owner.try_borrow_mut() else {
                return Ok(());
            };
            overlay::update_preview(
                &mut tree,
                hover.trigger,
                active,
                hover.focused.get(),
                Duration::from_secs_f64(performance.now() * 0.001),
                frame,
            )
        };
        hover.schedule(delay)?;
        if changed {
            self.router.refresh_owner(&self.owner, false)?;
        }
        Ok(())
    }

    fn dismiss_hover(self: &Rc<Self>, id: NodeId) -> Result<(), JsValue> {
        let Some(hover) = &self.panels[&id].hover else {
            return Ok(());
        };
        let changed = self
            .owner
            .try_borrow_mut()
            .is_ok_and(|mut tree| overlay::dismiss_hover_anchor(&mut tree, hover.trigger));
        hover.schedule(None)?;
        if changed {
            self.router.refresh_owner(&self.owner, false)?;
            self.update_hover(id)?;
        }
        Ok(())
    }

    fn control(&self, event: &Event) -> Option<NodeId> {
        event.composed_path().iter().find_map(|target| {
            let target = target.dyn_into::<js_sys::Object>().ok()?;
            self.element_control(&target)
        })
    }

    fn element_control(&self, target: &js_sys::Object) -> Option<NodeId> {
        let identity = self.controls.get(target).dyn_into::<js_sys::Array>().ok()?;
        Some(NodeId::from_raw(
            identity.get(0).as_f64()? as u32,
            identity.get(1).as_f64()? as u32,
        ))
    }

    fn input(self: &Rc<Self>, event: &Event, input: Input<'_>) -> Result<bool, JsValue> {
        if event.default_prevented() || self.projecting.get() || !self.root.is_connected() {
            return Ok(false);
        }
        if self
            .router
            .top_matching(|layer| layer.modal)
            .is_some_and(|(owner, layer)| {
                !path_has(event, owner.panels[&layer.panel].element.as_ref())
            })
        {
            return Ok(false);
        }
        let navigates = matches!(
            input,
            Input::Key(
                "ArrowUp"
                    | "ArrowDown"
                    | "ArrowLeft"
                    | "ArrowRight"
                    | "Home"
                    | "End"
                    | "Escape"
                    | "Tab"
            )
        );
        let Some(mut control) = self.control(event).or_else(|| {
            let (mount, layer) = self.router.top()?;
            let panel = &mount.panels[&layer.panel].element;
            if navigates
                && Rc::ptr_eq(self, &mount)
                && event.composed_path().get(0) == *panel.unchecked_ref::<JsValue>()
            {
                layer.focus
            } else {
                None
            }
        }) else {
            return Ok(false);
        };
        let frame = viewport(&self.router.document);
        if input != Input::Hover
            && self
                .owner
                .try_borrow()
                .is_ok_and(|tree| overlay::routed(&tree, control))
        {
            // Scroll events can still be queued when a keyboard event reaches
            // the previously focused row. Reconcile before routing that input.
            self.router.refresh_owner(&self.owner, false)?;
            if self
                .elements
                .get(&control)
                .is_none_or(|element| visible_anchor(element, frame).is_none())
            {
                if !navigates {
                    return Ok(true);
                }
                if let Some(focused) = focused_element(&self.root)
                    .and_then(|element| self.element_control(element.unchecked_ref()))
                    .filter(|&id| {
                        self.owner
                            .try_borrow()
                            .is_ok_and(|tree| overlay::routed(&tree, id))
                    })
                {
                    control = focused;
                }
            }
        }
        let mut actions = Vec::new();
        let target = self.owner.try_borrow_mut().ok().and_then(|mut tree| {
            record_media_width(&mut tree, &self.router.document);
            if overlay::routed(&tree, control) {
                overlay::route_deferred(&mut tree, control, input, frame, &mut actions)
            } else if input == Input::Activate {
                overlay::activate(&mut tree, control, frame)
            } else {
                None
            }
        });
        let projected = if let Some(target) = target {
            self.router.refresh_owner(&self.owner, false).map(|()| {
                self.router.focus(&self.owner, target);
            })
        } else {
            Ok(())
        };
        for action in actions {
            super::fire_action(&self.owner, action.index(), action.generation());
        }
        projected?;
        Ok(target.is_some())
    }

    fn dismiss(self: &Rc<Self>, outside: bool, restore: bool) -> Result<(), JsValue> {
        let next = self
            .owner
            .try_borrow_mut()
            .ok()
            .and_then(|mut tree| overlay::dismiss(&mut tree, outside));
        if let Some(next) = next {
            self.router.refresh_owner(&self.owner, false)?;
            if restore {
                self.router.focus(&self.owner, next);
            }
        }
        Ok(())
    }

    fn swipe(self: &Rc<Self>, dx: f32, dy: f32) -> Result<bool, JsValue> {
        let next = self.owner.try_borrow_mut().ok().and_then(|mut tree| {
            record_media_width(&mut tree, &self.router.document);
            overlay::swipe(&mut tree, dx, dy, viewport(&self.router.document))
        });
        if let Some(next) = next {
            self.router.refresh_owner(&self.owner, false)?;
            self.router.focus(&self.owner, next);
        }
        Ok(next.is_some())
    }

    fn focus(&self, id: NodeId) {
        if let Some(element) = self.elements.get(&id) {
            // Mount initialization and explicit activation both arrive here.
            // If the browser rejected a destination, use the live Tab order
            // inside its own panel even when native autofocus is unavailable.
            if element.is_instance_of::<web_sys::HtmlAnchorElement>()
                && !element.has_attribute("href")
                && !element.has_attribute("tabindex")
            {
                if let Ok(Some(panel)) = element.closest("dialog[data-mikui-floating-view]") {
                    let target = tab_stops(&panel)
                        .into_iter()
                        .next()
                        .unwrap_or_else(|| panel.unchecked_into());
                    let _ = target.focus();
                }
                return;
            }
            // A native radio group or other composite can render a wrapper.
            let element = if element.dyn_ref::<HtmlElement>().is_some_and(tabbable)
                || element.has_attribute("tabindex")
            {
                Some(element.clone().unchecked_into())
            } else {
                tab_stops(element).into_iter().next()
            };
            if let Some(element) = element.filter(focusable) {
                let _ = element.focus();
            }
        }
    }

    fn refresh(self: &Rc<Self>, desired: &[Layer], initialize: bool) -> Result<(), JsValue> {
        if !self.root.is_connected() || self.projecting.replace(true) {
            return Ok(());
        }
        let result = self.project(desired, initialize);
        self.projecting.set(false);
        result
    }

    // A disclosure can restore authored editor defaults on open. Only write
    // requested outputs at this boundary, never during an active composition.
    fn initialize_editors(&self, tree: &AppTree, layer: Layer) -> Result<(), JsValue> {
        for &id in overlay::outputs(tree, layer.root) {
            let Some(NodeKind::TextField(field)) = tree.get(id).map(|node| &node.kind) else {
                continue;
            };
            if field.kind == mikui_runtime::TextFieldKind::File
                || !overlay::contains(tree, layer.panel, id)
                || tree.is_composing(id)
            {
                continue;
            }
            if let Some(input) = self
                .elements
                .get(&id)
                .and_then(|el| el.dyn_ref::<web_sys::HtmlInputElement>())
            {
                let native = super::NativeTextField::new(&self.router.document)?;
                native.write_value(input, &field.value)?;
                super::write_text_field_selection(&native, input, field)?;
            }
        }
        Ok(())
    }

    /// Tell the stylesheet which edge a panel placed on one is on and whether
    /// it is past its breakpoint, and give it and its parts the attributes,
    /// visibility and spacing that a later run of the view may have changed.
    /// A scroll also comes through here, so nothing is done until the tree or
    /// the edge has changed.
    fn style_edge_panel(&self, tree: &AppTree, id: NodeId) -> Result<(), JsValue> {
        let (Some(panel), Some(recipe)) =
            (self.panels.get(&id), tree.presentation::<PanelRecipe>(id))
        else {
            return Ok(());
        };
        let width = super::viewport_width_px(self.router.document.default_view().as_ref());
        let Some(edge) = overlay::panel_edge(tree, id, width) else {
            return Ok(());
        };
        let styled = Styled {
            revision: tree.subtree_revision(id),
            epoch: tree.epoch(),
            edge,
            past: width >= recipe.breakpoint,
        };
        if panel.styled.get() == Some(styled) {
            return Ok(());
        }
        let element: &Element = panel.element.as_ref();
        let name = match edge {
            Edge::Top => "top",
            Edge::Right => "right",
            Edge::Bottom => "bottom",
            Edge::Left => "left",
            Edge::Center => "center",
        };
        if element.get_attribute("data-edge").as_deref() != Some(name) {
            element.set_attribute("data-edge", name)?;
        }
        if element.has_attribute("data-past-breakpoint") != styled.past {
            element.toggle_attribute_with_force("data-past-breakpoint", styled.past)?;
        }
        #[cfg(test)]
        WALKS.set(WALKS.get() + 1);
        for part in drawer_parts(tree, id) {
            let Some(element) = self.elements.get(&part) else {
                continue;
            };
            super::view_geometry::project_attributes(tree, part, element)?;
            super::view_geometry::project_visibility(tree, part, element)?;
            if let Some(spacing) = tree.presentation::<Spacing>(part) {
                super::view_geometry::project_spacing(spacing, element)?;
            }
            // A centered panel's description is not balanced; one that a view
            // moved there, or back, was mounted as the other.
            if element.get_attribute("data-slot").as_deref() == Some("drawer-description") {
                let style = super::table_element_style(element)?;
                if tree
                    .presentation::<BalancedText>(part)
                    .is_some_and(|balanced| balanced.below_px.is_none())
                {
                    style.set_property("text-wrap", "balance")?;
                } else {
                    style.remove_property("text-wrap")?;
                }
            }
        }
        panel.styled.set(Some(styled));
        Ok(())
    }

    fn project(self: &Rc<Self>, desired: &[Layer], initialize: bool) -> Result<(), JsValue> {
        if self.shadow_style.borrow().is_none() {
            if let Ok(shadow) = self.root.get_root_node().dyn_into::<web_sys::ShadowRoot>() {
                let style = overlay_style(&self.router.document)?;
                shadow.append_child(&style)?;
                self.shadow_style.replace(Some(style));
            }
        }
        if let Ok(tree) = self.owner.try_borrow() {
            for output in &self.outputs {
                output.sync(&tree)?;
            }
        }
        let desired: Vec<_> = desired
            .iter()
            .copied()
            .filter(|layer| {
                self.panels
                    .get(&layer.panel)
                    .is_some_and(|p| p.element.is_connected())
            })
            .collect();
        let previous = self.shown.borrow().clone();
        for &id in previous.iter().rev() {
            if !desired.iter().any(|layer| layer.panel == id) {
                self.router.remove(self, id);
                self.panels[&id].hide()?;
            }
        }
        let mut focus = None;
        for &layer in &desired {
            let mut layer = layer;
            let panel = &self.panels[&layer.panel];
            let shown = previous.contains(&layer.panel) && self.router.is_shown(self, layer.panel);
            if !shown {
                if let Ok(tree) = self.owner.try_borrow() {
                    self.initialize_editors(&tree, layer)?;
                    if tree
                        .binding::<mikui_core::components::view_input::ViewInput>(layer.root)
                        .is_some()
                    {
                        drop(tree);
                        panel
                            .element
                            .dispatch_event(&Event::new(super::view_input::BEFORE_SHOW)?)?;
                    }
                }
            }
            let auto_height = self
                .owner
                .try_borrow()
                .is_ok_and(|tree| overlay::anchor_auto_height(&tree, layer.panel));
            if auto_height && !shown {
                if let Ok(tree) = self.owner.try_borrow() {
                    panel.reveal(&tree, layer.panel)?;
                }
                panel.show(layer.modal)?;
            }
            if let Ok(tree) = self.owner.try_borrow() {
                let mut saved_scroll = None;
                if overlay::anchored(&tree, layer.panel) {
                    if overlay::anchor_auto_width(&tree, layer.panel) {
                        panel.element.style().set_property("width", "max-content")?;
                        let measured = panel.element.get_bounding_client_rect().width().ceil();
                        overlay::fit_anchor_width(&tree, &mut layer, measured as f32);
                    }
                    let frame = viewport(&self.router.document);
                    if let Some(anchor) = visible_anchor(panel.trigger.as_ref(), frame) {
                        overlay::fit_trigger_width(&tree, &mut layer, anchor.width);
                        let requested = layer.rect;
                        if auto_height {
                            // Determine the available width before measuring.
                            // Widening a scrolling panel temporarily also
                            // changes wrapping and can clamp its scroll offset.
                            overlay::place(&tree, &mut layer, frame, anchor);
                            layer.rect.height = requested.height;
                            saved_scroll = panel.measure_height(&tree, &mut layer)?;
                            layer.rect.width = requested.width;
                        }
                        overlay::place(&tree, &mut layer, frame, anchor);
                    } else if auto_height {
                        saved_scroll = panel.measure_height(&tree, &mut layer)?;
                    }
                }
                panel.set_layer(&tree, layer)?;
                self.style_edge_panel(&tree, layer.panel)?;
                if let Some((viewport, top)) = saved_scroll {
                    if viewport.scroll_top() != top {
                        viewport.set_scroll_top(top);
                    }
                }
            }
            if shown {
                self.router.update(self, layer);
                continue;
            }
            if !auto_height {
                panel.show(layer.modal)?;
            }
            self.router.push(self, layer);
            if panel.hover.is_none() {
                focus = Some(layer.focus.unwrap_or(layer.panel));
            }
        }
        self.shown
            .replace(desired.iter().map(|layer| layer.panel).collect());
        if let Some(focus) = focus.filter(|_| initialize) {
            self.focus(focus);
        }
        Ok(())
    }
}

impl Drop for Mount {
    fn drop(&mut self) {
        for id in self.shown.get_mut().iter().rev() {
            let _ = self.panels[id].hide();
        }
        if !self.shown.get_mut().is_empty() {
            if let Ok(mut tree) = self.owner.try_borrow_mut() {
                overlay::reconcile(&mut tree, viewport(&self.router.document));
            }
        }
        if let Some(style) = self.shadow_style.get_mut().take() {
            style.remove();
        }
    }
}

#[derive(Clone)]
struct Projected {
    mount: Weak<Mount>,
    layer: Layer,
}

struct Router {
    document: Document,
    mounts: RefCell<Vec<Weak<Mount>>>,
    layers: RefCell<Vec<Projected>>,
    guards: RefCell<Vec<AttachedListener>>,
    drag: RefCell<Option<Drag>>,
    swallow_click: Cell<Option<i32>>,
    key_top: WeakMap,
    style: Element,
}

impl Router {
    fn new(document: &Document) -> Result<Rc<Self>, JsValue> {
        if let Some(existing) = ROUTERS.with_borrow_mut(|routers| {
            routers.retain(|router| router.strong_count() > 0);
            routers
                .iter()
                .filter_map(Weak::upgrade)
                .find(|router| &router.document == document)
        }) {
            return Ok(existing);
        }
        let style = overlay_style(document)?;
        if let Some(head) = document.head() {
            head.append_child(&style)?;
        } else if let Some(root) = document.document_element() {
            root.append_child(&style)?;
        }
        let router = Rc::new(Self {
            document: document.clone(),
            mounts: RefCell::default(),
            layers: RefCell::default(),
            guards: RefCell::default(),
            drag: RefCell::default(),
            swallow_click: Cell::new(None),
            key_top: WeakMap::new(),
            style,
        });
        let window = document
            .default_view()
            .ok_or_else(|| JsValue::from_str("Overlay document has no window"))?;
        router.listen(window.as_ref(), "keydown", true, |router, event| {
            if let Some((mount, layer)) = router.top() {
                let panel = &mount.panels[&layer.panel].element;
                router.key_top.set(event.unchecked_ref(), panel.as_ref());
            }
        })?;
        router.listen(document.as_ref(), "keydown", false, |router, event| {
            router.key(event)
        })?;
        router.listen(document.as_ref(), "focusin", false, |router, event| {
            router.guard_focus(event)
        })?;
        router.listen(document.as_ref(), "pointerdown", true, |router, event| {
            router.pointer_down(event)
        })?;
        for name in [
            "pointermove",
            "pointerup",
            "pointercancel",
            "lostpointercapture",
        ] {
            router.listen(window.as_ref(), name, true, move |router, event| {
                router.pointer_drag(name, event)
            })?;
        }
        router.listen(window.as_ref(), "click", true, |router, event| {
            let Some(id) = router.swallow_click.get() else {
                return;
            };
            let matching = event.dyn_ref::<PointerEvent>().map_or_else(
                || {
                    event
                        .dyn_ref::<MouseEvent>()
                        .is_some_and(|mouse| mouse.detail() > 0)
                },
                |pointer| pointer.pointer_id() == id,
            );
            if matching {
                router.swallow_click.set(None);
                event.prevent_default();
                event.stop_immediate_propagation();
            }
        })?;
        router.listen(document.as_ref(), "scroll", true, |router, _| {
            router.refresh()
        })?;
        router.listen(window.as_ref(), "resize", false, |router, _| {
            router.refresh()
        })?;
        for (_, ancestor) in super::embedding_frames(document) {
            router.listen(ancestor.as_ref(), "scroll", true, |router, _| {
                router.refresh()
            })?;
            if let Some(window) = ancestor.default_view() {
                router.listen(window.as_ref(), "resize", false, |router, _| {
                    router.refresh()
                })?;
            }
        }
        ROUTERS.with_borrow_mut(|routers| routers.push(Rc::downgrade(&router)));
        Ok(router)
    }

    fn listen(
        self: &Rc<Self>,
        target: &EventTarget,
        name: &'static str,
        capture: bool,
        handler: impl Fn(&Rc<Self>, &Event) + 'static,
    ) -> Result<(), JsValue> {
        let weak = Rc::downgrade(self);
        let closure = Closure::<dyn Fn(Event)>::new(move |event: Event| {
            if let Some(router) = weak.upgrade() {
                handler(&router, &event);
            }
        });
        self.guards
            .borrow_mut()
            .push(AttachedListener::attach(target, name, capture, closure)?);
        Ok(())
    }

    fn top(&self) -> Option<(Rc<Mount>, Layer)> {
        self.top_matching(|_| true)
    }

    fn top_matching(&self, filter: impl Fn(&Layer) -> bool) -> Option<(Rc<Mount>, Layer)> {
        self.layers
            .borrow()
            .iter()
            .rev()
            .filter(|entry| filter(&entry.layer))
            .find_map(|entry| {
                let mount = entry.mount.upgrade()?;
                mount
                    .panels
                    .get(&entry.layer.panel)
                    .filter(|panel| panel.element.is_connected())?;
                Some((mount, entry.layer))
            })
    }

    fn is_top(&self, mount: &Rc<Mount>, panel: NodeId) -> bool {
        self.top()
            .is_some_and(|(owner, layer)| layer.panel == panel && Rc::ptr_eq(&owner, mount))
    }

    fn is_shown(&self, mount: &Rc<Mount>, id: NodeId) -> bool {
        self.layers
            .borrow()
            .iter()
            .any(|entry| entry.layer.panel == id && entry.mount.ptr_eq(&Rc::downgrade(mount)))
    }

    fn push(&self, mount: &Rc<Mount>, layer: Layer) {
        let mut layers = self.layers.borrow_mut();
        layers.retain(|entry| entry.mount.strong_count() > 0);
        layers.push(Projected {
            mount: Rc::downgrade(mount),
            layer,
        });
    }

    fn update(&self, mount: &Rc<Mount>, layer: Layer) {
        if let Some(entry) = self.layers.borrow_mut().iter_mut().find(|entry| {
            entry.layer.panel == layer.panel && entry.mount.ptr_eq(&Rc::downgrade(mount))
        }) {
            entry.layer = layer;
        }
    }

    fn remove(&self, mount: &Rc<Mount>, id: NodeId) {
        self.layers
            .borrow_mut()
            .retain(|entry| entry.layer.panel != id || !entry.mount.ptr_eq(&Rc::downgrade(mount)));
    }

    fn focus(&self, owner: &Rc<RefCell<AppTree>>, target: NodeId) {
        let mount = self
            .mounts
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .find(|mount| {
                Rc::ptr_eq(&mount.owner, owner)
                    && mount
                        .elements
                        .get(&target)
                        .is_some_and(|element| element.is_connected())
            });
        if let Some(mount) = mount {
            mount.focus(target);
        }
    }

    fn refresh_owner(&self, owner: &Rc<RefCell<AppTree>>, initialize: bool) -> Result<(), JsValue> {
        let old_modal = self
            .top_matching(|layer| layer.modal)
            .filter(|(mount, _)| Rc::ptr_eq(&mount.owner, owner));
        let mounts: Vec<_> = self
            .mounts
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .filter(|mount| Rc::ptr_eq(&mount.owner, owner))
            .collect();
        let frame = viewport(&self.document);
        let panel = |id| mounts.iter().find_map(|mount| mount.panels.get(&id));
        let (reconciled, desired, focus_lost) = {
            let Ok(mut tree) = owner.try_borrow_mut() else {
                return Ok(());
            };
            record_media_width(&mut tree, &self.document);
            let reconciled = overlay::reconcile(&mut tree, frame);
            let before = overlay::layers(&tree, frame);
            let lists: Vec<_> = before
                .iter()
                .map(|layer| layer.panel)
                .filter(|&id| mikui_core::components::select::is_list_panel(&tree, id))
                .collect();
            let clipped = overlay::reconcile_anchors(&mut tree, |id| {
                // An open list stays when its trigger scrolls out of sight.
                lists.contains(&id)
                    || panel(id).is_some_and(|p| {
                        p.element.is_connected() && visible_anchor(&p.trigger, frame).is_some()
                    })
            });
            let (desired, focus_lost) = if clipped {
                let desired = overlay::layers(&tree, frame);
                let focus_lost = before.into_iter().rev().find(|layer| {
                    !desired.iter().any(|kept| kept.panel == layer.panel)
                        && panel(layer.panel).is_some_and(|p| {
                            focused_element(&p.element).is_some_and(|target| {
                                super::shadow_including_contains(&p.element, &target)
                            })
                        })
                });
                (desired, focus_lost)
            } else {
                (before, None)
            };
            (reconciled, desired, focus_lost)
        };
        // Nested layers can be rendered by a different row than their owner
        // panel. Reproject all parts of this tree on each Core transition.
        for mount in &mounts {
            mount.refresh(&desired, initialize)?;
        }
        super::select_list::refresh(owner);
        // A content-sized panel is measured once it is shown. A new height
        // moves it, and whatever is stacked on it.
        let resized = owner.try_borrow_mut().ok().and_then(|mut tree| {
            let mut changed = false;
            for layer in &desired {
                if !overlay::is_content_sized(&tree, layer.panel, frame.width) {
                    continue;
                }
                let Some(panel) = panel(layer.panel) else {
                    continue;
                };
                if let Ok(height) = panel.content_height(layer.rect.width) {
                    changed |= overlay::record_extent(&mut tree, layer.panel, height);
                }
            }
            changed.then(|| overlay::layers(&tree, frame))
        });
        if let Some(desired) = &resized {
            for mount in &mounts {
                mount.refresh(desired, false)?;
            }
        }
        let desired = resized.unwrap_or(desired);
        let recovery = owner
            .try_borrow()
            .ok()
            .and_then(|tree| recover_anchor_focus(&tree, &mounts, &desired, focus_lost, frame));
        if let Some(target) = recovery {
            self.focus(owner, target);
        }
        if let Some((old_mount, layer)) = old_modal.filter(|_| reconciled) {
            if !self.is_shown(&old_mount, layer.panel) {
                if let Some((new_mount, new_layer)) = self.top_matching(|layer| layer.modal) {
                    new_mount.focus(new_layer.focus.unwrap_or(new_layer.panel));
                } else if let Some(trigger) = old_mount
                    .panels
                    .get(&layer.panel)
                    .map(|p| &p.trigger)
                    .filter(|e| focusable(e))
                {
                    trigger.focus()?;
                } else {
                    let root = old_mount
                        .root
                        .closest(&format!("[{}]", super::ROOT_MARKER_ATTR))?
                        .unwrap_or_else(|| old_mount.root.clone());
                    if let Some(target) = tab_stops(&root).first() {
                        target.focus()?;
                    }
                }
            }
        }
        Ok(())
    }

    fn refresh(&self) {
        let mounts: Vec<_> = self
            .mounts
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .collect();
        self.mounts
            .borrow_mut()
            .retain(|mount| mount.strong_count() > 0);
        let mut refreshed = std::collections::HashSet::new();
        for mount in mounts {
            if !mount.shown.borrow().is_empty() && refreshed.insert(Rc::as_ptr(&mount.owner)) {
                log_error(self.refresh_owner(&mount.owner, false));
            }
        }
    }
}

fn recover_anchor_focus(
    tree: &AppTree,
    mounts: &[Rc<Mount>],
    layers: &[Layer],
    lost: Option<Layer>,
    frame: Bounds,
) -> Option<NodeId> {
    let element = |id| mounts.iter().find_map(|mount| mount.elements.get(&id));
    let parent = if let Some(lost) = lost {
        layers
            .iter()
            .rfind(|layer| overlay::contains(tree, layer.panel, lost.trigger))?
    } else {
        layers.iter().rev().find(|layer| {
            let Some(active) = element(layer.panel).and_then(focused_element) else {
                return false;
            };
            overlay::outputs(tree, layer.root)
                .iter()
                .copied()
                .any(|id| {
                    overlay::contains(tree, layer.panel, id)
                        && overlay::routed(tree, id)
                        && element(id).is_some_and(|row| {
                            super::shadow_including_contains(row, &active)
                                && visible_anchor(row, frame).is_none()
                        })
                })
        })?
    };
    let visible = |id| {
        element(id).is_some_and(|element| {
            element.dyn_ref::<HtmlElement>().is_some_and(focusable)
                && visible_anchor(element, frame).is_some()
        })
    };
    Some(
        parent
            .focus
            .filter(|&id| visible(id))
            .or_else(|| {
                overlay::outputs(tree, parent.root)
                    .iter()
                    .copied()
                    .find(|&id| {
                        overlay::contains(tree, parent.panel, id)
                            && overlay::routed(tree, id)
                            && visible(id)
                    })
            })
            .unwrap_or(parent.panel),
    )
}

impl Drop for Router {
    fn drop(&mut self) {
        self.style.remove();
    }
}

fn inside_rect(panel: &Element, x: f32, y: f32) -> bool {
    let rect = panel.get_bounding_client_rect();
    let x = f64::from(x);
    let y = f64::from(y);
    x >= rect.left() && x < rect.right() && y >= rect.top() && y < rect.bottom()
}

fn path_has(event: &Event, element: &Element) -> bool {
    event
        .composed_path()
        .iter()
        .any(|target| target == *element.unchecked_ref::<JsValue>())
}

fn log_error(result: Result<(), JsValue>) {
    if let Err(error) = result {
        web_sys::console::error_1(&error);
    }
}

impl Router {
    fn inside_anchor_ancestry(&self, mount: &Mount, top: Layer, event: &Event) -> bool {
        let Ok(tree) = mount.owner.try_borrow() else {
            return false;
        };
        let control = mount.control(event);
        let peer = |trigger| control.is_some_and(|id| overlay::peer_triggers(&tree, trigger, id));
        overlay::anchored(&tree, top.panel)
            && (peer(top.trigger)
                || self.layers.borrow().iter().any(|entry| {
                    let Some(parent) = entry.mount.upgrade() else {
                        return false;
                    };
                    let layer = entry.layer;
                    if layer.panel == top.panel
                        || !Rc::ptr_eq(&mount.owner, &parent.owner)
                        || !overlay::anchored(&tree, layer.panel)
                        || !overlay::contains(&tree, layer.panel, top.trigger)
                    {
                        return false;
                    }
                    let panel = &parent.panels[&layer.panel];
                    peer(layer.trigger)
                        || path_has(event, panel.element.as_ref())
                        || path_has(event, panel.trigger.as_ref())
                }))
    }

    fn accepts(&self, event: &Event, panel: &Element) -> bool {
        let own_modal = popup_modal(panel);
        let event_modal = modal_in_path(event);
        let focused_modal = focused_element(panel).as_ref().and_then(popup_modal);
        event_modal
            .or(focused_modal)
            .is_none_or(|modal| Some(modal) == own_modal)
    }

    fn key(&self, event: &Event) {
        let Some(key) = event.dyn_ref::<KeyboardEvent>() else {
            return;
        };
        if event.default_prevented()
            || key.is_composing()
            || key.alt_key()
            || key.ctrl_key()
            || key.meta_key()
        {
            return;
        }
        let Some((mount, layer)) = self.top() else {
            return;
        };
        let panel = &mount.panels[&layer.panel].element;
        if self.key_top.get(event.unchecked_ref()) != *panel.unchecked_ref::<JsValue>()
            || !self.accepts(event, panel.as_ref())
        {
            return;
        }
        if key.key() == "Escape" && !key.shift_key() {
            event.prevent_default();
            if !key.repeat() {
                if mount.panels[&layer.panel].hover.is_some() {
                    log_error(mount.dismiss_hover(layer.panel));
                } else {
                    log_error(mount.dismiss(false, true));
                }
            }
        } else if key.key() == "Tab" {
            // A panel with no enabled row receives focus directly. There is
            // no routed row to close the chain and restore its trigger.
            if event.composed_path().get(0) == *panel.unchecked_ref::<JsValue>()
                && mount
                    .owner
                    .try_borrow()
                    .is_ok_and(|tree| overlay::anchored(&tree, layer.panel))
            {
                log_error(mount.dismiss(true, true));
            }
            if let Some((owner, modal)) = self.top_matching(|layer| layer.modal) {
                let panel = &owner.panels[&modal.panel].element;
                if self.accepts(event, panel.as_ref()) {
                    wrap_tab(event, panel.as_ref(), key.shift_key());
                }
            }
        }
    }

    fn dismiss_exited_scopes(&self, event: &Event) {
        let Some((owner, top)) = self.top() else {
            return;
        };
        if owner.projecting.get() {
            return;
        }
        // Scope ancestry follows the tree. Other branches can be interleaved
        // in stacking order, so popping adjacent layers would close siblings.
        let changed = {
            let Ok(mut tree) = owner.owner.try_borrow_mut() else {
                return;
            };
            let mut changed = false;
            for entry in self.layers.borrow().iter().rev() {
                let Some(mount) = entry.mount.upgrade() else {
                    continue;
                };
                if !Rc::ptr_eq(&mount.owner, &owner.owner) || mount.projecting.get() {
                    continue;
                }
                let trigger = entry.layer.trigger;
                let Some(id) = overlay::focus_scope(&tree, trigger) else {
                    continue;
                };
                if !overlay::contains(&tree, id, top.trigger) {
                    continue;
                }
                let Some(scope) = mount.elements.get(&id) else {
                    continue;
                };
                if !self.accepts(event, scope) || path_has(event, scope) {
                    continue;
                }
                changed |= overlay::dismiss_on_focus_exit(&mut tree, trigger);
            }
            changed
        };
        if changed {
            log_error(self.refresh_owner(&owner.owner, false));
        }
    }

    fn guard_focus(&self, event: &Event) {
        self.dismiss_exited_scopes(event);
        let Some((owner, modal)) = self.top_matching(|layer| layer.modal) else {
            return;
        };
        let panel = &owner.panels[&modal.panel].element;
        if owner.projecting.get()
            || !self.accepts(event, panel.as_ref())
            || path_has(event, panel.as_ref())
        {
            return;
        }
        owner.focus(modal.focus.unwrap_or(modal.panel));
    }

    fn pointer_down(&self, event: &Event) {
        let Some(pointer) = event.dyn_ref::<PointerEvent>() else {
            return;
        };
        if event.default_prevented() || pointer.button() != 0 || !pointer.is_primary() {
            return;
        }
        self.swallow_click.set(None);
        self.finish_drag();
        let Some((mount, layer)) = self.top() else {
            return;
        };
        let panel = &mount.panels[&layer.panel];
        if !self.accepts(event, panel.element.as_ref()) {
            return;
        }
        let Some(point) = pointer_point(pointer) else {
            return;
        };
        let originated_at_panel =
            event.composed_path().get(0) == *panel.element.unchecked_ref::<JsValue>();
        let inside = path_has(event, panel.element.as_ref())
            && (!originated_at_panel || inside_rect(panel.element.as_ref(), point.x, point.y));
        if !inside {
            if path_has(event, panel.trigger.as_ref())
                || self.inside_anchor_ancestry(&mount, layer, event)
            {
                return;
            }
            if layer.modal {
                // Consume the remainder even if Core closes the modal before
                // the browser dispatches the corresponding click.
                self.swallow_click.set(Some(pointer.pointer_id()));
                event.prevent_default();
            }
            if layer.dismiss_outside {
                if panel.hover.is_some() {
                    log_error(mount.dismiss_hover(layer.panel));
                } else {
                    log_error(mount.dismiss(true, layer.modal));
                }
            }
            return;
        }

        let Some(edge) = layer.swipe else { return };
        let Some(origin) = event
            .composed_path()
            .iter()
            .find_map(|value| value.dyn_into::<Element>().ok())
        else {
            return;
        };
        if origin
            // A Scroll Area's bar has its own drag.
            .closest(
                "button, input, select, textarea, a[href], label, [contenteditable=true], \
                 [data-slot=scroll-area-scrollbar]",
            )
            .ok()
            .flatten()
            .is_some_and(|control| panel.element.contains(Some(&control)))
        {
            return;
        }
        let handle = origin
            .closest(HANDLE)
            .ok()
            .flatten()
            .filter(|handle| panel.element.contains(Some(handle)));
        if pointer.pointer_type() == "touch" && handle.is_none() {
            return;
        }
        self.drag.replace(Some(Drag {
            mount: Rc::downgrade(&mount),
            panel: layer.panel,
            pointer: pointer.pointer_id(),
            edge,
            x: point.x,
            y: point.y,
            captured: false,
        }));
    }

    fn pointer_drag(&self, name: &str, event: &Event) {
        let Some(pointer) = event.dyn_ref::<PointerEvent>() else {
            return;
        };
        let Some(mut drag) = self.drag.take() else {
            return;
        };
        if pointer.pointer_id() != drag.pointer {
            self.drag.replace(Some(drag));
            return;
        }
        let Some(mount) = drag.mount.upgrade() else {
            return;
        };
        let panel = &mount.panels[&drag.panel].element;
        // A touch starts with implicit capture on its handle. Transferring
        // that capture to the panel first emits loss on the previous target.
        if name == "lostpointercapture"
            && event.composed_path().get(0) != *panel.unchecked_ref::<JsValue>()
        {
            self.drag.replace(Some(drag));
            return;
        }
        if !self.is_top(&mount, drag.panel)
            || matches!(name, "pointercancel" | "lostpointercapture")
        {
            drag.reset(panel);
            return;
        }
        let Some(point) = pointer_point(pointer) else {
            drag.reset(panel);
            return;
        };
        let dx = point.x - drag.x;
        let dy = point.y - drag.y;
        let (main, cross) = if matches!(drag.edge, Edge::Left | Edge::Right) {
            (dx, dy)
        } else {
            (dy, dx)
        };
        if name == "pointerup" {
            drag.reset(panel);
            if drag.captured || (main.abs() > cross.abs() && main.abs() > f32::EPSILON) {
                match mount.swipe(dx, dy) {
                    Ok(true) => {
                        self.swallow_click.set(Some(pointer.pointer_id()));
                        event.prevent_default();
                    }
                    Ok(false) => {
                        if drag.captured {
                            self.swallow_click.set(Some(pointer.pointer_id()));
                        }
                    }
                    Err(error) => web_sys::console::error_1(&error),
                }
            }
            return;
        }
        if pointer.pointer_type() == "mouse" && pointer.buttons() & 1 == 0 {
            drag.reset(panel);
            return;
        }
        if !drag.captured && main.abs() >= 4.0 && main.abs() > cross.abs() {
            drag.captured = panel.set_pointer_capture(pointer.pointer_id()).is_ok();
        }
        if drag.captured {
            let translation = if matches!(drag.edge, Edge::Left | Edge::Right) {
                format!("{dx}px 0")
            } else {
                format!("0 {dy}px")
            };
            let _ = panel.style().set_property("translate", &translation);
            event.prevent_default();
        }
        self.drag.replace(Some(drag));
    }

    fn finish_drag(&self) {
        if let Some(drag) = self.drag.take() {
            if let Some(mount) = drag.mount.upgrade() {
                drag.reset(&mount.panels[&drag.panel].element);
            }
        }
    }
}

struct Drag {
    mount: Weak<Mount>,
    panel: NodeId,
    pointer: i32,
    edge: Edge,
    x: f32,
    y: f32,
    captured: bool,
}

impl Drag {
    fn reset(&self, panel: &HtmlDialogElement) {
        let _ = panel.style().remove_property("translate");
        if self.captured {
            let _ = panel.release_pointer_capture(self.pointer);
        }
    }
}

fn tab_stops(panel: &Element) -> Vec<HtmlElement> {
    let Ok(nodes) = panel.query_selector_all("*") else {
        return Vec::new();
    };
    let mut stops: Vec<_> = (0..nodes.length())
        .filter_map(|index| nodes.item(index)?.dyn_into::<HtmlElement>().ok())
        .filter(tabbable)
        .collect();
    // Positive indices precede the normal DOM order, including composites.
    stops.sort_by_key(|element| (element.tab_index() <= 0, element.tab_index().max(0)));
    stops
}

fn same_radio_group(a: &HtmlInputElement, b: &HtmlInputElement) -> bool {
    a.type_() == "radio"
        && b.type_() == "radio"
        && !a.name().is_empty()
        && a.name() == b.name()
        && a.form() == b.form()
        && a.get_root_node() == b.get_root_node()
}

fn wrap_tab(event: &Event, panel: &Element, reverse: bool) {
    let active = focused_element(panel);
    let stops = tab_stops(panel);
    // Let the browser move between all ordinary controls. Only handle the
    // wrap boundary, where an unchecked radio group is a single native stop.
    let mut ordered: Vec<&HtmlElement> = Vec::new();
    let mut indices: Vec<_> = stops.iter().collect();
    if reverse {
        indices.reverse();
    }
    for element in indices {
        let Some(radio) = element
            .dyn_ref::<HtmlInputElement>()
            .filter(|input| input.type_() == "radio" && !input.name().is_empty())
        else {
            ordered.push(element);
            continue;
        };
        if ordered.iter().any(|other| {
            other
                .dyn_ref::<HtmlInputElement>()
                .is_some_and(|other| same_radio_group(radio, other))
        }) {
            continue;
        }
        let checked = stops.iter().find(|other| {
            other
                .dyn_ref::<HtmlInputElement>()
                .is_some_and(|other| same_radio_group(radio, other) && other.checked())
        });
        if let Some(checked) = checked {
            if checked == element {
                ordered.push(element);
            }
        } else {
            ordered.push(element);
        }
    }
    let at_end = match (active, ordered.last()) {
        (Some(active), Some(last)) => {
            !super::shadow_including_contains(panel, &active)
                || active.is_same_node(Some(last.unchecked_ref()))
                || active.dyn_ref::<HtmlInputElement>().is_some_and(|active| {
                    last.dyn_ref::<HtmlInputElement>()
                        .is_some_and(|last| same_radio_group(active, last))
                })
                || active == *panel
        }
        _ => true,
    };
    if at_end {
        event.prevent_default();
        if let Some(first) = ordered.first() {
            let _ = first.focus();
        } else {
            let _ = panel.unchecked_ref::<HtmlElement>().focus();
        }
    }
}
