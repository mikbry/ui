//! The existing sibling View floats in viewport coordinates. Keeping the
//! original elements preserves aria-controls and the mount's listener lifetime.
use super::{ancestor_tree_roots, fire_action, set_content_display, windowed};
use crate::{dialog::claim_popup_backdrop, live_update::focused_element, utils::event_path};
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
use web_sys::{
    Event, EventTarget, FocusEvent, HtmlButtonElement, HtmlElement, KeyboardEvent, MouseEvent,
    MutationObserver, MutationObserverInit, Node, ShadowRoot, ShadowRootMode,
};

thread_local! { static NEXT_ID: Cell<u64> = const { Cell::new(0) }; }

struct Popup {
    trigger: HtmlButtonElement,
    id: NodeId,
    owner: Rc<RefCell<AppTree>>,
    anchor: Cell<Option<Point>>,
    listeners: RefCell<Vec<windowed::AttachedListener>>,
    popover: RefCell<Option<Popover>>,
}

struct Popover {
    panel: HtmlElement,
    observer: MutationObserver,
    _callback: Closure<dyn Fn()>,
}

impl Drop for Popover {
    fn drop(&mut self) {
        self.observer.disconnect();
    }
}

impl Popup {
    // Resolve roots at invocation. The renderer builds a detached subtree,
    // and a host may move it between documents or shadow roots before opening.
    fn listen(
        self: &Rc<Self>,
        target: &EventTarget,
        name: &'static str,
        capture: bool,
        handler: impl Fn(&Rc<Self>, &Event) + 'static,
    ) -> Result<(), JsValue> {
        let weak = Rc::downgrade(self);
        let listener = Closure::<dyn Fn(Event)>::new(move |event: Event| {
            if let Some(menu) = weak.upgrade() {
                if menu.trigger.is_connected() && menu.open() {
                    handler(&menu, &event);
                }
            }
        });
        let listener = windowed::AttachedListener::attach(target, name, capture, listener)?;
        self.listeners.borrow_mut().push(listener);
        Ok(())
    }

    fn listen_while_open(self: &Rc<Self>, content: &HtmlElement) -> Result<(), JsValue> {
        let wrapper = self.trigger.parent_element().ok_or(JsValue::UNDEFINED)?;
        if content.has_attribute("popover") {
            self.watch_popover(&wrapper, content)?;
        }
        self.listen(&wrapper, "keydown", false, |menu, event| {
            if let Some(key) = event.dyn_ref::<KeyboardEvent>() {
                menu.key(key);
            }
        })?;
        self.listen(content, "click", false, |menu, event| {
            if event
                .dyn_ref::<MouseEvent>()
                .is_some_and(|e| e.button() == 0 && !e.default_prevented())
            {
                if let Some(item) = menu.item(event) {
                    menu.select(item);
                }
            }
        })?;
        self.listen(content, "pointerover", false, |menu, event| {
            if let Some(item) = menu.item(event) {
                if menu::set_highlighted(&mut menu.owner.borrow_mut(), menu.id, item) {
                    menu.focus();
                }
            }
        })?;
        self.listen(&wrapper, "focusout", true, |menu, event| {
            let next = event
                .dyn_ref::<FocusEvent>()
                .and_then(FocusEvent::related_target)
                .and_then(|target| target.dyn_into::<Node>().ok());
            if !next.is_some_and(|node| {
                menu.trigger.contains(Some(&node))
                    || menu.content().is_some_and(|el| el.contains(Some(&node)))
            }) {
                menu.close(false);
            }
        })?;

        // A closed root hides its descendants from outer capture. Track
        // each dispatch only for this opening. Inner capture claims popup
        // events before host bubble, even across nested closed roots.
        let pending = Rc::new(js_sys::WeakSet::<Event>::new_typed());
        for root in ancestor_tree_roots(&self.trigger) {
            for name in ["pointerdown", "contextmenu", "click"] {
                let deferred = pending.clone();
                self.listen(&root, name, true, move |menu, event| {
                    let origin = event_path(event).next();
                    if menu.inside(event) {
                        deferred.delete(event);
                    } else if let Some(shadow) =
                        super::closed_shadow_at(&menu.trigger, origin.as_ref())
                    {
                        deferred.add(event);
                        if name == "pointerdown" && event.is_trusted() {
                            menu.watch_host_press(&shadow, event, &deferred);
                        }
                    } else {
                        menu.close(claim_popup_backdrop(event, &menu.trigger));
                    }
                })?;
                if let Some(shadow) = root
                    .dyn_ref::<ShadowRoot>()
                    .filter(|s| s.mode() == ShadowRootMode::Closed)
                {
                    let deferred = pending.clone();
                    self.listen(&shadow.host(), name, false, move |menu, event| {
                        // A hit on the host itself never entered its root.
                        if deferred.delete(event) {
                            menu.close(claim_popup_backdrop(event, &menu.trigger));
                        }
                    })?;
                }
            }
            self.listen(&root, "scroll", true, |menu, event| {
                if let Some(content) = menu.content() {
                    if event.target().as_ref() != Some(content.as_ref()) {
                        menu.place(&content);
                    }
                }
            })?;
        }
        if let Some(window) = content.owner_document().and_then(|d| d.default_view()) {
            self.listen(&window, "blur", false, |menu, _| menu.close(false))?;
            self.listen(&window, "resize", false, |menu, _| {
                if let Some(content) = menu.content() {
                    menu.place(&content);
                }
            })?;
        }
        Ok(())
    }

