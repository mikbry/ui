//! Owned default DOM projection. The browser owns sequential focus and links.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use mikui_core::headless::{
    NavigationItem, NavigationKey, NavigationLayout, NavigationLink, NavigationMenu,
    NavigationOutcome, NavigationTarget,
};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{
    Document, Event, EventTarget, FocusEvent, HtmlElement, KeyboardEvent, MouseEvent, Node,
    PointerEvent,
};

thread_local! {
    static NEXT_ID: Cell<u64> = const { Cell::new(0) };
}

type Listener = (EventTarget, &'static str, Closure<dyn Fn(Event)>);

struct Projection {
    document: Document,
    root: HtmlElement,
    model: RefCell<NavigationMenu>,
    items: Vec<HtmlElement>,
    panels: Vec<Option<(HtmlElement, Vec<HtmlElement>)>>,
}

impl Projection {
    fn contains(&self, node: Option<&EventTarget>) -> bool {
        node.and_then(|node| node.dyn_ref::<Node>())
            .is_some_and(|node| self.root.contains(Some(node)))
    }

    fn target(&self, node: &Node) -> Option<NavigationTarget> {
        self.items.iter().enumerate().find_map(|(group, item)| {
            if item.contains(Some(node)) {
                return Some(NavigationTarget::Item(group));
            }
            let (_, links) = self.panels.get(group)?.as_ref()?;
            let index = links.iter().position(|link| link.contains(Some(node)))?;
            Some(NavigationTarget::Link { group, index })
        })
    }

    fn event_target(&self, event: &Event) -> Option<NavigationTarget> {
        self.target(event.target()?.dyn_ref()?)
    }

    fn focused(&self) -> Option<NavigationTarget> {
        self.target(self.document.active_element()?.as_ref())
    }

    fn control(&self, target: NavigationTarget) -> Option<&HtmlElement> {
        match target {
            NavigationTarget::Item(index) => self.items.get(index),
            NavigationTarget::Link { group, index } => {
                self.panels.get(group)?.as_ref()?.1.get(index)
            }
        }
    }

    fn sync(&self, outcome: NavigationOutcome) -> Result<(), JsValue> {
        // Restore a trigger while its old panel is still visible. Focusing a
        // new panel link instead requires making the destination visible first.
        if let Some(target @ NavigationTarget::Item(_)) = outcome.focus {
            if let Some(control) = self.control(target) {
                control.focus()?;
            }
        }
        let (open, layout) = {
            let model = self.model.borrow();
            (model.open_group(), model.layout())
        };
        self.root.set_attribute(
            "data-orientation",
            match layout {
                NavigationLayout::Horizontal => "horizontal",
                NavigationLayout::Vertical => "vertical",
            },
        )?;
        for (index, panel) in self.panels.iter().enumerate() {
            if let Some((panel, _)) = panel {
                let expanded = open == Some(index);
                panel.set_hidden(!expanded);
                self.items[index]
                    .set_attribute("aria-expanded", if expanded { "true" } else { "false" })?;
            }
        }
        if let Some(target @ NavigationTarget::Link { .. }) = outcome.focus {
            if let Some(control) = self.control(target) {
                control.focus()?;
            }
        }
        Ok(())
    }

    fn dismiss(&self, restore_focus: bool) -> Result<(), JsValue> {
        let focused = restore_focus.then(|| self.focused()).flatten();
        let outcome = self.model.borrow_mut().dismiss(focused);
        self.sync(outcome)
    }
}

/// A navigation landmark that owns its elements and input listeners. Retain
/// the owner for the life of the mount. The built-in chrome uses the default
/// component stylesheet. Link URLs are supplied by the application and use
/// native anchor behavior, including modifier clicks and context menus.
pub struct WebNavigationMenu {
    projection: Rc<Projection>,
    listeners: Vec<Listener>,
}

impl WebNavigationMenu {
    /// Mount below `parent`. Below `48rem` groups expand inline and use
    /// vertical navigation. A document can host multiple independent menus.
    pub fn new(
        parent: &HtmlElement,
        label: &str,
        mut model: NavigationMenu,
    ) -> Result<Self, JsValue> {
        let document = parent
            .owner_document()
            .ok_or_else(|| JsValue::from_str("Navigation Menu requires a document"))?;
        let media = document
            .default_view()
            .ok_or_else(|| JsValue::from_str("Navigation Menu requires a window"))?
            .match_media("(max-width: 47.999rem)")?
            .ok_or_else(|| JsValue::from_str("Navigation Menu requires matchMedia"))?;
        model.dismiss(None);
        model.set_layout(layout(media.matches()));
        let root = element(&document, "nav", "mikui-navigation-menu")?;
        root.set_attribute("aria-label", label)?;
        let list = element(&document, "ul", "mikui-navigation-list")?;
        root.append_child(&list)?;
        let mut items = Vec::new();
        let mut panels = Vec::new();
        for entry in model.items() {
            let item = element(&document, "li", "mikui-navigation-item")?;
            list.append_child(&item)?;
            match entry {
                NavigationItem::Link(link) => {
                    let anchor = anchor(&document, link)?;
                    item.append_child(&anchor)?;
                    items.push(anchor);
                    panels.push(None);
                }
                NavigationItem::Group { label, links } => {
                    let button = element(&document, "button", "mikui-navigation-control")?;
                    button.set_attribute("type", "button")?;
                    button.set_text_content(Some(label));
                    let indicator = element(&document, "span", "mikui-navigation-chevron")?;
                    indicator.set_attribute("aria-hidden", "true")?;
                    button.append_child(&indicator)?;
                    let (trigger_id, panel_id) = panel_ids(&document);
                    button.set_id(&trigger_id);
                    button.set_attribute("aria-controls", &panel_id)?;
                    if links.is_empty() {
                        button.set_attribute("disabled", "")?;
                    }
                    item.append_child(&button)?;

                    let panel = element(&document, "ul", "mikui-navigation-panel")?;
                    panel.set_id(&panel_id);
                    panel.set_attribute("aria-labelledby", &trigger_id)?;
                    item.append_child(&panel)?;
                    let mut controls = Vec::new();
                    for link in links {
                        let row = document.create_element("li")?;
                        let anchor = anchor(&document, link)?;
                        row.append_child(&anchor)?;
                        panel.append_child(&row)?;
                        controls.push(anchor);
                    }
                    items.push(button);
                    panels.push(Some((panel, controls)));
                }
            }
        }
        let projection = Rc::new(Projection {
            document,
            root,
            model: RefCell::new(model),
            items,
            panels,
        });
        let mut owner = Self {
            projection,
            listeners: Vec::new(),
        };
        owner.projection.sync(NavigationOutcome::default())?;

        let root: EventTarget = owner.projection.root.clone().into();
        owner.listen(&root, "keydown", |p, event| {
            let Some(key) = event.dyn_ref::<KeyboardEvent>() else {
                return Ok(());
            };
            if event.default_prevented()
                || key.alt_key()
                || key.ctrl_key()
                || key.meta_key()
                || key.shift_key()
                || key.is_composing()
            {
                return Ok(());
            }
            let Some(target) = p.event_target(event) else {
                return Ok(());
            };
            let Some(input) = navigation_key(&key.key()) else {
                return Ok(());
            };
            let outcome = p
                .model
                .borrow_mut()
                .key(target, input, p.root.matches(":dir(rtl)")?);
            if outcome.handled {
                event.prevent_default();
                if input == NavigationKey::Escape {
                    event.stop_propagation();
                }
                p.sync(outcome)?;
            }
            Ok(())
        })?;
        owner.listen(&root, "click", |p, event| {
            if event.default_prevented()
                || event.dyn_ref::<MouseEvent>().is_some_and(|click| {
                    click.button() != 0
                        || click.alt_key()
                        || click.ctrl_key()
                        || click.meta_key()
                        || click.shift_key()
                })
            {
                return Ok(());
            }
            let Some(target) = p.event_target(event) else {
                return Ok(());
            };
            let outcome = p.model.borrow_mut().press(target);
            if !outcome.handled {
                event.prevent_default();
            }
            p.sync(outcome)
        })?;
        owner.listen(&root, "pointerover", |p, event| {
            if let Some(pointer) = event.dyn_ref::<PointerEvent>() {
                if pointer.pointer_type() == "mouse" {
                    if let Some(target @ NavigationTarget::Item(index)) = p.event_target(event) {
                        let previous = pointer
                            .related_target()
                            .and_then(|node| p.target(node.dyn_ref()?));
                        if previous != Some(target) {
                            p.model.borrow_mut().hover(index, p.focused());
                            p.sync(NavigationOutcome::default())?;
                        }
                    }
                }
            }
            Ok(())
        })?;
        owner.listen(&root, "pointerleave", |p, event| {
            if is_mouse(event) {
                p.model.borrow_mut().pointer_left();
                p.sync(NavigationOutcome::default())?;
            }
            Ok(())
        })?;
        owner.listen(&root, "focusin", |p, event| {
            let target = p.event_target(event);
            // Mouse focus precedes click. Collapsing an inline panel here
            // would move the pressed control out from under the pointer.
            if let Some(NavigationTarget::Item(index)) = target {
                if p.model.borrow().layout() == NavigationLayout::Vertical
                    && p.items[index].matches(":active")?
                {
                    return Ok(());
                }
            }
            p.model.borrow_mut().focus_changed(target);
            p.sync(NavigationOutcome::default())
        })?;
        owner.listen(&root, "focusout", |p, event| {
            if let Some(event) = event.dyn_ref::<FocusEvent>() {
                if !p.contains(event.related_target().as_ref()) {
                    p.dismiss(false)?;
                }
            }
            Ok(())
        })?;
        let document = owner.projection.document.clone().into();
        owner.listen(&document, "pointerdown", |p, event| {
            if !p.contains(event.target().as_ref()) && p.model.borrow().open_group().is_some() {
                p.dismiss(true)?;
            }
            Ok(())
        })?;
        owner.listen(&document, "keydown", |p, event| {
            if let Some(key) = event.dyn_ref::<KeyboardEvent>() {
                if !event.default_prevented()
                    && key.key() == "Escape"
                    && !(key.alt_key()
                        || key.ctrl_key()
                        || key.meta_key()
                        || key.shift_key()
                        || key.is_composing())
                    && !p.contains(event.target().as_ref())
                    && p.model.borrow().open_group().is_some()
                {
                    p.dismiss(false)?;
                }
            }
            Ok(())
        })?;
        owner.listen(&media.clone().into(), "change", move |p, _| {
            p.model.borrow_mut().set_layout(layout(media.matches()));
            p.sync(NavigationOutcome::default())
        })?;

        parent.append_child(owner.element())?;
        Ok(owner)
    }

    pub fn element(&self) -> &HtmlElement {
        &self.projection.root
    }

    pub fn open_group(&self) -> Option<usize> {
        self.projection.model.borrow().open_group()
    }

    fn listen(
        &mut self,
        target: &EventTarget,
        kind: &'static str,
        handler: impl Fn(&Projection, &Event) -> Result<(), JsValue> + 'static,
    ) -> Result<(), JsValue> {
        let p = Rc::clone(&self.projection);
        let closure = Closure::<dyn Fn(Event)>::new(move |event| {
            if p.root.is_connected() {
                if let Err(error) = handler(&p, &event) {
                    web_sys::console::error_1(&error);
                }
            }
        });
        target.add_event_listener_with_callback(kind, closure.as_ref().unchecked_ref())?;
        self.listeners.push((target.clone(), kind, closure));
        Ok(())
    }
}

impl Drop for WebNavigationMenu {
    fn drop(&mut self) {
        for (target, kind, closure) in self.listeners.drain(..) {
            let _ =
                target.remove_event_listener_with_callback(kind, closure.as_ref().unchecked_ref());
        }
        self.projection.root.remove();
    }
}

fn navigation_key(key: &str) -> Option<NavigationKey> {
    Some(match key {
        "ArrowLeft" => NavigationKey::Left,
        "ArrowRight" => NavigationKey::Right,
        "ArrowUp" => NavigationKey::Up,
        "ArrowDown" => NavigationKey::Down,
        "Home" => NavigationKey::Home,
        "End" => NavigationKey::End,
        "Escape" => NavigationKey::Escape,
        _ => return None,
    })
}

fn layout(compact: bool) -> NavigationLayout {
    if compact {
        NavigationLayout::Vertical
    } else {
        NavigationLayout::Horizontal
    }
}

fn is_mouse(event: &Event) -> bool {
    event
        .dyn_ref::<PointerEvent>()
        .is_some_and(|event| event.pointer_type() == "mouse")
}

fn element(document: &Document, tag: &str, class: &str) -> Result<HtmlElement, JsValue> {
    let element: HtmlElement = document.create_element(tag)?.dyn_into()?;
    element.set_class_name(class);
    Ok(element)
}

fn anchor(document: &Document, link: &NavigationLink) -> Result<HtmlElement, JsValue> {
    let anchor = element(document, "a", "mikui-navigation-control")?;
    anchor.set_attribute("href", &link.href)?;
    anchor.set_text_content(Some(&link.label));
    if link.current {
        anchor.set_attribute("aria-current", "page")?;
    }
    Ok(anchor)
}

fn panel_ids(document: &Document) -> (String, String) {
    NEXT_ID.with(|next| loop {
        let serial = next.get() + 1;
        next.set(serial);
        let trigger = format!("mikui-navigation-trigger-{serial}");
        let panel = format!("mikui-navigation-panel-{serial}");
        if document.get_element_by_id(&trigger).is_none()
            && document.get_element_by_id(&panel).is_none()
        {
            return (trigger, panel);
        }
    })
}
