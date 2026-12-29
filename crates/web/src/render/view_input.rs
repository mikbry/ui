//! Route input for views that opt in to a core event binding.
use mikui_core::components::view_input::{DelayedTick, ViewEvent, ViewInput, ViewResponse};
use mikui_runtime::{AppTree, Direction, NodeId};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Element, Event, KeyboardEvent, MouseEvent, PointerEvent};

use super::{
    live_view::{descendant, Output},
    windowed::{keep_listener, listen_for_element, on_row_dispose},
};

pub(super) const BEFORE_SHOW: &str = "mikui-before-show";

struct Projection {
    owner: Rc<RefCell<AppTree>>,
    id: NodeId,
    outputs: Rc<Vec<Output>>,
    root: Element,
    start: Cell<Option<(i32, i32, i32)>>,
    notifying: Cell<bool>,
    notifications: RefCell<std::collections::VecDeque<Box<dyn FnOnce()>>>,
}

impl Projection {
    fn sync(&self, tree: &AppTree) -> Result<(), JsValue> {
        for output in self.outputs.iter() {
            output.sync(tree)?;
        }
        Ok(())
    }

    fn schedule_tick(self: &Rc<Self>, tree: &AppTree) {
        if let Some(ticket) = DelayedTick::take(tree, self.id) {
            let weak = Rc::downgrade(self);
            crate::utils::after_delay(ticket.delay, move |elapsed| {
                ticket.record_elapsed(elapsed);
                let Some(view) = weak.upgrade() else { return };
                if view.root.is_connected() && ticket.current(&view.owner.borrow(), view.id) {
                    view.change(ViewEvent::Tick);
                }
            });
        }
    }

    fn change(self: &Rc<Self>, action: ViewEvent<'_>) -> bool {
        let width = crate::utils::window()
            .inner_width()
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or_default();
        let changed =
            ViewInput::dispatch(&mut self.owner.borrow_mut(), self.id, action, width as f32);
        if changed {
            // Focusing a projected control can synchronously dispatch another
            // change. Save each notification before touching the DOM, then
            // drain in selection order after the outer focus call returns.
            let response = self
                .owner
                .borrow()
                .binding::<ViewResponse>(self.id)
                .cloned();
            let outer = !self.notifying.replace(true);
            if let Some(notify) = response.as_ref().and_then(ViewResponse::take_notification) {
                self.notifications.borrow_mut().push_back(notify);
            }
            self.schedule_tick(&self.owner.borrow());
            if let Err(err) = self.sync(&self.owner.borrow()) {
                web_sys::console::error_1(&err);
            }
            if response
                .as_ref()
                .is_some_and(ViewResponse::take_overlay_change)
            {
                if let Err(e) = super::overlay::refresh_after_input(&self.owner) {
                    web_sys::console::error_1(&e);
                }
            }
            if let ViewEvent::Activate(control)
            | ViewEvent::Key(control, _)
            | ViewEvent::Drag {
                surface: control, ..
            } = action
            {
                let target = {
                    let tree = self.owner.borrow();
                    response
                        .as_ref()
                        .and_then(ViewResponse::take_focus)
                        .or_else(|| ViewInput::focus_target(&tree, control))
                        .and_then(|id| descendant(&tree, self.id, &self.root, id))
                };
                if let Some(element) =
                    target.and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
                {
                    if !element.matches(":focus").unwrap_or(false) {
                        let _ = element.focus();
                    }
                }
            }
            if outer {
                loop {
                    let Some(notify) = self.notifications.borrow_mut().pop_front() else {
                        break;
                    };
                    notify();
                }
                self.notifying.set(false);
            }
        }
        changed
    }
}

/// Resolve the untransformed border box without rounding fractional CSS
/// pixels. The pointer fraction itself stays in viewport coordinates.
fn track_width(element: &Element) -> Option<f64> {
    let style = crate::utils::window().get_computed_style(element).ok()??;
    let px = |name| {
        style
            .get_property_value(name)
            .ok()?
            .strip_suffix("px")?
            .parse::<f64>()
            .ok()
    };
    let mut width = px("width")?;
    if style.get_property_value("box-sizing").ok()? != "border-box" {
        for edge in [
            "padding-left",
            "padding-right",
            "border-left-width",
            "border-right-width",
        ] {
            width += px(edge)?;
        }
    }
    Some(width)
}

