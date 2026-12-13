//! Owned DOM projection of the headless Resizable split.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use mikui_core::headless::{Resizable, ResizableOrientation};
use mikui_core::layout::FlexDirection;
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{
    Document, Element, Event, EventTarget, HtmlElement, KeyboardEvent, MutationObserver,
    MutationObserverInit, MutationRecord, Node, PointerEvent, ShadowRoot, ShadowRootMode,
};

struct DragRequest {
    pointer_id: i32,
    start_coordinate: f64,
    percent_per_pixel: f64,
}

struct Drag {
    request: DragRequest,
    start_primary: f64,
}

struct Projection {
    model: Resizable,
    root: HtmlElement,
    panels: [HtmlElement; 2],
    separator: HtmlElement,
    pending: Option<DragRequest>,
    drag: Option<Drag>,
    capture_offer_callback: Option<Closure<dyn FnMut(Event)>>,
    capture_offer_root: Option<ShadowRoot>,
    disconnect_observer: Option<Observer>,
    ancestors: Vec<Node>,
    closed_hosts: Vec<Element>,
}

impl Projection {
    fn sync(&self) -> Result<(), JsValue> {
        let sizes = self.model.sizes();
        for (panel, size) in self.panels.iter().zip(sizes) {
            panel.style().set_property("flex-grow", &size.to_string())?;
        }
        self.separator
            .set_attribute("aria-valuenow", &sizes[0].to_string())
    }

    fn horizontal(&self) -> bool {
        self.model.orientation() == ResizableOrientation::Horizontal
    }

    fn reversed(&self) -> bool {
        self.horizontal()
            && self
                .root
                .owner_document()
                .and_then(|document| document.default_view())
                .and_then(|window| window.get_computed_style(&self.root).ok().flatten())
                .and_then(|style| style.get_property_value("direction").ok())
                .is_some_and(|direction| direction == "rtl")
    }

    fn coordinate(&self, pointer: &PointerEvent) -> f64 {
        f64::from(if self.horizontal() {
            pointer.client_x()
        } else {
            pointer.client_y()
        })
    }

    fn keydown(&mut self, event: &KeyboardEvent) -> bool {
        if self.drag.is_some()
            || event.target() != event.current_target()
            || event.alt_key()
            || event.ctrl_key()
            || event.meta_key()
            || event.shift_key()
        {
            return false;
        }
        let key = event.key();
        let key = match key.as_str() {
            "ArrowLeft" if self.reversed() => "ArrowRight",
            "ArrowRight" if self.reversed() => "ArrowLeft",
            key => key,
        };
        let before = self.model.sizes();
        if self.model.resize_key(key) {
            event.prevent_default();
        }
        self.model.sizes() != before
    }

    fn request_drag(&mut self, event: &PointerEvent) {
        if self.drag.is_some()
            || !self.separator.is_connected()
            || !event.is_trusted()
            || event.composed_path().get(0) != *self.separator.unchecked_ref::<JsValue>()
            || !event.is_primary()
            || event.button() != 0
            || self.pending.as_ref().is_some_and(|request| {
                request.pointer_id != event.pointer_id()
                    && self.separator.has_pointer_capture(request.pointer_id)
            })
        {
            return;
        }
        let span: f64 = self
            .panels
            .iter()
            .map(|panel| {
                let rect = panel.get_bounding_client_rect();
                if self.horizontal() {
                    rect.width()
                } else {
                    rect.height()
                }
            })
            .sum();
        if !span.is_finite() || span <= 0.0 {
            return;
        }
        let pointer_id = event.pointer_id();
        self.pending = None;
        if self.watch_ancestors().is_err()
            || self.watch_capture_offer().is_err()
            || self.separator.set_pointer_capture(pointer_id).is_err()
        {
            self.stop_watching();
            return;
        }
        let direction = if self.reversed() { -1.0 } else { 1.0 };
        self.pending = Some(DragRequest {
            pointer_id,
            start_coordinate: self.coordinate(event),
            percent_per_pixel: direction * 100.0 / span,
        });
    }

