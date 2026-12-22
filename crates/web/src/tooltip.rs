//! Display-only DOM projection and optional row-owned interaction binding.
//!
//! Keep [`TooltipBinding`] in the owning row and drop it before replacing that
//! row. Drop cancels timers, removes listeners/ARIA, and removes only this
//! tooltip's overlay entry. No document callback retains the row or AppTree.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use mikui_core::components::tooltip;
use mikui_core::geometry::{Point, Rect, Size};
use mikui_core::headless::TooltipState;
use mikui_core::overlay::{DismissOn, OverlayEntry, OverlayStack};
use mikui_runtime::NodeId;
use serde_json::Value;
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Document, Element, Event, EventTarget, HtmlElement, Window};

/// A property of `event`, or `undefined` when it has none.
fn field(event: &Event, name: &str) -> JsValue {
    js_sys::Reflect::get(event, &JsValue::from_str(name)).unwrap_or(JsValue::UNDEFINED)
}

/// The DOM interface name of `event` (`KeyboardEvent`, `PointerEvent`, ...),
/// from its `Symbol.toStringTag`, which also holds for events of another frame.
fn interface(event: &Event) -> String {
    js_sys::Reflect::get(event, &js_sys::Symbol::to_string_tag())
        .ok()
        .and_then(|tag| tag.as_string())
        .unwrap_or_default()
}

pub(crate) fn render(document: &Document, props: &Value) -> Result<Element, JsValue> {
    let bubble = document.create_element("div")?;
    bubble.set_attribute("role", "tooltip")?;
    bubble.set_class_name("mikui-tooltip");
    bubble.set_text_content(Some(tooltip::content(props)));
    bubble.set_attribute("style", "position:fixed;pointer-events:none;z-index:2147483647;transition:none;animation:none;background:var(--foreground,#171717);color:var(--background,#fff);border-radius:4px;padding:2px 6px;box-sizing:border-box;overflow:hidden")?;
    paint(&bubble, props, tooltip::visible(props))?;
    Ok(bubble)
}

fn window(element: &Element) -> Window {
    element.owner_document().unwrap().default_view().unwrap()
}

fn paint(bubble: &Element, props: &Value, visible: bool) -> Result<Rect, JsValue> {
    let win = window(bubble);
    let viewport = Size::new(
        win.inner_width()?.as_f64().unwrap_or(1280.0) as f32,
        win.inner_height()?.as_f64().unwrap_or(720.0) as f32,
    );
    let rect = tooltip::rect(props, Point::new(0.0, 0.0), viewport);
    let style = bubble.unchecked_ref::<HtmlElement>().style();
    for (name, value) in [
        ("left", rect.origin.x),
        ("top", rect.origin.y),
        ("width", rect.size.width),
        ("height", rect.size.height),
    ] {
        style.set_property(name, &format!("{value}px"))?;
    }
    style.set_property("display", if visible { "block" } else { "none" })?;
    Ok(rect)
}