fn wire_drag(projection: &Rc<Projection>, track: &Element, surface: NodeId) -> Result<(), JsValue> {
    let style = super::table_element_style(track)?;
    style.set_property("user-select", "none")?;
    style.set_property("touch-action", "pan-y")?;
    let active = Rc::new(Cell::new(None));
    for kind in [
        "pointerdown",
        "pointermove",
        "pointerup",
        "pointercancel",
        "lostpointercapture",
        "pointerleave",
    ] {
        let p = projection.clone();
        let active = active.clone();
        let element = track.clone();
        let pointer = Closure::<dyn FnMut(PointerEvent)>::new(move |event: PointerEvent| {
            let id = event.pointer_id();
            let start = kind == "pointerdown";
            if start {
                if event.default_prevented()
                    || !event.is_primary()
                    || event.button() != 0
                    || active.get().is_some()
                {
                    return;
                }
            } else if active.get() != Some(id) {
                return;
            }
            if kind == "pointerleave" && element.has_pointer_capture(id) {
                return;
            }
            if matches!(
                kind,
                "pointercancel" | "lostpointercapture" | "pointerleave"
            ) || (kind == "pointermove" && event.buttons() & 1 == 0)
            {
                active.set(None);
                let _ = element.release_pointer_capture(id);
                return;
            }
            if kind == "pointerup" {
                active.set(None);
                let _ = element.release_pointer_capture(id);
            }
            // The pointer and bounding rectangle share viewport coordinates,
            // while the slider insets use the untransformed border-box width.
            let rect = element.get_bounding_client_rect();
            let layout_width = track_width(&element).unwrap_or(rect.width());
            if layout_width <= 0. || rect.width() <= 0. {
                return;
            }
            let x = f64::from(event.client_x());
            let distance = if p.owner.borrow().direction(surface) == Direction::Rtl {
                rect.right() - x
            } else {
                x - rect.left()
            };
            let fraction = (distance / rect.width()).clamp(0.0, 1.0) as f32;
            if p.change(ViewEvent::Drag {
                surface,
                width: layout_width as f32,
                fraction,
                start,
            }) && start
            {
                active.set(Some(id));
                let _ = element.set_pointer_capture(id);
                event.prevent_default();
            }
        });
        listen_for_element(&projection.root, track, kind, false, pointer)?;
    }
    let element = track.clone();
    let blur = Closure::<dyn FnMut(Event)>::new(move |_| {
        if let Some(id) = active.take() {
            let _ = element.release_pointer_capture(id);
        }
    });
    listen_for_element(
        &projection.root,
        &crate::utils::window(),
        "blur",
        false,
        blur,
    )
}

