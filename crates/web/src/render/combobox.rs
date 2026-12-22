use std::cell::{Cell, RefCell};
use std::rc::Rc;

use mikui_core::components::combobox::{self, Interaction, Snapshot};
use mikui_runtime::{AppTree, NodeId};
use serde_json::Value;
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{
    Document, Element, Event, EventTarget, HtmlElement, HtmlInputElement, KeyboardEvent,
    ShadowRoot, Window,
};

use super::{
    closed_shadow_at, fire_action,
    popup::PopupOwner,
    windowed::{listen_for_element, AttachedListener},
};
use crate::dialog::claim_popup_backdrop;

thread_local! {
    static NEXT_ID: Cell<u64> = const { Cell::new(0) };
}

type PressTimer = (Window, i32, Closure<dyn FnMut()>);

// Owned by one open popup. Dropping the press removes both routes and
// cancels the fallback, including on close/reopen or projection disposal.
struct PendingPress {
    event: Event,
    _shadow: AttachedListener,
    _host: AttachedListener,
    fallback: PressTimer,
}

impl Drop for PendingPress {
    fn drop(&mut self) {
        let (window, handle, _) = &self.fallback;
        window.clear_timeout_with_handle(*handle);
    }
}

struct Projection {
    owner: Rc<RefCell<AppTree>>,
    id: NodeId,
    root: Element,
    input: HtmlInputElement,
    popup: HtmlElement,
    list: HtmlElement,
    empty: HtmlElement,
    status: Element,
    options: Vec<HtmlElement>,
    groups: Vec<(HtmlElement, Vec<usize>)>,
    chips: Vec<(HtmlElement, HtmlElement)>,
    toggle: Option<HtmlElement>,
    was_connected: Cell<bool>,
    keep_query_until_blur: Cell<bool>,
    dismissal: PopupOwner,
    outside_listener: Cell<Option<AttachedListener>>,
    pending_presses: RefCell<Vec<PendingPress>>,
}

impl Projection {
    // Host capture can synchronously dispatch another press of the same kind.
    // Only the matching event may consume its routes and timer.
    fn finish_press(&self, event: &Event) {
        self.pending_presses
            .borrow_mut()
            .retain(|press| press.event != *event);
    }

    fn sync(&self, snapshot: &Snapshot) -> Result<(), JsValue> {
        let model = &snapshot.model;
        let open = model.is_open();
        if open {
            self.dismissal.open(&self.popup);
            self.keep_query_until_blur.set(false);
        } else {
            self.dismissal.close();
            self.pending_presses.borrow_mut().clear();
        }
        let value = if self.keep_query_until_blur.get() {
            model.query()
        } else {
            snapshot.display()
        };
        // Leave the native caret, selection and IME alone during input.
        if self.input.value() != value {
            self.input.set_value(value);
        }

        self.input
            .set_attribute("aria-expanded", if open { "true" } else { "false" })?;
        self.popup.set_hidden(!open);
        if let Some(toggle) = &self.toggle {
            toggle.set_attribute("aria-expanded", if open { "true" } else { "false" })?;
            if snapshot.appearance.popup {
                let selected = model.value().map_or(snapshot.label.as_str(), |index| {
                    model.items()[index].label()
                });
                if let Some(text) = toggle.first_element_child() {
                    text.set_text_content(Some(selected));
                }
            } else {
                let clear = snapshot.appearance.clearable && model.value().is_some();
                toggle.set_attribute(
                    "aria-label",
                    if clear {
                        "Clear selection"
                    } else {
                        "Show options"
                    },
                )?;
                toggle.set_attribute("data-action", if clear { "clear" } else { "toggle" })?;
            }
        }
        for (index, (chip, _)) in self.chips.iter().enumerate() {
            chip.set_hidden(!snapshot.is_value(index));
        }
        for (group, indices) in &self.groups {
            group.set_hidden(!indices.iter().any(|&index| model.is_item_visible(index)));
        }
        let mut any_visible = false;
        let mut active = None;
        for (index, option) in self.options.iter().enumerate() {
            let visible = model.is_item_visible(index);
            any_visible |= visible;
            option.set_hidden(!visible);
            let highlighted =
                open && visible && !model.is_item_disabled(index) && model.is_selected(index);
            // The open listbox follows focus. Only confirmation changes the value.
            let selected = if snapshot.appearance.nova {
                snapshot.is_value(index)
            } else if open {
                highlighted
            } else {
                model.is_value(index)
            };
            option.set_attribute("aria-selected", if selected { "true" } else { "false" })?;
            option.toggle_attribute_with_force("data-committed", snapshot.is_value(index))?;
            option.toggle_attribute_with_force("data-highlighted", highlighted)?;
            if highlighted {
                active = Some(option);
            }
        }
        let empty_message = if open && !any_visible {
            snapshot.empty_message.as_str()
        } else {
            ""
        };
        if self.status.text_content().as_deref() != Some(empty_message) {
            self.status.set_text_content(Some(empty_message));
            self.empty.set_text_content(Some(empty_message));
        }
        self.empty.set_hidden(!open || any_visible);
        if let Some(active) = active {
            self.input
                .set_attribute("aria-activedescendant", &active.id())?;
            self.reveal(active);
        } else {
            self.input.remove_attribute("aria-activedescendant")?;
        }
        Ok(())
    }