    fn scope_pointer(&mut self, event: &PointerEvent) -> bool {
        let request = self
            .drag
            .as_ref()
            .map(|drag| &drag.request)
            .or(self.pending.as_ref());
        if !event.is_trusted()
            || request.is_none_or(|request| request.pointer_id != event.pointer_id())
        {
            return false;
        }

        let origin = event.composed_path().get(0);
        let own = origin == *self.separator.unchecked_ref::<JsValue>();
        let hidden = self
            .closed_hosts
            .iter()
            .any(|host| origin == *host.unchecked_ref::<JsValue>());
        match event.type_().as_str() {
            "gotpointercapture" => {
                // A closed root can hide the actual capture target. The
                // offer listener in that root checks it after window capture.
                if own || (hidden && self.separator.has_pointer_capture(event.pointer_id())) {
                    return false;
                }
                if self.pending.take().is_some() {
                    self.stop_watching();
                    return false;
                }
                self.cancel_drag()
            }
            "pointerdown" | "pointercancel" => self.cancel_drag(),
            "pointerup" if own => self.pointer(event),
            // Inside a closed tree the separator can verify the actual path.
            "pointerup" if hidden && self.separator.has_pointer_capture(event.pointer_id()) => {
                false
            }
            "pointerup" => self.cancel_drag(),
            "lostpointercapture"
                if own
                    || origin.is_instance_of::<Document>()
                    || event.target() == event.current_target()
                    || (hidden && !self.separator.has_pointer_capture(event.pointer_id())) =>
            {
                self.cancel_drag()
            }
            _ => false,
        }
    }

    fn pointer(&mut self, event: &PointerEvent) -> bool {
        if !event.is_trusted() {
            return false;
        }
        let name = event.type_();
        if self
            .pending
            .as_ref()
            .is_some_and(|request| request.pointer_id == event.pointer_id())
        {
            match name.as_str() {
                "gotpointercapture" => {
                    if !self.separator.has_pointer_capture(event.pointer_id()) {
                        self.pending = None;
                        self.stop_watching();
                        return false;
                    }
                    self.stop_watching_capture_offer();
                    self.drag = self.pending.take().map(|request| Drag {
                        request,
                        start_primary: self.model.sizes()[0],
                    });
                }
                "pointerup" | "pointercancel" | "lostpointercapture" => return self.cancel_drag(),
                _ => {}
            }
        }
        let Some(drag) = &self.drag else {
            return false;
        };
        if drag.request.pointer_id != event.pointer_id() {
            return false;
        }
        let changed = match name.as_str() {
            "pointermove" | "pointerup" => {
                let delta = self.coordinate(event) - drag.request.start_coordinate;
                self.model
                    .set_primary(drag.start_primary + delta * drag.request.percent_per_pixel)
            }
            "pointercancel" | "lostpointercapture" => return self.cancel_drag(),
            _ => return false,
        };
        if name == "pointerup" {
            self.release_drag();
        }
        changed
    }

    fn cancel_drag(&mut self) -> bool {
        let changed = self
            .drag
            .as_ref()
            .is_some_and(|drag| self.model.set_primary(drag.start_primary));
        self.release_drag();
        changed
    }

    fn watch_capture_offer(&mut self) -> Result<(), JsValue> {
        if let Ok(root) = self.separator.get_root_node().dyn_into::<ShadowRoot>() {
            let callback = self.capture_offer_callback.as_ref().unwrap();
            root.add_event_listener_with_callback_and_bool(
                "gotpointercapture",
                callback.as_ref().unchecked_ref(),
                true,
            )?;
            self.capture_offer_root = Some(root);
        }
        Ok(())
    }

