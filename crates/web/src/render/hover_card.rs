//! Each trigger owns its portal and frame callback through the rendering
//! scope. Only weak references escape that scope, including during a delay.
use super::windowed;
use mikui_core::components::hover_card::{self, Interaction};
use mikui_core::geometry::{Point, Rect, Size};
use mikui_core::overlay::Side;
use mikui_runtime::{AppTree, Node, NodeId};
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::Duration;
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Document, Element, Event, HtmlButtonElement, HtmlElement, Window};

/// Targets whose Escape belongs to them: menus, menu bars, listboxes and every modal surface.
const OWNS_ESCAPE: &str = "[role=menu],[role=menubar],[role=menuitem],[role=menuitemcheckbox],[role=menuitemradio],[role=listbox],[role=dialog],[role=alertdialog],[aria-modal=true],dialog[open]";

thread_local! {
    static CURRENT: RefCell<Weak<RefCell<Preview>>> = RefCell::default();
}

struct Preview {
    window: Window,
    button: HtmlButtonElement,
    panel: HtmlElement,
    owner: Rc<RefCell<AppTree>>,
    id: NodeId,
    timing: Interaction<Duration>,
    over_trigger: bool,
    over_panel: bool,
    focused: bool,
    frame: Option<i32>,
    callback: Closure<dyn FnMut()>,
    geometry: Option<(Rect, Size)>,
    _panel_listeners: windowed::DeferredListeners,
}

fn now(window: &Window) -> Duration {
    Duration::from_secs_f64(window.performance().unwrap().now() / 1000.)
}

impl Preview {
    // Overflow clips at the client box (inside borders and scrollbars).
    // Only the visible part anchors the portal, which escapes those clips.
    // Every box is in viewport space: an ancestor's client box is projected through the scale its bounding rect shows over its
    // layout (offset) size, so a transformed ancestor clips where it is painted. Scope: translation and per-axis scale only. A rotated
    // or skewed ancestor is NOT projected exactly: its bounding rect is an axis-aligned box, so the ratio overstates the scale and the
    // client box can over-admit. That case needs a matrix-based projection and live evidence.
    fn anchor(&self) -> Option<(Rect, Size)> {
        if !crate::modal_focus::focusable(&self.button) {
            return None;
        }
        let root = self.button.owner_document()?.document_element()?;
        let viewport = Size::new(root.client_width() as f32, root.client_height() as f32);
        let r = self.button.get_bounding_client_rect();
        let mut x = r.left().max(0.);
        let mut y = r.top().max(0.);
        let mut right = r.right().min(viewport.width as f64);
        let mut bottom = r.bottom().min(viewport.height as f64);
        let mut parent = self.button.parent_element();
        while let Some(el) = parent {
            let style = self.window.get_computed_style(&el).ok()??;
            let bounds = el.get_bounding_client_rect();
            let (scale_x, scale_y) = el.dyn_ref::<HtmlElement>().map_or((1., 1.), |html| {
                let ratio = |shown: f64, layout: i32| {
                    if layout > 0 {
                        shown / f64::from(layout)
                    } else {
                        1.
                    }
                };
                (
                    ratio(bounds.width(), html.offset_width()),
                    ratio(bounds.height(), html.offset_height()),
                )
            });
            if style.get_property_value("overflow-x").ok()? != "visible" {
                let left = bounds.left() + f64::from(el.client_left()) * scale_x;
                x = x.max(left);
                right = right.min(left + f64::from(el.client_width()) * scale_x);
            }
            if style.get_property_value("overflow-y").ok()? != "visible" {
                let top = bounds.top() + f64::from(el.client_top()) * scale_y;
                y = y.max(top);
                bottom = bottom.min(top + f64::from(el.client_height()) * scale_y);
            }
            parent = el.parent_element();
        }
        (right > x && bottom > y).then_some((
            Rect::new(
                Point::new(x as f32, y as f32),
                Size::new((right - x) as f32, (bottom - y) as f32),
            ),
            viewport,
        ))
    }

    fn hide(&mut self) {
        self.panel.remove();
        self.geometry = None;
        self.over_panel = false;
        let _ = self.button.remove_attribute("aria-describedby");
        let _ = self.button.set_attribute("data-state", "closed");
        if let Some(frame) = self.frame.take() {
            let _ = self.window.cancel_animation_frame(frame);
        }
    }

    fn dismiss(&mut self) {
        if let Ok(mut tree) = self.owner.try_borrow_mut() {
            self.timing.dismiss(&mut tree, self.id);
        }
        // Removing the portal can prevent its final mouseleave delivery.
        if !self.over_trigger && !self.focused {
            self.timing = Interaction::new(now(&self.window));
        }
        self.hide();
    }