    fn reveal(&self, option: &HtmlElement) {
        let list = self.list.get_bounding_client_rect();
        let row = option.get_bounding_client_rect();
        let delta = if row.top() < list.top() {
            (row.top() - list.top()).floor()
        } else {
            (row.bottom() - list.bottom()).ceil().max(0.0)
        };
        if delta != 0.0 {
            self.list
                .set_scroll_top(self.list.scroll_top() + delta as i32);
        }
    }

    fn is_open(&self) -> bool {
        !self.popup.hidden()
    }

    fn interact(&self, interaction: Interaction<'_>) {
        if !self.root.is_connected() || self.input.disabled() {
            return;
        }
        self.was_connected.set(true);
        let editing_continues =
            matches!(interaction, Interaction::Confirm | Interaction::Choose(_));
        let was_open = self.is_open();
        let Some((snapshot, action)) = self
            .owner
            .try_borrow_mut()
            .ok()
            .and_then(|mut tree| combobox::interact(&mut tree, self.id, interaction))
        else {
            return;
        };
        if self.sync(&snapshot).is_ok() {
            if editing_continues
                && was_open
                && !self.is_open()
                && self.input.matches(":focus").unwrap_or(false)
            {
                if snapshot.appearance.popup {
                    if let Some(button) = &self.toggle {
                        let _ = button.focus();
                    }
                } else {
                    self.input.select();
                }
            }
            if let Some(action) = action {
                fire_action(&self.owner, action.index(), action.generation());
            }
        }
    }

    fn keydown(&self, event: &KeyboardEvent) {
        if event.is_composing()
            || event.key_code() == 229
            || event.alt_key()
            || event.ctrl_key()
            || event.meta_key()
            || event.shift_key()
        {
            return;
        }
        let interaction = match event.key().as_str() {
            "ArrowUp" => Interaction::Previous,
            "ArrowDown" => Interaction::Next,
            "Enter" if self.is_open() => Interaction::Confirm,
            "Escape" if self.is_open() => {
                event.prevent_default();
                event.stop_propagation();
                self.interact(Interaction::Dismiss);
                if self.root.has_attribute("data-combobox-button") {
                    if let Some(button) = &self.toggle {
                        let _ = button.focus();
                    }
                } else {
                    self.input.select();
                }
                return;
            }
            _ => return,
        };
        event.prevent_default();
        self.interact(interaction);
    }