pub(super) fn wire(
    root: &Element,
    tree: &AppTree,
    owner: &Rc<RefCell<AppTree>>,
    id: NodeId,
) -> Result<(), JsValue> {
    // An unavailable member of a roving group must not displace its
    // current keyboard focus on the browser's default mouse press.
    if tree
        .presentation::<mikui_core::components::view_input::PreservePointerFocus>(id)
        .is_some()
    {
        let target = root.clone();
        let down = Closure::<dyn FnMut(MouseEvent)>::new(move |event: MouseEvent| {
            if event.button() == 0
                && target.get_attribute("aria-disabled").as_deref() == Some("true")
            {
                event.prevent_default();
            }
        });
        listen_for_element(root, root, "mousedown", false, down)?;
    }
    let Some(input) = tree.binding::<ViewInput>(id) else {
        return super::live_view::wire(root, tree, owner, id, None);
    };
    let find = |target| {
        descendant(tree, id, root, target).ok_or_else(|| JsValue::from_str("View input missing"))
    };
    let outputs = input
        .outputs
        .iter()
        .copied()
        .map(|target| {
            let output = Output::mount(tree, id, root, target)
                .ok_or_else(|| JsValue::from_str("View output missing"))?;
            // Apply managed visibility before the first measurement. Utility
            // display rules can otherwise expose an initially hidden control.
            // Leave breakpoint-owned visibility to the responsive projection.
            if tree.get(target).is_some_and(|node| {
                let style = &node.resolved;
                style.hidden
                    && style.sm.as_ref().and_then(|s| s.hidden).is_none()
                    && style.md.as_ref().and_then(|s| s.hidden).is_none()
            }) {
                output.sync(tree)?;
            }
            Ok::<_, JsValue>(output)
        })
        .collect::<Result<Vec<_>, _>>()?;
    // Native edit and model events may update the same controls. Share the
    // output cache so removed dynamic attributes are cleared in both directions.
    let outputs = Rc::new(outputs);
    super::live_view::wire(
        root,
        tree,
        owner,
        id,
        Some((&input.outputs, outputs.clone())),
    )?;
    let p = Rc::new(Projection {
        root: root.clone(),
        owner: owner.clone(),
        id,
        outputs,
        start: Cell::new(None),
        notifying: Cell::new(false),
        notifications: RefCell::default(),
    });
    // A view can request a one-shot update as part of lowering.
    p.schedule_tick(tree);
    let window = crate::utils::window();
    // Initial rendering holds an immutable tree borrow. Synchronize its
    // responsive stop count once that borrow has returned to the browser.
    let projection = p.clone();
    let initial = Closure::once_into_js(move || {
        if projection.root.is_connected() {
            projection.change(ViewEvent::Resize);
        }
    });
    window.request_animation_frame(initial.unchecked_ref())?;
    if let Some((_, panel)) = mikui_core::components::overlay::parts(tree, id) {
        let projection = p.clone();
        let sync = Closure::<dyn FnMut(Event)>::new(move |_| {
            if let Ok(tree) = projection.owner.try_borrow() {
                if let Err(error) = projection.sync(&tree) {
                    web_sys::console::error_1(&error);
                }
            }
        });
        let target = find(panel)?;
        listen_for_element(root, &target, BEFORE_SHOW, false, sync)?;
    }
    let drag = input.drag_surface.map(find).transpose()?;
    for &control in &input.controls {
        let element = find(control)?;
        let drags = drag
            .as_ref()
            .is_some_and(|track| track.contains(Some(&element)));
        let projection = p.clone();
        let listener = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            if drags
                && event
                    .dyn_ref::<MouseEvent>()
                    .is_some_and(|click| click.detail() > 0)
            {
                return;
            }
            projection.change(ViewEvent::Activate(control));
        });
        listen_for_element(root, &element, "click", false, listener)?;
        let projection = p.clone();
        let key = Closure::<dyn FnMut(KeyboardEvent)>::new(move |event: KeyboardEvent| {
            if event.alt_key() || event.is_composing() || event.target() != event.current_target() {
                return;
            }
            let modified = event.ctrl_key() || event.meta_key();
            if event.repeat()
                && (!modified || event.key() == "Enter")
                && ViewInput::consume_repeat(&projection.owner.borrow(), control, &event.key())
            {
                event.prevent_default();
                return;
            }
            if modified {
                let routed = projection
                    .owner
                    .borrow()
                    .binding::<ViewResponse>(projection.id)
                    .is_some();
                if !routed || event.key() != "Enter" || event.shift_key() {
                    return;
                }
            }
            let key = if modified {
                "Control+Enter".to_owned()
            } else {
                event.key()
            };
            if projection.change(ViewEvent::Key(control, &key)) {
                event.prevent_default();
            }
        });
        listen_for_element(root, &element, "keydown", false, key)?;
    }
    if let Some((track, surface)) = drag.as_ref().zip(input.drag_surface) {
        wire_drag(&p, track, surface)?;
    }
    if let Some(surface) = input.swipe_surface {
        let track = find(surface)?;
        // A clipped view is still selectable unless it owns a swipe gesture.
        let style = super::table_element_style(&track)?;
        style.set_property("user-select", "none")?;
        let vertical = tree
            .get(surface)
            .is_some_and(|node| node.resolved.flex_column);
        style.set_property("touch-action", if vertical { "pan-x" } else { "pan-y" })?;
        for kind in ["pointerdown", "pointerup", "pointercancel"] {
            let projection = p.clone();
            let pointer = Closure::<dyn FnMut(PointerEvent)>::new(move |event: PointerEvent| {
                if !event.is_primary() {
                    return;
                }
                if kind == "pointerdown" {
                    // A Scroll Area's bar has its own drag.
                    let on_bar = event
                        .target()
                        .and_then(|target| target.dyn_into::<Element>().ok())
                        .and_then(|target| {
                            target
                                .closest("[data-slot=scroll-area-scrollbar]")
                                .ok()
                                .flatten()
                        });
                    if on_bar.is_some() {
                        projection.start.set(None);
                        return;
                    }
                    projection.start.set(Some((
                        event.pointer_id(),
                        event.client_x(),
                        event.client_y(),
                    )));
                    return;
                }
                let Some((id, x, y)) = projection.start.take() else {
                    return;
                };
                if kind != "pointercancel" && event.pointer_id() == id {
                    projection.change(ViewEvent::Swipe {
                        dx: (event.client_x() - x) as f32,
                        dy: (event.client_y() - y) as f32,
                    });
                }
            });
            listen_for_element(root, &track, kind, false, pointer)?;
        }
    }
    let projection = p.clone();
    let resize = Closure::<dyn FnMut(Event)>::new(move |_| {
        projection.change(ViewEvent::Resize);
    });
    listen_for_element(root, &window, "resize", false, resize)?;
    if let Some(delay) = input.interval {
        let timer = Closure::<dyn FnMut()>::new(move || {
            if p.root.is_connected() && !p.root.matches(":hover, :focus-within").unwrap_or(false) {
                p.change(ViewEvent::Tick);
            }
        });
        let handle = window.set_interval_with_callback_and_timeout_and_arguments_0(
            timer.as_ref().unchecked_ref(),
            delay.as_millis() as i32,
        )?;
        keep_listener(timer);
        on_row_dispose(move || window.clear_interval_with_handle(handle));
    }
    Ok(())
}