    fn show(&mut self, anchor: Rect, viewport: Size) -> Result<(), JsValue> {
        if self.geometry == Some((anchor, viewport)) && self.panel.is_connected() {
            return Ok(());
        }
        let document = self.button.owner_document().unwrap();
        let style = self.panel.style();
        style.set_property(
            "width",
            &format!("{}px", hover_card::WIDTH.min(viewport.width)),
        )?;
        style.set_property("height", "auto")?;
        // The portal lives under `body`, so carry the trigger's own computed direction (including a nested override).
        let direction = self
            .window
            .get_computed_style(&self.button)
            .ok()
            .flatten()
            .and_then(|computed| computed.get_property_value("direction").ok())
            .filter(|value| value == "rtl" || value == "ltr")
            .unwrap_or_else(|| "ltr".to_owned());
        self.panel.set_dir(&direction);
        if !self.panel.is_connected() {
            let tree = self.owner.borrow();
            self.panel
                .set_text_content(hover_card::content(&tree, self.id));
            document
                .body()
                .ok_or(JsValue::NULL)?
                .append_child(&self.panel)?;
        }
        let height = self.panel.get_bounding_client_rect().height() as f32;
        let placed = hover_card::placement(anchor, height, viewport).ok_or(JsValue::NULL)?;
        let rect = placed.rect;
        for (name, value) in [
            ("left", rect.origin.x),
            ("top", rect.origin.y),
            ("height", rect.size.height),
        ] {
            style.set_property(name, &format!("{value}px"))?;
        }
        self.panel.set_attribute(
            "data-side",
            match placed.side {
                Side::Top => "top",
                Side::Bottom => "bottom",
                Side::Left => "left",
                Side::Right => "right",
            },
        )?;
        self.button
            .set_attribute("aria-describedby", &self.panel.id())?;
        self.button.set_attribute("data-state", "open")?;
        self.geometry = Some((anchor, viewport));
        Ok(())
    }

    fn sync(&mut self) {
        // Tab can deliver focus before the browser scrolls the trigger into
        // view. Allow that scroll during the opening delay only.
        let anchor = self.anchor();
        if anchor.is_none() && (!self.focused || !self.button.is_connected()) {
            self.dismiss();
            return;
        }
        let active = self.over_trigger || self.focused || self.over_panel;
        let (open, pending) = {
            let Ok(mut tree) = self.owner.try_borrow_mut() else {
                return;
            };
            if !hover_card::enabled(&tree, self.id) {
                drop(tree);
                self.dismiss();
                return;
            }
            let (_, pending) = self
                .timing
                .update(&mut tree, self.id, active, now(&self.window));
            (hover_card::is_hover_card_open(&tree, self.id), pending)
        };
        if open {
            let Some((anchor, viewport)) = anchor else {
                self.dismiss();
                return;
            };
            if self.show(anchor, viewport).is_err() {
                self.dismiss();
                return;
            }
        } else if pending.is_none() {
            self.hide();
            return;
        }
        // While live, also follow layout shifts and retire detached anchors
        // even if the browser supplies no leave/blur event.
        if self.frame.is_none() {
            self.frame = self
                .window
                .request_animation_frame(self.callback.as_ref().unchecked_ref())
                .ok();
        }
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.dismiss();
    }
}