    fn listen_outside(self: &Rc<Self>, document: &Document) -> Result<(), JsValue> {
        // The local listeners own the projection. A document listener must
        // never keep it alive after row, subtree or wrapper disposal.
        let projection = Rc::downgrade(self);
        let listener = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            let Some(this) = projection.upgrade() else {
                return;
            };
            // render_tree returns a detached wrapper. Only a disconnect
            // after a live interaction or document press retires the listener.
            if !this.root.is_connected() {
                if this.was_connected.get() {
                    this.dismissal.close();
                    this.pending_presses.borrow_mut().clear();
                    this.outside_listener.take();
                }
                return;
            }
            this.was_connected.set(true);
            if this.is_open() && this.dismissal.owns(&event) {
                // A stopped synthetic event can be dispatched again before its timer runs.
                this.finish_press(&event);
                if let Err(error) = this.capture_press(&event, None) {
                    web_sys::console::error_1(&error);
                }
            }
        });
        self.outside_listener.set(Some(AttachedListener::capture(
            document,
            "pointerdown",
            listener,
        )?));
        Ok(())
    }

    fn capture_press(
        self: &Rc<Self>,
        event: &Event,
        outside_hit: Option<bool>,
    ) -> Result<(), JsValue> {
        let path = event.composed_path();
        if path.includes(&self.root, 0) || path.includes(&self.popup, 0) {
            return Ok(());
        }
        // Resolve boundaries at dispatch, since an open control may move.
        let origin = path.get(0);
        let hidden = closed_shadow_at(&self.root, origin.dyn_ref());
        let Some(shadow) = hidden else {
            // Dialog owns the rest of a claimed gesture, so the editor
            // keeps focus and its uncommitted query until it actually blurs.
            if claim_popup_backdrop(event, &self.root) {
                self.keep_query_until_blur
                    .set(self.input.matches(":focus")?);
            }
            self.interact(Interaction::Dismiss);
            return Ok(());
        };

        let host = shadow.host();
        // Keep the original hit through nested closed boundaries, even if a
        // host changes the layout before shadow capture.
        let outside_hit = match outside_hit {
            Some(hit) => hit,
            None => self.trusted_outside_hit(event)?,
        };
        // Shadow capture gets first claim on retargeted events, including
        // synthetic ones. Only a direct host press skips it and reaches the
        // host's non-capture listener with this press still pending.
        let route = |inside: bool| {
            let expected = event.clone();
            let projection = Rc::downgrade(self);
            Closure::<dyn FnMut(Event)>::new(move |event: Event| {
                if event != expected {
                    return;
                }
                let Some(this) = projection.upgrade() else {
                    return;
                };
                this.finish_press(&event);
                if inside {
                    if let Err(error) = this.capture_press(&event, Some(outside_hit)) {
                        web_sys::console::error_1(&error);
                    }
                } else {
                    this.interact(Interaction::Dismiss);
                }
            })
        };
        let pending = PendingPress {
            event: event.clone(),
            _shadow: AttachedListener::capture(&shadow, "pointerdown", route(true))?,
            _host: AttachedListener::attach(&host, "pointerdown", false, route(false))?,
            fallback: self.host_fallback(event, outside_hit)?,
        };
        self.pending_presses.borrow_mut().push(pending);
        Ok(())
    }

    fn trusted_outside_hit(&self, event: &Event) -> Result<bool, JsValue> {
        // A prior host capture listener can stop even our first host listener.
        // Snapshot the hit here, before that listener can also change layout.
        // Synthetic events have no native hit, so only their route can decide.
        let Some(pointer) = event
            .dyn_ref::<web_sys::PointerEvent>()
            .filter(|pointer| pointer.is_trusted())
        else {
            return Ok(false);
        };
        // The stable web-sys MouseEvent getters truncate to i32. A fractional
        // PointerEvent can land just across the edge of the shadow content.
        let x = js_sys::Reflect::get(pointer, &"clientX".into())?.as_f64();
        let y = js_sys::Reflect::get(pointer, &"clientY".into())?.as_f64();
        let (Some(x), Some(y)) = (x, y) else {
            return Ok(false);
        };
        // Ask the control's own tree so an outer closed root cannot retarget
        // the field and a sibling toolbar to the same inner host.
        let shadow = self.root.get_root_node().dyn_into::<ShadowRoot>()?;
        Ok(shadow
            .element_from_point(x as f32, y as f32)
            .is_some_and(|hit| !self.root.contains(Some(&hit)) && !self.popup.contains(Some(&hit))))
    }

    fn host_fallback(
        self: &Rc<Self>,
        event: &Event,
        outside_hit: bool,
    ) -> Result<PressTimer, JsValue> {
        // Chrome can run microtasks between native listeners. A task also
        // releases both routes for stopped presses with no trusted outside hit.
        let window = crate::utils::window();
        let projection = Rc::downgrade(self);
        let event = event.clone();
        let finish = Closure::<dyn FnMut()>::new(move || {
            if let Some(this) = projection.upgrade() {
                this.finish_press(&event);
                if outside_hit && this.is_open() && this.root.contains(Some(&this.popup)) {
                    this.interact(Interaction::Dismiss);
                }
            }
        });
        let handle = window.set_timeout_with_callback_and_timeout_and_arguments_0(
            finish.as_ref().unchecked_ref(),
            0,
        )?;
        Ok((window, handle, finish))
    }

    fn listen(
        self: &Rc<Self>,
        target: &EventTarget,
        name: &'static str,
        handler: impl Fn(&Self, Event) + 'static,
    ) -> Result<(), JsValue> {
        let projection = Rc::clone(self);
        let listener = Closure::<dyn Fn(Event)>::new(move |event| handler(&projection, event));
        listen_for_element(&self.root, target, name, false, listener)
    }
}

