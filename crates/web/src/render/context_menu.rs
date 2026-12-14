//! The existing sibling View floats in viewport coordinates. Keeping the
//! original elements preserves aria-controls and the mount's listener lifetime.
use super::{fire_action, set_content_display, windowed};
use crate::{dialog::claim_popup_backdrop, utils::event_path};
use mikui_core::{
    components::{alert_dialog, context_menu as menu},
    geometry::{Point, Size},
};
use mikui_runtime::{AppTree, NodeId};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Document, Event, HtmlButtonElement, HtmlElement, KeyboardEvent, MouseEvent};

thread_local! { static NEXT_ID: Cell<u64> = const { Cell::new(0) }; }

#[derive(Clone)]
struct Popup {
    trigger: HtmlButtonElement,
    id: NodeId,
    owner: Rc<RefCell<AppTree>>,
    anchor: Rc<Cell<Option<Point>>>,
}

impl Popup {
    // Bind document events to this trigger's render scope, including when
    // just the menu subtree is disposed while the surrounding app stays live.
    fn listen(
        &self,
        document: &Document,
        name: &'static str,
        capture: bool,
        handler: impl Fn(&Self, &Event) + 'static,
    ) -> Result<(), JsValue> {
        let menu = self.clone();
        let listener = Closure::<dyn Fn(Event)>::new(move |event: Event| {
            if menu.trigger.is_connected() && menu.open() {
                handler(&menu, &event);
            }
        });
        windowed::listen_for_element(&self.trigger, document, name, capture, listener)
    }

    fn content(&self) -> Option<HtmlElement> {
        self.trigger.next_element_sibling()?.dyn_into().ok()
    }

    fn open(&self) -> bool {
        menu::is_context_menu_open(&self.owner.borrow(), self.id)
    }

    fn inside(&self, event: &Event) -> bool {
        self.content()
            .is_some_and(|el| event_path(event).any(|node| node.is_same_node(Some(&el))))
    }

    fn item(&self, event: &Event) -> Option<NodeId> {
        let target = event_path(event).next()?;
        let rows = self.content()?.children();
        let tree = self.owner.borrow();
        let items = menu::item_ids(&tree, self.id);
        let index = (0..rows.length())
            .find(|&i| rows.item(i).is_some_and(|row| row.contains(Some(&target))))?;
        let item = *items.get(index as usize)?;
        // A callback may replace a row, reusing its slot but not its generation.
        let row = rows.item(index)?;
        let identity = format!("{}-{}", item.index(), item.generation());
        (row.get_attribute("data-command").as_deref() == Some(identity.as_str())
            && !row.has_attribute("disabled"))
        .then_some(item)
    }

    fn show(&self, point: Option<Point>) -> bool {
        let Some(content) = self.content() else {
            return false;
        };
        // A host can move focus programmatically behind an AlertDialog.
        // Its contextmenu capture alone cannot stop a keyboard invocation.
        if !self.trigger.is_connected()
            || self.trigger.disabled()
            || !alert_dialog::open_trigger_ids(&self.owner.borrow()).is_empty()
        {
            return false;
        }
        if self.open() {
            self.close(false);
        }
        if !menu::open_floating(&mut self.owner.borrow_mut(), self.id, point.is_some()) {
            return false;
        }
        let _ = self.trigger.set_attribute("aria-expanded", "true");
        set_content_display(&content, true);
        content.set_tab_index(-1);
        self.anchor.set(point);
        let style = content.style();
        for (name, value) in [
            ("position", "fixed"),
            ("display", "grid"),
            ("z-index", "50"),
            ("margin", "0"),
            ("box-sizing", "border-box"),
            ("width", "max-content"),
            ("min-width", "min(8rem, 100vw)"),
            ("max-width", "100vw"),
            ("max-height", "100vh"),
            ("overflow", "auto"),
            ("left", "0"),
            ("top", "0"),
        ] {
            let _ = style.set_property(name, value);
        }
        self.place(&content);
        self.focus();
        true
    }

    fn place(&self, content: &HtmlElement) {
        let style = content.style();
        let anchor = self.anchor.get().unwrap_or_else(|| {
            let rect = self.trigger.get_bounding_client_rect();
            Point::new(rect.left() as f32, rect.bottom() as f32)
        });
        if let Some(root) = content.owner_document().and_then(|d| d.document_element()) {
            let bounds = content.get_bounding_client_rect();
            let rect = menu::popup_rect(
                anchor,
                Size::new(bounds.width() as f32, bounds.height() as f32),
                Size::new(root.client_width() as f32, root.client_height() as f32),
                2.,
            );
            let _ = style.set_property("left", &format!("{}px", rect.origin.x));
            let _ = style.set_property("top", &format!("{}px", rect.origin.y));
        }
    }

    fn focus(&self) {
        let Some(content) = self.content() else {
            return;
        };
        let tree = self.owner.borrow();
        let highlighted = menu::highlighted_item_id(&tree, self.id);
        let mut target = content.clone();
        let rows = content.children();
        for (index, &id) in menu::item_ids(&tree, self.id).iter().enumerate() {
            let Some(row) = rows.item(index as u32) else {
                continue;
            };
            let active = Some(id) == highlighted;
            let _ = row
                .class_list()
                .toggle_with_force("command-item-highlighted", active);
            if active {
                target = row.unchecked_into();
            }
        }
        drop(tree);
        let _ = target.focus();
    }

    fn close(&self, restore: bool) {
        if !menu::close_context_menu(&mut self.owner.borrow_mut(), self.id) {
            return;
        }
        self.hide(restore);
    }

