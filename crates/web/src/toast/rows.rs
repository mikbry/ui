//! Mount-owned interactive projection, using the same explicit owner as Carousel.
use std::{cell::RefCell, rc::Rc};

use mikui_core::headless::toast::{Toast, ToastId, ToastStack, ToastTarget, ToastVariant};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Element, Event, HtmlButtonElement, HtmlElement, KeyboardEvent};

use super::ToastAnnouncer;

mod viewport;
pub use viewport::WebToastViewport;

type Listener = (&'static str, Closure<dyn Fn(Event)>);

struct Row {
    id: ToastId,
    root: Element,
    compact: HtmlElement,
    message: HtmlElement,
    read: HtmlButtonElement,
    minimise: HtmlButtonElement,
    dismiss: HtmlButtonElement,
}

impl Row {
    fn new(parent: &Element, toast: &Toast) -> Result<Self, JsValue> {
        let document = parent.owner_document().unwrap();
        let root = document.create_element("li")?;
        let message = document.create_element("p")?.dyn_into::<HtmlElement>()?;
        message.set_text_content(Some(&toast.message));
        let compact = document.create_element("p")?.dyn_into::<HtmlElement>()?;
        compact.set_text_content(Some(&toast.message));
        compact.set_attribute(
            "style",
            "white-space:nowrap;overflow:hidden;text-overflow:ellipsis",
        )?;
        let severity = match toast.variant {
            ToastVariant::Success => "Success",
            ToastVariant::Warning => "Warning",
            ToastVariant::Destructive => "Error",
            _ => "Information",
        };
        root.set_attribute("aria-label", &format!("{severity}: {}", toast.message))?;
        root.set_attribute("style", "min-width:0;padding:1rem;border:1px solid var(--border,#ddd);border-radius:0.5rem;background:var(--background,#fff);color:var(--foreground,#111);animation:none;transition:none")?;
        root.append_child(&message)?;
        root.append_child(&compact)?;
        let button = |label: &str| -> Result<HtmlButtonElement, JsValue> {
            let button = document
                .create_element("button")?
                .dyn_into::<HtmlButtonElement>()?;
            button.set_type("button");
            button.set_text_content(Some(label));
            root.append_child(&button)?;
            Ok(button)
        };
        let read = button("Mark read")?;
        let minimise = button("Minimise")?;
        let dismiss = button("Dismiss")?;
        Ok(Self {
            id: toast.id,
            root,
            compact,
            message,
            read,
            minimise,
            dismiss,
        })
    }

    fn style_viewport(&self) -> Result<(), JsValue> {
        let style = self.root.unchecked_ref::<HtmlElement>().style();
        style.set_property("pointer-events", "auto")?;
        style.set_property("flex", "none")?;
        style.set_property("overflow-wrap", "anywhere")?;
        for button in [&self.read, &self.minimise, &self.dismiss] {
            button.set_class_name("btn btn-outline btn-sm");
        }
        Ok(())
    }

    fn target(&self, element: &Element) -> Option<ToastTarget> {
        for (button, target) in [
            (&self.read, ToastTarget::MarkRead(self.id)),
            (&self.minimise, ToastTarget::ToggleMinimise(self.id)),
            (&self.dismiss, ToastTarget::Dismiss(self.id)),
        ] {
            if !button.disabled() && button.contains(Some(element)) {
                return Some(target);
            }
        }
        None
    }
}

// Body and the document element represent lost focus during removal.
fn focused_control(root: &Element) -> Option<Element> {
    crate::live_update::focused_element(root)
        .filter(|f| f.is_connected() && f.tag_name() != "BODY" && f.tag_name() != "HTML")
}

// Both operations can synchronously dispatch blur and focusout in Chrome.
enum RowEffect {
    Remove(Element),
    Disable(HtmlButtonElement),
}

struct Projection {
    stack: Rc<RefCell<ToastStack>>,
    root: Element,
    focus_return: HtmlElement,
    rows: Vec<Row>,
    disabled: bool,
    announcer: ToastAnnouncer,
    viewport: Option<viewport::Host>,
    // Keep the original distance order until focus() and all synchronous host
    // callbacks finish. A nested sync can remove a target before focusin, when
    // Chrome temporarily reports body as activeElement.
    recovery: Option<Vec<ToastId>>,
    focusing: bool,
    applying_effect: bool,
    disposed: bool,
}

impl Projection {
    fn sync(projection: &Rc<RefCell<Self>>) -> Result<(), JsValue> {
        // Commit each transition, even if a blur handler immediately
        // marks a new arrival read or changes the nearest deadline.
        let retired = {
            let mut p = projection.borrow_mut();
            if p.disposed {
                return Ok(());
            }
            p.schedule()?;
            p.announcer.reconcile()?
        };
        for entry in retired {
            entry.remove();
        }
        loop {
            let effect = {
                let mut p = projection.borrow_mut();
                // Only the outer pass reconciles rows after blur dispatch.
                if p.disposed || p.applying_effect {
                    return Ok(());
                }
                let Some(effect) = p.reconcile()? else { break };
                p.applying_effect = true;
                effect
            };
            match effect {
                RowEffect::Remove(row) => row.remove(),
                RowEffect::Disable(button) => button.set_disabled(true),
            }
            let mut p = projection.borrow_mut();
            p.applying_effect = false;
            if p.recovery.is_some() && focused_control(&p.root).is_some() {
                // A blur handler explicitly redirected focus.
                p.recovery = None;
            }
        }
        Self::flush_focus(projection)
    }

    fn reconcile(&mut self) -> Result<Option<RowEffect>, JsValue> {
        let active = {
            let stack = self.stack.borrow();
            let active = stack.active();
            if self.viewport.is_some() {
                active[active.len().saturating_sub(viewport::VISIBLE_CAP)..].to_vec()
            } else {
                active.to_vec()
            }
        };
        let focused = focused_control(&self.root);
        let focused_row = self
            .rows
            .iter()
            .position(|row| focused.as_ref().is_some_and(|f| row.root.contains(Some(f))));
        if let Some(index) = focused_row {
            let row = &self.rows[index];
            let toast = active.iter().find(|t| t.id == row.id);
            let button = focused
                .as_ref()
                .and_then(|f| f.dyn_ref::<HtmlButtonElement>());
            let disable = button.filter(|b| {
                self.disabled || b.disabled() || (toast.is_some_and(|t| t.read) && *b == &row.read)
            });
            if toast.is_none() || disable.is_some() {
                if self.disabled {
                    // Returning to the host is terminal, even if a focus handler
                    // re-enables the mount. Re-enabling never takes focus.
                    self.recovery = Some(Vec::new());
                } else if self.recovery.is_none() {
                    let mut order: Vec<_> = (0..self.rows.len()).collect();
                    // Compare both sides in the original DOM order. Equal
                    // distances prefer the following (older) row.
                    order.sort_by_key(|&i| (i.abs_diff(index), i < index));
                    self.recovery = Some(order.into_iter().map(|i| self.rows[i].id).collect());
                }
                if toast.is_none() {
                    return Ok(Some(RowEffect::Remove(self.rows.remove(index).root)));
                }
                if let Some(button) = disable.filter(|b| !b.disabled()) {
                    return Ok(Some(RowEffect::Disable(button.clone())));
                }
            }
        }
        // Focus tells us where to recover, never whether removal can call
        // back into the owner. Commit the ID change, release the borrow and
        // recompute from the live stack after each synchronous DOM effect.
        if let Some(index) = self
            .rows
            .iter()
            .position(|row| !active.iter().any(|t| t.id == row.id))
        {
            return Ok(Some(RowEffect::Remove(self.rows.remove(index).root)));
        }
        for (index, toast) in active.iter().rev().enumerate() {
            if !self.rows.iter().any(|row| row.id == toast.id) {
                let row = Row::new(&self.root, toast)?;
                if self.viewport.is_some() {
                    row.style_viewport()?;
                }
                self.rows.insert(index, row);
            }
            let row = &self.rows[index];
            row.message.set_hidden(toast.minimised);
            row.compact.set_hidden(!toast.minimised);
            for (button, disabled) in [
                (&row.read, self.disabled || toast.read),
                (&row.minimise, self.disabled),
                (&row.dismiss, self.disabled),
            ] {
                if disabled && !button.disabled() {
                    return Ok(Some(RowEffect::Disable(button.clone())));
                }
                if !disabled && button.disabled() {
                    button.set_disabled(false);
                }
            }
            let expanded = if toast.minimised { "false" } else { "true" };
            if row.minimise.get_attribute("aria-expanded").as_deref() != Some(expanded) {
                row.minimise.set_text_content(Some(if toast.minimised {
                    "Restore"
                } else {
                    "Minimise"
                }));
                row.minimise.set_attribute("aria-expanded", expanded)?;
            }
            // Only insert new rows. Moving surviving DOM would disturb focus.
            if row.root.parent_element().as_ref() != Some(&self.root) {
                let next = self.root.children().item(index as u32);
                self.root
                    .insert_before(&row.root, next.as_ref().map(|e| e.as_ref()))?;
            }
        }
        Ok(None)
    }

    fn recovery_target(&self) -> Option<HtmlElement> {
        let order = self.recovery.as_ref()?;
        if !self.disabled && self.root.is_connected() {
            if let Some(row) = order
                .iter()
                .find_map(|id| self.rows.iter().find(|row| row.id == *id))
            {
                return Some(row.dismiss.clone().unchecked_into());
            }
        }
        self.focus_return
            .is_connected()
            .then(|| self.focus_return.clone())
    }

    // No RefCell borrow may survive focus(): focus/focusin handlers are allowed
    // to call sync(), set_disabled(), or dispatch another delegated action.
    // Nested updates render immediately but leave focus effects to this driver.
    fn flush_focus(projection: &Rc<RefCell<Self>>) -> Result<(), JsValue> {
        {
            let mut p = projection.borrow_mut();
            if p.focusing {
                return Ok(());
            }
            p.focusing = true;
        }
        let result = (|| {
            loop {
                let target = projection.borrow().recovery_target();
                let Some(target) = target else { break };
                target.focus()?;
                let p = projection.borrow();
                let redirected = focused_control(&p.root)
                    .as_ref()
                    .is_some_and(|f| f != target.as_ref());
                if redirected || p.recovery_target().as_ref() == Some(&target) {
                    break;
                }
                // The callback expired/disabled the attempted target. Resolve
                // again from current state, retaining the original distances.
            }
            Ok(())
        })();
        let mut p = projection.borrow_mut();
        p.focusing = false;
        p.recovery = None;
        result
    }

    fn input(&mut self, event: &Event) -> bool {
        if self.disabled || !self.root.is_connected() || event.default_prevented() {
            return false;
        }
        let Some(element) = event.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
            return false;
        };
        let target = if event.type_() == "click" {
            self.rows.iter().find_map(|row| row.target(&element))
        } else {
            let Some(key) = event.dyn_ref::<KeyboardEvent>() else {
                return false;
            };
            if key.key() != "Escape"
                || key.repeat()
                || key.is_composing()
                || key.alt_key()
                || key.ctrl_key()
                || key.meta_key()
                || key.shift_key()
            {
                return false;
            }
            let focused = focused_control(&self.root);
            self.rows
                .iter()
                .find(|row| {
                    row.root.contains(Some(&element))
                        && focused.as_ref().is_some_and(|f| row.root.contains(Some(f)))
                })
                .map(|row| ToastTarget::Dismiss(row.id))
        };
        if let Some(target) = target {
            if self.stack.borrow_mut().apply(target) {
                if event.type_() == "keydown" {
                    event.prevent_default();
                    event.stop_propagation();
                }
                return true;
            }
        }
        false
    }
}

