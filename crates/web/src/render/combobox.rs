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
    closed_shadow_at, end_projected_composition, fire_action,
    popup::PopupOwner,
    windowed::{listen_for_element, AttachedListener},
    Composer, InputSelection, NativeTextField,
};
use crate::dialog::claim_popup_backdrop;

thread_local! {
    static NEXT_ID: Cell<u64> = const { Cell::new(0) };
}

type PressTimer = (Window, i32, Closure<dyn FnMut()>);

/// The props that a composition's filtering can move.
const STATE: [&str; 5] = ["value", "values", "open", "query", "highlighted"];

#[derive(Default)]
enum Composing {
    #[default]
    No,
    Open {
        /// The native text and selection at the start.
        text: String,
        selection: InputSelection,
        /// What a cancelled composition gives back.
        before: Value,
        /// Whether a closed input still showed its query then.
        keep_query: bool,
        /// The state as this projection left it. Another one is the program's.
        ours: Value,
    },
    /// Ended with this text. The browser may send one more `input` for it,
    /// which is not a new query.
    Ended(String),
}

fn props(tree: &AppTree, id: NodeId) -> Option<&Value> {
    match &tree.get(id)?.kind {
        mikui_runtime::NodeKind::Custom { props, .. } => Some(props),
        _ => None,
    }
}

fn state(props: &Value) -> Value {
    let state = STATE.map(|key| (key.to_owned(), props[key].clone()));
    Value::Object(state.into_iter().collect())
}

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
    /// While open, the list filters but the native text and selection are
    /// never written.
    composing: RefCell<Composing>,
    native: Rc<NativeTextField>,
    /// Set while the mount ends the browser's composition: its events are not
    /// the user's.
    ending: Cell<bool>,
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
        if !self.is_composing() && self.input.value() != value {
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

    fn is_composing(&self) -> bool {
        matches!(*self.composing.borrow(), Composing::Open { .. })
    }

    fn interact(&self, interaction: Interaction<'_>) {
        if !self.root.is_connected() || self.input.disabled() {
            return;
        }
        self.was_connected.set(true);
        let editing_continues =
            matches!(interaction, Interaction::Confirm | Interaction::Choose(_));
        let was_open = self.is_open();
        let chooses = matches!(
            interaction,
            Interaction::Choose(_) | Interaction::Clear | Interaction::Confirm
        );
        let removes = matches!(interaction, Interaction::Remove(_));
        let Some((snapshot, action)) = self.owner.try_borrow_mut().ok().and_then(|mut tree| {
            let current = state(props(&tree, self.id)?);
            let (snapshot, action) = combobox::interact(&mut tree, self.id, interaction)?;
            let after = state(props(&tree, self.id)?);
            let mut composing = self.composing.borrow_mut();
            if let Composing::Open {
                before,
                keep_query,
                ours,
                ..
            } = &mut *composing
            {
                if current != *ours {
                    *before = current.clone();
                    *keep_query = false;
                }
                // A choice is the user's, so it replaces the composing text.
                if chooses && after != current {
                    *composing = Composing::Ended(snapshot.display().to_owned());
                } else {
                    if removes {
                        before["values"] = after["values"].clone();
                    }
                    *ours = after;
                }
            }
            Some((snapshot, action))
        }) else {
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
                } else if !self.is_composing() {
                    self.input.select();
                }
            }
            if let Some(action) = action {
                fire_action(&self.owner, action.index(), action.generation());
            }
        }
    }

    fn typed(&self) {
        let value = self.input.value();
        let settled = {
            let mut composing = self.composing.borrow_mut();
            match &*composing {
                Composing::Ended(text) => {
                    let settled = *text == value;
                    *composing = Composing::No;
                    settled
                }
                _ => false,
            }
        };
        if !settled {
            self.interact(Interaction::Filter(&value));
        }
    }

    fn start_composition(&self) {
        if self.is_composing() {
            return;
        }
        let start = self
            .owner
            .try_borrow()
            .ok()
            .and_then(|tree| props(&tree, self.id).map(state));
        let selection = match self.native.read_selection(&self.input) {
            Ok(selection) => selection,
            Err(error) => return web_sys::console::error_1(&error),
        };
        *self.composing.borrow_mut() = start.map_or(Composing::No, |before| Composing::Open {
            text: self.input.value(),
            selection,
            keep_query: self.keep_query_until_blur.get(),
            ours: before.clone(),
            before,
        });
    }

    /// Changed text is the user's and stays the query. Unchanged text was
    /// cancelled: the state of the start returns, unless the program has
    /// written since.
    fn end_composition(&self) {
        if !self.is_composing() {
            return;
        }
        let Composing::Open {
            text,
            before,
            keep_query,
            ours,
            ..
        } = self.composing.take()
        else {
            return;
        };
        let value = self.input.value();
        if value != text {
            *self.composing.borrow_mut() = Composing::Ended(value.clone());
            // Each `input` has filtered already, unless something came after.
            let filtered = self.owner.try_borrow().is_ok_and(|tree| {
                props(&tree, self.id)
                    .is_some_and(|props| props["open"] == true && props["query"] == value.as_str())
            });
            if !filtered {
                self.interact(Interaction::Filter(&value));
            }
            return;
        }
        let snapshot = self.owner.try_borrow_mut().ok().and_then(|mut tree| {
            let mut props = props(&tree, self.id)?.clone();
            let ours = state(&props) == ours;
            self.keep_query_until_blur.set(ours && keep_query);
            if ours {
                for key in STATE {
                    props[key] = before[key].clone();
                }
                tree.set_custom_props(self.id, &props);
            }
            Snapshot::from_props(&props)
        });
        if let Some(Err(error)) = snapshot.map(|snapshot| self.sync(&snapshot)) {
            web_sys::console::error_1(&error);
        }
        *self.composing.borrow_mut() = Composing::Ended(self.input.value());
    }

    /// Focus went to `next`; outside the control, that closes it.
    fn left(&self, next: Option<&web_sys::Node>) {
        if !self.root.contains(next)
            && (self.keep_query_until_blur.replace(false) || self.is_open())
        {
            self.interact(Interaction::Dismiss);
        }
    }

    fn keydown(&self, event: &KeyboardEvent) {
        if event.is_composing() || event.key_code() == 229 {
            return;
        }
        // Text typed after a key is new, also when it reads the same.
        if !self.is_composing() {
            self.composing.take();
        }
        if event.alt_key() || event.ctrl_key() || event.meta_key() || event.shift_key() {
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
                } else if !self.is_composing() {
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
        let listener = Closure::<dyn Fn(Event)>::new(move |event| {
            if !projection.ending.get() {
                handler(&projection, event);
            }
        });
        listen_for_element(&self.root, target, name, false, listener)
    }
}

