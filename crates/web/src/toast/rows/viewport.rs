//! Bounded host for the shared Custom viewport. The standalone row adapter
//! stays clock-free. Both paths use the same delegated input and focus driver.
use std::{
    cell::{OnceCell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};

use mikui_core::components::ToastPlacement;
use mikui_core::headless::toast::{ToastId, ToastStack, ToastTarget, ToastVariant};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Element, HtmlElement, Performance, Window};

use super::{Projection, WebToastStack};

// Match the native viewport's overflow and presentation bounds.
const ACTIVE_CAP: usize = 8;
pub(super) const VISIBLE_CAP: usize = 3;

pub(super) struct Host {
    window: Window,
    performance: Performance,
    deadlines: Vec<(ToastId, f64)>,
    pending: Option<(i32, f64)>,
    wake: Closure<dyn Fn()>,
}

impl Host {
    fn new(projection: &Rc<RefCell<Projection>>) -> Result<Self, JsValue> {
        let window = projection
            .borrow()
            .root
            .owner_document()
            .and_then(|document| document.default_view())
            .ok_or_else(|| JsValue::from_str("Toast requires a window"))?;
        let performance = window
            .performance()
            .ok_or_else(|| JsValue::from_str("Toast requires a monotonic clock"))?;
        let weak = Rc::downgrade(projection);
        let wake = Closure::wrap(Box::new(move || {
            let Some(projection) = weak.upgrade() else {
                return;
            };
            {
                let mut p = projection.borrow_mut();
                p.viewport.as_mut().unwrap().pending = None;
                p.expire();
            }
            if let Err(error) = Projection::sync(&projection) {
                web_sys::console::error_1(&error);
            }
        }) as Box<dyn Fn()>);
        Ok(Self {
            window,
            performance,
            deadlines: Vec::new(),
            pending: None,
            wake,
        })
    }

    fn cancel(&mut self) {
        if let Some((handle, _)) = self.pending.take() {
            self.window.clear_timeout_with_handle(handle);
        }
    }

