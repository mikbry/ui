use std::cell::{Cell, RefCell};
use std::rc::Rc;

use mikui_core::components::combobox::{self, Interaction, Snapshot};
use mikui_core::geometry::{Point, Rect, Size};
use mikui_runtime::{AppTree, IconDocument, NodeId, NodeKind};
use serde_json::Value;
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{
    Document, Element, Event, EventTarget, HtmlElement, HtmlInputElement, KeyboardEvent, Node,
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

pub(crate) struct Projection {
    owner: Rc<RefCell<AppTree>>,
    id: NodeId,
    root: Element,
    input: HtmlInputElement,
    popup: HtmlElement,
    list: HtmlElement,
    empty: HtmlElement,
    status: Element,
    // What a run of the view can replace. Cloned out, never held borrowed: a
    // DOM write can blur and come back here.
    parts: RefCell<Parts>,
    // What the toggle would have done when the pointer went down on it.
    pressed_action: RefCell<Option<Option<String>>>,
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
    // A scroll or a resize moves the panel with its anchor.
    follow_listeners: RefCell<Vec<AttachedListener>>,
    pending_presses: RefCell<Vec<PendingPress>>,
}

/// The elements drawn from the options and the appearance, with the listeners
/// that go when they are replaced.
#[derive(Clone, Default)]
struct Parts {
    form: Option<Form>,
    rows: Rc<Rows>,
    chips: Rc<Chips>,
    toggle: Option<Rc<Toggle>>,
}

#[derive(Clone, PartialEq)]
struct Form {
    nova: bool,
    popup: bool,
    multiple: bool,
    icon: Option<IconDocument>,
}

/// Label, group, description and whether it is disabled.
type Item = (String, Option<String>, Option<String>, bool);

#[derive(Default)]
struct Rows {
    items: Vec<Item>,
    options: Vec<HtmlElement>,
    groups: Vec<(HtmlElement, Vec<usize>)>,
    _listeners: Vec<AttachedListener>,
}

#[derive(Default)]
struct Chips {
    items: Vec<String>,
    chips: Vec<HtmlElement>,
    _listeners: Vec<AttachedListener>,
}

struct Toggle {
    button: HtmlElement,
    popup: bool,
    _listeners: [AttachedListener; 2],
}

impl Composing {
    /// A state other than the one left here was written by the program. A
    /// cancel keeps it.
    fn take_written(&mut self, current: &Value) {
        if let Self::Open {
            before,
            keep_query,
            ours,
            ..
        } = self
        {
            if current != ours {
                *before = current.clone();
                *keep_query = false;
                *ours = current.clone();
            }
        }
    }
}

impl Projection {
    fn toggle(&self) -> Option<HtmlElement> {
        let parts = self.parts.borrow();
        parts.toggle.as_ref().map(|toggle| toggle.button.clone())
    }

    // Host capture can synchronously dispatch another press of the same kind.
    // Only the matching event may consume its routes and timer.
    fn finish_press(&self, event: &Event) {
        self.pending_presses
            .borrow_mut()
            .retain(|press| press.event != *event);
    }

    fn sync(&self, snapshot: &Snapshot) -> Result<(), JsValue> {
        if let Some(active) = self.project(snapshot)? {
            self.reveal(&active);
        }
        Ok(())
    }

    /// Show the state, and return the highlighted option without scrolling.
    fn project(&self, snapshot: &Snapshot) -> Result<Option<HtmlElement>, JsValue> {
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
        let parts = self.parts.borrow().clone();
        if let Some(Toggle { button: toggle, .. }) = parts.toggle.as_deref() {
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
        for (index, chip) in parts.chips.chips.iter().enumerate() {
            chip.set_hidden(!snapshot.is_value(index));
        }
        for (group, indices) in &parts.rows.groups {
            group.set_hidden(!indices.iter().any(|&index| model.is_item_visible(index)));
        }
        let mut any_visible = false;
        let mut active = None;
        for (index, option) in parts.rows.options.iter().enumerate() {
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
        } else {
            self.input.remove_attribute("aria-activedescendant")?;
        }
        if open {
            self.place()?;
        }
        Ok(active.cloned())
    }

    fn follow(self: &Rc<Self>, document: &Document) -> Result<(), JsValue> {
        let Some(window) = document.default_view() else {
            return Ok(());
        };
        let targets: [(&EventTarget, &'static str); 2] =
            [(document, "scroll"), (&window, "resize")];
        for (target, name) in targets {
            let projection = Rc::downgrade(self);
            let listener = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
                let Some(this) = projection.upgrade() else {
                    return;
                };
                let inside = event
                    .target()
                    .and_then(|target| target.dyn_into::<Node>().ok())
                    .is_some_and(|node| this.popup.contains(Some(&node)));
                if inside || this.popup.hidden() {
                    return;
                }
                if let Err(error) = this.place() {
                    web_sys::console::error_1(&error);
                }
            });
            self.follow_listeners
                .borrow_mut()
                .push(AttachedListener::capture(target, name, listener)?);
        }
        Ok(())
    }

    /// Stand the open panel where the reference puts it.
    fn place(&self) -> Result<(), JsValue> {
        let window = self
            .popup
            .owner_document()
            .and_then(|document| document.default_view());
        let Some(window) = window.filter(|_| self.popup.is_connected()) else {
            return Ok(());
        };
        let has = |name| self.root.has_attribute(name);
        let nova = has("data-combobox-nova");
        let multiple = has("data-combobox-multiple");
        // The input, or the whole field where the input is not in it alone.
        let anchor: Element = if multiple || has("data-combobox-button") {
            self.root
                .query_selector(":scope > .combobox-field")?
                .unwrap_or_else(|| self.root.clone())
        } else {
            self.input.clone().into()
        };
        let (popup, list) = (self.popup.style(), self.list.style());
        // Measure without the last limit; keep the reader's place in the list.
        let scroll = self.list.scroll_top();
        list.remove_property("max-height")?;
        let anchor = anchor.get_bounding_client_rect();
        let width = anchor.width() as f32 + if nova && !multiple { 28.0 } else { 0.0 };
        for (name, value) in [
            ("box-sizing", "border-box"),
            ("right", "auto"),
            ("left", "0px"),
            ("top", "0px"),
            ("inline-size", &format!("{width}px")),
        ] {
            popup.set_property(name, value)?;
        }
        // At zero, its box says where its offsets count from.
        let origin = self.popup.get_bounding_client_rect();
        let rows = self.list.get_bounding_client_rect().height() as f32;
        let fixed = origin.height() as f32 - rows;
        let rtl = window
            .get_computed_style(&self.root)?
            .map(|style| style.get_property_value("direction"))
            .transpose()?
            .is_some_and(|direction| direction == "rtl");
        let inner = |size: Result<JsValue, JsValue>| size.map(|v| v.as_f64().unwrap_or(0.0) as f32);
        let placed = combobox::Panel {
            anchor: Rect::new(
                Point::new(anchor.x() as f32, anchor.y() as f32),
                Size::new(anchor.width() as f32, anchor.height() as f32),
            ),
            gap: if nova { 6.0 } else { 4.0 },
            width,
            fixed,
            list: rows,
            reserve: if nova { 36.0 } else { fixed },
            rtl,
        }
        .place(Rect::new(
            Point::ZERO,
            Size::new(inner(window.inner_width())?, inner(window.inner_height())?),
        ));
        list.set_property("max-height", &format!("{}px", placed.size.height - fixed))?;
        popup.set_property(
            "left",
            &format!("{}px", placed.origin.x - origin.x() as f32),
        )?;
        popup.set_property("top", &format!("{}px", placed.origin.y - origin.y() as f32))?;
        self.list.set_scroll_top(scroll);
        Ok(())
    }

    /// The place of the highlighted option among the shown ones.
    fn highlight_place(&self) -> Option<usize> {
        let id = self.input.get_attribute("aria-activedescendant")?;
        let rows = self.parts.borrow().rows.clone();
        let mut shown = rows.options.iter().filter(|option| !option.hidden());
        shown.position(|option| option.id() == id)
    }

    /// How far the list must scroll to show all of `option`.
    fn distance(&self, option: &HtmlElement) -> f64 {
        let list = self.list.get_bounding_client_rect();
        let row = option.get_bounding_client_rect();
        if row.top() < list.top() {
            (row.top() - list.top()).floor()
        } else {
            (row.bottom() - list.bottom()).ceil().max(0.0)
        }
    }

    /// Whether the list shows all of the highlighted option.
    fn shows_highlight(&self) -> bool {
        let id = self.input.get_attribute("aria-activedescendant");
        let rows = self.parts.borrow().rows.clone();
        (rows.options.iter())
            .find(|option| id.as_ref() == Some(&option.id()))
            .is_some_and(|option| self.distance(option) == 0.0)
    }

    fn reveal(&self, option: &HtmlElement) {
        let delta = self.distance(option);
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
            // A composition can outlast the list of a hidden owner.
            if matches!(interaction, Interaction::Filter(_)) && self.is_hidden(&tree) {
                return None;
            }
            let current = state(props(&tree, self.id)?);
            let (snapshot, action) = combobox::interact(&mut tree, self.id, interaction)?;
            let after = state(props(&tree, self.id)?);
            let mut composing = self.composing.borrow_mut();
            composing.take_written(&current);
            if let Composing::Open { before, ours, .. } = &mut *composing {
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
                    if let Some(button) = self.toggle() {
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

    /// Responsive classes follow the window of the document that holds the
    /// Combobox, which may be a frame.
    pub(crate) fn is_hidden(&self, tree: &AppTree) -> bool {
        let window = self
            .root
            .owner_document()
            .and_then(|document| document.default_view());
        tree.is_hidden_at_viewport(self.id, super::viewport_width_px(window.as_ref()))
    }

    /// Before a run of the view: keep what the program has written apart from
    /// what the run changes.
    pub(crate) fn before_run(&self, tree: &AppTree) {
        if let Some(props) = props(tree, self.id) {
            self.composing.borrow_mut().take_written(&state(props));
        }
    }

    /// After a run of the view, whose options were `old`: the state that a
    /// cancel gives back follows the run. Choices move with their options, and
    /// a value that the view decided, or a list that it closed, stays so.
    pub(crate) fn follow_run(&self, old: &combobox::Options, tree: &AppTree) {
        let mut composing = self.composing.borrow_mut();
        let Composing::Open { before, ours, .. } = &mut *composing else {
            return;
        };
        let (Some(props), Some(new)) = (props(tree, self.id), combobox::options(tree, self.id))
        else {
            return;
        };
        let current = state(props);
        combobox::follow_saved_choices(before, old, &new);
        combobox::follow_saved_choices(ours, old, &new);
        for key in ["value", "values"] {
            if current[key] != ours[key] {
                before[key] = current[key].clone();
            }
        }
        // A list dismissed earlier must not return to a disabled or hidden one.
        if props["disabled"] == true || self.is_hidden(tree) {
            before["open"] = false.into();
        }
        *ours = current;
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
        if self.input.disabled() || self.is_composing() {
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
            // A disabled or hidden owner takes no query: show its value.
            let shut = self.owner.try_borrow().ok().and_then(|tree| {
                (self.input.disabled() || self.is_hidden(&tree))
                    .then(|| Snapshot::from_props(props(&tree, self.id)?))?
            });
            if let Some(snapshot) = shut {
                if let Err(error) = self.sync(&snapshot) {
                    web_sys::console::error_1(&error);
                }
                *self.composing.borrow_mut() = Composing::Ended(self.input.value());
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

    fn blurred(&self, next: Option<&web_sys::Node>) {
        // Browsers may send no `compositionend` to a field losing focus.
        self.end_composition();
        self.left(next);
        // Closing rewrote the input, so what the browser may still send for
        // the composition is no new query.
        if let Composing::Ended(text) = &mut *self.composing.borrow_mut() {
            *text = self.input.value();
        }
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
        if self.input.disabled() || event.is_composing() || event.key_code() == 229 {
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
                    if let Some(button) = self.toggle() {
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
                    this.follow_listeners.borrow_mut().clear();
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

    fn part_listener(
        self: &Rc<Self>,
        target: &EventTarget,
        name: &'static str,
        handler: impl Fn(&Self, Event) + 'static,
    ) -> Result<AttachedListener, JsValue> {
        // The input's listeners keep the projection alive, not these.
        let projection = Rc::downgrade(self);
        let listener = Closure::<dyn Fn(Event)>::new(move |event| {
            if let Some(this) = projection.upgrade() {
                handler(&this, event);
            }
        });
        AttachedListener::attach(target, name, false, listener)
    }

    pub(crate) fn root(&self) -> &Element {
        &self.root
    }

    /// Show what the tree has after a run of the view. The input stays.
    pub(crate) fn update(
        self: &Rc<Self>,
        document: &Document,
        snapshot: &Snapshot,
        class: &str,
    ) -> Result<(), JsValue> {
        // Where the user scrolled the list to. It stays there, unless the
        // highlight moves to another place or was in view and no longer is.
        // Read before anything changes: a new class can change the rows' height.
        let (scroll, place) = (self.list.scroll_top(), self.highlight_place());
        let shown = self.shows_highlight();
        let appearance = &snapshot.appearance;
        self.root.set_class_name(&format!("combobox {class}"));
        for (name, on) in [
            ("data-combobox-nova", appearance.nova),
            ("data-combobox-button", appearance.popup),
            ("data-combobox-multiple", appearance.multiple),
        ] {
            self.root.toggle_attribute_with_force(name, on)?;
        }
        self.input.set_placeholder(&snapshot.placeholder);
        self.input.set_disabled(snapshot.disabled);
        self.input.set_attribute("aria-label", &snapshot.label)?;
        if appearance.invalid {
            self.input.set_attribute("aria-invalid", "true")?;
        } else {
            self.input.remove_attribute("aria-invalid")?;
        }
        let focused = self.input.matches(":focus")?;
        let rows = self.parts.borrow().rows.clone();
        self.draw(document, snapshot)?;
        // A move without `Element.moveBefore` loses the focus, and the list
        // closes as for any other loss. A browser may send no `blur` for it.
        if focused && !self.input.matches(":focus")? {
            self.blurred(None);
        }
        // A blur on the way may have changed the tree.
        let current = self.owner.try_borrow().ok().and_then(|tree| {
            match tree.get(self.id).map(|node| &node.kind) {
                Some(NodeKind::Custom { props, .. }) => Snapshot::from_props(props),
                _ => None,
            }
        });
        let active = self.project(current.as_ref().unwrap_or(snapshot))?;
        // Rows that are drawn again start from the top. Rows that stay keep
        // their position, which may be a fraction of a pixel.
        if !Rc::ptr_eq(&rows, &self.parts.borrow().rows) {
            self.list.set_scroll_top(scroll);
        }
        if let Some(active) = active.filter(|_| shown || self.highlight_place() != place) {
            self.reveal(&active);
        }
        Ok(())
    }

    /// Build the parts that differ from those on the page. A replaced option or
    /// chip gets none of the clicks of a press that began on the old one.
    fn draw(self: &Rc<Self>, document: &Document, snapshot: &Snapshot) -> Result<(), JsValue> {
        let appearance = &snapshot.appearance;
        let old = self.parts.borrow().clone();
        let form = Form {
            nova: appearance.nova,
            popup: appearance.popup,
            multiple: appearance.multiple,
            icon: appearance.leading_icon.clone(),
        };
        self.list.set_attribute("aria-label", &snapshot.label)?;
        if appearance.multiple {
            self.list.set_attribute("aria-multiselectable", "true")?;
        } else {
            self.list.remove_attribute("aria-multiselectable")?;
        }

        let model = &snapshot.model;
        let items: Vec<Item> = (model.items().iter().enumerate())
            .map(|(index, item)| {
                (
                    item.label().to_owned(),
                    snapshot.group(index).map(str::to_owned),
                    snapshot.description(index).map(str::to_owned),
                    item.is_disabled(),
                )
            })
            .collect();
        // A press that began on a row of one selection mode is not one of the other.
        let same_mode = (old.form.as_ref()).is_some_and(|old| old.multiple == form.multiple);
        let rows = if same_mode && old.rows.items == items {
            old.rows.clone()
        } else {
            self.list.set_text_content(None);
            Rc::new(self.draw_rows(document, items)?)
        };

        let labels: Vec<String> = (model.items().iter())
            .filter(|_| appearance.nova && appearance.multiple)
            .map(|item| item.label().to_owned())
            .collect();
        // A chip removes by position, so other options make other chips.
        let chips = if old.rows.items == rows.items && old.chips.items == labels {
            old.chips.clone()
        } else {
            old.chips.chips.iter().for_each(|chip| chip.remove());
            Rc::new(self.draw_chips(document, labels)?)
        };

        // The button stays, so it keeps its focus. A click whose meaning
        // changed during the press is ignored where it is handled.
        let wanted = appearance.nova && !appearance.multiple;
        let kept =
            (old.toggle.as_ref()).filter(|toggle| wanted && toggle.popup == appearance.popup);
        let toggle = match kept {
            Some(toggle) => Some(toggle.clone()),
            None => {
                if let Some(toggle) = &old.toggle {
                    toggle.button.remove();
                }
                wanted
                    .then(|| self.draw_toggle(document, appearance.popup))
                    .transpose()?
                    .map(Rc::new)
            }
        };
        if let Some(toggle) = &toggle {
            toggle
                .button
                .toggle_attribute_with_force("disabled", snapshot.disabled)?;
        }

        let parts = Parts {
            form: Some(form),
            rows,
            chips,
            toggle,
        };
        self.parts.replace(parts.clone());
        self.arrange(document, &old, &parts)
    }

    /// Put the parts around the input, moving it only when its container
    /// changes with the appearance.
    fn arrange(&self, document: &Document, old: &Parts, parts: &Parts) -> Result<(), JsValue> {
        let Some(form) = &parts.form else {
            return Ok(());
        };
        let prior = self.root.query_selector(":scope > .combobox-field")?;
        let field = match (&prior, form.nova) {
            (Some(field), true) => Some(field.clone()),
            (None, true) => {
                let field = document.create_element("div")?;
                field.set_class_name("combobox-field");
                self.root
                    .insert_before(&field, self.root.first_child().as_ref())?;
                Some(field)
            }
            (_, false) => None,
        };
        if let Some(field) = &field {
            let mut icon = field.query_selector(":scope > .combobox-leading-icon")?;
            if old.form.as_ref().map(|old| &old.icon) != Some(&form.icon) {
                if let Some(old_icon) = icon.take() {
                    old_icon.remove();
                }
                if let Some(document_icon) = &form.icon {
                    let drawn = super::icon::build_svg(document, 16, document_icon.document())?;
                    drawn.set_attribute("class", "combobox-leading-icon")?;
                    icon = Some(drawn);
                }
            }
            let mut children: Vec<Element> = icon.into_iter().collect();
            children.extend(parts.chips.chips.iter().map(|chip| chip.clone().into()));
            if !form.popup {
                children.push(self.input.clone().into());
            }
            if let Some(toggle) = &parts.toggle {
                children.push(toggle.button.clone().into());
            }
            place(field, &children)?;
        }
        if form.popup {
            place(&self.popup, &[self.input.clone().into()])?;
        } else if !form.nova {
            place(&self.root, &[self.input.clone().into()])?;
        }
        if let Some(prior) = prior.filter(|_| !form.nova) {
            prior.remove();
        }
        Ok(())
    }

    fn draw_toggle(self: &Rc<Self>, document: &Document, popup: bool) -> Result<Toggle, JsValue> {
        let button: HtmlElement = document.create_element("button")?.dyn_into()?;
        button.set_class_name("combobox-toggle");
        button.set_attribute("type", "button")?;
        button.set_attribute("aria-haspopup", "listbox")?;
        button.set_attribute("aria-controls", &self.list.id())?;
        if popup {
            let value = document.create_element("span")?;
            button.append_child(&value)?;
        }
        let glyph = document.create_element("span")?;
        glyph.set_class_name("combobox-toggle-icon");
        glyph.set_attribute("aria-hidden", "true")?;
        button.append_child(&glyph)?;
        let press = self.part_listener(&button, "mousedown", |this, event| {
            event.prevent_default();
            let action = this
                .toggle()
                .and_then(|button| button.get_attribute("data-action"));
            this.pressed_action.replace(Some(action));
        })?;
        let click = self.part_listener(&button, "click", |this, event| {
            let button = this.toggle();
            let action = button
                .as_ref()
                .and_then(|button| button.get_attribute("data-action"));
            // A click from the keyboard counts no presses and began just now.
            let pointer = event
                .dyn_ref::<web_sys::MouseEvent>()
                .is_some_and(|event| event.detail() > 0);
            let pressed = this.pressed_action.take();
            if pointer && pressed.is_some_and(|pressed| pressed != action) {
                return;
            }
            if action.as_deref() == Some("clear") {
                this.interact(Interaction::Clear);
                let _ = this.input.focus();
            } else if this.is_open() {
                this.interact(Interaction::Dismiss);
                if let Some(button) = &button {
                    let _ = button.focus();
                }
            } else {
                this.interact(Interaction::Open);
                let _ = this.input.focus();
            }
        })?;
        Ok(Toggle {
            button,
            popup,
            _listeners: [press, click],
        })
    }

    fn draw_chips(
        self: &Rc<Self>,
        document: &Document,
        items: Vec<String>,
    ) -> Result<Chips, JsValue> {
        let mut chips = Vec::new();
        let mut listeners = Vec::new();
        for (index, label) in items.iter().enumerate() {
            let chip: HtmlElement = document.create_element("span")?.dyn_into()?;
            chip.set_class_name("combobox-chip");
            chip.set_text_content(Some(label));
            let remove: HtmlElement = document.create_element("button")?.dyn_into()?;
            remove.set_attribute("type", "button")?;
            remove.set_attribute("aria-label", &format!("Remove {label}"))?;
            remove.set_text_content(Some("×"));
            chip.append_child(&remove)?;
            listeners.push(
                self.part_listener(&remove, "mousedown", |_, event| event.prevent_default())?,
            );
            listeners.push(self.part_listener(&remove, "click", move |this, _| {
                this.interact(Interaction::Remove(index));
                let _ = this.input.focus();
            })?);
            chips.push(chip);
        }
        Ok(Chips {
            items,
            chips,
            _listeners: listeners,
        })
    }

    /// Append the options to the empty list.
    fn draw_rows(self: &Rc<Self>, document: &Document, items: Vec<Item>) -> Result<Rows, JsValue> {
        let list_id = self.list.id();
        let mut options = Vec::new();
        let mut listeners = Vec::new();
        let mut groups: Vec<(HtmlElement, Vec<usize>)> = Vec::new();
        let mut last_group = None;
        for (index, (label, group, description, disabled)) in items.iter().enumerate() {
            let option: HtmlElement = document.create_element("div")?.dyn_into()?;
            option.set_class_name("combobox-option");
            option.set_id(&format!("{list_id}-{index}"));
            option.set_attribute("role", "option")?;
            if *disabled {
                option.set_attribute("aria-disabled", "true")?;
            }
            let group = group.as_deref();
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
                    self.list.append_child(&section)?;
                    groups.push((section, Vec::new()));
                }
            }
            option.set_text_content(Some(label));
            if let Some(description) = description {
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
                self.list.append_child(&option)?;
            }
            if !disabled {
                listeners.push(self.part_listener(&option, "click", move |this, _| {
                    this.interact(Interaction::Choose(index));
                })?);
            }
            options.push(option);
        }
        Ok(Rows {
            items,
            options,
            groups,
            _listeners: listeners,
        })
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

/// Append or insert the children that `parent` does not have yet, in order.
/// Those it has are not moved, so a focused one keeps its focus. One that comes
/// from another place moves with `Element.moveBefore` where the browser has it,
/// which keeps focus too.
fn place(parent: &Element, children: &[Element]) -> Result<(), JsValue> {
    let mut previous: Option<Node> = None;
    for child in children {
        if child.parent_element().as_ref() != Some(parent) {
            let next = match &previous {
                Some(previous) => previous.next_sibling(),
                None => parent.first_child(),
            };
            let mover = js_sys::Reflect::get(parent, &JsValue::from_str("moveBefore"))?;
            match mover.dyn_ref::<js_sys::Function>() {
                Some(mover) if child.is_connected() && parent.is_connected() => {
                    let next = next.as_ref().map_or(JsValue::NULL, |next| next.into());
                    mover.call2(parent, child, &next)?;
                }
                _ => {
                    parent.insert_before(child, next.as_ref())?;
                }
            }
        }
        previous = Some(child.clone().into());
    }
    Ok(())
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
    let popup: HtmlElement = document.create_element("div")?.dyn_into()?;
    popup.set_class_name("combobox-popup");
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

    let projection = Rc::new(Projection {
        owner: Rc::clone(owner),
        id,
        root: root.clone(),
        input,
        popup,
        list,
        empty,
        status,
        parts: RefCell::default(),
        pressed_action: RefCell::default(),
        was_connected: Cell::new(false),
        keep_query_until_blur: Cell::new(false),
        composing: RefCell::default(),
        native: Rc::new(NativeTextField::new(document)?),
        ending: Cell::new(false),
        dismissal: PopupOwner::new(document)?,
        outside_listener: Cell::new(None),
        follow_listeners: RefCell::default(),
        pending_presses: RefCell::new(Vec::new()),
    });
    projection.draw(document, &snapshot)?;
    projection.sync(&snapshot)?;
    let composer: Rc<dyn Composer> = projection.clone();
    crate::live_update::record_composer(owner, id, &composer);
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
        let next = event
            .dyn_ref::<web_sys::FocusEvent>()
            .and_then(web_sys::FocusEvent::related_target)
            .and_then(|target| target.dyn_into::<web_sys::Node>().ok());
        this.blurred(next.as_ref());
    })?;
    // Keep input focus through a mouse selection. The option remains outside
    // the tab order, including when a screen reader activates it by click.
    projection.listen(&projection.popup, "mousedown", |_, event| {
        event.prevent_default()
    })?;
    projection.listen_outside(document)?;
    projection.follow(document)?;
    crate::live_update::record_combobox(owner, id, &projection);
    Ok(root)
}