    fn stop_watching_capture_offer(&mut self) {
        if let Some(root) = self.capture_offer_root.take() {
            let callback = self.capture_offer_callback.as_ref().unwrap();
            let _ = root.remove_event_listener_with_callback_and_bool(
                "gotpointercapture",
                callback.as_ref().unchecked_ref(),
                true,
            );
        }
    }

    fn watch_ancestors(&mut self) -> Result<(), JsValue> {
        self.stop_watching();
        let (observer, _) = self.disconnect_observer.as_ref().unwrap();
        let options = MutationObserverInit::new();
        options.set_child_list(true);
        let mut node: Node = self.separator.clone().into();
        self.ancestors.push(node.clone());
        loop {
            if let Some(parent) = node.parent_node() {
                observer.observe_with_options(&parent, &options)?;
                self.ancestors.push(parent.clone());
                node = parent;
            } else if let Some(shadow) = node.dyn_ref::<ShadowRoot>() {
                let host = shadow.host();
                if shadow.mode() == ShadowRootMode::Closed {
                    self.closed_hosts.push(host.clone());
                }
                node = host.into();
                self.ancestors.push(node.clone());
            } else {
                return Ok(());
            }
        }
    }

    fn stop_watching(&mut self) {
        self.stop_watching_capture_offer();
        if let Some((observer, _)) = &self.disconnect_observer {
            observer.disconnect();
        }
        self.ancestors.clear();
        self.closed_hosts.clear();
    }

    fn cancel_if_detached(&mut self, records: &js_sys::Array) -> bool {
        if self.pending.is_none() && self.drag.is_none() {
            return false;
        }
        // Check the original ancestry: a node can be reinserted or moved
        // to a different tree before the observer delivers its records.
        let detached = !self.separator.is_connected()
            || records.iter().any(|record| {
                let removed = record.unchecked_into::<MutationRecord>().removed_nodes();
                (0..removed.length()).any(|i| {
                    removed
                        .item(i)
                        .is_some_and(|node| self.ancestors.contains(&node))
                })
            });
        detached && self.cancel_drag()
    }

    fn release_drag(&mut self) {
        let request = self
            .drag
            .take()
            .map(|drag| drag.request)
            .or_else(|| self.pending.take());
        self.stop_watching();
        if let Some(request) = request {
            if self.separator.has_pointer_capture(request.pointer_id) {
                let _ = self.separator.release_pointer_capture(request.pointer_id);
            }
        }
    }
}