    // Host capture may stop both routes. Snapshot a real host hit before
    // handlers can move the menu. A task (not a microtask) runs after all
    // native listeners. Closing or reopening drops this opening's set.
    fn watch_host_press(
        self: &Rc<Self>,
        shadow: &ShadowRoot,
        event: &Event,
        pending: &Rc<js_sys::WeakSet<Event>>,
    ) {
        let Some(point) = event.dyn_ref().and_then(crate::dialog::pointer_point) else {
            return;
        };
        if shadow.element_from_point(point.x, point.y).as_ref() != Some(&shadow.host()) {
            return;
        }
        let owner = Rc::downgrade(self);
        let pending = Rc::downgrade(pending);
        let event = event.clone();
        let finish = Closure::once_into_js(move || {
            if let (Some(menu), Some(pending)) = (owner.upgrade(), pending.upgrade()) {
                if pending.delete(&event) && menu.trigger.is_connected() {
                    menu.close(false);
                }
            }
        });
        let _ = crate::utils::window()
            .set_timeout_with_callback_and_timeout_and_arguments_0(finish.unchecked_ref(), 0);
    }

    fn content(&self) -> Option<HtmlElement> {
        if let Some(popover) = self.popover.borrow().as_ref() {
            return Some(popover.panel.clone());
        }
        self.trigger.next_element_sibling()?.dyn_into().ok()
    }

    fn watch_popover(
        self: &Rc<Self>,
        wrapper: &Node,
        content: &HtmlElement,
    ) -> Result<(), JsValue> {
        // Removing the panel or any ancestor can silently clear its top-layer
        // state, even if reinserted before the observer runs. A normal
        // hidePopover() instead sends a (possibly coalesced) toggle.
        let weak = Rc::downgrade(self);
        let callback = Closure::<dyn Fn()>::new(move || {
            if let Some(menu) = weak.upgrade() {
                menu.reconcile_popover();
            }
        });
        let popover = Popover {
            panel: content.clone(),
            observer: MutationObserver::new(callback.as_ref().unchecked_ref())?,
            _callback: callback,
        };
        // Observe only direct child lists along this opening's path. Cross
        // closed roots via their hosts. Sibling changes merely recheck :popover-open.
        let options = MutationObserverInit::new();
        options.set_child_list(true);
        let parent = |node: &Node| node.parent_node().or_else(|| super::shadow_host(node));
        for ancestor in std::iter::successors(Some(wrapper.clone()), parent) {
            popover.observer.observe_with_options(&ancestor, &options)?;
        }
        self.popover.replace(Some(popover));
        self.listen(content, "toggle", false, |menu, _| menu.reconcile_popover())
    }

    fn reconcile_popover(&self) {
        let dismissed = self
            .popover
            .borrow()
            .as_ref()
            .is_some_and(|popover| !popover.panel.matches(":popover-open").unwrap_or(false));
        if dismissed {
            self.close(false);
        }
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

    fn show(self: &Rc<Self>, point: Option<Point>) -> bool {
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
            ("inset", "auto"),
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
        // The top layer keeps viewport coordinates even below transforms
        // and overflow clips. Manual mode leaves dismissal with this menu.
        if js_sys::Reflect::has(&content, &"showPopover".into()).unwrap_or(false)
            && (content.set_popover(Some("manual")).is_err()
                || content.show_popover().is_err()
                || !content.matches(":popover-open").unwrap_or(false))
        {
            self.close(false);
            return false;
        }
        if self.listen_while_open(&content).is_err() {
            self.close(false);
            return false;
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
        self.listeners.borrow_mut().clear();
        let _ = self.trigger.set_attribute("aria-expanded", "false");
        if let Some(content) = self.content() {
            self.popover.take();
            if content.has_attribute("popover") && content.matches(":popover-open").unwrap_or(false)
            {
                let _ = content.hide_popover();
            }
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
        // A callback may reopen the same menu with a new set of listeners.
        self.listeners.borrow_mut().clear();
        if let Some(action) = action {
            fire_action(&self.owner, action.index(), action.generation());
        }
        if !self.open() {
            let restore = focused_element(&self.trigger).is_some_and(|active| {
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
            "Tab" => {
                // Start native sequential navigation at the trigger so
                // Shift+Tab reaches its predecessor instead of the trigger.
                self.close(true);
                return;
            }
            "ContextMenu" => {}
            "F10" if event.shift_key() => {}
            _ => return,
        }
        event.prevent_default();
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        if !self.listeners.get_mut().is_empty() {
            if let Ok(mut tree) = self.owner.try_borrow_mut() {
                menu::close_context_menu(&mut tree, self.id);
            }
            self.hide(false);
        }
    }
}

pub(super) fn install(
    trigger: &HtmlButtonElement,
    id: NodeId,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<(), JsValue> {
    let name = NEXT_ID.with(|next| {
        next.set(next.get() + 1);
        format!("mikui-context-{}", next.get())
    });
    trigger.set_id(&name);
    let popup = Rc::new(Popup {
        trigger: trigger.clone(),
        id,
        owner: owner.clone(),
        anchor: Cell::new(None),
        listeners: RefCell::new(Vec::new()),
        popover: RefCell::new(None),
    });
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

    let menu = popup;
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
        // Input can arrive before a queued toggle or mutation callback.
        menu.reconcile_popover();
        if invoke && !menu.open() && (event.repeat() || menu.show(None)) {
            event.prevent_default();
            event.stop_propagation();
        }
    });
    windowed::listen_for_element(trigger, trigger, "keydown", false, keydown)
}
