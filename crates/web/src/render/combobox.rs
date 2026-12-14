use std::cell::{Cell, RefCell};
use std::rc::Rc;

use mikui_core::components::combobox::{self, Interaction, Snapshot};
use mikui_runtime::{AppTree, NodeId};
use serde_json::Value;
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{
    Document, Element, Event, EventTarget, HtmlElement, HtmlInputElement, KeyboardEvent, ShadowRoot,
};

use super::{
    add_self_detaching_capturing_document_listener, fire_action,
    windowed::{keep_event_listener, AttachedListener},
};

thread_local! {
    static NEXT_ID: Cell<u64> = const { Cell::new(0) };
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
}

impl Projection {
    fn sync(&self, snapshot: &Snapshot) -> Result<(), JsValue> {
        let model = &snapshot.model;
        let open = model.is_open();
        let value = if open {
            model.query()
        } else {
            model
                .value()
                .map_or("", |index| model.items()[index].label())
        };
        // Leave the native caret, selection and IME alone during input.
        if self.input.value() != value {
            self.input.set_value(value);
        }

        self.input
            .set_attribute("aria-expanded", if open { "true" } else { "false" })?;
        self.popup.set_hidden(!open);
        let mut any_visible = false;
        let mut active = None;
        for (index, option) in self.options.iter().enumerate() {
            let visible = model.is_item_visible(index);
            any_visible |= visible;
            option.set_hidden(!visible);
            let highlighted =
                open && visible && !model.is_item_disabled(index) && model.is_selected(index);
            // The open listbox follows focus. Only confirmation changes the value.
            let selected = if open {
                highlighted
            } else {
                model.is_value(index)
            };
            option.set_attribute("aria-selected", if selected { "true" } else { "false" })?;
            option.toggle_attribute_with_force("data-committed", model.is_value(index))?;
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
                self.input.select();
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
                self.input.select();
                return;
            }
            _ => return,
        };
        event.prevent_default();
        self.interact(interaction);
    }

    fn listen(
        self: &Rc<Self>,
        target: &EventTarget,
        name: &'static str,
        handler: impl Fn(&Self, Event) + 'static,
    ) -> Result<(), JsValue> {
        let projection = Rc::clone(self);
        let listener = Closure::<dyn Fn(Event)>::new(move |event| handler(&projection, event));
        target.add_event_listener_with_callback(name, listener.as_ref().unchecked_ref())?;
        keep_event_listener(target, name, listener);
        Ok(())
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
    root.set_class_name(&format!("combobox {class}"));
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
    root.append_child(&input)?;

    let popup: HtmlElement = document.create_element("div")?.dyn_into()?;
    popup.set_class_name("combobox-popup");
    let list: HtmlElement = document.create_element("div")?.dyn_into()?;
    list.set_class_name("combobox-list");
    list.set_id(&list_id);
    list.set_tab_index(-1);
    list.set_attribute("role", "listbox")?;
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
    for (index, item) in snapshot.model.items().iter().enumerate() {
        let option: HtmlElement = document.create_element("div")?.dyn_into()?;
        option.set_class_name("combobox-option");
        option.set_id(&format!("{list_id}-{index}"));
        option.set_attribute("role", "option")?;
        if item.is_disabled() {
            option.set_attribute("aria-disabled", "true")?;
        }
        option.set_text_content(Some(item.label()));
        list.append_child(&option)?;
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
    });
    projection.sync(&snapshot)?;
    if snapshot.disabled {
        return Ok(root);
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
    projection.listen(&projection.input, "blur", |this, _| {
        if this.is_open() {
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
    // A closed shadow tree exposes only its host at document capture. Follow
    // the path through each such boundary before the press reaches its target.
    // Resolve the roots at dispatch because render_tree returns a detached tree.
    let mut shadow_listeners = Vec::new();
    add_self_detaching_capturing_document_listener(
        document,
        "pointerdown",
        root.clone(),
        move |event: &Event| {
            shadow_listeners.clear();
            if !projection.is_open() {
                return;
            }
            let path = event.composed_path();
            let mut inside = projection.root.clone();
            while !path.includes(&inside, 0) {
                let Ok(shadow) = inside.get_root_node().dyn_into::<ShadowRoot>() else {
                    projection.interact(Interaction::Dismiss);
                    return;
                };
                let this = Rc::clone(&projection);
                let listener = Closure::<dyn Fn(Event)>::new(move |event: Event| {
                    if this.is_open() && !event.composed_path().includes(&inside, 0) {
                        this.interact(Interaction::Dismiss);
                    }
                });
                if let Ok(listener) = AttachedListener::capture(&shadow, "pointerdown", listener) {
                    shadow_listeners.push(listener);
                }
                inside = shadow.host();
            }
        },
    )?;
    Ok(root)
}
