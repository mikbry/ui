//! Owned normal-DOM Sheet. Native `<dialog>.showModal()` supplies top-layer
//! modality, inert background, focus containment and browser focus recovery.
//! This is browser-only; construct no DOM objects during SSR. Keep the owner
//! alive while mounted. Content is transferred, and detached on owner drop.
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use mikui_core::{
    geometry::{Point, Rect, Size},
    headless::Sheet,
    overlay::OverlayStack,
};
use mikui_runtime::NodeId;
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{
    Document, Element, Event, EventTarget, HtmlDialogElement, HtmlElement, KeyboardEvent,
    PointerEvent,
};

type Listener = (EventTarget, &'static str, Closure<dyn FnMut(Event)>);
fn node() -> NodeId {
    NodeId::from_raw(0, 0)
}

fn focusable(element: &HtmlElement) -> bool {
    element.is_connected()
        && !element
            .matches(":disabled, [aria-disabled=true], [inert], [inert] *")
            .unwrap_or(true)
        && element.get_client_rects().length() > 0
        && element
            .owner_document()
            .and_then(|d| d.default_view())
            .and_then(|w| w.get_computed_style(element).ok().flatten())
            .is_some_and(|style| {
                style
                    .get_property_value("visibility")
                    .is_ok_and(|v| v != "hidden" && v != "collapse")
            })
}

fn tabbable(element: &HtmlElement) -> bool {
    // tabIndex reflects native HTML controls (including summary and embedded
    // content), but editing hosts have an implicit stop even when it is -1.
    // isContentEditable resolves empty/plaintext-only/invalid values and
    // inheritance, including contenteditable=false boundaries. Nested editable
    // descendants only get their own stop with an explicit nonnegative index.
    let editing_host = !element.has_attribute("tabindex")
        && element.is_content_editable()
        && !element
            .parent_element()
            .and_then(|p| p.dyn_into::<HtmlElement>().ok())
            .is_some_and(|p| p.is_content_editable());
    if !(element.tab_index() >= 0 || editing_host) || !focusable(element) {
        return false;
    }
    // Descendants of closed details can still have layout rects in Chrome.
    // Only the first summary subtree remains available to keyboard navigation.
    let mut ancestor = element.parent_element();
    while let Some(parent) = ancestor {
        if parent.matches("details:not([open])").unwrap_or(false) {
            let summary = parent.query_selector(":scope > summary").ok().flatten();
            if !summary.is_some_and(|s| s.contains(Some(element))) {
                return false;
            }
        }
        ancestor = parent.parent_element();
    }
    true
}

struct Projection {
    document: Document,
    dialog: HtmlDialogElement,
    model: Sheet,
    stack: OverlayStack,
    trigger: Option<HtmlElement>,
    restore: Option<HtmlElement>,
}

impl Projection {
    fn layout(&mut self) -> Result<(), JsValue> {
        let viewport_element = self
            .document
            .document_element()
            .ok_or_else(|| JsValue::from_str("Sheet requires document.documentElement"))?;
        let viewport = Rect::new(
            Point::ZERO,
            Size::new(
                viewport_element.client_width() as f32,
                viewport_element.client_height() as f32,
            ),
        );
        let panel = self
            .model
            .panel_rect(viewport)
            .ok_or_else(|| JsValue::from_str("Sheet requires a nonempty viewport"))?;
        for (name, value) in [
            ("left", panel.origin.x),
            ("top", panel.origin.y),
            ("width", panel.size.width),
            ("height", panel.size.height),
        ] {
            self.dialog
                .style()
                .set_property(name, &format!("{value}px"))?;
        }
        if self.model.is_open() {
            self.stack.set_top_rect(panel);
        }
        Ok(())
    }

    fn open(&mut self, from_trigger: bool) -> Result<(), JsValue> {
        if self.model.is_open() || (from_trigger && self.trigger_disabled()) {
            return Ok(());
        }
        if !self.dialog.is_connected() {
            return Err(JsValue::from_str("Sheet must be mounted before opening"));
        }
        if self
            .document
            .query_selector("dialog.mikui-sheet[open]")?
            .is_some()
        {
            return Err(JsValue::from_str(
                "Close the current Sheet before opening another",
            ));
        }
        self.layout()?;
        self.restore = self
            .trigger
            .as_ref()
            .filter(|t| focusable(t))
            .cloned()
            .or_else(|| {
                self.document
                    .active_element()?
                    .dyn_into::<HtmlElement>()
                    .ok()
                    .filter(focusable)
            });
        self.dialog.show_modal()?;
        self.model.open();
        let r = self.dialog.get_bounding_client_rect();
        self.stack.push(mikui_core::overlay::OverlayEntry {
            node: node(),
            rect: Rect::new(
                Point::new(r.x() as f32, r.y() as f32),
                Size::new(r.width() as f32, r.height() as f32),
            ),
            owned: vec![],
            modal: true,
            trigger: None,
            dismiss: mikui_core::overlay::DismissOn::modal(),
        });
        self.expanded(true)?;
        Ok(())
    }

    fn trigger_disabled(&self) -> bool {
        self.model.trigger_disabled()
            || self
                .trigger
                .as_ref()
                .is_some_and(|t| t.matches(":disabled, [aria-disabled=true]").unwrap_or(true))
    }

    fn expanded(&self, open: bool) -> Result<(), JsValue> {
        if let Some(trigger) = &self.trigger {
            trigger.set_attribute("aria-expanded", if open { "true" } else { "false" })?;
        }
        Ok(())
    }

    fn close(&mut self) {
        if !self.model.close() {
            return;
        }
        self.stack.remove(node());
        self.dialog.close();
        let _ = self.expanded(false);
        if let Some(restore) = self.restore.take().filter(focusable) {
            let _ = restore.focus();
        } else if let Some(active) = self
            .document
            .active_element()
            .and_then(|e| e.dyn_into::<HtmlElement>().ok())
            .filter(|e| !focusable(e))
        {
            // Native dialog may restore an aria-disabled (still natively
            // focusable) trigger. Do not retain that invalid destination.
            let _ = active.blur();
        }
    }
}

/// A bounded Sheet with an accessible plain-text name, native Close button and
/// arbitrary host DOM content. `trigger` is an optional host-owned button; its
/// disabled/aria-disabled state is respected. Programmatic `open` works without
/// a trigger. The browser chooses initial focus (Close, then content Tab order).
///
/// One Sheet at a time per document is supported. Do not externally remove an
/// open dialog or mutate its controls; close/drop the owner first. No canvas,
/// animation, swipe, portal framework or SSR hydration behavior is implied.
pub struct WebSheet {
    projection: Rc<RefCell<Projection>>,
    listeners: Vec<Listener>,
    style: Element,
    trigger_attributes: Vec<(&'static str, Option<String>)>,
}

impl WebSheet {
    pub fn new(
        document: &Document,
        name: &str,
        mut model: Sheet,
        content: Element,
        trigger: Option<HtmlElement>,
    ) -> Result<Self, JsValue> {
        model.close();
        let dialog: HtmlDialogElement = document.create_element("dialog")?.dyn_into()?;
        thread_local! { static NEXT: Cell<u64> = const { Cell::new(0) }; }
        let id = NEXT.with(|n| {
            let next = n.get() + 1;
            n.set(next);
            format!("mikui-sheet-{next}")
        });
        dialog.set_id(&id);
        dialog.set_class_name("mikui-sheet");
        dialog.set_attribute("aria-label", name)?;
        dialog.set_attribute("aria-modal", "true")?;
        dialog.set_attribute("style", "position:fixed;inset:auto;margin:0;box-sizing:border-box;max-width:none;max-height:none;padding:24px;border:1px solid var(--border,#ddd);border-radius:0;background:var(--background,white);color:var(--foreground,#111);overflow:auto;")?;
        let close = document.create_element("button")?;
        close.set_attribute("type", "button")?;
        close.set_attribute("data-sheet-close", "")?;
        close.set_text_content(Some("Close"));
        dialog.append_child(&close)?;
        dialog.append_child(&content)?;
        let style = document.create_element("style")?;
        style.set_text_content(Some(".mikui-sheet::backdrop{background:rgb(0 0 0 / .5)}"));
        let mut owner = Self {
            projection: Rc::new(RefCell::new(Projection {
                document: document.clone(),
                dialog: dialog.clone(),
                model,
                stack: OverlayStack::new(),
                trigger: trigger.clone(),
                restore: None,
            })),
            listeners: Vec::new(),
            style,
            trigger_attributes: Vec::new(),
        };
        if let Some(trigger) = &trigger {
            owner
                .trigger_attributes
                .push(("aria-disabled", trigger.get_attribute("aria-disabled")));
            if owner.projection.borrow().model.trigger_disabled() {
                trigger.set_attribute("aria-disabled", "true")?;
            }
            for (name, value) in [
                ("aria-haspopup", "dialog"),
                ("aria-controls", id.as_str()),
                ("aria-expanded", "false"),
            ] {
                owner
                    .trigger_attributes
                    .push((name, trigger.get_attribute(name)));
                trigger.set_attribute(name, value)?;
            }
            owner.listen(trigger.as_ref(), "click", |p, _| p.open(true))?;
        }
        owner.listen(close.as_ref(), "click", |p, _| {
            p.close();
            Ok(())
        })?;
        owner.listen(dialog.as_ref(), "cancel", |p, event| {
            event.prevent_default();
            if p.stack.escape_target() == Some(node()) {
                p.close();
            }
            Ok(())
        })?;
        owner.listen(dialog.as_ref(), "keydown", |p, event| {
            let Some(key) = event.dyn_ref::<KeyboardEvent>() else {
                return Ok(());
            };
            if !p.model.is_open()
                || key.default_prevented()
                || key.is_composing()
                || key.ctrl_key()
                || key.alt_key()
                || key.meta_key()
            {
                return Ok(());
            }
            if key.key() == "Escape" && p.stack.escape_target() == Some(node()) {
                key.prevent_default();
                key.stop_propagation();
                p.close();
                return Ok(());
            }
            if key.key() != "Tab" {
                return Ok(());
            }
            // Native dialog makes the page inert, but Chrome may send Tab at
            // the last control to browser chrome. Sheet keeps its local cycle.
            // Re-read mounted controls for every press, including host updates.
            let candidates = p.dialog.query_selector_all("*")?;
            let mut stops = (0..candidates.length())
                .filter_map(|i| candidates.item(i)?.dyn_into::<HtmlElement>().ok())
                .filter(tabbable)
                .collect::<Vec<_>>();
            stops.sort_by_key(|e| (e.tab_index() <= 0, e.tab_index().max(0)));
            if !stops.is_empty() {
                let active = p.document.active_element();
                let current = stops
                    .iter()
                    .position(|e| active.as_ref().is_some_and(|a| a == e.as_ref()));
                let next = match (current, key.shift_key()) {
                    (Some(i), true) => (i + stops.len() - 1) % stops.len(),
                    (Some(i), false) => (i + 1) % stops.len(),
                    (None, true) => stops.len() - 1,
                    (None, false) => 0,
                };
                stops[next].focus()?;
            }
            key.prevent_default();
            key.stop_propagation();
            Ok(())
        })?;
        owner.listen(dialog.as_ref(), "close", |p, _| {
            // A queued close event from a prior life must not close a reopen.
            if !p.dialog.open() {
                p.close();
            }
            Ok(())
        })?;
        owner.listen(dialog.as_ref(), "pointerdown", |p, event| {
            let Some(pointer) = event.dyn_ref::<PointerEvent>() else {
                return Ok(());
            };
            if !pointer.is_primary() || pointer.button() != 0 || !p.model.is_open() {
                return Ok(());
            }
            // The browser retargets backdrop input to the dialog. Geometry
            // distinguishes its backdrop from inert interior chrome.
            p.layout()?;
            if p.stack.outside_press_dismisses(
                Point::new(pointer.client_x() as f32, pointer.client_y() as f32),
                None,
            ) {
                event.prevent_default();
                event.stop_propagation();
                p.close();
            }
            Ok(())
        })?;
        let window = document
            .default_view()
            .ok_or_else(|| JsValue::from_str("Sheet requires a browser window"))?;
        owner.listen(window.as_ref(), "resize", |p, _| p.layout())?;
        document
            .head()
            .ok_or_else(|| JsValue::from_str("Sheet requires document.head"))?
            .append_child(&owner.style)?;
        document
            .body()
            .ok_or_else(|| JsValue::from_str("Sheet requires document.body"))?
            .append_child(&dialog)?;
        owner.projection.borrow_mut().layout()?;
        Ok(owner)
    }

    fn listen(
        &mut self,
        target: &EventTarget,
        kind: &'static str,
        mut handler: impl FnMut(&mut Projection, Event) -> Result<(), JsValue> + 'static,
    ) -> Result<(), JsValue> {
        let weak: Weak<RefCell<Projection>> = Rc::downgrade(&self.projection);
        let closure = Closure::wrap(Box::new(move |event: Event| {
            if let Some(p) = weak.upgrade() {
                // Native dialog close/focus events can run synchronously.
                if let Ok(mut p) = p.try_borrow_mut() {
                    if let Err(error) = handler(&mut p, event) {
                        web_sys::console::error_1(&error);
                    }
                }
            }
        }) as Box<dyn FnMut(Event)>);
        target.add_event_listener_with_callback(kind, closure.as_ref().unchecked_ref())?;
        self.listeners.push((target.clone(), kind, closure));
        Ok(())
    }

    pub fn element(&self) -> HtmlDialogElement {
        self.projection.borrow().dialog.clone()
    }
    pub fn is_open(&self) -> bool {
        self.projection.borrow().model.is_open()
    }
    pub fn open(&self) -> Result<(), JsValue> {
        self.projection.borrow_mut().open(false)
    }
    pub fn close(&self) {
        self.projection.borrow_mut().close();
    }
    /// Update the requested panel thickness using [`Sheet::extent`]'s
    /// validation and viewport clamping. Hosts can implement responsive
    /// recipes without changing the fixed 320-unit default or modal policy.
    /// Open geometry and outside-press bounds are refreshed together.
    pub fn set_extent(&self, extent: f32) -> Result<(), JsValue> {
        let mut p = self.projection.borrow_mut();
        p.model = std::mem::take(&mut p.model).extent(extent);
        p.layout()
    }
    pub fn set_trigger_disabled(&self, disabled: bool) {
        let mut p = self.projection.borrow_mut();
        p.model.set_trigger_disabled(disabled);
        if let Some(trigger) = &p.trigger {
            let _ = trigger.set_attribute("aria-disabled", if disabled { "true" } else { "false" });
        }
    }
}

impl Drop for WebSheet {
    fn drop(&mut self) {
        for (target, kind, closure) in self.listeners.drain(..) {
            let _ =
                target.remove_event_listener_with_callback(kind, closure.as_ref().unchecked_ref());
        }
        let mut p = self.projection.borrow_mut();
        p.close();
        p.dialog.remove();
        self.style.remove();
        if let Some(trigger) = &p.trigger {
            for (name, value) in &self.trigger_attributes {
                if let Some(value) = value {
                    let _ = trigger.set_attribute(name, value);
                } else {
                    let _ = trigger.remove_attribute(name);
                }
            }
        }
    }
}