/// An explicit DOM Toast mount over a caller-owned core stack.
///
/// Retain this owner while mounted, just like `WebCarousel`. Call [`Self::sync`]
/// after host transitions, including expiry. New rows never take focus. Escape
/// dismisses only the focused row; Tab/Enter/Space use native button behavior.
/// Removing a focused row moves to the nearest surviving Dismiss button, then
/// the supplied connected, focusable host control. Equal distances prefer the
/// following (older) row. Disabling or dropping the mount also returns focus
/// there when needed. It never traps focus. Host focus/focusin handlers may call
/// `sync` or `set_disabled`; further focus recovery waits until that dispatch
/// finishes and respects explicit host focus redirects.
///
/// A separate owned [`ToastAnnouncer`] announces additions; visible rows and
/// history never become live regions. Mount before pushing, then sync in a later
/// host update. Use [`crate::DomMount::bind_toast_viewport`] for a shared-tree mount with
/// bounded expiry. This standalone constructor adds no timers or animation.
/// Hosts must not externally mutate the owned rows or replace the stack with
/// an earlier snapshot. The focus return control belongs outside the list.
///
/// ```no_run
/// use std::{cell::RefCell, rc::Rc};
/// use mikui_core::headless::toast::{ToastStack, ToastVariant};
/// use mikui_web::toast::WebToastStack;
/// # fn mount(parent: &web_sys::Element, host_button: web_sys::HtmlElement)
/// # -> Result<WebToastStack, wasm_bindgen::JsValue> {
/// let stack = Rc::new(RefCell::new(ToastStack::new()));
/// let rows = WebToastStack::new(parent, stack.clone(), host_button)?;
/// // In a later host update, after the empty live region is observed:
/// stack.borrow_mut().push(ToastVariant::Success, "Saved");
/// rows.sync()?;
/// // Keep the returned owner alive for this mount.
/// # Ok(rows)
/// # }
/// ```
pub struct WebToastStack {
    projection: Rc<RefCell<Projection>>,
    listeners: Vec<Listener>,
}