    pub(super) fn schedule(&mut self, stack: &ToastStack) -> Result<(), JsValue> {
        self.deadlines
            .retain(|(id, _)| stack.active().iter().any(|t| t.id == *id));
        let next = self
            .deadlines
            .iter()
            .map(|&(_, deadline)| deadline)
            .reduce(f64::min);
        if self.pending.map(|(_, deadline)| deadline) == next {
            return Ok(());
        }
        self.cancel();
        if let Some(deadline) = next {
            // Round up fractional milliseconds. A long delay saturates at
            // i32::MAX and is checked against the absolute deadline on wake.
            let delay = (deadline - self.performance.now()).max(0.0).ceil() as i32;
            let handle = self
                .window
                .set_timeout_with_callback_and_timeout_and_arguments_0(
                    self.wake.as_ref().unchecked_ref(),
                    delay,
                )?;
            self.pending = Some((handle, deadline));
        }
        Ok(())
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl Projection {
    pub(super) fn schedule(&mut self) -> Result<(), JsValue> {
        if let Some(host) = &mut self.viewport {
            host.schedule(&self.stack.borrow())?;
        }
        Ok(())
    }

    // A throttled tab may receive input before its queued timeout.
    pub(super) fn expire(&mut self) -> bool {
        let Some(host) = &mut self.viewport else {
            return false;
        };
        let now = host.performance.now();
        let mut stack = self.stack.borrow_mut();
        let mut changed = false;
        host.deadlines.retain(|&(id, deadline)| {
            if deadline <= now {
                changed |= stack.apply(ToastTarget::Dismiss(id));
                return false;
            }
            true
        });
        changed
    }
}

/// A non-owning handle from [`crate::DomMount::bind_toast_viewport`].
///
/// Eight active entries share one nearest-deadline timeout. The newest three
/// are interactive. Every unread arrival is announced once, including entries
/// subsequently covered by newer rows. No polling, animation or focus on push.
/// Calls on a detached or disposed mount return an error.
#[derive(Clone)]
pub struct WebToastViewport {
    slot: Weak<OnceCell<WebToastStack>>,
}

impl WebToastViewport {
    pub(crate) fn bind(
        slot: &Rc<OnceCell<WebToastStack>>,
        parent: &Element,
        placement: ToastPlacement,
        focus_return: HtmlElement,
    ) -> Result<Self, JsValue> {
        if slot.get().is_some() {
            return Err(JsValue::from_str("Toast viewport already bound"));
        }
        let rows = WebToastStack::new(parent, Rc::default(), focus_return)?;
        let (edge, direction) = match placement {
            ToastPlacement::TopRight => ("top", "column"),
            ToastPlacement::BottomRight => ("bottom", "column-reverse"),
        };
        // A manual popover paints in the browser's top layer even inside a
        // transformed containing block. Keep DOM ancestry, Tab order and CSS
        // inheritance intact. Removing the owned list also exits the top layer.
        let list = rows.element().dyn_into::<HtmlElement>()?;
        list.set_attribute("style", &format!(
            "position:fixed;inset:auto;{edge}:12px;right:12px;width:min(320px,100% - 24px);height:auto;max-height:calc(100dvh - 24px);overflow:auto;pointer-events:none;border:0;background:transparent;color:inherit;list-style:none;padding:0;margin:0;display:flex;flex-direction:{direction};gap:8px"
        ))?;
        list.set_popover(Some("manual"))?;
        list.show_popover()?;
        let host = Host::new(&rows.projection)?;
        rows.projection.borrow_mut().viewport = Some(host);
        slot.set(rows)
            .map_err(|_| JsValue::from_str("Toast viewport already bound"))?;
        Ok(Self {
            slot: Rc::downgrade(slot),
        })
    }

    fn projection(&self) -> Result<Rc<RefCell<Projection>>, JsValue> {
        self.slot
            .upgrade()
            .and_then(|slot| slot.get().map(|rows| rows.projection.clone()))
            .filter(|p| p.borrow().root.is_connected())
            .ok_or_else(|| JsValue::from_str("Toast viewport is no longer mounted"))
    }

    /// Enqueue a notification, optionally expiring after the given duration.
    /// Overflow dismisses the oldest active ID through the shared lifecycle.
    pub fn push(
        &self,
        variant: ToastVariant,
        message: impl Into<String>,
        lifetime: Option<Duration>,
    ) -> Result<ToastId, JsValue> {
        let message = message.into();
        let projection = self.projection()?;
        let id = {
            let mut p = projection.borrow_mut();
            p.expire();
            let id = {
                let mut stack = p.stack.borrow_mut();
                if stack.active().len() == ACTIVE_CAP {
                    let oldest = stack.active()[0].id;
                    stack.apply(ToastTarget::Dismiss(oldest));
                }
                stack.push(variant, message)
            };
            if let Some(duration) = lifetime {
                let host = p.viewport.as_mut().unwrap();
                let deadline = host.performance.now() + duration.as_secs_f64() * 1000.0;
                host.deadlines.push((id, deadline));
            }
            id
        };
        Projection::sync(&projection)?;
        Ok(id)
    }

    /// Dispatch by stable ID. A stale target cannot affect a replacement.
    pub fn apply(&self, target: ToastTarget) -> Result<bool, JsValue> {
        let projection = self.projection()?;
        let expired = projection.borrow_mut().expire();
        let changed = projection.borrow().stack.borrow_mut().apply(target);
        if expired || changed {
            Projection::sync(&projection)?;
        }
        Ok(changed)
    }

    /// Snapshot of the shared lifecycle, including unread count and history.
    pub fn stack(&self) -> Result<ToastStack, JsValue> {
        Ok(self.projection()?.borrow().stack.borrow().clone())
    }
}
