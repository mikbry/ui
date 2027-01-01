//! Route input for views that opt in to a core event binding.
use mikui_core::components::{
    slider::{self, SliderPart},
    view_input::{
        shifted_key, DelayedTick, TabindexFocus, VerticalDrag, ViewEvent, ViewInput, ViewResponse,
    },
};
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
/// Asks a mounted view to write its elements again, after the tree changed.
pub(crate) const SYNC: &str = "mikui-sync";

pub(super) struct Projection {
    pub(super) owner: Rc<RefCell<AppTree>>,
    pub(super) id: NodeId,
    outputs: Rc<Vec<Output>>,
    pub(super) root: Element,
    /// A Tabs, whose triggers and panels can come and go.
    tabs: bool,
    start: Cell<Option<(i32, i32, i32)>>,
    notifying: Cell<bool>,
    notifications: RefCell<std::collections::VecDeque<Box<dyn FnOnce()>>>,
    /// A Slider's control and its element, whose thumbs can come and go.
    slider: Option<(NodeId, Element)>,
}

impl Projection {
    fn sync(&self, tree: &AppTree) -> Result<(), JsValue> {
        if self.tabs {
            return super::tabs::project(tree, self.id, &self.root);
        }
        if let Some((control, element)) = &self.slider {
            super::slider::sync(tree, *control, element, &self.owner)?;
        }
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

    /// An arrow held with shift is offered by that name first.
    fn key(self: &Rc<Self>, control: NodeId, name: &str, shift: bool) -> bool {
        shifted_key(name)
            .filter(|_| shift)
            .is_some_and(|shifted| self.change(ViewEvent::Key(control, shifted)))
            || self.change(ViewEvent::Key(control, name))
    }

    pub(super) fn change(self: &Rc<Self>, action: ViewEvent<'_>) -> bool {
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
                    // A thumb takes the focus on its input. After a press it
                    // shows no ring, as the reference's.
                    if let Some(input) = super::slider::input_of(&element) {
                        if !input.matches(":focus").unwrap_or(false) {
                            focus_quietly(&input, matches!(action, ViewEvent::Drag { .. }));
                        }
                    } else if !element.matches(":focus").unwrap_or(false) {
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

/// `focus()` that shows no focus ring, where the browser can be asked.
fn focus_quietly(element: &web_sys::HtmlElement, quiet: bool) {
    let options = js_sys::Object::new();
    let set = |name: &str, value: bool| {
        let _ = js_sys::Reflect::set(&options, &name.into(), &value.into());
    };
    set("preventScroll", true);
    if quiet {
        set("focusVisible", false);
    }
    let _ = element.focus_with_options(options.unchecked_ref());
}

/// The untransformed border box along an axis, without rounding fractional CSS
/// pixels. The pointer fraction itself stays in viewport coordinates.
fn track_length(element: &Element, vertical: bool) -> Option<f64> {
    let style = crate::utils::window().get_computed_style(element).ok()??;
    let px = |name: &str| {
        style
            .get_property_value(name)
            .ok()?
            .strip_suffix("px")?
            .parse::<f64>()
            .ok()
    };
    let (size, sides) = if vertical {
        ("height", ["top", "bottom"])
    } else {
        ("width", ["left", "right"])
    };
    let mut length = px(size)?;
    if style.get_property_value("box-sizing").ok()? != "border-box" {
        for side in sides {
            length += px(&format!("padding-{side}"))?;
            length += px(&format!("border-{side}-width"))?;
        }
    }
    Some(length)
}

/// The linear part, `[a, b, c, d]` as in CSS `matrix()`, of what turns or
/// scales `element` on the page: its own `rotate`, `scale` and `transform`,
/// and those of everything around it.
fn linear_transform(element: &Element) -> [f64; 4] {
    // `first`, then `then`.
    fn after(then: [f64; 4], first: [f64; 4]) -> [f64; 4] {
        let [a, b, c, d] = then;
        let [e, f, g, h] = first;
        [a * e + c * f, b * e + d * f, a * g + c * h, b * g + d * h]
    }
    let mut total = [1., 0., 0., 1.];
    let mut next = Some(web_sys::Node::from(element.clone()));
    while let Some(node) = next {
        // A slot of an open shadow root stands around what it shows.
        next = js_sys::Reflect::get(&node, &"assignedSlot".into())
            .ok()
            .filter(|slot| slot.is_object())
            .map(|slot| slot.unchecked_into())
            .or_else(|| node.parent_node())
            .or_else(|| super::shadow_host(&node));
        if node.node_type() != web_sys::Node::ELEMENT_NODE {
            continue;
        }
        let Ok(Some(style)) = crate::utils::window().get_computed_style(node.unchecked_ref())
        else {
            continue;
        };
        let value = |name: &str| style.get_property_value(name).unwrap_or_default();
        let transform = value("transform");
        if let Some((kind, list)) = transform.trim_end_matches(')').split_once('(') {
            let list: Vec<f64> = list
                .split(',')
                .filter_map(|at| at.trim().parse().ok())
                .collect();
            let at = match (kind, list.len()) {
                ("matrix", 6) => Some([0, 1, 2, 3]),
                ("matrix3d", 16) => Some([0, 1, 4, 5]),
                _ => None,
            };
            if let Some(at) = at {
                total = after(at.map(|i| list[i]), total);
            }
        }
        let scale: Vec<f64> = value("scale")
            .split_whitespace()
            .filter_map(|at| at.parse().ok())
            .collect();
        if let Some(&x) = scale.first() {
            let y = scale.get(1).copied().unwrap_or(x);
            total = after([x, 0., 0., y], total);
        }
        // Only about the z axis, which is written as an angle alone.
        if let Some(degrees) = value("rotate")
            .strip_suffix("deg")
            .and_then(|at| at.parse::<f64>().ok())
        {
            let (sin, cos) = degrees.to_radians().sin_cos();
            total = after([cos, sin, -sin, cos], total);
        }
    }
    total
}

/// The pointer's distance along a turned track, in the track's own box, whose
/// centre stays the centre of the bounding rectangle. `None` when nothing
/// turns it, so the rectangle's own edges say the distance.
fn turned_distance(
    element: &Element,
    (x, y): (f64, f64),
    length: f64,
    vertical: bool,
    rtl: bool,
    mirrors: bool,
) -> Option<f64> {
    let [a, b, c, d] = linear_transform(element);
    let level = b.abs() < 1e-9 && c.abs() < 1e-9;
    let flipped = if mirrors {
        a < 0. || d < 0.
    } else {
        a < 0. && d < 0.
    };
    let determinant = a * d - b * c;
    if level && !flipped || determinant.abs() < 1e-9 {
        return None;
    }
    let rect = element.get_bounding_client_rect();
    let dx = x - (rect.left() + rect.width() / 2.);
    let dy = y - (rect.top() + rect.height() / 2.);
    let along = if vertical {
        (b * dx - a * dy) / determinant
    } else {
        let right = (d * dx - c * dy) / determinant;
        if rtl {
            -right
        } else {
            right
        }
    };
    Some(length / 2. + along)
}

fn wire_drag(projection: &Rc<Projection>, track: &Element, surface: NodeId) -> Result<(), JsValue> {
    let (styled, vertical) = {
        let tree = projection.owner.borrow();
        (
            slider::part(&tree, surface) == Some(SliderPart::Control),
            tree.presentation::<VerticalDrag>(surface).is_some(),
        )
    };
    // The stylesheet says both for a Slider's control.
    if !styled {
        let style = super::table_element_style(track)?;
        style.set_property("user-select", "none")?;
        style.set_property("touch-action", if vertical { "pan-x" } else { "pan-y" })?;
    }
    let active = Rc::new(Cell::new(None));
    let uncaptured = Rc::new(Cell::new(false));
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
        let uncaptured = uncaptured.clone();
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
            // A child's implicit capture of a touch, given to the surface.
            if kind == "lostpointercapture" && event.target().as_ref() != Some(element.as_ref()) {
                return;
            }
            if uncaptured.get() && matches!(kind, "pointermove" | "pointerleave") {
                uncaptured.set(false);
                let _ = element.set_pointer_capture(id);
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
            // while the slider insets use the untransformed border box.
            let (vertical, rtl) = {
                let tree = p.owner.borrow();
                (
                    tree.presentation::<VerticalDrag>(surface).is_some(),
                    tree.direction(surface) == Direction::Rtl,
                )
            };
            let rect = element.get_bounding_client_rect();
            let extent = if vertical {
                rect.height()
            } else {
                rect.width()
            };
            let length = track_length(&element, vertical).unwrap_or(extent);
            if length <= 0. || extent <= 0. {
                return;
            }
            // The bindings give these as whole pixels.
            let client = |name: &str, whole: i32| {
                js_sys::Reflect::get(&event, &name.into())
                    .ok()
                    .and_then(|at| at.as_f64())
                    .unwrap_or_else(|| f64::from(whole))
            };
            let x = client("clientX", event.client_x());
            let y = client("clientY", event.client_y());
            // A Slider follows a mirrored track, as its native input would.
            let turned = turned_distance(&element, (x, y), length, vertical, rtl, styled);
            let fraction = if let Some(distance) = turned {
                (distance / length) as f32
            } else {
                let distance = if vertical {
                    rect.bottom() - y
                } else if rtl {
                    rect.right() - x
                } else {
                    x - rect.left()
                };
                (distance / extent) as f32
            };
            if p.change(ViewEvent::Drag {
                surface,
                width: length as f32,
                fraction,
                start,
            }) && start
            {
                active.set(Some(id));
                // A mouse on a Slider is captured when it first moves: before,
                // the capture would take `:hover` from the pressed thumb.
                uncaptured.set(styled && event.pointer_type() == "mouse");
                if !uncaptured.get() {
                    let _ = element.set_pointer_capture(id);
                }
                event.prevent_default();
            }
        });
        listen_for_element(&projection.root, track, kind, false, pointer)?;
    }
    if styled {
        // A press on a disabled Slider leaves the focus on no element, as on
        // any content that cannot take it: an enclosing view otherwise would.
        let p = projection.clone();
        let down = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            let disabled = slider::root_of_control(&p.owner.borrow(), surface)
                .and_then(|root| slider::read(&p.owner.borrow(), root))
                .is_some_and(|slider| slider.disabled);
            if !disabled {
                return;
            }
            event.prevent_default();
            if let Some(focused) = crate::utils::document()
                .active_element()
                .and_then(|at| at.dyn_into::<web_sys::HtmlElement>().ok())
            {
                let _ = focused.blur();
            }
        });
        listen_for_element(&projection.root, track, "mousedown", false, down)?;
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

/// A key on a thumb that a press focused shows the ring, as on the reference:
/// the browser only asks when the focus moves.
fn show_ring(input: &Element) {
    if input.matches(":focus-visible").unwrap_or(true) {
        return;
    }
    let Some(input) = input.dyn_ref::<web_sys::HtmlElement>() else {
        return;
    };
    let _ = input.blur();
    let options = js_sys::Object::new();
    for name in ["preventScroll", "focusVisible"] {
        let _ = js_sys::Reflect::set(&options, &name.into(), &true.into());
    }
    let _ = input.focus_with_options(options.unchecked_ref());
}

pub(super) fn is_disabled(element: &Element) -> bool {
    element.get_attribute("aria-disabled").as_deref() == Some("true")
}

/// Whether passive content of `member` took the focus, and no control in it.
fn focus_went_inside(event: &Event, member: &Element) -> bool {
    const CONTROLS: &str =
        "a[href], button, input, select, textarea, [tabindex]:not([tabindex='-1'])";
    let Some(at) = event.target().and_then(|at| at.dyn_into::<Element>().ok()) else {
        return false;
    };
    at != *member
        && at
            .closest(CONTROLS)
            .ok()
            .flatten()
            .is_none_or(|control| control.contains(Some(member)))
}

/// The focus of a member of a [`TabindexFocus`] group. A press, a tap and Tab
/// move it as the browser does.
fn wire_member(
    projection: &Rc<Projection>,
    element: &Element,
    member: NodeId,
) -> Result<(), JsValue> {
    let p = projection.clone();
    let focus = Closure::<dyn FnMut(Event)>::new(move |_| {
        // Focus can move during an update.
        let free = p.owner.try_borrow_mut().is_ok();
        if free {
            p.change(ViewEvent::Focus(member));
        }
    });
    listen_for_element(&projection.root, element, "focus", false, focus)?;
    // Text takes a `tabindex` of its own: a press on it hands the focus on.
    let target = element.clone();
    let inside = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
        if focus_went_inside(&event, &target) {
            if let Some(member) = target.dyn_ref::<web_sys::HtmlElement>() {
                let _ = member.focus();
            }
        }
    });
    listen_for_element(&projection.root, element, "focusin", false, inside)?;
    // A press on a disabled member leaves the focus on no element.
    let target = element.clone();
    let down = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
        if is_disabled(&target) {
            event.prevent_default();
            if let Some(focused) = crate::utils::document()
                .active_element()
                .and_then(|at| at.dyn_into::<web_sys::HtmlElement>().ok())
            {
                let _ = focused.blur();
            }
        }
    });
    listen_for_element(&projection.root, element, "mousedown", false, down)
}