pub(super) fn render(
    document: &Document,
    id: NodeId,
    props: &Value,
    class: &str,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let snapshot =
        Snapshot::from_props(props).ok_or_else(|| JsValue::from_str("invalid Combobox props"))?;
    let serial = NEXT_ID.with(|next| {
        let serial = next.get();
        next.set(serial + 1);
        serial
    });
    let list_id = format!("mikui-combobox-{serial}-list");

    let root = document.create_element("div")?;
    let appearance = &snapshot.appearance;
    root.set_class_name(&format!("combobox {class}"));
    if appearance.nova {
        root.set_attribute("data-combobox-nova", "")?;
    }
    if appearance.popup {
        root.set_attribute("data-combobox-button", "")?;
    }
    if appearance.multiple {
        root.set_attribute("data-combobox-multiple", "")?;
    }
    let input: HtmlInputElement = document.create_element("input")?.dyn_into()?;
    input.set_type("text");
    input.set_class_name("text-field combobox-input");
    input.set_placeholder(&snapshot.placeholder);
    input.set_disabled(snapshot.disabled);
    input.set_autocomplete("off");
    input.set_attribute("role", "combobox")?;
    input.set_attribute("aria-autocomplete", "list")?;
    input.set_attribute("aria-controls", &list_id)?;
    input.set_attribute("aria-label", &snapshot.label)?;
    if appearance.invalid {
        input.set_attribute("aria-invalid", "true")?;
    }
    let mut toggle = None;
    let mut chips = Vec::new();
    if appearance.nova {
        let field = document.create_element("div")?;
        field.set_class_name("combobox-field");
        if let Some(icon) = &appearance.leading_icon {
            let icon = super::icon::build_svg(document, 16, icon.document())?;
            icon.set_attribute("class", "combobox-leading-icon")?;
            field.append_child(&icon)?;
        }
        if appearance.multiple {
            for item in snapshot.model.items() {
                let chip: HtmlElement = document.create_element("span")?.dyn_into()?;
                chip.set_class_name("combobox-chip");
                chip.set_text_content(Some(item.label()));
                let remove: HtmlElement = document.create_element("button")?.dyn_into()?;
                remove.set_attribute("type", "button")?;
                remove.set_attribute("aria-label", &format!("Remove {}", item.label()))?;
                remove.set_text_content(Some("×"));
                chip.append_child(&remove)?;
                field.append_child(&chip)?;
                chips.push((chip, remove));
            }
        }
        if !appearance.popup {
            field.append_child(&input)?;
        }
        if !appearance.multiple {
            let button: HtmlElement = document.create_element("button")?.dyn_into()?;
            button.set_class_name("combobox-toggle");
            button.set_attribute("type", "button")?;
            button.set_attribute("aria-haspopup", "listbox")?;
            button.set_attribute("aria-controls", &list_id)?;
            if snapshot.disabled {
                button.set_attribute("disabled", "")?;
            }
            if appearance.popup {
                let value = document.create_element("span")?;
                button.append_child(&value)?;
            }
            let glyph = document.create_element("span")?;
            glyph.set_class_name("combobox-toggle-icon");
            glyph.set_attribute("aria-hidden", "true")?;
            button.append_child(&glyph)?;
            field.append_child(&button)?;
            toggle = Some(button);
        }
        root.append_child(&field)?;
    } else {
        root.append_child(&input)?;
    }

    let popup: HtmlElement = document.create_element("div")?.dyn_into()?;
    popup.set_class_name("combobox-popup");
    if appearance.popup {
        popup.append_child(&input)?;
    }
    let list: HtmlElement = document.create_element("div")?.dyn_into()?;
    list.set_class_name("combobox-list");
    list.set_id(&list_id);
    list.set_tab_index(-1);
    list.set_attribute("role", "listbox")?;
    if appearance.multiple {
        list.set_attribute("aria-multiselectable", "true")?;
    }
    list.set_attribute("aria-label", &snapshot.label)?;
    popup.append_child(&list)?;
    let empty: HtmlElement = document.create_element("div")?.dyn_into()?;
    empty.set_class_name("combobox-empty");
    empty.set_attribute("aria-hidden", "true")?;
    popup.append_child(&empty)?;
    root.append_child(&popup)?;
    // Keep an empty live region exposed even while the visual popup is hidden.
    let status = document.create_element("div")?;
    status.set_class_name("combobox-status");
    status.set_attribute("role", "status")?;
    root.append_child(&status)?;

    let mut options = Vec::new();
    let mut groups: Vec<(HtmlElement, Vec<usize>)> = Vec::new();
    let mut last_group = None;
    for (index, item) in snapshot.model.items().iter().enumerate() {
        let option: HtmlElement = document.create_element("div")?.dyn_into()?;
        option.set_class_name("combobox-option");
        option.set_id(&format!("{list_id}-{index}"));
        option.set_attribute("role", "option")?;
        if item.is_disabled() {
            option.set_attribute("aria-disabled", "true")?;
        }
        let group = snapshot.group(index);
        if group != last_group {
            last_group = group;
            if let Some(group) = group {
                let section: HtmlElement = document.create_element("div")?.dyn_into()?;
                section.set_attribute("role", "group")?;
                section.set_attribute("aria-label", group)?;
                section.set_class_name("combobox-option-group");
                let title = document.create_element("div")?;
                title.set_class_name("combobox-option-group-label");
                title.set_text_content(Some(group));
                section.append_child(&title)?;
                list.append_child(&section)?;
                groups.push((section, Vec::new()));
            }
        }
        option.set_text_content(Some(item.label()));
        if let Some(description) = snapshot.description(index) {
            let detail = document.create_element("small")?;
            detail.set_class_name("combobox-option-description");
            detail.set_text_content(Some(description));
            option.append_child(&detail)?;
        }
        if group.is_some() {
            let (section, indices) = groups.last_mut().expect("combobox group is present");
            section.append_child(&option)?;
            indices.push(index);
        } else {
            list.append_child(&option)?;
        }
        options.push(option);
    }

    let projection = Rc::new(Projection {
        owner: Rc::clone(owner),
        id,
        root: root.clone(),
        input,
        popup,
        list,
        empty,
        status,
        options,
        groups,
        chips,
        toggle,
        was_connected: Cell::new(false),
        keep_query_until_blur: Cell::new(false),
        dismissal: PopupOwner::new(document)?,
        outside_listener: Cell::new(None),
        pending_presses: RefCell::new(Vec::new()),
    });
    projection.sync(&snapshot)?;
    if snapshot.disabled {
        return Ok(root);
    }

    if let Some(toggle) = &projection.toggle {
        projection.listen(toggle, "mousedown", |_, event| event.prevent_default())?;
        projection.listen(toggle, "click", |this, _| {
            let clear = this
                .toggle
                .as_ref()
                .and_then(|button| button.get_attribute("data-action"))
                .as_deref()
                == Some("clear");
            if clear {
                this.interact(Interaction::Clear);
                let _ = this.input.focus();
            } else if this.is_open() {
                this.interact(Interaction::Dismiss);
                if let Some(button) = &this.toggle {
                    let _ = button.focus();
                }
            } else {
                this.interact(Interaction::Open);
                let _ = this.input.focus();
            }
        })?;
    }
    for (index, (_, chip)) in projection.chips.iter().enumerate() {
        projection.listen(chip, "mousedown", |_, event| event.prevent_default())?;
        projection.listen(chip, "click", move |this, _| {
            this.interact(Interaction::Remove(index));
            let _ = this.input.focus();
        })?;
    }
    projection.listen(&projection.input, "focus", |this, _| {
        if !this.is_open() {
            this.input.select();
        }
    })?;
    projection.listen(&projection.input, "click", |this, _| {
        if !this.is_open() {
            this.interact(Interaction::Open);
        }
    })?;
    projection.listen(&projection.input, "input", |this, _| {
        this.interact(Interaction::Filter(&this.input.value()));
    })?;
    projection.listen(&projection.input, "keydown", |this, event| {
        if let Some(event) = event.dyn_ref::<KeyboardEvent>() {
            this.keydown(event);
        }
    })?;
    projection.listen(&projection.input, "blur", |this, event| {
        let next = event
            .dyn_ref::<web_sys::FocusEvent>()
            .and_then(web_sys::FocusEvent::related_target)
            .and_then(|target| target.dyn_into::<web_sys::Node>().ok());
        if !this.root.contains(next.as_ref())
            && (this.keep_query_until_blur.replace(false) || this.is_open())
        {
            this.interact(Interaction::Dismiss);
        }
    })?;
    // Keep input focus through a mouse selection. The option remains outside
    // the tab order, including when a screen reader activates it by click.
    projection.listen(&projection.popup, "mousedown", |_, event| {
        event.prevent_default()
    })?;
    for (index, option) in projection.options.iter().enumerate() {
        if !snapshot.model.is_item_disabled(index) {
            projection.listen(option, "click", move |this, _| {
                this.interact(Interaction::Choose(index));
            })?;
        }
    }
    projection.listen_outside(document)?;
    Ok(root)
}
