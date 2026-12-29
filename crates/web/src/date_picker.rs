//! Owned nonmodal Date Picker, composed with [`crate::calendar::WebCalendar`].
//! One layer per document; share its OverlayStack with surrounding overlays.
//! Keep owners alive while mounted. No shared walker/reconciliation hooks.
use crate::{
    calendar::WebCalendar,
    deferred::Deferred,
    render::{clipped_viewport, embedding_frames},
};
use mikui_core::{
    components::overlay::{AnchorAlign, PanelPosition},
    geometry::{Point, Rect, Size},
    headless::{Calendar, CalendarDate, CalendarRange, DatePicker},
    overlay::{OverlayStack, Side},
};
use mikui_runtime::NodeId;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{
    Document, Event, EventTarget, HtmlElement, KeyboardEvent, MouseEvent, MutationObserver,
    MutationObserverInit, Node,
};

type Listener = (EventTarget, &'static str, Closure<dyn Fn(Event)>, bool);
type Observer = (MutationObserver, Closure<dyn Fn()>);
struct Layer {
    document: Document,
    stack: Rc<RefCell<OverlayStack>>,
    mounts: RefCell<HashMap<NodeId, Weak<RefCell<Projection>>>>,
    listeners: RefCell<Vec<Listener>>,
    observer: RefCell<Option<Observer>>,
    restoring: Cell<bool>,
    next_z: Cell<u32>,
    dispatch_top: js_sys::WeakMap,
}
impl Drop for Layer {
    fn drop(&mut self) {
        remove_listeners(self.listeners.get_mut());
        if let Some((observer, _)) = self.observer.get_mut().take() {
            observer.disconnect();
        }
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
fn usable(element: &HtmlElement) -> bool {
    element.is_connected()
        && element.get_client_rects().length() > 0
        && !element
            .matches(":disabled, [aria-disabled=true], [inert], [inert] *, [hidden], [hidden] *")
            .unwrap_or(true)
        && element
            .owner_document()
            .and_then(|d| d.default_view())
            .and_then(|w| w.get_computed_style(element).ok().flatten())
            .is_some_and(|s| {
                s.get_property_value("visibility")
                    .is_ok_and(|v| v != "hidden" && v != "collapse")
            })
}
fn unmodified(key: &KeyboardEvent) -> bool {
    !(key.alt_key() || key.ctrl_key() || key.meta_key() || key.shift_key() || key.is_composing())
}

/// Shared topmost dismissal scope. Document Escape runs during bubbling, after
/// descendant handlers can consume it. Foreign top entries suspend this layer.
#[derive(Clone)]
pub struct WebDatePickerLayer(Rc<Layer>);
impl WebDatePickerLayer {
    pub fn new(document: &Document, stack: Rc<RefCell<OverlayStack>>) -> Result<Self, JsValue> {
        let layer = Rc::new(Layer {
            document: document.clone(),
            stack,
            mounts: RefCell::new(HashMap::new()),
            listeners: RefCell::new(Vec::new()),
            observer: RefCell::new(None),
            restoring: Cell::new(false),
            next_z: Cell::new(1000),
            dispatch_top: js_sys::WeakMap::new(),
        });
        let window = document
            .default_view()
            .ok_or_else(|| JsValue::from_str("Date Picker requires a window"))?;
        // Snapshot before descendant/document handlers run. A foreign overlay
        // may remove itself during this event; that must not make the same
        // Escape/outside press fall through to a newly uncovered picker.
        // Weak event keys do not retain targets after a mount is disposed.
        for name in ["keydown", "pointerdown"] {
            let weak = Rc::downgrade(&layer);
            let callback = Closure::wrap(Box::new(move |event: Event| {
                if let Some(layer) = weak.upgrade() {
                    let top = layer.stack.borrow().top_node();
                    let identity =
                        top.map(|node| format!("{}/{}", node.index(), node.generation()));
                    layer.dispatch_top.set(
                        event.unchecked_ref(),
                        &identity.map_or(JsValue::NULL, |id| JsValue::from_str(&id)),
                    );
                }
            }) as Box<dyn Fn(Event)>);
            let target: EventTarget = window.clone().into();
            target.add_event_listener_with_callback_and_bool(
                name,
                callback.as_ref().unchecked_ref(),
                true,
            )?;
            layer
                .listeners
                .borrow_mut()
                .push((target, name, callback, true));
        }
        let mut events = vec![
            (document.clone().into(), "keydown", false),
            (document.clone().into(), "pointerdown", true),
            (document.clone().into(), "focusin", true),
            (document.clone().into(), "scroll", true),
            (window.clone().into(), "resize", false),
            (window.into(), "blur", false),
        ];
        for (_, parent) in embedding_frames(document) {
            if let Some(window) = parent.default_view() {
                events.push((window.into(), "resize", false));
            }
            events.push((parent.into(), "scroll", true));
        }
        for (target, name, capture) in events {
            let weak = Rc::downgrade(&layer);
            let callback = Closure::wrap(Box::new(move |event: Event| {
                let Some(layer) = weak.upgrade() else { return };
                if layer.restoring.get() {
                    return;
                }
                let Some(node) = layer.stack.borrow().top_node() else {
                    return;
                };
                if matches!(name, "keydown" | "pointerdown")
                    && layer.dispatch_top.get(event.unchecked_ref()).as_string()
                        != Some(format!("{}/{}", node.index(), node.generation()))
                {
                    return;
                }
                let Some(owner) = layer.mounts.borrow().get(&node).and_then(Weak::upgrade) else {
                    return;
                };
                let Ok(mut p) = owner.try_borrow_mut() else {
                    return;
                };
                let result = (|| {
                    if !p.live() {
                        return p.close(false);
                    }
                    if matches!(name, "scroll" | "resize") {
                        return p.place();
                    }
                    if name == "keydown" {
                        let Some(key) = event.dyn_ref::<KeyboardEvent>() else {
                            return Ok(());
                        };
                        if key.key() == "Escape"
                            && unmodified(key)
                            && !event.default_prevented()
                            && layer.stack.borrow().escape_target() == Some(node)
                        {
                            event.prevent_default();
                            event.stop_immediate_propagation();
                            return p.close(true);
                        }
                        return Ok(());
                    }
                    let inside = event
                        .target()
                        .and_then(|t| t.dyn_into::<Node>().ok())
                        .is_some_and(|t| p.root.contains(Some(&t)));
                    let hit = inside.then_some(node);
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
                        p.close(false)?;
                    }
                    Ok(())
                })();
                if let Err(error) = result {
                    web_sys::console::error_1(&error);
                }
            }) as Box<dyn Fn(Event)>);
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
        // A removed/disabled/hidden trigger must not leave an orphan open popup
        // or a focus-return destination waiting for the next input event.
        let weak = Rc::downgrade(&layer);
        let callback = Closure::wrap(Box::new(move || {
            let Some(layer) = weak.upgrade() else { return };
            let owners: Vec<_> = layer
                .mounts
                .borrow()
                .values()
                .filter_map(Weak::upgrade)
                .collect();
            for owner in owners {
                if let Ok(mut p) = owner.try_borrow_mut() {
                    if p.model.is_open() && !p.live() {
                        if let Err(error) = p.close(false) {
                            web_sys::console::error_1(&error);
                        }
                    }
                }
            }
        }) as Box<dyn Fn()>);
        let observer = MutationObserver::new(callback.as_ref().unchecked_ref())?;
        let options = MutationObserverInit::new();
        options.set_child_list(true);
        options.set_subtree(true);
        options.set_attributes(true);
        observer.observe_with_options(document, &options)?;
        *layer.observer.borrow_mut() = Some((observer, callback));
        Ok(Self(layer))
    }
}
struct Projection {
    layer: Rc<Layer>,
    node: NodeId,
    model: DatePicker,
    calendar: WebCalendar,
    root: HtmlElement,
    trigger: HtmlElement,
    popup: HtmlElement,
    clear: HtmlElement,
    name: String,
    custom_content: Option<HtmlElement>,
    preserve_trigger: bool,
    return_focus: Option<Rc<dyn Fn()>>,
    align: DatePickerAlign,
    gap: f32,
    align_offset: f32,
}

/// Horizontal alignment of the popup against its anchor.
#[derive(Clone, Copy)]
pub enum DatePickerAlign {
    Start,
    Center,
    End,
}

impl Projection {
    fn live(&self) -> bool {
        self.root.is_connected()
            && self.root.owner_document().as_ref() == Some(&self.layer.document)
            && self.root.contains(Some(&self.trigger))
            && self.root.contains(Some(&self.popup))
            && usable(&self.trigger)
    }
    fn sync(&self) -> Result<(), JsValue> {
        self.trigger
            .set_attribute("aria-expanded", &self.model.is_open().to_string())?;
        if !self.preserve_trigger {
            let text = self
                .calendar
                .selected()
                .map_or_else(|| "Choose date".into(), |d| d.to_string());
            self.trigger.set_text_content(Some(&text));
            self.trigger
                .set_attribute("aria-label", &format!("{}: {text}", self.name))?;
        }
        self.popup.set_hidden(!self.model.is_open());
        Ok(())
    }
    fn place(&self) -> Result<(), JsValue> {
        if !self.model.is_open() {
            return Ok(());
        }
        let r = self.trigger.get_bounding_client_rect();
        let document = &self.layer.document;
        let client = self
            .layer
            .document
            .document_element()
            .ok_or_else(|| JsValue::from_str("Missing viewport"))?;
        let viewport = clipped_viewport(
            document.default_view(),
            (0.0, 0.0),
            (
                f64::from(client.client_width()),
                f64::from(client.client_height()),
            ),
        );
        let style = self.popup.style();
        style.set_property("max-width", &format!("{}px", viewport.size.width))?;
        style.set_property("max-height", &format!("{}px", viewport.size.height))?;
        // Measured from the window's corner: at its old place a panel near an
        // edge would be squeezed.
        style.set_property("left", "0px")?;
        style.set_property("top", "0px")?;
        let content = self.popup.get_bounding_client_rect();
        let align = match self.align {
            DatePickerAlign::Start => AnchorAlign::Start,
            DatePickerAlign::Center => AnchorAlign::Center,
            DatePickerAlign::End => AnchorAlign::End,
        };
        let mut position = PanelPosition::new(Side::Bottom, align, self.gap);
        position.align_offset = self.align_offset;
        // The page's direction, as in the reference, whose panel stands in the
        // body: a `dir` on the panel or around the trigger does not turn it.
        position.rtl = match document.body() {
            Some(body) => body.matches(":dir(rtl)")?,
            None => false,
        };
        position.fallback_axis = true;
        let mut rect = position
            .place(
                Rect::new(
                    Point::new(r.x() as f32, r.y() as f32),
                    Size::new(r.width() as f32, r.height() as f32),
                ),
                Size::new(content.width() as f32, content.height() as f32),
                viewport,
            )
            .rect;
        // Cut to the window's height above, the panel can only be read whole
        // when it fills the window.
        if rect.size.height + 0.5 >= viewport.size.height {
            rect.origin.y = viewport.origin.y;
        }
        // On the device's pixel grid, as the reference's: between two pixels the
        // rows paint one lower.
        let ratio = document
            .default_view()
            .map_or(1.0, |window| window.device_pixel_ratio()) as f32;
        rect.origin.x = (rect.origin.x * ratio).round() / ratio;
        rect.origin.y = (rect.origin.y * ratio).round() / ratio;
        style.set_property("left", &format!("{}px", rect.origin.x))?;
        style.set_property("top", &format!("{}px", rect.origin.y))?;
        if self.layer.stack.borrow().top_node() == Some(self.node) {
            self.layer.stack.borrow_mut().set_top_rect(rect);
        }
        Ok(())
    }
    fn open(&mut self) -> Result<bool, JsValue> {
        if !self.live() {
            self.close(false)?;
            return Ok(false);
        }
        let changed = self.calendar.update(|c| self.model.open(c))?;
        if changed {
            self.layer.stack.borrow_mut().push(self.model.entry(
                self.node,
                None,
                Rect::new(Point::ZERO, Size::ZERO),
                vec![self.node],
            ));
            // Stack depth can shrink when a covered owner closes. A reopened
            // picker must still paint above every older popup, independent of
            // DOM order or the depth at which that older popup first opened.
            let z = self
                .layer
                .next_z
                .get()
                .checked_add(1)
                .expect("Date Picker stacking order exhausted");
            self.layer.next_z.set(z);
            self.popup.style().set_property("z-index", &z.to_string())?;
            self.sync()?;
            self.place()?;
            if let Some(content) = &self.custom_content {
                if let Some(day) = content.query_selector("button[data-day][tabindex='0']")? {
                    day.unchecked_ref::<HtmlElement>().focus()?;
                }
            } else {
                self.calendar.focus_active()?;
            }
        }
        Ok(changed)
    }
    fn restore_focus(&self) -> Result<(), JsValue> {
        // Synchronous focusin from closing the top picker must not dismiss a
        // lower picker as a second effect of the same Escape/selection event.
        self.layer.restoring.set(true);
        let result = if let Some(callback) = self.return_focus.clone() {
            wasm_bindgen_futures::spawn_local(async move { callback() });
            Ok(())
        } else {
            self.trigger.focus()
        };
        self.layer.restoring.set(false);
        result
    }
    fn finish_close(&self, was_open: bool, restore: bool) -> Result<(), JsValue> {
        let was_top = self.layer.stack.borrow().top_node() == Some(self.node);
        self.layer.stack.borrow_mut().remove(self.node);
        self.sync()?;
        if was_open && was_top && restore && self.live() {
            self.restore_focus()?;
        } else if let Some(active) = self
            .layer
            .document
            .active_element()
            .filter(|active| self.popup.contains(Some(active)))
            .and_then(|active| active.dyn_into::<HtmlElement>().ok())
        {
            // Removed/disabled triggers are never focus destinations. Avoid
            // leaving keyboard focus on a now-hidden day or Clear button.
            active.blur()?;
        }
        Ok(())
    }
    fn close(&mut self, restore: bool) -> Result<(), JsValue> {
        let changed = self.calendar.update(|c| self.model.close(c))?;
        self.finish_close(changed, restore)
    }
    fn select(&mut self, date: CalendarDate) -> Result<bool, JsValue> {
        let was_open = self.model.is_open();
        let accepted = self.calendar.update(|c| self.model.select(c, date))?;
        if accepted {
            self.finish_close(was_open, true)?;
        }
        Ok(accepted)
    }
    fn clear(&mut self) -> Result<bool, JsValue> {
        let was_open = self.model.is_open();
        let accepted = self.calendar.update(|c| self.model.clear(c))?;
        if accepted {
            self.finish_close(was_open, true)?;
        }
        Ok(accepted)
    }
}

/// Owns trigger, named nonmodal dialog, Calendar and Clear button. Supply a
/// node identity unique in the shared stack for this owner. Enter/Space
/// use native button clicks; ArrowDown opens and focuses the active day. Tab is
/// browser-owned and leaving the subtree dismisses without stealing focus.
/// Dates are numeric ISO, headings English Monday-first. No text parsing, SSR,
/// portal, animation, form integration or screen-reader interoperability claim.
pub struct WebDatePicker {
    projection: Rc<RefCell<Projection>>,
    listeners: Vec<Listener>,
    // The Calendar's change callback is delivered only after this owner's
    // projection borrow is released, so it can read the picker back (#1181).
    notify: Rc<Deferred<Option<CalendarDate>>>,
}
impl WebDatePicker {
    pub fn new(
        layer: &WebDatePickerLayer,
        node: NodeId,
        name: &str,
        calendar: Calendar,
    ) -> Result<Self, JsValue> {
        let document = &layer.0.document;
        let element = |tag: &str| document.create_element(tag)?.dyn_into::<HtmlElement>();
        let root = element("div")?;
        root.set_class_name("mikui-date-picker");
        let trigger = element("button")?;
        trigger.set_attribute("type", "button")?;
        trigger.set_class_name("date-picker-trigger");
        trigger.set_attribute("aria-label", name)?;
        trigger.set_attribute("aria-haspopup", "dialog")?;
        let popup = element("div")?;
        popup.set_class_name("date-picker-popup");
        thread_local! { static NEXT: Cell<u32> = const { Cell::new(0) }; }
        let id = NEXT.with(|n| {
            let id = n
                .get()
                .checked_add(1)
                .expect("Date Picker identity exhausted");
            n.set(id);
            id
        });
        popup.set_id(&format!("mikui-date-picker-{id}"));
        trigger.set_attribute("aria-controls", &popup.id())?;
        popup.set_attribute("role", "dialog")?;
        popup.set_attribute("aria-label", name)?;
        popup.set_attribute("style", "position:fixed;box-sizing:border-box;max-width:100vw;max-height:100vh;overflow:auto;background:var(--background,white);color:var(--foreground,#111);border:1px solid var(--border,#ddd);border-radius:8px;padding:12px")?;
        let disabled = calendar.is_disabled();
        let calendar = WebCalendar::new(document, name, calendar)?;
        popup.append_child(&calendar.element())?;
        let clear = element("button")?;
        clear.set_attribute("type", "button")?;
        clear.set_class_name("date-picker-clear");
        clear.set_text_content(Some("Clear date"));
        popup.append_child(&clear)?;
        root.append_child(&trigger)?;
        root.append_child(&popup)?;
        let projection = Rc::new(RefCell::new(Projection {
            layer: layer.0.clone(),
            node,
            model: DatePicker::new(),
            calendar,
            root,
            trigger,
            popup,
            clear,
            name: name.into(),
            custom_content: None,
            preserve_trigger: false,
            return_focus: None,
            align: DatePickerAlign::Center,
            gap: 4.0,
            align_offset: 0.0,
        }));
        let weak = Rc::downgrade(&projection);
        let notify = projection.borrow().calendar.notifier();
        let flush = notify.clone();
        projection.borrow_mut().calendar.on_select(move |date| {
            if let Some(p) = weak.upgrade() {
                let hold = flush.hold();
                if let Ok(mut p) = p.try_borrow_mut() {
                    if let Err(error) = p.select(date) {
                        web_sys::console::error_1(&error);
                    }
                }
                drop(hold);
                flush.flush();
            }
        });
        layer
            .0
            .mounts
            .borrow_mut()
            .insert(node, Rc::downgrade(&projection));
        let mut owner = Self {
            projection,
            listeners: Vec::new(),
            notify,
        };
        owner.set_disabled(disabled)?;
        for name in ["click", "keydown"] {
            let target = owner.element().into();
            let weak = Rc::downgrade(&owner.projection);
            let notify = owner.notify.clone();
            let callback = Closure::wrap(Box::new(move |event: Event| {
                let Some(p) = weak.upgrade() else { return };
                let hold = notify.hold();
                let Ok(mut p) = p.try_borrow_mut() else {
                    return;
                };
                let result = (|| {
                    let on_trigger = event
                        .target()
                        .and_then(|t| t.dyn_into::<Node>().ok())
                        .is_some_and(|t| p.trigger.contains(Some(&t)));
                    if name == "keydown" {
                        let Some(key) = event.dyn_ref::<KeyboardEvent>() else {
                            return Ok(());
                        };
                        if on_trigger
                            && key.key() == "ArrowDown"
                            && unmodified(key)
                            && !event.default_prevented()
                            && p.open()?
                        {
                            event.prevent_default();
                        }
                    } else if on_trigger {
                        if p.model.is_open() {
                            p.close(true)?;
                        } else {
                            p.open()?;
                        }
                    } else if event.target() == Some(p.clear.clone().into()) {
                        p.clear()?;
                    }
                    Ok(())
                })();
                drop(p);
                drop(hold);
                notify.flush();
                if let Err(error) = result {
                    web_sys::console::error_1(&error);
                }
            }) as Box<dyn Fn(Event)>);
            let target: EventTarget = target;
            target.add_event_listener_with_callback(name, callback.as_ref().unchecked_ref())?;
            owner.listeners.push((target, name, callback, false));
        }
        Ok(owner)
    }
    /// Reuse an existing native button as the anchored trigger.
    pub fn adopt_trigger(&self, trigger: HtmlElement) -> Result<(), JsValue> {
        let mut p = self.projection.borrow_mut();
        trigger.set_attribute("aria-haspopup", "dialog")?;
        trigger.set_attribute("aria-controls", &p.popup.id())?;
        p.root.replace_child(&trigger, &p.trigger)?;
        p.root.style().set_property("display", "contents")?;
        p.trigger = trigger;
        p.preserve_trigger = true;
        p.sync()
    }

    pub fn popup_element(&self) -> HtmlElement {
        self.projection.borrow().popup.clone()
    }

    pub fn trigger_element(&self) -> HtmlElement {
        self.projection.borrow().trigger.clone()
    }

    /// Align the panel to the trigger and specify its distance in CSS pixels.
    pub fn set_placement(&self, align: DatePickerAlign, gap: f32) -> Result<(), JsValue> {
        let mut p = self.projection.borrow_mut();
        p.align = align;
        p.gap = gap.max(0.0);
        p.place()
    }

    /// Move an aligned panel along its trigger, in CSS pixels. As in the
    /// reference, the sign follows the inline direction, and with `End` a
    /// negative offset moves the panel past the trigger's end.
    pub fn set_align_offset(&self, offset: f32) -> Result<(), JsValue> {
        let mut p = self.projection.borrow_mut();
        p.align_offset = offset;
        p.place()
    }

    /// Run `anchor` to move the trigger of an open picker, then place the panel
    /// again. Writes styles only, so a caller may hold its own state borrowed.
    #[cfg(feature = "webgpu")]
    pub(crate) fn follow_anchor(&self, anchor: impl FnOnce(&HtmlElement)) {
        let Ok(p) = self.projection.try_borrow() else {
            return;
        };
        if !p.model.is_open() {
            return;
        }
        anchor(&p.trigger);
        if let Err(error) = p.place() {
            web_sys::console::error_1(&error);
        }
    }

    /// Keep anchoring and dismissal while projecting a richer Calendar panel.
    pub fn set_calendar_content(&self, content: HtmlElement) -> Result<(), JsValue> {
        let mut p = self.projection.borrow_mut();
        if let Some(existing) = p.custom_content.take() {
            existing.remove();
        }
        p.calendar.element().set_hidden(true);
        p.clear.set_hidden(true);
        // The panel takes the Popover's frame from the stylesheet: a ring and a
        // shadow outside, so the content has the whole panel.
        let style = p.popup.style();
        style.set_property("padding", "0")?;
        for name in ["border", "border-radius", "background", "color"] {
            style.remove_property(name)?;
        }
        p.popup.class_list().add_1("date-picker-calendar-panel")?;
        p.popup.append_child(&content)?;
        p.custom_content = Some(content);
        p.place()
    }

    /// Restore focus through the host's own trigger projection after Escape
    /// or selection. The callback runs outside the current projection borrow.
    pub fn set_return_focus(&self, callback: impl Fn() + 'static) {
        self.projection.borrow_mut().return_focus = Some(Rc::new(callback));
    }

    pub fn element(&self) -> HtmlElement {
        self.projection.borrow().root.clone()
    }
    pub fn is_open(&self) -> bool {
        self.projection.borrow().model.is_open()
    }
    pub fn selected(&self) -> Option<CalendarDate> {
        self.projection.borrow().calendar.selected()
    }
    pub fn open(&self) -> Result<bool, JsValue> {
        self.projection.borrow_mut().open()
    }
    pub fn close(&self) -> Result<(), JsValue> {
        self.projection.borrow_mut().close(true)
    }
    pub fn select(&self, date: CalendarDate) -> Result<bool, JsValue> {
        let hold = self.notify.hold();
        let result = self.projection.borrow_mut().select(date);
        drop(hold);
        self.notify.flush();
        result
    }
    pub fn clear(&self) -> Result<bool, JsValue> {
        let hold = self.notify.hold();
        let result = self.projection.borrow_mut().clear();
        drop(hold);
        self.notify.flush();
        result
    }
    pub fn set_range(&self, range: CalendarRange) -> Result<(), JsValue> {
        let hold = self.notify.hold();
        let mut p = self.projection.borrow_mut();
        let result = (|| {
            p.calendar.set_range_deferred(range)?;
            if p.model.is_open() && !p.live() {
                p.close(false)?;
            }
            p.sync()?;
            p.place()
        })();
        drop(p);
        drop(hold);
        self.notify.flush();
        result
    }
    pub fn set_disabled(&self, disabled: bool) -> Result<(), JsValue> {
        let mut p = self.projection.borrow_mut();
        if disabled {
            p.close(false)?;
        }
        let Projection {
            calendar, model, ..
        } = &mut *p;
        calendar.update(|c| model.set_disabled(c, disabled))?;
        for element in [&p.trigger, &p.clear] {
            if disabled {
                element.set_attribute("disabled", "")?;
            } else {
                element.remove_attribute("disabled")?;
            }
        }
        p.sync()
    }
}
impl Drop for WebDatePicker {
    fn drop(&mut self) {
        remove_listeners(&mut self.listeners);
        let mut p = self.projection.borrow_mut();
        let _ = p.close(false);
        p.layer.mounts.borrow_mut().remove(&p.node);
        p.root.remove();
    }
}