pub(super) fn render(
    node: &Node,
    props: &serde_json::Value,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let button = document
        .create_element("button")?
        .dyn_into::<HtmlButtonElement>()?;
    button.set_type("button");
    button.set_text_content(props["label"].as_str());
    button.set_class_name(&format!(
        "btn btn-ghost hover-card-trigger {}",
        node.class.raw()
    ));
    button.set_attribute("data-slot", "hover-card-trigger")?;
    button.set_attribute("data-state", "closed")?;
    if props["disabled"] == true {
        button.set_disabled(true);
        return Ok(button.into());
    }
    let window = document.default_view().ok_or(JsValue::NULL)?;
    let panel = document.create_element("div")?.dyn_into::<HtmlElement>()?;
    thread_local! { static NEXT: std::cell::Cell<u64> = const {std::cell::Cell::new(0)}; }
    NEXT.with(|next| {
        panel.set_id(&format!("mikui-hover-card-{}", next.get()));
        next.set(next.get() + 1);
    });
    panel.set_attribute("data-slot", "hover-card-content")?;
    panel.set_attribute("data-state", "open")?;
    panel.set_class_name("mikui-hover-card-content");
    panel.set_attribute("style","position:fixed;z-index:50;box-sizing:border-box;overflow:hidden;overflow-wrap:anywhere;white-space:pre-wrap;padding:min(16px,4vw,4vh);max-width:100vw;max-height:100vh;border:1px solid var(--border,#ddd);border-radius:6px;background:var(--popover,#fff);color:var(--popover-foreground,#171717);box-shadow:0 4px 8px #0002;font-size:14px;line-height:20px")?;
    // The portalled text surface must never take focus from an editor.
    let panel_listeners = windowed::DeferredListeners::default();
    let prevent_focus =
        Closure::wrap(Box::new(|event: Event| event.prevent_default()) as Box<dyn FnMut(Event)>);
    panel.add_event_listener_with_callback("mousedown", prevent_focus.as_ref().unchecked_ref())?;
    panel_listeners.keep(&panel, "mousedown", prevent_focus);
    let state = Rc::new_cyclic(|weak: &Weak<RefCell<Preview>>| {
        let weak = weak.clone();
        let callback = Closure::wrap(Box::new(move || {
            if let Some(state) = weak.upgrade() {
                let mut preview = state.borrow_mut();
                preview.frame = None;
                preview.sync();
            }
        }) as Box<dyn FnMut()>);
        RefCell::new(Preview {
            window: window.clone(),
            button: button.clone(),
            panel: panel.clone(),
            owner: Rc::clone(owner),
            id: node.id,
            timing: Interaction::new(now(&window)),
            over_trigger: false,
            over_panel: false,
            focused: false,
            frame: None,
            callback,
            geometry: None,
            _panel_listeners: panel_listeners,
        })
    });
    for (target, name) in [
        (button.as_ref(), "mouseenter"),
        (button.as_ref(), "mouseleave"),
        (button.as_ref(), "focusin"),
        (button.as_ref(), "focusout"),
        (panel.as_ref(), "mouseenter"),
        (panel.as_ref(), "mouseleave"),
        (document.as_ref(), "keydown"),
        (document.as_ref(), "pointerdown"),
        (window.as_ref(), "blur"),
    ] {
        let state = Rc::clone(&state);
        let handler = Closure::wrap(Box::new(move |event: Event| {
            let mut preview = state.borrow_mut();
            let on_panel = event
                .target()
                .is_some_and(|target| target == web_sys::EventTarget::from(preview.panel.clone()));
            match name {
                "keydown" | "pointerdown" | "blur" => {
                    if !CURRENT.with_borrow(|current| current.as_ptr() == Rc::as_ptr(&state)) {
                        return;
                    }
                    if name == "keydown" {
                        if event.default_prevented()
                            || !event
                                .dyn_ref::<web_sys::KeyboardEvent>()
                                .is_some_and(|key| key.key() == "Escape")
                        {
                            return;
                        }
                        // An active menu or modal gets first refusal: Escape from inside one belongs to it, and the card
                        // stays until a later Escape.
                        // The card's own trigger and surface are the topmost layer for their own Escape.
                        let on_trigger = event.target().is_some_and(|t| {
                            t == web_sys::EventTarget::from(preview.button.clone())
                        });
                        if !on_panel
                            && !on_trigger
                            && event
                                .target()
                                .and_then(|target| target.dyn_into::<Element>().ok())
                                .is_some_and(|target| {
                                    target.closest(OWNS_ESCAPE).ok().flatten().is_some()
                                })
                        {
                            return;
                        }
                        if preview.frame.is_none() {
                            return;
                        }
                        event.prevent_default();
                        event.stop_propagation();
                    }
                    if name == "pointerdown"
                        && (on_panel
                            || event.target().is_some_and(|t| {
                                t == web_sys::EventTarget::from(preview.button.clone())
                            }))
                    {
                        return;
                    }
                    preview.dismiss();
                    return;
                }
                "focusin" | "focusout" => preview.focused = name == "focusin",
                _ if on_panel => preview.over_panel = name == "mouseenter",
                _ => preview.over_trigger = name == "mouseenter",
            }
            if matches!(name, "mouseenter" | "focusin") {
                let old = CURRENT.replace(Rc::downgrade(&state));
                if let Some(old) = old.upgrade().filter(|old| !Rc::ptr_eq(old, &state)) {
                    old.borrow_mut().dismiss();
                }
            }
            preview.sync();
        }) as Box<dyn FnMut(Event)>);
        windowed::listen_for_element(
            &button,
            target,
            name,
            // Escape runs in the bubble phase, after the focused menu or modal; an outside press is still seen first.
            name == "pointerdown",
            handler,
        )?;
    }
    Ok(button.into())
}