type Listener = (EventTarget, &'static str, Closure<dyn FnMut(Event)>, bool);
type Observer = (MutationObserver, Closure<dyn Fn(js_sys::Array)>);

/// Two persistent content slots and a focusable separator. Keep the owner
/// alive while the root is mounted. Dropping it releases any pointer capture,
/// removes the listeners and detaches the root.
pub struct WebResizable {
    projection: Rc<RefCell<Projection>>,
    listeners: Vec<Listener>,
}

impl WebResizable {
    /// Build a split around two distinct, independent content elements.
    /// The elements are moved into the panel slots once, then stay mounted
    /// through both keyboard and pointer resizing. Give the separator the
    /// accessible name of the primary pane. For vertical layout, give the
    /// root or its container a definite height.
    pub fn new(
        document: &Document,
        label: &str,
        model: Resizable,
        [primary, secondary]: [Element; 2],
    ) -> Result<Self, JsValue> {
        if primary.contains(Some(&secondary)) || secondary.contains(Some(&primary)) {
            return Err(JsValue::from_str("resizable content must be independent"));
        }
        let root: HtmlElement = document.create_element("div")?.dyn_into()?;
        root.set_class_name("mikui-resizable");
        let horizontal = model.layout().direction == FlexDirection::Row;
        let (axis, direction, separator_axis, cursor) = if horizontal {
            ("horizontal", "row", "vertical", "col-resize")
        } else {
            ("vertical", "column", "horizontal", "row-resize")
        };
        root.set_attribute("data-orientation", axis)?;
        root.set_attribute(
            "style",
            &format!("display:flex;flex-direction:{direction};min-width:0;min-height:0;writing-mode:horizontal-tb"),
        )?;

        let first: HtmlElement = document.create_element("div")?.dyn_into()?;
        let second: HtmlElement = document.create_element("div")?.dyn_into()?;
        for panel in [&first, &second] {
            panel.set_class_name("mikui-resizable-panel");
            panel.set_attribute(
                "style",
                "flex:0 1 0px;min-width:0;min-height:0;overflow:auto",
            )?;
        }
        thread_local! { static NEXT: Cell<u64> = const { Cell::new(0) }; }
        let id = NEXT.with(|counter| {
            let next = counter.get() + 1;
            counter.set(next);
            format!("mikui-resizable-primary-{next}")
        });
        first.set_id(&id);

        let separator: HtmlElement = document.create_element("div")?.dyn_into()?;
        separator.set_class_name("mikui-resizable-separator");
        separator.set_tab_index(0);
        separator.set_attribute("role", "separator")?;
        separator.set_attribute("aria-label", label)?;
        separator.set_attribute("aria-controls", &id)?;
        separator.set_attribute("aria-orientation", separator_axis)?;
        separator.set_attribute("aria-valuemin", &model.limits().min.to_string())?;
        separator.set_attribute("aria-valuemax", &model.limits().max.to_string())?;
        separator.set_attribute(
            "style",
            &format!("flex:0 0 24px;min-width:0;min-height:0;display:grid;place-items:center;touch-action:none;user-select:none;cursor:{cursor};outline-offset:-2px"),
        )?;
        let line = document.create_element("span")?;
        line.set_attribute("aria-hidden", "true")?;
        let (width, height) = if horizontal {
            ("1px", "100%")
        } else {
            ("100%", "1px")
        };
        line.set_attribute(
            "style",
            &format!("width:{width};height:{height};background:var(--border,GrayText);pointer-events:none"),
        )?;
        separator.append_child(&line)?;
        root.append_child(&first)?;
        root.append_child(&separator)?;
        root.append_child(&second)?;
        let projection = Projection {
            model,
            root,
            panels: [first, second],
            separator,
            pending: None,
            drag: None,
            capture_offer_callback: None,
            capture_offer_root: None,
            disconnect_observer: None,
            ancestors: Vec::new(),
            closed_hosts: Vec::new(),
        };
        projection.sync()?;

        // Reparenting connected custom elements can synchronously dispatch
        // events on the separator from a lifecycle callback.
        projection.panels[0].append_child(&primary)?;
        projection.panels[1].append_child(&secondary)?;

        let separator: EventTarget = projection.separator.clone().into();
        let mut owner = Self {
            projection: Rc::new(RefCell::new(projection)),
            listeners: Vec::new(),
        };
        owner.observe_disconnect()?;
        let callback = owner.listener_callback(|p, event| {
            if event.dyn_ref::<PointerEvent>().is_some_and(|pointer| {
                pointer.is_trusted()
                    && p.pending
                        .as_ref()
                        .is_some_and(|request| request.pointer_id == pointer.pointer_id())
                    && pointer.composed_path().get(0) != *p.separator.unchecked_ref::<JsValue>()
            }) {
                // The event records a competing acquisition even when an
                // earlier listener has already handed pending capture back.
                p.pending = None;
                p.stop_watching();
            }
            false
        });
        owner.projection.borrow_mut().capture_offer_callback = Some(callback);
        owner.listen(&separator, "keydown", false, |p, event| {
            event
                .dyn_ref::<KeyboardEvent>()
                .is_some_and(|key| p.keydown(key))
        })?;
        owner.listen(&separator, "pointerdown", false, |p, event| {
            if let Some(pointer) = event.dyn_ref::<PointerEvent>() {
                p.request_drag(pointer);
            }
            false
        })?;
        for name in [
            "gotpointercapture",
            "pointermove",
            "pointerup",
            "pointercancel",
            "lostpointercapture",
        ] {
            owner.listen(&separator, name, false, |p, event| {
                event.composed_path().get(0) == *p.separator.unchecked_ref::<JsValue>()
                    && event
                        .dyn_ref::<PointerEvent>()
                        .is_some_and(|pointer| p.pointer(pointer))
            })?;
        }

        let scope: EventTarget = if let Some(window) = document.default_view() {
            let window = window.into();
            owner.listen(&window, "blur", false, |p, _| p.cancel_drag())?;
            window
        } else {
            document.clone().into()
        };
        // Capture phase sees a takeover even if the new owner immediately
        // returns capture, and sees terminal events routed outside the split.
        for name in [
            "gotpointercapture",
            "lostpointercapture",
            "pointerdown",
            "pointerup",
            "pointercancel",
        ] {
            owner.listen(&scope, name, true, |p, event| {
                event
                    .dyn_ref::<PointerEvent>()
                    .is_some_and(|pointer| p.scope_pointer(pointer))
            })?;
        }
        Ok(owner)
    }

    fn observe_disconnect(&self) -> Result<(), JsValue> {
        let weak = Rc::downgrade(&self.projection);
        let callback = Closure::wrap(Box::new(move |records: js_sys::Array| {
            if let Some(projection) = weak.upgrade() {
                let mut projection = projection.borrow_mut();
                if projection.cancel_if_detached(&records) {
                    if let Err(error) = projection.sync() {
                        web_sys::console::error_1(&error);
                    }
                }
            }
        }) as Box<dyn Fn(js_sys::Array)>);
        let observer = MutationObserver::new(callback.as_ref().unchecked_ref())?;
        self.projection.borrow_mut().disconnect_observer = Some((observer, callback));
        Ok(())
    }

    fn listen(
        &mut self,
        target: &EventTarget,
        name: &'static str,
        capture: bool,
        action: impl Fn(&mut Projection, &Event) -> bool + 'static,
    ) -> Result<(), JsValue> {
        let callback = self.listener_callback(action);
        target.add_event_listener_with_callback_and_bool(
            name,
            callback.as_ref().unchecked_ref(),
            capture,
        )?;
        self.listeners
            .push((target.clone(), name, callback, capture));
        Ok(())
    }

    fn listener_callback(
        &self,
        action: impl Fn(&mut Projection, &Event) -> bool + 'static,
    ) -> Closure<dyn FnMut(Event)> {
        let weak = Rc::downgrade(&self.projection);
        Closure::wrap(Box::new(move |event: Event| {
            if let Some(projection) = weak.upgrade() {
                let mut projection = projection.borrow_mut();
                // An earlier event listener may have detached and reinserted
                // the split during this dispatch.
                let rolled_back = !projection.ancestors.is_empty()
                    && projection
                        .disconnect_observer
                        .as_ref()
                        .map(|(observer, _)| observer.take_records())
                        .is_some_and(|records| projection.cancel_if_detached(&records));
                if action(&mut projection, &event) || rolled_back {
                    if let Err(error) = projection.sync() {
                        web_sys::console::error_1(&error);
                    }
                }
            }
        }) as Box<dyn FnMut(Event)>)
    }

    pub fn element(&self) -> HtmlElement {
        self.projection.borrow().root.clone()
    }

    pub fn sizes(&self) -> [f64; 2] {
        self.projection.borrow().model.sizes()
    }
}

impl Drop for WebResizable {
    fn drop(&mut self) {
        for (target, name, callback, capture) in &self.listeners {
            let _ = target.remove_event_listener_with_callback_and_bool(
                name,
                callback.as_ref().unchecked_ref(),
                *capture,
            );
        }
        let root = {
            let mut projection = self.projection.borrow_mut();
            projection.release_drag();
            projection.root.clone()
        };
        root.remove();
    }
}