impl WebToastStack {
    pub fn new(
        parent: &Element,
        stack: Rc<RefCell<ToastStack>>,
        focus_return: HtmlElement,
    ) -> Result<Self, JsValue> {
        let document = parent
            .owner_document()
            .ok_or_else(|| JsValue::from_str("Toast mount requires a document"))?;
        let root = document.create_element("ol")?;
        root.set_attribute("aria-label", "Notifications")?;
        root.set_attribute("style", "list-style:none;padding:0;display:grid;gap:0.5rem")?;
        let announcer = ToastAnnouncer::new(parent, stack.clone())?;
        let mut owner = Self {
            projection: Rc::new(RefCell::new(Projection {
                stack,
                root,
                focus_return,
                rows: Vec::new(),
                disabled: false,
                announcer,
                viewport: None,
                recovery: None,
                focusing: false,
                applying_effect: false,
                disposed: false,
            })),
            listeners: Vec::new(),
        };
        for name in ["click", "keydown"] {
            let weak = Rc::downgrade(&owner.projection);
            let callback = Closure::wrap(Box::new(move |event: Event| {
                if let Some(p) = weak.upgrade() {
                    let expired = p.borrow_mut().expire();
                    let changed = p.borrow_mut().input(&event);
                    if changed || expired {
                        if let Err(error) = Projection::sync(&p) {
                            web_sys::console::error_1(&error);
                        }
                    }
                }
            }) as Box<dyn Fn(Event)>);
            owner
                .projection
                .borrow()
                .root
                .add_event_listener_with_callback(name, callback.as_ref().unchecked_ref())?;
            owner.listeners.push((name, callback));
        }
        parent.append_child(&owner.projection.borrow().root)?;
        // Announcements deliberately wait for the host's first sync.
        Ok(owner)
    }

    pub fn element(&self) -> Element {
        self.projection.borrow().root.clone()
    }

    pub fn sync(&self) -> Result<(), JsValue> {
        Projection::sync(&self.projection)
    }

    /// Blocks UI actions, including synthetic events; host transitions continue.
    pub fn set_disabled(&self, disabled: bool) -> Result<(), JsValue> {
        self.projection.borrow_mut().disabled = disabled;
        self.sync()
    }
}

impl Drop for WebToastStack {
    fn drop(&mut self) {
        let (root, log, focus_return) = {
            // An in-flight timeout or action may still hold the projection.
            let mut p = self.projection.borrow_mut();
            p.disposed = true;
            p.recovery = None;
            p.viewport.take();
            (
                p.root.clone(),
                p.announcer.log.clone(),
                p.focus_return.clone(),
            )
        };
        for (name, callback) in &self.listeners {
            let _ =
                root.remove_event_listener_with_callback(name, callback.as_ref().unchecked_ref());
        }
        log.remove();
        let contained_focus = focused_control(&root).is_some_and(|f| root.contains(Some(&f)));
        root.remove();
        if contained_focus && focus_return.is_connected() && focused_control(&root).is_none() {
            let _ = focus_return.focus();
        }
    }
}