/// Keys, values and focus of a Slider's thumbs, heard on its control.
fn wire_thumbs(
    projection: &Rc<Projection>,
    control: NodeId,
    element: &Element,
) -> Result<(), JsValue> {
    for kind in ["keydown", "input", "focusin"] {
        let p = projection.clone();
        let inside = element.clone();
        let listener = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            let Some(target) = event.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
                return;
            };
            let Some(thumb) = super::slider::thumb_at(&p.owner.borrow(), control, &inside, &target)
            else {
                return;
            };
            if let Some(key) = event.dyn_ref::<KeyboardEvent>() {
                if !(key.alt_key() || key.ctrl_key() || key.meta_key() || key.is_composing())
                    && p.key(thumb, &key.key(), key.shift_key())
                {
                    event.prevent_default();
                    show_ring(&target);
                }
            } else if kind == "input" {
                let Some(input) = target.dyn_ref::<web_sys::HtmlInputElement>() else {
                    return;
                };
                p.change(ViewEvent::Value(thumb, input.value_as_number() as f32));
                // Also when the tree stayed: the input shows its value.
                if let Err(error) = super::slider::project_input(&p.owner.borrow(), thumb, input) {
                    web_sys::console::error_1(&error);
                }
            } else {
                // Focus can move during an update, which then writes all.
                let Ok(mut tree) = p.owner.try_borrow_mut() else {
                    return;
                };
                slider::focus_thumb(&mut tree, thumb);
                drop(tree);
                if let Err(error) = p.sync(&p.owner.borrow()) {
                    web_sys::console::error_1(&error);
                }
            }
        });
        // While the event goes down, so that one that does not bubble is heard.
        listen_for_element(&projection.root, element, kind, true, listener)?;
    }
    Ok(())
}

