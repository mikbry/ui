//! Owned DOM projection of the headless Resizable split.

use std::{cell::Cell, cell::RefCell, rc::Rc};

use mikui_core::headless::{Resizable, ResizableOrientation};
use mikui_core::layout::FlexDirection;
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Document, Element, Event, HtmlElement, KeyboardEvent, PointerEvent};

struct Drag {
    pointer_id: i32,
    start_coordinate: f64,
    start_primary: f64,
    percent_per_pixel: f64,
}

struct Projection {
    model: Resizable,
    root: HtmlElement,
    panels: [HtmlElement; 2],
    separator: HtmlElement,
    drag: Option<Drag>,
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

    fn begin_drag(&mut self, event: &PointerEvent) {
        if self.drag.is_some() || !event.is_primary() || event.button() != 0 {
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
        if self.separator.set_pointer_capture(pointer_id).is_err() {
            return;
        }
        let direction = if self.reversed() { -1.0 } else { 1.0 };
        self.drag = Some(Drag {
            pointer_id,
            start_coordinate: self.coordinate(event),
            start_primary: self.model.sizes()[0],
            percent_per_pixel: direction * 100.0 / span,
        });
    }

    fn pointer(&mut self, event: &PointerEvent) -> bool {
        if event.target() != event.current_target() {
            return false;
        }
        let name = event.type_();
        if name == "pointerdown" {
            self.begin_drag(event);
            return false;
        }
        let Some(drag) = &self.drag else {
            return false;
        };
        if drag.pointer_id != event.pointer_id() {
            return false;
        }
        let changed = match name.as_str() {
            "pointermove" | "pointerup" => {
                let delta = self.coordinate(event) - drag.start_coordinate;
                self.model
                    .set_primary(drag.start_primary + delta * drag.percent_per_pixel)
            }
            "pointercancel" | "lostpointercapture" => self.model.set_primary(drag.start_primary),
            _ => return false,
        };
        if name != "pointermove" {
            self.release_drag();
        }
        changed
    }

    fn release_drag(&mut self) {
        if let Some(drag) = self.drag.take() {
            if self.separator.has_pointer_capture(drag.pointer_id) {
                let _ = self.separator.release_pointer_capture(drag.pointer_id);
            }
        }
    }
}

type Listener = (&'static str, Closure<dyn FnMut(Event)>);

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

        let mut owner = Self {
            projection: Rc::new(RefCell::new(Projection {
                model,
                root,
                panels: [first, second],
                separator,
                drag: None,
            })),
            listeners: Vec::new(),
        };
        owner.projection.borrow().sync()?;
        owner.listen("keydown", |p, event| {
            event
                .dyn_ref::<KeyboardEvent>()
                .is_some_and(|key| p.keydown(key))
        })?;
        for name in [
            "pointerdown",
            "pointermove",
            "pointerup",
            "pointercancel",
            "lostpointercapture",
        ] {
            owner.listen(name, |p, event| {
                event
                    .dyn_ref::<PointerEvent>()
                    .is_some_and(|pointer| p.pointer(pointer))
            })?;
        }
        let projection = owner.projection.borrow();
        projection.panels[0].append_child(&primary)?;
        projection.panels[1].append_child(&secondary)?;
        drop(projection);
        Ok(owner)
    }

    fn listen(
        &mut self,
        name: &'static str,
        action: impl Fn(&mut Projection, &Event) -> bool + 'static,
    ) -> Result<(), JsValue> {
        let weak = Rc::downgrade(&self.projection);
        let callback = Closure::wrap(Box::new(move |event: Event| {
            if let Some(projection) = weak.upgrade() {
                let mut projection = projection.borrow_mut();
                if action(&mut projection, &event) {
                    if let Err(error) = projection.sync() {
                        web_sys::console::error_1(&error);
                    }
                }
            }
        }) as Box<dyn FnMut(Event)>);
        self.projection
            .borrow()
            .separator
            .add_event_listener_with_callback(name, callback.as_ref().unchecked_ref())?;
        self.listeners.push((name, callback));
        Ok(())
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
        let mut projection = self.projection.borrow_mut();
        for (name, callback) in &self.listeners {
            let _ = projection
                .separator
                .remove_event_listener_with_callback(name, callback.as_ref().unchecked_ref());
        }
        projection.release_drag();
        projection.root.remove();
    }
}
