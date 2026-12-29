//! Pointer lifecycle for context menus opened by a touch hold.
use std::{cell::RefCell, rc::Rc};

use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Event, EventTarget, PointerEvent};

type PointerListener = (&'static str, Closure<dyn Fn(Event)>);

struct Touch {
    id: i32,
    x: f64,
    y: f64,
    sequence: u32,
}

/// Owns the touch listeners. Movement, cancellation and another touch
/// invalidate the previous hold before it can open an overlay.
pub(crate) struct LongPress {
    target: EventTarget,
    listeners: Vec<PointerListener>,
    pending: Rc<RefCell<Option<Touch>>>,
}

impl LongPress {
    pub(crate) fn new(
        target: EventTarget,
        allowed: impl Fn(f64, f64) -> bool + 'static,
        open: impl Fn(f64, f64, i32) + 'static,
    ) -> Result<Self, JsValue> {
        let pending: Rc<RefCell<Option<Touch>>> = Rc::default();
        let sequence = Rc::new(std::cell::Cell::new(0_u32));
        let open = Rc::new(open);
        let mut owner = Self {
            target,
            listeners: Vec::new(),
            pending: pending.clone(),
        };
        let gesture = pending.clone();
        owner.listen("pointerdown", move |event| {
            let Some(event) = event.dyn_ref::<PointerEvent>() else {
                return;
            };
            if event.pointer_type() != "touch" {
                return;
            }
            let blocked = gesture.borrow_mut().take().is_some();
            let (x, y) = (f64::from(event.client_x()), f64::from(event.client_y()));
            // A Scroll Area's bar has its own drag.
            let on_bar = event
                .target()
                .and_then(|target| target.dyn_into::<web_sys::Element>().ok())
                .and_then(|target| {
                    target
                        .closest("[data-slot=scroll-area-scrollbar]")
                        .ok()
                        .flatten()
                });
            if blocked || on_bar.is_some() || !event.is_primary() || !allowed(x, y) {
                return;
            }
            let Some(window) = web_sys::window() else {
                return;
            };
            let id = sequence.get().wrapping_add(1);
            sequence.set(id);
            let pointer = event.pointer_id();
            *gesture.borrow_mut() = Some(Touch {
                id: pointer,
                x,
                y,
                sequence: id,
            });
            let ownership = Rc::downgrade(&gesture);
            let open = open.clone();
            let timer = Closure::once_into_js(move || {
                let Some(gesture) = ownership.upgrade() else {
                    return;
                };
                let valid = gesture
                    .borrow()
                    .as_ref()
                    .is_some_and(|touch| touch.sequence == id);
                if valid {
                    gesture.borrow_mut().take();
                    open(x, y, pointer);
                }
            });
            let _ = window
                .set_timeout_with_callback_and_timeout_and_arguments_0(timer.unchecked_ref(), 500);
        })?;
        for name in ["pointermove", "pointercancel", "pointerup"] {
            let gesture = pending.clone();
            owner.listen(name, move |event| {
                let Some(event) = event.dyn_ref::<PointerEvent>() else {
                    return;
                };
                let mut pending = gesture.borrow_mut();
                if pending.as_ref().is_some_and(|touch| {
                    touch.id == event.pointer_id()
                        && (name != "pointermove"
                            || (touch.x - f64::from(event.client_x()))
                                .hypot(touch.y - f64::from(event.client_y()))
                                > 8.0)
                }) {
                    pending.take();
                }
            })?;
        }
        Ok(owner)
    }

    fn listen(&mut self, name: &'static str, run: impl Fn(Event) + 'static) -> Result<(), JsValue> {
        let closure = Closure::wrap(Box::new(run) as Box<dyn Fn(Event)>);
        self.target
            .add_event_listener_with_callback(name, closure.as_ref().unchecked_ref())?;
        self.listeners.push((name, closure));
        Ok(())
    }
}

impl Drop for LongPress {
    fn drop(&mut self) {
        self.pending.borrow_mut().take();
        for (name, listener) in self.listeners.drain(..) {
            let _ = self
                .target
                .remove_event_listener_with_callback(name, listener.as_ref().unchecked_ref());
        }
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod tests {
    use super::LongPress;
    use std::{cell::Cell, rc::Rc};
    use wasm_bindgen::JsCast;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn a_hold_on_a_scroll_bar_opens_nothing() {
        let document = crate::utils::document();
        let target = document.create_element("div").unwrap();
        let bar = document.create_element("div").unwrap();
        bar.set_attribute("data-slot", "scroll-area-scrollbar")
            .unwrap();
        target.append_child(&bar).unwrap();
        let opened = Rc::new(Cell::new(0));
        let count = opened.clone();
        let _press = LongPress::new(
            target.clone().into(),
            |_, _| true,
            move |_, _, _| count.set(count.get() + 1),
        )
        .unwrap();
        for (element, expected) in [(bar, 0), (target, 1)] {
            let init = web_sys::PointerEventInit::new();
            init.set_bubbles(true);
            init.set_is_primary(true);
            init.set_pointer_type("touch");
            let down =
                web_sys::PointerEvent::new_with_event_init_dict("pointerdown", &init).unwrap();
            element.dispatch_event(down.unchecked_ref()).unwrap();
            let held = js_sys::Promise::new(&mut |resolve, _| {
                web_sys::window()
                    .unwrap()
                    .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 600)
                    .unwrap();
            });
            wasm_bindgen_futures::JsFuture::from(held).await.unwrap();
            assert_eq!(opened.get(), expected);
        }
    }
}
