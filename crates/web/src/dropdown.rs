//! Owned one-level DOM Dropdown recipe for #597, using the #271 contract.
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::{Rc, Weak},
};

use mikui_core::{
    geometry::{Point, Rect, Size},
    headless::{Dropdown, Focusable},
    input::Key,
    overlay::{place_anchored, Anchor, KeyOutcome, OverlayBinding, OverlayStack, Side},
};
use mikui_runtime::NodeId;
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Document, Event, EventTarget, HtmlElement, KeyboardEvent, MouseEvent, Node};

type Listener = (EventTarget, &'static str, Closure<dyn FnMut(Event)>, bool);
thread_local! { static NEXT_ID: RefCell<u32> = const { RefCell::new(0) }; }

struct Layer {
    document: Document,
    stack: RefCell<OverlayStack>,
    mounts: RefCell<HashMap<NodeId, Weak<RefCell<Projection>>>>,
    listeners: RefCell<Vec<Listener>>,
}
impl Layer {
    fn top(&self) -> Option<Rc<RefCell<Projection>>> {
        let id = self.stack.borrow().top_node()?;
        self.mounts.borrow().get(&id)?.upgrade()
    }
}
impl Drop for Layer {
    fn drop(&mut self) {
        remove_listeners(self.listeners.get_mut());
    }
}

/// Shared dismissal scope for independent Dropdown mounts in one document.
/// Create one layer per document and clone it for every menu in that scope.
/// The layer installs one set of document/window listeners; the last owner
/// removes them. This is a dropdown-only recipe, not a general modal host.
#[derive(Clone)]
pub struct WebDropdownLayer(Rc<Layer>);
impl WebDropdownLayer {
    pub fn new(document: &Document) -> Result<Self, JsValue> {
        let layer = Rc::new(Layer {
            document: document.clone(),
            stack: RefCell::new(OverlayStack::new()),
            mounts: RefCell::new(HashMap::new()),
            listeners: RefCell::new(Vec::new()),
        });
        let window = document
            .default_view()
            .ok_or_else(|| JsValue::from_str("document has no window"))?;
        for (target, name, capture) in [
            (document.clone().into(), "pointerdown", true),
            (document.clone().into(), "focusin", true),
            (window.clone().into(), "blur", false),
            (window.clone().into(), "resize", false),
            (document.clone().into(), "scroll", true),
        ] {
            let weak = Rc::downgrade(&layer);
            let callback = Closure::wrap(Box::new(move |event: Event| {
                let Some(layer) = weak.upgrade() else { return };
                let Some(top) = layer.top() else { return };
                // Programmatic focus during a projection update is synchronous.
                let Ok(mut p) = top.try_borrow_mut() else {
                    return;
                };
                let result = (|| {
                    if name == "resize" || name == "scroll" {
                        return p.place();
                    }
                    let target = event.target().and_then(|t| t.dyn_into::<Node>().ok());
                    let inside = target.as_ref().is_some_and(|t| p.root.contains(Some(t)));
                    let hit = inside.then_some(p.node);
                    let dismiss = if name == "pointerdown" {
                        let Some(mouse) = event.dyn_ref::<MouseEvent>() else {
                            return Ok(());
                        };
                        mouse.button() == 0
                            && layer.stack.borrow().outside_press_dismisses(
                                Point::new(mouse.client_x() as f32, mouse.client_y() as f32),
                                hit,
                            )
                    } else {
                        layer.stack.borrow().focus_loss_dismisses(hit)
                    };
                    if dismiss {
                        p.close(name == "pointerdown")?;
                    }
                    Ok(())
                })();
                if let Err(error) = result {
                    web_sys::console::error_1(&error);
                }
            }) as Box<dyn FnMut(Event)>);
            let target: EventTarget = target;
            target.add_event_listener_with_callback_and_bool(
                name,
                callback.as_ref().unchecked_ref(),
                capture,
            )?;
            layer
                .listeners
                .borrow_mut()
                .push((target, name, callback, capture));
        }
        Ok(Self(layer))
    }
}

struct Projection {
    model: Dropdown,
    layer: Rc<Layer>,
    node: NodeId,
    binding: OverlayBinding,
    root: HtmlElement,
    trigger: HtmlElement,
    popup: HtmlElement,
    rows: Vec<HtmlElement>,
}
impl Projection {
    fn place(&mut self) -> Result<(), JsValue> {
        if !self.model.is_open() {
            return Ok(());
        }
        let window = self.layer.document.default_view().unwrap();
        let trigger = self.trigger.get_bounding_client_rect();
        let content = self.popup.get_bounding_client_rect();
        let rect = place_anchored(
            Anchor::Element(Rect::new(
                Point::new(trigger.x() as f32, trigger.y() as f32),
                Size::new(trigger.width() as f32, trigger.height() as f32),
            )),
            Size::new(content.width() as f32, content.height() as f32),
            Side::Bottom,
            4.0,
            Size::new(
                window.inner_width()?.as_f64().unwrap_or(0.0) as f32,
                window.inner_height()?.as_f64().unwrap_or(0.0) as f32,
            ),
        );
        self.popup
            .style()
            .set_property("left", &format!("{}px", rect.origin.x))?;
        self.popup
            .style()
            .set_property("top", &format!("{}px", rect.origin.y))?;
        self.layer.stack.borrow_mut().set_top_rect(rect);
        Ok(())
    }
    fn sync(&self, focus: bool) -> Result<(), JsValue> {
        self.trigger
            .set_attribute("aria-expanded", &self.model.is_open().to_string())?;
        self.popup.set_hidden(!self.model.is_open());
        for (i, row) in self.rows.iter().enumerate() {
            row.set_attribute("tabindex", "-1")?;
            row.set_attribute("data-highlighted", &self.model.is_selected(i).to_string())?;
        }
        if focus && self.model.is_open() {
            self.model
                .selected_index()
                .map(|i| &self.rows[i])
                .unwrap_or(&self.popup)
                .focus()?;
        }
        Ok(())
    }
    fn open(&mut self, last: bool) -> Result<(), JsValue> {
        if let Some(other) = self.layer.top() {
            if let Ok(mut other) = other.try_borrow_mut() {
                other.close(false)?;
            }
        }
        let selected = if last {
            (0..self.model.len())
                .rev()
                .find(|&i| !self.model.is_item_disabled(i))
        } else {
            (0..self.model.len()).find(|&i| !self.model.is_item_disabled(i))
        };
        if let Some(i) = selected {
            self.model.select_index(i);
        }
        self.binding.open(
            &mut self.layer.stack.borrow_mut(),
            &mut self.model,
            Rect::new(Point::new(0.0, 0.0), Size::ZERO),
            vec![self.node],
        );
        self.model.focus();
        self.sync(false)?;
        self.place()?;
        self.sync(true)
    }
    fn close(&mut self, return_focus: bool) -> Result<(), JsValue> {
        self.layer.stack.borrow_mut().remove(self.node);
        self.model.close();
        self.model.blur();
        self.sync(false)?;
        if return_focus {
            self.trigger.focus()?;
        }
        Ok(())
    }
    fn key(&mut self, key: Key, event: &Event) -> Result<(), JsValue> {
        let outcome = if key.is_activation() {
            if !self.model.is_open() || self.layer.stack.borrow().top_node() != Some(self.node) {
                return Ok(());
            }
            let selected = self.model.selected_index();
            // Confirmation invokes user code, which may destroy or activate
            // another mount sharing this stack. Hold no stack borrow across
            // it, and remove only our entry afterward (a new top may exist).
            self.model.confirm();
            let refocus = if self.model.is_open() {
                None
            } else {
                self.layer
                    .stack
                    .borrow_mut()
                    .remove(self.node)
                    .and_then(|entry| entry.trigger)
            };
            KeyOutcome {
                consumed: true,
                confirmed: selected.filter(|_| !self.model.is_open()),
                refocus,
            }
        } else {
            self.binding
                .handle_key(&mut self.layer.stack.borrow_mut(), &mut self.model, key)
        };
        if outcome.consumed {
            event.prevent_default();
            event.stop_propagation();
        }
        if !self.model.is_open() {
            self.model.blur();
        }
        self.sync(self.model.is_open())?;
        if outcome.refocus.is_some() && self.layer.stack.borrow().top_node().is_none() {
            self.trigger.focus()?;
        }
        Ok(())
    }
}

impl Drop for Projection {
    fn drop(&mut self) {
        let _ = self.close(false);
        self.layer.mounts.borrow_mut().remove(&self.node);
        self.root.remove();
    }
}

/// A fixed action menu backed by the supplied headless model. Mount `element()`
/// and retain this owner. Drop detaches it, removes its overlay and listeners.
/// Labels are plain text. Disabled rows cannot be highlighted or activated.
/// Remount for structural changes; hosts must not mutate owned DOM. Callbacks
/// must not synchronously query/update this owner; they may drop it, destroy
/// another mount or activate another mount's trigger. No submenu or typeahead
/// support.
pub struct WebDropdown {
    projection: Rc<RefCell<Projection>>,
    listeners: Vec<Listener>,
}
impl WebDropdown {
    pub fn new(
        layer: &WebDropdownLayer,
        label: &str,
        mut model: Dropdown,
    ) -> Result<Self, JsValue> {
        model.close();
        model.blur();
        let document = &layer.0.document;
        let id = NEXT_ID.with(|next| {
            let mut n = next.borrow_mut();
            *n = n.checked_add(1).expect("dropdown IDs exhausted");
            *n
        });
        let node = NodeId::from_raw(id, 0);
        let root: HtmlElement = document.create_element("div")?.dyn_into()?;
        root.set_class_name("mikui-dropdown");
        let trigger: HtmlElement = document.create_element("button")?.dyn_into()?;
        trigger.set_attribute("type", "button")?;
        trigger.set_id(&format!("mikui-dropdown-trigger-{id}"));
        trigger.set_text_content(Some(label));
        trigger.set_attribute("aria-haspopup", "menu")?;
        let popup: HtmlElement = document.create_element("div")?.dyn_into()?;
        popup.set_id(&format!("mikui-dropdown-menu-{id}"));
        popup.set_class_name("mikui-dropdown-popup");
        popup.set_attribute("role", "menu")?;
        popup.set_attribute("aria-labelledby", &trigger.id())?;
        popup.set_attribute("tabindex", "-1")?;
        popup.style().set_property("position", "fixed")?;
        popup.style().set_property("z-index", "1000")?;
        trigger.set_attribute("aria-controls", &popup.id())?;
        let mut rows = Vec::new();
        for item in model.items() {
            let row: HtmlElement = document.create_element("div")?.dyn_into()?;
            row.set_attribute("role", "menuitem")?;
            row.set_attribute("aria-disabled", &item.is_disabled().to_string())?;
            row.set_text_content(Some(item.label()));
            popup.append_child(&row)?;
            rows.push(row);
        }
        root.append_child(&trigger)?;
        root.append_child(&popup)?;
        let projection = Rc::new(RefCell::new(Projection {
            model,
            layer: layer.0.clone(),
            node,
            binding: OverlayBinding::new(node, node),
            root,
            trigger,
            popup,
            rows,
        }));
        layer
            .0
            .mounts
            .borrow_mut()
            .insert(node, Rc::downgrade(&projection));
        let mut owner = Self {
            projection,
            listeners: Vec::new(),
        };
        owner.projection.borrow().sync(false)?;
        let trigger: EventTarget = owner.projection.borrow().trigger.clone().into();
        owner.listen(trigger.clone(), "click", |p, _| {
            if p.model.is_open() {
                p.close(true)
            } else {
                p.open(false)
            }
        })?;
        owner.listen(trigger, "keydown", |p, event| {
            let Some(k) = event.dyn_ref::<KeyboardEvent>() else {
                return Ok(());
            };
            if k.alt_key() || k.ctrl_key() || k.meta_key() {
                return Ok(());
            }
            if p.model.is_open() && matches!(k.key().as_str(), "Escape" | "Tab") {
                if let Some(key) = crate::overlay::from_dom_key_str(&k.key()) {
                    p.key(key, event)?;
                }
                return Ok(());
            }
            if k.shift_key() {
                return Ok(());
            }
            if matches!(k.key().as_str(), "ArrowDown" | "ArrowUp") {
                event.prevent_default();
                event.stop_propagation();
                p.open(k.key() == "ArrowUp")?;
            }
            // Enter/Space use the native button's single click activation.
            Ok(())
        })?;
        let popup: EventTarget = owner.projection.borrow().popup.clone().into();
        owner.listen(popup, "keydown", |p, event| {
            let Some(k) = event.dyn_ref::<KeyboardEvent>() else {
                return Ok(());
            };
            if k.alt_key() || k.ctrl_key() || k.meta_key() {
                return Ok(());
            }
            if !matches!(
                k.key().as_str(),
                "ArrowUp" | "ArrowDown" | "Enter" | " " | "Escape" | "Tab"
            ) {
                return Ok(());
            }
            if let Some(key) = crate::overlay::from_dom_key_str(&k.key()) {
                p.key(key, event)?;
            }
            Ok(())
        })?;
        let row_count = owner.projection.borrow().rows.len();
        for i in 0..row_count {
            let row: EventTarget = owner.projection.borrow().rows[i].clone().into();
            for name in ["pointerdown", "pointermove", "click"] {
                owner.listen(row.clone(), name, move |p, event| {
                    if !p.model.is_open() || p.layer.stack.borrow().top_node() != Some(p.node) {
                        return Ok(());
                    }
                    if p.model.is_item_disabled(i) {
                        if name == "pointerdown" {
                            event.prevent_default();
                        }
                        return Ok(());
                    }
                    if name == "pointerdown" {
                        return Ok(());
                    }
                    p.model.select_index(i);
                    if name == "click" {
                        p.key(Key::Enter, event)
                    } else {
                        p.sync(true)
                    }
                })?;
            }
        }
        Ok(owner)
    }
    fn listen(
        &mut self,
        target: EventTarget,
        name: &'static str,
        action: impl Fn(&mut Projection, &Event) -> Result<(), JsValue> + 'static,
    ) -> Result<(), JsValue> {
        let weak = Rc::downgrade(&self.projection);
        let callback = Closure::wrap(Box::new(move |event: Event| {
            let Some(p) = weak.upgrade() else { return };
            let Ok(mut p) = p.try_borrow_mut() else {
                return;
            };
            if let Err(error) = action(&mut p, &event) {
                web_sys::console::error_1(&error);
            }
        }) as Box<dyn FnMut(Event)>);
        target.add_event_listener_with_callback(name, callback.as_ref().unchecked_ref())?;
        self.listeners.push((target, name, callback, false));
        Ok(())
    }
    pub fn element(&self) -> HtmlElement {
        self.projection.borrow().root.clone()
    }
    pub fn is_open(&self) -> bool {
        self.projection.borrow().model.is_open()
    }
    pub fn selected(&self) -> Option<usize> {
        self.projection.borrow().model.selected_index()
    }
}
impl Drop for WebDropdown {
    fn drop(&mut self) {
        remove_listeners(&mut self.listeners);
        // An in-flight listener retains the projection until its model/stack
        // borrows have ended. Its Drop then detaches the DOM and overlay, so
        // an action can safely unmount its own owner during confirmation.
    }
}
fn remove_listeners(listeners: &mut Vec<Listener>) {
    for (target, name, callback, capture) in listeners.drain(..) {
        let _ = target.remove_event_listener_with_callback_and_bool(
            name,
            callback.as_ref().unchecked_ref(),
            capture,
        );
    }
}
