//! Mount-owned interactive projection, using the same explicit owner as Carousel.
use std::{cell::RefCell, rc::Rc};

use mikui_core::headless::toast::{Toast, ToastId, ToastStack, ToastTarget, ToastVariant};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Element, Event, HtmlButtonElement, HtmlElement, KeyboardEvent};

use super::ToastAnnouncer;

type Listener = (&'static str, Closure<dyn FnMut(Event)>);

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

struct Projection {
    stack: Rc<RefCell<ToastStack>>,
    root: Element,
    focus_return: HtmlElement,
    rows: Vec<Row>,
    disabled: bool,
    announcer: ToastAnnouncer,
}

impl Projection {
    fn sync(&mut self) -> Result<(), JsValue> {
        let active = self.stack.borrow().active().to_vec();
        let focused = self.root.owner_document().unwrap().active_element();
        let removed_focus = self.rows.iter().position(|row| {
            focused.as_ref().is_some_and(|f| row.root.contains(Some(f)))
                && !active.iter().any(|t| t.id == row.id)
        });
        let recovery = removed_focus.and_then(|index| {
            self.rows[index + 1..]
                .iter()
                .chain(self.rows[..index].iter().rev())
                .find(|row| active.iter().any(|t| t.id == row.id))
                .map(|row| row.id)
        });
        self.rows.retain(|row| {
            if active.iter().any(|t| t.id == row.id) {
                true
            } else {
                row.root.remove();
                false
            }
        });
        for (index, toast) in active.iter().rev().enumerate() {
            if !self.rows.iter().any(|row| row.id == toast.id) {
                self.rows.insert(index, Row::new(&self.root, toast)?);
            }
            let row = &self.rows[index];
            row.message.set_hidden(toast.minimised);
            row.compact.set_hidden(!toast.minimised);
            row.read.set_disabled(self.disabled || toast.read);
            row.minimise.set_disabled(self.disabled);
            row.dismiss.set_disabled(self.disabled);
            row.minimise.set_text_content(Some(if toast.minimised {
                "Restore"
            } else {
                "Minimise"
            }));
            row.minimise
                .set_attribute("aria-expanded", &(!toast.minimised).to_string())?;
            // Only insert new rows. Moving surviving DOM would disturb focus.
            if row.root.parent_element().as_ref() != Some(&self.root) {
                let next = self.root.children().item(index as u32);
                self.root
                    .insert_before(&row.root, next.as_ref().map(|e| e.as_ref()))?;
            }
        }
        if removed_focus.is_some() {
            if let Some(row) = self
                .rows
                .iter()
                .find(|row| Some(row.id) == recovery && !self.disabled)
            {
                row.dismiss.focus()?;
            } else {
                self.return_focus()?;
            }
        } else if let Some(focused) = focused.filter(|f| self.root.contains(Some(f))) {
            if self.disabled {
                self.return_focus()?;
            } else if focused
                .dyn_ref::<HtmlButtonElement>()
                .is_some_and(|b| b.disabled())
            {
                if let Some(row) = self.rows.iter().find(|r| r.root.contains(Some(&focused))) {
                    row.dismiss.focus()?;
                }
            }
        }
        self.announcer.sync()
    }

    fn return_focus(&self) -> Result<(), JsValue> {
        if self.focus_return.is_connected() {
            self.focus_return.focus()?;
        }
        Ok(())
    }

    fn input(&mut self, event: &Event) -> Result<(), JsValue> {
        if self.disabled || !self.root.is_connected() || event.default_prevented() {
            return Ok(());
        }
        let Some(element) = event.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
            return Ok(());
        };
        let target = if event.type_() == "click" {
            self.rows.iter().find_map(|row| row.target(&element))
        } else {
            let Some(key) = event.dyn_ref::<KeyboardEvent>() else {
                return Ok(());
            };
            if key.key() != "Escape"
                || key.repeat()
                || key.is_composing()
                || key.alt_key()
                || key.ctrl_key()
                || key.meta_key()
                || key.shift_key()
            {
                return Ok(());
            }
            let focused = self.root.owner_document().unwrap().active_element();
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
                self.sync()?;
            }
        }
        Ok(())
    }
}

/// An explicit DOM Toast mount over a caller-owned core stack.
///
/// Retain this owner while mounted, just like `WebCarousel`. Call [`Self::sync`]
/// after host transitions, including expiry. New rows never take focus. Escape
/// dismisses only the focused row; Tab/Enter/Space use native button behavior.
/// Removing a focused row moves to the nearest surviving Dismiss button, then
/// the supplied connected, focusable host control. Disabling or dropping the
/// mount also returns focus there when needed. It never traps focus.
///
/// A separate owned [`ToastAnnouncer`] announces additions; visible rows and
/// history never become live regions. Mount before pushing, then sync in a later
/// host update. History display, user-defined actions and shared-tree lowering
/// remain separate work. There are no timers or animation. Labels use English.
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
            })),
            listeners: Vec::new(),
        };
        for name in ["click", "keydown"] {
            let weak = Rc::downgrade(&owner.projection);
            let callback = Closure::wrap(Box::new(move |event: Event| {
                if let Some(p) = weak.upgrade() {
                    // Focus recovery may synchronously trigger host input handlers.
                    let Ok(mut p) = p.try_borrow_mut() else {
                        return;
                    };
                    if let Err(error) = p.input(&event) {
                        web_sys::console::error_1(&error);
                    }
                }
            }) as Box<dyn FnMut(Event)>);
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
        self.projection.borrow_mut().sync()
    }

    /// Blocks UI actions, including synthetic events; host transitions continue.
    pub fn set_disabled(&self, disabled: bool) -> Result<(), JsValue> {
        let mut p = self.projection.borrow_mut();
        p.disabled = disabled;
        p.sync()
    }
}

impl Drop for WebToastStack {
    fn drop(&mut self) {
        let p = self.projection.borrow();
        for (name, callback) in &self.listeners {
            let _ = p
                .root
                .remove_event_listener_with_callback(name, callback.as_ref().unchecked_ref());
        }
        if p.root
            .owner_document()
            .and_then(|d| d.active_element())
            .is_some_and(|f| p.root.contains(Some(&f)))
        {
            let _ = p.return_focus();
        }
        p.root.remove();
    }
}