impl Composer for Projection {
    fn is_composing(&self) -> bool {
        !self.ending.get() && Projection::is_composing(self)
    }

    fn close(&self, confirm: bool) -> Result<bool, JsValue> {
        // Called again from the `blur` that is ending the composition.
        if self.ending.get() {
            return Ok(false);
        }
        // Read before the browser may commit something on its way out.
        let (text, selection) = match &*self.composing.borrow() {
            Composing::Open { .. } if confirm => {
                (self.input.value(), self.native.read_selection(&self.input)?)
            }
            Composing::Open {
                text, selection, ..
            } => (text.clone(), selection.clone()),
            _ => return Ok(false),
        };
        let (lost_focus, ended) =
            end_projected_composition(&self.input, &self.native, &self.ending);
        self.input.set_value(&text);
        self.end_composition();
        let selected = if self.input.value() == text {
            self.native.write_selection(&self.input, &selection)
        } else {
            Ok(())
        };
        if lost_focus {
            let next = crate::live_update::focused_element(&self.input);
            self.left(next.as_deref());
        }
        ended.and(selected).map(|()| true)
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
        composing: RefCell::default(),
        native: Rc::new(NativeTextField::new(document)?),
        ending: Cell::new(false),
        dismissal: PopupOwner::new(document)?,
        outside_listener: Cell::new(None),
        pending_presses: RefCell::new(Vec::new()),
    });
    projection.sync(&snapshot)?;
    if snapshot.disabled {
        return Ok(root);
    }
    let composer: Rc<dyn Composer> = projection.clone();
    crate::live_update::record_composer(owner, id, &composer);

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
    projection.listen(&projection.input, "input", |this, _| this.typed())?;
    projection.listen(&projection.input, "compositionstart", |this, _| {
        this.start_composition();
    })?;
    projection.listen(&projection.input, "compositionend", |this, _| {
        this.end_composition();
    })?;
    projection.listen(&projection.input, "keydown", |this, event| {
        if let Some(event) = event.dyn_ref::<KeyboardEvent>() {
            this.keydown(event);
        }
    })?;
    projection.listen(&projection.input, "blur", |this, event| {
        // Browsers may send no `compositionend` to a field losing focus.
        this.end_composition();
        let next = event
            .dyn_ref::<web_sys::FocusEvent>()
            .and_then(web_sys::FocusEvent::related_target)
            .and_then(|target| target.dyn_into::<web_sys::Node>().ok());
        this.left(next.as_ref());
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
