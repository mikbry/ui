//! Owned DOM Dropdown recipe for #597, using the #271 contract.
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap},
    rc::{Rc, Weak},
};

use mikui_core::{
    geometry::{Point, Rect, Size},
    headless::{menu_list::MenuListItem, Dropdown, Focusable, KeyboardInteractable},
    input::Key,
    overlay::{place_anchored, Anchor, OverlayBinding, OverlayStack, Side},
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
        self.mount(id)
    }

    fn mount(&self, id: NodeId) -> Option<Rc<RefCell<Projection>>> {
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
                Projection::update(&top, |p| {
                    if name == "resize" || name == "scroll" {
                        return p.place();
                    }
                    // A capture listener may have opened a peer since this
                    // focus event was dispatched.
                    let target = if name == "focusin" {
                        layer.document.active_element().map(Into::into)
                    } else {
                        event.target().and_then(|t| t.dyn_into::<Node>().ok())
                    };
                    let inside = target.as_ref().is_some_and(|t| p.root.contains(Some(t)));
                    let hit = inside.then_some(p.node);
                    let dismiss = if name == "pointerdown" {
                        let Some(mouse) = event.dyn_ref::<MouseEvent>() else {
                            return Ok(());
                        };
                        let stack = layer.stack.borrow();
                        // The browser has already hit-tested both surfaces, including
                        // overlapping mounts. Use geometry only without a DOM target.
                        mouse.button() == 0
                            && if target.is_some() {
                                !inside
                                    && stack.top().is_some_and(|entry| entry.dismiss.outside_press)
                            } else {
                                stack.outside_press_dismisses(
                                    Point::new(mouse.client_x() as f32, mouse.client_y() as f32),
                                    hit,
                                )
                            }
                    } else {
                        layer.stack.borrow().focus_loss_dismisses(hit)
                    };
                    if dismiss {
                        p.close(name == "pointerdown")?;
                    } else if name == "focusin" && inside {
                        p.focus_entered(target.as_ref().unwrap())?;
                    }
                    Ok(())
                });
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

struct Popup {
    element: HtmlElement,
    rows: Vec<HtmlElement>,
}

impl Popup {
    fn new(
        document: &Document,
        id: &str,
        trigger: &HtmlElement,
        items: &[MenuListItem],
    ) -> Result<Self, JsValue> {
        let element: HtmlElement = document.create_element("div")?.dyn_into()?;
        element.set_id(id);
        element.set_class_name("mikui-dropdown-popup");
        element.set_attribute("role", "menu")?;
        element.set_attribute("aria-labelledby", &trigger.id())?;
        element.set_attribute("tabindex", "-1")?;
        element.style().set_property("position", "fixed")?;
        element.style().set_property("z-index", "1000")?;
        trigger.set_attribute("aria-haspopup", "menu")?;
        trigger.set_attribute("aria-controls", id)?;
        let mut rows = Vec::new();
        for item in items {
            let row: HtmlElement = document.create_element("div")?.dyn_into()?;
            row.set_attribute("role", "menuitem")?;
            row.set_attribute("tabindex", "-1")?;
            row.set_attribute("aria-disabled", &item.is_disabled().to_string())?;
            row.set_text_content(Some(item.label()));
            element.append_child(&row)?;
            rows.push(row);
        }
        Ok(Self { element, rows })
    }

    fn sync(&self, open: bool, selected: Option<usize>) -> Result<(), JsValue> {
        self.element.set_hidden(!open);
        for (i, row) in self.rows.iter().enumerate() {
            row.set_attribute("data-highlighted", &(selected == Some(i)).to_string())?;
        }
        Ok(())
    }

    fn focus_target(&self, selected: Option<usize>) -> &HtmlElement {
        selected.map(|i| &self.rows[i]).unwrap_or(&self.element)
    }

    fn row_at(&self, target: &Node) -> Option<usize> {
        self.rows.iter().position(|row| row.contains(Some(target)))
    }

    fn place(&self, anchor: &HtmlElement, side: Side, viewport: Size) -> Result<Rect, JsValue> {
        let anchor = anchor.get_bounding_client_rect();
        let content = self.element.get_bounding_client_rect();
        let rect = place_anchored(
            Anchor::Element(Rect::new(
                Point::new(anchor.x() as f32, anchor.y() as f32),
                Size::new(anchor.width() as f32, anchor.height() as f32),
            )),
            Size::new(content.width() as f32, content.height() as f32),
            side,
            4.0,
            viewport,
        );
        self.element
            .style()
            .set_property("left", &format!("{}px", rect.origin.x))?;
        self.element
            .style()
            .set_property("top", &format!("{}px", rect.origin.y))?;
        Ok(rect)
    }
}

struct Projection {
    model: Dropdown,
    layer: Rc<Layer>,
    alive: Rc<Cell<bool>>,
    node: NodeId,
    binding: OverlayBinding,
    root: HtmlElement,
    trigger: HtmlElement,
    popup: Popup,
    submenus: BTreeMap<usize, Popup>,
}
impl Projection {
    fn update(projection: &RefCell<Self>, action: impl FnOnce(&mut Self) -> Result<(), JsValue>) {
        // A DOM focus change can run another mount's listeners synchronously.
        let Ok(mut p) = projection.try_borrow_mut() else {
            return;
        };
        if !p.alive.get() {
            return;
        }
        let result = action(&mut p);
        let reconciled = p.reconcile();
        if let Err(error) = result.and(reconciled) {
            web_sys::console::error_1(&error);
        }
    }

    fn reconcile(&mut self) -> Result<(), JsValue> {
        // A peer may have removed our stack entry while this update held a
        // borrow. Only this mount's model and DOM need to catch up.
        if self.model.is_open() && !self.is_top() {
            self.close(false)?;
        }
        Ok(())
    }

    fn is_top(&self) -> bool {
        self.alive.get()
            && self.model.is_open()
            && self.layer.stack.borrow().top_node() == Some(self.node)
    }

    fn place(&self) -> Result<(), JsValue> {
        if !self.is_top() {
            return Ok(());
        }
        let window = self.layer.document.default_view().unwrap();
        let viewport = Size::new(
            window.inner_width()?.as_f64().unwrap_or(0.0) as f32,
            window.inner_height()?.as_f64().unwrap_or(0.0) as f32,
        );
        let rect = self.popup.place(&self.trigger, Side::Bottom, viewport)?;
        self.layer.stack.borrow_mut().set_top_rect(rect);
        if let Some(owner) = self.model.active_submenu() {
            self.submenus[&owner].place(&self.popup.rows[owner], Side::Right, viewport)?;
        }
        Ok(())
    }
    fn sync(&self) -> Result<(), JsValue> {
        self.trigger
            .set_attribute("aria-expanded", &self.model.is_open().to_string())?;
        self.popup
            .sync(self.model.is_open(), self.model.selected_index())?;
        for (&owner, popup) in &self.submenus {
            let open = self.model.active_submenu() == Some(owner);
            self.popup.rows[owner].set_attribute("aria-expanded", &open.to_string())?;
            let selected = self
                .model
                .submenu(owner)
                .and_then(|menu| menu.selected_index());
            popup.sync(open, selected)?;
        }
        Ok(())
    }
    fn focus_menu(&mut self) -> Result<(), JsValue> {
        if !self.is_top() {
            return Ok(());
        }
        let target = if let Some(owner) = self.model.active_submenu() {
            self.submenus[&owner].focus_target(
                self.model
                    .submenu(owner)
                    .and_then(|menu| menu.selected_index()),
            )
        } else {
            self.popup.focus_target(self.model.selected_index())
        }
        .clone();
        target.focus()?;
        // A synchronous focus handler can redirect focus while our
        // document listener is unable to borrow this projection.
        if !self.is_top() {
            return Ok(());
        }
        match self.layer.document.active_element() {
            Some(active) if active == *target.as_ref() => Ok(()),
            Some(active) if self.root.contains(Some(&active)) => self.focus_entered(&active),
            _ => self.close(false),
        }
    }
    fn focus_trigger(&self) -> Result<(), JsValue> {
        if self.alive.get()
            && self.trigger.is_connected()
            && self.layer.stack.borrow().top_node().is_none()
        {
            self.trigger.focus()?;
        }
        Ok(())
    }

    fn key_targets_selection(&self, event: &Event) -> bool {
        let (popup, index, disabled) = if let Some(owner) = self.model.active_submenu() {
            let menu = self.model.submenu(owner).unwrap();
            let Some(index) = menu.selected_index() else {
                return false;
            };
            (&self.submenus[&owner], index, menu.is_item_disabled(index))
        } else {
            let Some(index) = self.model.selected_index() else {
                return false;
            };
            (&self.popup, index, self.model.is_item_disabled(index))
        };
        let row = &popup.rows[index];
        !disabled
            && event.target().as_ref() == Some(row.as_ref())
            && self.layer.document.active_element().as_ref() == Some(row.as_ref())
    }

    fn focus_entered(&mut self, target: &Node) -> Result<(), JsValue> {
        if let Some(owner) = self.model.active_submenu() {
            let popup = &self.submenus[&owner];
            if popup.element.contains(Some(target)) {
                if popup
                    .row_at(target)
                    .is_some_and(|i| self.model.select_submenu_index(owner, i))
                {
                    self.sync()?;
                }
                return Ok(());
            }
            self.model.close_submenu();
        }
        if let Some(i) = self.popup.row_at(target) {
            self.model.select_index(i);
        }
        self.sync()
    }
    fn open(&mut self, last: bool) -> Result<(), JsValue> {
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
        let displaced = {
            let mut stack = self.layer.stack.borrow_mut();
            let displaced = stack.top_node().filter(|&node| node != self.node);
            if let Some(node) = displaced {
                stack.remove(node);
            }
            self.binding.open(
                &mut stack,
                &mut self.model,
                Rect::new(Point::new(0.0, 0.0), Size::ZERO),
                vec![self.node],
            );
            displaced
        };
        if let Some(other) = displaced.and_then(|node| self.layer.mount(node)) {
            if let Ok(mut other) = other.try_borrow_mut() {
                other.reconcile()?;
            }
        }
        if !self.is_top() {
            return Ok(());
        }
        self.model.focus();
        self.sync()?;
        self.place()?;
        self.focus_menu()
    }
    fn close(&mut self, return_focus: bool) -> Result<(), JsValue> {
        self.layer.stack.borrow_mut().remove(self.node);
        self.model.close();
        self.model.blur();
        self.sync()?;
        if return_focus {
            self.focus_trigger()?;
        }
        Ok(())
    }
    fn key(&mut self, key: Key, event: &Event) -> Result<(), JsValue> {
        if !self.is_top() {
            return Ok(());
        }
        let child = self.model.active_submenu();
        let (consumed, refocus) = if key.is_activation() {
            // Confirmation invokes user code, which may destroy or activate
            // another mount sharing this stack. Hold no stack borrow across
            // it, and remove only our entry afterward (a new top may exist).
            self.model.confirm();
            let refocus = if self.model.is_open() {
                false
            } else {
                // Hiding the popup can clear focus, so check the callback's
                // destination while its rows are still visible.
                let focus_inside = self
                    .layer
                    .document
                    .active_element()
                    .is_some_and(|active| self.root.contains(Some(&active)));
                self.layer
                    .stack
                    .borrow_mut()
                    .remove(self.node)
                    .and_then(|entry| entry.trigger)
                    .is_some()
                    && focus_inside
            };
            (true, refocus)
        } else if matches!(key, Key::Left | Key::Right) || (key == Key::Escape && child.is_some()) {
            if let Some(key) = key.as_str() {
                self.model.handle_key_down(key);
            }
            (self.model.active_submenu() != child, false)
        } else {
            let outcome =
                self.binding
                    .handle_key(&mut self.layer.stack.borrow_mut(), &mut self.model, key);
            (outcome.consumed, outcome.refocus.is_some())
        };
        if consumed {
            event.prevent_default();
            event.stop_propagation();
        } else if !refocus {
            return Ok(());
        }
        if !self.model.is_open() {
            self.model.blur();
        }
        self.sync()?;
        if self.model.is_open() {
            if self.model.active_submenu() != child {
                self.place()?;
            }
            self.focus_menu()?;
        } else if refocus {
            self.focus_trigger()?;
        }
        Ok(())
    }

    fn pointer_row(
        &mut self,
        owner: Option<usize>,
        index: usize,
        event: &Event,
        name: &str,
    ) -> Result<(), JsValue> {
        let child = self.model.active_submenu();
        if !self.is_top() || owner.is_some_and(|i| child != Some(i)) {
            return Ok(());
        }
        let disabled = match owner {
            Some(owner) => self.model.submenu(owner).unwrap().is_item_disabled(index),
            None => self.model.is_item_disabled(index),
        };
        if name == "pointerdown" {
            // Keep focus in the child until a click actually selects a parent row.
            if disabled || (owner.is_none() && child.is_some()) {
                event.prevent_default();
            }
            return Ok(());
        }
        if disabled || (name == "pointermove" && owner != child) {
            return Ok(());
        }
        match owner {
            Some(owner) => {
                if !self.model.select_submenu_index(owner, index) {
                    return Ok(());
                }
            }
            None => {
                self.model.select_index(index);
                if child == Some(index) {
                    // This is the branch trigger; it never confirms a child leaf.
                    event.prevent_default();
                    event.stop_propagation();
                    return self.focus_menu();
                }
            }
        }
        if name == "click" {
            self.key(Key::Enter, event)
        } else {
            self.sync()?;
            self.focus_menu()
        }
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
/// another mount or activate another mount's trigger. Submenus share the root
/// mount's dismissal scope and are limited to one child level.
pub struct WebDropdown {
    projection: Rc<RefCell<Projection>>,
    alive: Rc<Cell<bool>>,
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
        let popup = Popup::new(
            document,
            &format!("mikui-dropdown-menu-{id}"),
            &trigger,
            model.items(),
        )?;
        let mut submenus = BTreeMap::new();
        for (index, row) in popup.rows.iter().enumerate() {
            let Some(menu) = model.submenu(index) else {
                continue;
            };
            row.set_id(&format!("mikui-dropdown-item-{id}-{index}"));
            let submenu = Popup::new(
                document,
                &format!("mikui-dropdown-submenu-{id}-{index}"),
                row,
                menu.items(),
            )?;
            popup
                .element
                .insert_before(&submenu.element, row.next_sibling().as_ref())?;
            submenus.insert(index, submenu);
        }
        root.append_child(&trigger)?;
        root.append_child(&popup.element)?;
        let alive = Rc::new(Cell::new(true));
        let projection = Rc::new(RefCell::new(Projection {
            model,
            layer: layer.0.clone(),
            alive: alive.clone(),
            node,
            binding: OverlayBinding::new(node, node),
            root,
            trigger,
            popup,
            submenus,
        }));
        layer
            .0
            .mounts
            .borrow_mut()
            .insert(node, Rc::downgrade(&projection));
        let mut owner = Self {
            projection,
            alive,
            listeners: Vec::new(),
        };
        owner.projection.borrow().sync()?;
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
        // Child key events bubble here, so one listener routes both levels.
        let popup: EventTarget = owner.projection.borrow().popup.element.clone().into();
        owner.listen(popup, "keydown", |p, event| {
            let Some(k) = event.dyn_ref::<KeyboardEvent>() else {
                return Ok(());
            };
            if k.alt_key() || k.ctrl_key() || k.meta_key() {
                return Ok(());
            }
            if !matches!(
                k.key().as_str(),
                "ArrowUp"
                    | "ArrowDown"
                    | "ArrowLeft"
                    | "ArrowRight"
                    | "Enter"
                    | " "
                    | "Escape"
                    | "Tab"
            ) {
                return Ok(());
            }
            if let Some(key) = crate::overlay::from_dom_key_str(&k.key()) {
                // An earlier capture listener may have moved focus, including
                // between levels. Only the original, still-focused row may act.
                if (key.is_activation() || key == Key::Right) && !p.key_targets_selection(event) {
                    event.prevent_default();
                    event.stop_propagation();
                    return Ok(());
                }
                p.key(key, event)?;
            }
            Ok(())
        })?;
        let (rows, submenus) = {
            let p = owner.projection.borrow();
            let submenus: Vec<_> = p
                .submenus
                .iter()
                .map(|(&i, popup)| (i, popup.rows.clone()))
                .collect();
            (p.popup.rows.clone(), submenus)
        };
        owner.listen_rows(None, rows)?;
        for (index, rows) in submenus {
            owner.listen_rows(Some(index), rows)?;
        }
        Ok(owner)
    }

    fn listen_rows(&mut self, owner: Option<usize>, rows: Vec<HtmlElement>) -> Result<(), JsValue> {
        for (index, row) in rows.into_iter().enumerate() {
            for name in ["pointerdown", "pointermove", "click"] {
                self.listen(row.clone().into(), name, move |p, event| {
                    p.pointer_row(owner, index, event, name)
                })?;
            }
        }
        Ok(())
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
            Projection::update(&p, |p| action(p, &event));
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
        self.alive.set(false);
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
