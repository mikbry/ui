//! Owned standalone Calendar DOM recipe. No shared walker/live-update hooks.
//! Native table and buttons, roving day tabindex, ISO date labels. This module
//! makes no screen-reader interoperability claim. Keep the owner alive while
//! mounted; Drop detaches the region and unregisters every listener.
use crate::deferred::Deferred;
use mikui_core::headless::{Calendar, CalendarDate, CalendarRange, Focusable, HeadlessComponent};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Document, Event, EventTarget, HtmlElement, KeyboardEvent};

struct Projection {
    model: Calendar,
    root: HtmlElement,
    caption: HtmlElement,
    previous: HtmlElement,
    next: HtmlElement,
    days: Vec<HtmlElement>,
    on_select: Option<Rc<dyn Fn(CalendarDate)>>,
}
impl Projection {
    fn sync(&mut self) -> Result<(), JsValue> {
        // All 42 button nodes stay stable. Recover the roving target after a
        // keyboard/host month crossing only when a day currently owns focus.
        let day_focused = self
            .root
            .owner_document()
            .and_then(|d| d.active_element())
            .is_some_and(|active| self.days.iter().any(|day| **day == active));
        let state = *self.model.state();
        self.caption.set_text_content(Some(&format!(
            "{:04}-{:02}",
            state.month.year(),
            state.month.month()
        )));
        self.previous
            .set_attribute("aria-disabled", &(!self.model.can_previous()).to_string())?;
        self.next
            .set_attribute("aria-disabled", &(!self.model.can_next()).to_string())?;
        for (button, date) in self.days.iter().zip(self.model.cells()) {
            button.set_attribute(
                "tabindex",
                if date == Some(state.active) {
                    "0"
                } else {
                    "-1"
                },
            )?;
            button.set_attribute(
                "aria-pressed",
                &(date.is_some() && date == state.selected).to_string(),
            )?;
            button.set_attribute(
                "aria-disabled",
                &date
                    .is_none_or(|date| self.model.is_date_disabled(date))
                    .to_string(),
            )?;
            if let Some(date) = date {
                button.remove_attribute("hidden")?;
                button.set_text_content(Some(&date.day().to_string()));
                button.set_attribute("aria-label", &date.to_string())?;
                button.set_attribute("data-date", &date.to_string())?;
            } else {
                button.set_attribute("hidden", "")?;
                button.remove_attribute("data-date")?;
            }
        }
        if day_focused {
            let index = self
                .model
                .cells()
                .iter()
                .position(|date| *date == Some(state.active))
                .unwrap();
            self.days[index].focus()?;
            self.model.focus();
        }
        Ok(())
    }
    fn target_index(&self, event: &Event) -> Option<usize> {
        let target = event.target()?;
        self.days
            .iter()
            .position(|day| EventTarget::from(day.clone()) == target)
    }
}
// Immutable JS closures permit synchronous focusin re-entry; RefCell below
// gates the nested model access while the outer sync finishes focus recovery.
type Listener = (EventTarget, &'static str, Closure<dyn Fn(Event)>);
pub struct WebCalendar {
    projection: Rc<RefCell<Projection>>,
    listeners: Vec<Listener>,
    // The model's change callback is queued here and delivered only after the
    // projection borrow is released, so it can read this owner back (#1181).
    notify: Rc<Deferred<Option<CalendarDate>>>,
}
impl WebCalendar {
    /// `label` names the group. Week headings are English, Monday-first; date
    /// labels use numeric ISO format. Modified keys and Tab stay browser-owned.
    /// Boundary controls retain focus with aria-disabled; the model gates them.
    pub fn new(document: &Document, label: &str, mut model: Calendar) -> Result<Self, JsValue> {
        model.blur();
        let user = model
            .replace_on_change(None)
            .map(Rc::<dyn Fn(Option<CalendarDate>)>::from);
        let (notify, push) = Deferred::new(user);
        model.replace_on_change(Some(Box::new(push)));
        let element = |tag: &str| document.create_element(tag)?.dyn_into::<HtmlElement>();
        let root = element("section")?;
        root.set_class_name("mikui-calendar");
        root.set_attribute("role", "group")?;
        root.set_attribute("aria-label", label)?;
        let previous = element("button")?;
        previous.set_attribute("type", "button")?;
        previous.set_class_name("calendar-previous");
        previous.set_text_content(Some("Previous month"));
        let next = element("button")?;
        next.set_attribute("type", "button")?;
        next.set_class_name("calendar-next");
        next.set_text_content(Some("Next month"));
        root.append_child(&previous)?;
        root.append_child(&next)?;
        let table = element("table")?;
        let caption = element("caption")?;
        table.append_child(&caption)?;
        let head = element("thead")?;
        let row = element("tr")?;
        for name in [
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
            "Sunday",
        ] {
            let th = element("th")?;
            th.set_attribute("scope", "col")?;
            th.set_attribute("abbr", name)?;
            th.set_text_content(Some(&name[..2]));
            row.append_child(&th)?;
        }
        head.append_child(&row)?;
        table.append_child(&head)?;
        let body = element("tbody")?;
        let mut days = Vec::new();
        for _ in 0..6 {
            let row = element("tr")?;
            for _ in 0..7 {
                let cell = element("td")?;
                let button = element("button")?;
                button.set_attribute("type", "button")?;
                button.set_class_name("calendar-day");
                cell.append_child(&button)?;
                row.append_child(&cell)?;
                days.push(button);
            }
            body.append_child(&row)?;
        }
        table.append_child(&body)?;
        root.append_child(&table)?;
        let projection = Rc::new(RefCell::new(Projection {
            model,
            root,
            caption,
            previous,
            next,
            days,
            on_select: None,
        }));
        projection.borrow_mut().sync()?;
        let mut owner = Self {
            projection,
            listeners: Vec::new(),
            notify,
        };
        for event_name in ["focusin", "focusout", "keydown", "click"] {
            let target = owner.element().into();
            owner.listen(target, event_name, move |p, event| {
                let index = p.target_index(event);
                match event_name {
                    "focusout" => p.model.blur(),
                    "focusin" => {
                        if let Some(date) = index.and_then(|i| p.model.cells()[i]) {
                            p.model.focus_date(date);
                            p.model.focus();
                        }
                    }
                    "keydown" => {
                        if index.is_none() {
                            return;
                        }
                        let Some(key) = event.dyn_ref::<KeyboardEvent>() else {
                            return;
                        };
                        if key.alt_key() || key.ctrl_key() || key.meta_key() || key.shift_key() {
                            return;
                        }
                        // Enter/Space stay native button activation; arrows and
                        // page/week keys route only from day buttons.
                        if !matches!(key.key().as_str(), "Enter" | " ")
                            && p.model.navigation_key(&key.key())
                        {
                            event.prevent_default();
                        }
                    }
                    _ => {
                        if event.target() == Some(p.previous.clone().into()) {
                            p.model.previous();
                        } else if event.target() == Some(p.next.clone().into()) {
                            p.model.next();
                        } else if let Some(date) = index.and_then(|i| p.model.cells()[i]) {
                            p.model.select(date);
                        }
                    }
                }
            })?;
        }
        Ok(owner)
    }
    fn listen(
        &mut self,
        target: EventTarget,
        name: &'static str,
        action: impl Fn(&mut Projection, &Event) + 'static,
    ) -> Result<(), JsValue> {
        let weak = Rc::downgrade(&self.projection);
        let notify = self.notify.clone();
        let callback = Closure::wrap(Box::new(move |event: Event| {
            if let Some(p) = weak.upgrade() {
                // focus() can synchronously re-enter through focusin/out.
                if let Ok(mut p) = p.try_borrow_mut() {
                    let selected = if name == "click" {
                        p.target_index(&event)
                            .and_then(|i| p.model.cells()[i])
                            .filter(|date| !p.model.is_date_disabled(*date))
                    } else {
                        None
                    };
                    action(&mut p, &event);
                    if let Err(error) = p.sync() {
                        web_sys::console::error_1(&error);
                    }
                    let callback = p.on_select.clone();
                    drop(p);
                    // A composing owner (Date Picker) finishes selection and
                    // dismissal in `on_select` before change callbacks run.
                    if let (Some(date), Some(callback)) = (selected, callback) {
                        callback(date);
                    }
                    notify.flush();
                }
            }
        }) as Box<dyn Fn(Event)>);
        target.add_event_listener_with_callback(name, callback.as_ref().unchecked_ref())?;
        self.listeners.push((target, name, callback));
        Ok(())
    }
    // Composition hooks for owned Date Picker. Calendar retains its one model,
    // stable table/buttons and input routing. Notify only after releasing the
    // projection borrow, since dismissal can synchronously restore focus.
    pub(crate) fn on_select(&mut self, callback: impl Fn(CalendarDate) + 'static) {
        self.projection.borrow_mut().on_select = Some(Rc::new(callback));
    }
    /// Change callbacks queued by `update`/`set_range_deferred` are not
    /// delivered: the composing owner flushes them via `notifier` once its own
    /// borrow is released.
    pub(crate) fn update<R>(&self, action: impl FnOnce(&mut Calendar) -> R) -> Result<R, JsValue> {
        let mut p = self.projection.borrow_mut();
        let result = action(&mut p.model);
        p.sync()?;
        Ok(result)
    }
    pub(crate) fn notifier(&self) -> Rc<Deferred<Option<CalendarDate>>> {
        self.notify.clone()
    }
    pub(crate) fn set_range_deferred(&self, range: CalendarRange) -> Result<(), JsValue> {
        let mut p = self.projection.borrow_mut();
        p.model.set_range(range);
        p.sync()
    }
    pub(crate) fn focus_active(&self) -> Result<(), JsValue> {
        let p = self.projection.borrow();
        let index = p
            .model
            .cells()
            .iter()
            .position(|date| *date == Some(p.model.state().active))
            .unwrap();
        let target = p.days[index].clone();
        drop(p);
        target.focus()
    }
    pub fn element(&self) -> HtmlElement {
        self.projection.borrow().root.clone()
    }
    pub fn selected(&self) -> Option<CalendarDate> {
        self.projection.borrow().model.selected()
    }
    pub fn select(&self, date: CalendarDate) -> Result<bool, JsValue> {
        let mut p = self.projection.borrow_mut();
        let accepted = p.model.select(date);
        let synced = p.sync();
        drop(p);
        self.notify.flush();
        synced.map(|()| accepted)
    }
    pub fn set_range(&self, range: CalendarRange) -> Result<(), JsValue> {
        let result = self.set_range_deferred(range);
        self.notify.flush();
        result
    }
    pub fn set_disabled(&self, disabled: bool) -> Result<(), JsValue> {
        let mut p = self.projection.borrow_mut();
        p.model.set_disabled(disabled);
        p.sync()
    }
}
impl Drop for WebCalendar {
    fn drop(&mut self) {
        for (target, name, callback) in self.listeners.drain(..) {
            let _ =
                target.remove_event_listener_with_callback(name, callback.as_ref().unchecked_ref());
        }
        self.projection.borrow().root.remove();
    }
}