    fn hide(&self, restore: bool) {
        let _ = self.trigger.set_attribute("aria-expanded", "false");
        if let Some(content) = self.content() {
            set_content_display(&content, false);
        }
        if restore && self.trigger.is_connected() && !self.trigger.disabled() {
            let _ = self.trigger.focus();
        }
    }

    fn select(&self, item: NodeId) {
        let mut tree = self.owner.borrow_mut();
        if !menu::can_select(&tree, self.id, item) {
            return;
        }
        menu::set_highlighted(&mut tree, self.id, item);
        let action = menu::confirm_highlighted(&tree, self.id).flatten();
        // Retire selection before application code, without moving DOM
        // focus until the command has run.
        menu::close_context_menu(&mut tree, self.id);
        drop(tree);
        if let Some(action) = action {
            fire_action(&self.owner, action.index(), action.generation());
        }
        if !self.open() {
            let restore = self
                .trigger
                .owner_document()
                .and_then(|d| d.active_element())
                .is_some_and(|active| {
                    self.content()
                        .is_some_and(|content| content.contains(Some(&active)))
                });
            self.hide(restore);
        }
    }

    fn key(&self, event: &KeyboardEvent) {
        if event.default_prevented() {
            return;
        }
        if event.ctrl_key() || event.meta_key() || event.alt_key() {
            return;
        }
        // A different focused overlay owns its own dismissal.
        if !self.inside(event) && event.target().as_ref() != Some(self.trigger.as_ref()) {
            return;
        }
        let key = event.key();
        let item = self.item(event);
        match key.as_str() {
            "Escape" => {
                if !event.repeat() {
                    self.close(true);
                }
            }
            "ArrowUp" | "ArrowDown" => {
                let mut tree = self.owner.borrow_mut();
                if let Some(item) = item {
                    menu::set_highlighted(&mut tree, self.id, item);
                }
                menu::move_highlight(&mut tree, self.id, if key == "ArrowUp" { -1 } else { 1 });
                drop(tree);
                self.focus();
            }
            "Enter" | " " => {
                if !event.repeat() {
                    if let Some(item) = item {
                        self.select(item);
                    }
                }
            }
            "Tab" | "ContextMenu" => {}
            "F10" if event.shift_key() => {}
            _ => return,
        }
        event.prevent_default();
    }
}

pub(super) fn install(
    document: &Document,
    trigger: &HtmlButtonElement,
    id: NodeId,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<(), JsValue> {
    let name = NEXT_ID.with(|next| {
        next.set(next.get() + 1);
        format!("mikui-context-{}", next.get())
    });
    trigger.set_id(&name);
    let popup = Popup {
        trigger: trigger.clone(),
        id,
        owner: owner.clone(),
        anchor: Rc::new(Cell::new(None)),
    };
    let menu = popup.clone();
    let context = Closure::<dyn FnMut(MouseEvent)>::new(move |event: MouseEvent| {
        if event.default_prevented() || event.buttons() & 1 != 0 {
            return;
        }
        let point = (event.button() == 2 || event.client_x() != 0 || event.client_y() != 0)
            .then(|| Point::new(event.client_x() as f32, event.client_y() as f32));
        if menu.show(point) {
            event.prevent_default();
            event.stop_propagation();
        }
    });
    windowed::listen_for_element(trigger, trigger, "contextmenu", false, context)?;

    let menu = popup.clone();
    let keydown = Closure::<dyn FnMut(KeyboardEvent)>::new(move |event: KeyboardEvent| {
        if event.default_prevented() || event.ctrl_key() || event.meta_key() || event.alt_key() {
            return;
        }
        let key = event.key();
        let invoke = if event.shift_key() {
            key == "F10"
        } else {
            matches!(key.as_str(), "ContextMenu" | "ArrowDown" | "Enter")
        };
        if invoke && !menu.open() && (event.repeat() || menu.show(None)) {
            event.prevent_default();
            event.stop_propagation();
        }
    });
    windowed::listen_for_element(trigger, trigger, "keydown", false, keydown)?;

    for name in ["pointerdown", "contextmenu", "click"] {
        popup.listen(document, name, true, |menu, event| {
            if !menu.inside(event) {
                menu.close(claim_popup_backdrop(event, &menu.trigger));
            }
        })?;
    }
    if let Some(window) = document.default_view() {
        for name in ["resize", "scroll", "blur"] {
            let menu = popup.clone();
            let listener = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
                if !menu.trigger.is_connected() || !menu.open() {
                    return;
                }
                if name == "blur" {
                    menu.close(false);
                } else if let Some(content) = menu.content() {
                    if event.target().as_ref() != Some(content.as_ref()) {
                        menu.place(&content);
                    }
                }
            });
            windowed::listen_for_element(trigger, &window, name, name == "scroll", listener)?;
        }
    }
    popup.listen(document, "click", false, |menu, event| {
        if event
            .dyn_ref::<MouseEvent>()
            .is_some_and(|e| e.button() == 0 && !e.default_prevented())
        {
            if let Some(item) = menu.item(event) {
                menu.select(item);
            }
        }
    })?;
    popup.listen(document, "pointerover", false, |menu, event| {
        if let Some(item) = menu.item(event) {
            if menu::set_highlighted(&mut menu.owner.borrow_mut(), menu.id, item) {
                menu.focus();
            }
        }
    })?;
    popup.listen(document, "keydown", false, |menu, event| {
        if let Some(key) = event.dyn_ref::<KeyboardEvent>() {
            menu.key(key);
        }
    })
}