type Listener = (EventTarget, &'static str, Closure<dyn FnMut(Event)>);
type Timer = (i32, Closure<dyn FnMut()>);

struct Interaction {
    anchor: Element,
    bubble: Element,
    props: Value,
    state: TooltipState,
    stack: Rc<RefCell<OverlayStack>>,
    node: NodeId,
    last_ms: f64,
    timer: Option<Timer>,
}

impl Interaction {
    fn now(&self) -> f64 {
        window(&self.anchor).performance().unwrap().now()
    }

    fn advance(&mut self) {
        let now = self.now();
        self.state.advance(Duration::from_secs_f64(
            ((now - self.last_ms) / 1000.0).max(0.0),
        ));
        self.last_ms = now;
    }

    fn cancel_timer(&mut self) {
        if let Some((handle, _)) = self.timer.take() {
            window(&self.anchor).clear_timeout_with_handle(handle);
        }
    }

    fn sync(&mut self) {
        let connected = self.anchor.is_connected() && self.bubble.is_connected();
        if !connected {
            self.state.dismiss();
        }
        let r = self.anchor.get_bounding_client_rect();
        self.props["anchor_x"] = Value::from(r.x());
        self.props["anchor_y"] = Value::from(r.y());
        self.props["anchor_width"] = Value::from(r.width());
        self.props["anchor_height"] = Value::from(r.height());
        let visible = connected && self.state.is_visible();
        if let Ok(rect) = paint(&self.bubble, &self.props, visible) {
            let mut stack = self.stack.borrow_mut();
            if visible {
                stack.push(OverlayEntry {
                    node: self.node,
                    rect,
                    owned: vec![],
                    dismiss: DismissOn {
                        escape: true,
                        outside_press: true,
                        focus_loss: false,
                    },
                    modal: false,
                    trigger: None,
                });
            } else {
                stack.remove(self.node);
            }
        }
    }
}

/// Optional DOM event adapter for a controlled tooltip and its real anchor.
///
/// Pass the same stack used by surrounding overlays. Only its top entry can
/// dismiss on Escape/outside press; focus/pointer visibility remains independent.
/// Focus opens immediately, pointer uses the supplied state delays. No motion
/// is added, so reduced motion never shortens interaction delays.
pub struct TooltipBinding {
    interaction: Rc<RefCell<Interaction>>,
    listeners: Vec<Listener>,
    description_id: String,
}

impl TooltipBinding {
    pub fn new(
        anchor: Element,
        bubble: Element,
        props: Value,
        state: TooltipState,
        stack: Rc<RefCell<OverlayStack>>,
        node: NodeId,
    ) -> Result<Self, JsValue> {
        let doc = anchor.owner_document().unwrap();
        thread_local! { static NEXT_ID: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }
        let description_id = NEXT_ID.with(|next| {
            let n = next.get();
            next.set(n + 1);
            format!("mikui-tooltip-{n}")
        });
        bubble.set_id(&description_id);
        let previous = anchor.get_attribute("aria-describedby").unwrap_or_default();
        anchor.set_attribute(
            "aria-describedby",
            format!("{previous} {description_id}").trim(),
        )?;
        let interaction = Rc::new(RefCell::new(Interaction {
            anchor: anchor.clone(),
            bubble,
            props,
            state,
            stack,
            node,
            last_ms: window(&anchor).performance().unwrap().now(),
            timer: None,
        }));
        let mut binding = Self {
            interaction,
            listeners: Vec::new(),
            description_id,
        };
        for event in ["pointerenter", "pointerleave", "focus", "blur"] {
            binding.listen(anchor.clone().into(), event)?;
        }
        for event in ["keydown", "pointerdown", "scroll"] {
            binding.listen(doc.clone().into(), event)?;
        }
        binding.listen(window(&anchor).into(), "resize")?;
        binding.interaction.borrow_mut().sync();
        Ok(binding)
    }

    fn listen(&mut self, target: EventTarget, name: &'static str) -> Result<(), JsValue> {
        let weak = Rc::downgrade(&self.interaction);
        let callback = Closure::wrap(Box::new(move |event: Event| {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            // Check the event before borrowing the state. Any page script
            // can dispatch a plain `Event` named `keydown` or `pointerdown`;
            // a typed getter on it throws, and a throw while the state is
            // borrowed leaves it borrowed for good. Such events are ignored.
            // The interface check and the property lookups do not throw and
            // work for events from any frame.
            let key = match name {
                "keydown" if interface(&event) == "KeyboardEvent" => {
                    match field(&event, "key").as_string() {
                        Some(key) => Some(key),
                        None => return,
                    }
                }
                "keydown" => return,
                _ => None,
            };
            let press = match name {
                "pointerdown"
                    if matches!(interface(&event).as_str(), "PointerEvent" | "MouseEvent") =>
                {
                    match (
                        field(&event, "clientX").as_f64(),
                        field(&event, "clientY").as_f64(),
                    ) {
                        (Some(x), Some(y)) => Some(Point::new(x as f32, y as f32)),
                        _ => return,
                    }
                }
                "pointerdown" => return,
                _ => None,
            };
            let mut interaction = rc.borrow_mut();
            interaction.advance();
            match name {
                "pointerenter" => interaction.state.pointer_enter(),
                "pointerleave" => interaction.state.pointer_leave(),
                "focus" => interaction.state.set_focused(true),
                "blur" => interaction.state.set_focused(false),
                "keydown" => {
                    let dismiss = {
                        let stack = interaction.stack.borrow();
                        stack.escape_target() == Some(interaction.node)
                            || (stack.is_empty() && interaction.state.pending_delay().is_some())
                    };
                    if key.as_deref() == Some("Escape") && dismiss {
                        interaction.state.dismiss();
                        // Hover may leave the tooltip visible while another
                        // control owns the keyboard event (for example a
                        // popover dialog). Let that control handle Escape too.
                        if interaction.state.is_focused() {
                            event.stop_immediate_propagation();
                        }
                    }
                }
                "pointerdown" => {
                    let inside = event
                        .target()
                        .and_then(|t| t.dyn_into::<web_sys::Node>().ok())
                        .is_some_and(|t| interaction.anchor.contains(Some(&t)));
                    let dismiss = {
                        let stack = interaction.stack.borrow();
                        (stack.is_empty() && interaction.state.pending_delay().is_some())
                            || (stack.top_node() == Some(interaction.node)
                                && press.is_some_and(|p| stack.outside_press_dismisses(p, None)))
                    };
                    if !inside && dismiss {
                        // Dismiss during capture while allowing the outside
                        // control to handle this press (for example, a drag).
                        interaction.state.dismiss();
                    }
                }
                _ => {}
            }
            interaction.cancel_timer();
            interaction.sync();
            if let Some(delay) = interaction.state.pending_delay() {
                let weak = Rc::downgrade(&rc);
                let callback = Closure::wrap(Box::new(move || {
                    if let Some(rc) = weak.upgrade() {
                        let mut interaction = rc.borrow_mut();
                        interaction.state.advance(delay);
                        interaction.last_ms = interaction.now();
                        interaction.sync();
                    }
                }) as Box<dyn FnMut()>);
                if let Ok(handle) = window(&interaction.anchor)
                    .set_timeout_with_callback_and_timeout_and_arguments_0(
                        callback.as_ref().unchecked_ref(),
                        delay.as_millis().min(i32::MAX as u128) as i32,
                    )
                {
                    interaction.timer = Some((handle, callback));
                }
            }
        }) as Box<dyn FnMut(Event)>);
        target.add_event_listener_with_callback_and_bool(
            name,
            callback.as_ref().unchecked_ref(),
            matches!(name, "keydown" | "pointerdown" | "scroll"),
        )?;
        self.listeners.push((target, name, callback));
        Ok(())
    }
}

impl Drop for TooltipBinding {
    fn drop(&mut self) {
        for (target, name, callback) in self.listeners.drain(..) {
            let _ = target.remove_event_listener_with_callback_and_bool(
                name,
                callback.as_ref().unchecked_ref(),
                matches!(name, "keydown" | "pointerdown" | "scroll"),
            );
        }
        let mut interaction = self.interaction.borrow_mut();
        interaction.cancel_timer();
        interaction.state.dismiss();
        interaction.stack.borrow_mut().remove(interaction.node);
        let _ = paint(&interaction.bubble, &interaction.props, false);
        let descriptions = interaction
            .anchor
            .get_attribute("aria-describedby")
            .unwrap_or_default()
            .split_whitespace()
            .filter(|id| *id != self.description_id)
            .collect::<Vec<_>>()
            .join(" ");
        if descriptions.is_empty() {
            let _ = interaction.anchor.remove_attribute("aria-describedby");
        } else {
            let _ = interaction
                .anchor
                .set_attribute("aria-describedby", &descriptions);
        }
    }
}