/// A key on a control that is not a thumb.
pub(super) fn on_key(projection: &Rc<Projection>, control: NodeId, event: &KeyboardEvent) {
    if event.alt_key() || event.is_composing() {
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
    if projection.key(control, &key, event.shift_key() && !modified) {
        event.prevent_default();
    }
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
    let tabs = super::tabs::part(tree, id).is_some();
    // A Tabs writes all its parts from the tree.
    let outputs = input
        .outputs
        .iter()
        .copied()
        .filter(|_| !tabs)
        .map(|target| {
            let output = Output::mount(tree, owner, id, root, target)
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
    let slider = input
        .drag_surface
        .filter(|&surface| slider::part(tree, surface) == Some(SliderPart::Control))
        .map(|surface| find(surface).map(|element| (surface, element)))
        .transpose()?;
    let p = Rc::new(Projection {
        slider,
        tabs,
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
    let grouped = tree.presentation::<TabindexFocus>(id).is_some();
    if tabs {
        super::tabs::wire(&p)?;
    }
    if grouped && !tabs {
        for &member in &input.interactive {
            wire_member(&p, &find(member)?, member)?;
        }
    }
    let drag = input.drag_surface.map(find).transpose()?;
    for &control in input.controls.iter().filter(|_| !tabs) {
        // A Slider's control hears its thumbs, which can change in number.
        if slider::part(tree, control).is_some() {
            continue;
        }
        let element = find(control)?;
        let drags = drag
            .as_ref()
            .is_some_and(|track| track.contains(Some(&element)));
        let projection = p.clone();
        let target = element.clone();
        let listener = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            // A disabled member of a group holds the focus and does no more.
            if grouped && is_disabled(&target) {
                return;
            }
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
            if event.target() == event.current_target() {
                on_key(&projection, control, &event);
            }
        });
        listen_for_element(root, &element, "keydown", false, key)?;
    }
    if let Some((track, surface)) = drag.as_ref().zip(input.drag_surface) {
        wire_drag(&p, track, surface)?;
    }
    if let Some((control, element)) = &p.slider {
        wire_thumbs(&p, *control, element)?;
        let projection = p.clone();
        let sync = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            if event.target() == event.current_target() {
                if let Ok(tree) = projection.owner.try_borrow() {
                    if let Err(error) = projection.sync(&tree) {
                        web_sys::console::error_1(&error);
                    }
                }
            }
        });
        listen_for_element(root, root, SYNC, false, sync)?;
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
