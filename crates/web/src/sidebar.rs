//! Owned normal-DOM Sidebar with a persistent navigation subtree.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use mikui_core::headless::{Sidebar, SidebarMode, SidebarSide};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{
    Document, Element, Event, EventTarget, HtmlButtonElement, HtmlElement, KeyboardEvent,
    MediaQueryList,
};

use crate::{
    dialog::{WebDialog, WebDialogLayer},
    modal_focus::{exposed_in_details, focusable},
};

const SCOPE: &str = "data-mikui-sidebar-scope";
const SCOPE_SELECTOR: &str = "[data-mikui-sidebar-scope]";
const MODAL_SELECTOR: &str =
    "dialog:modal, [role=dialog][aria-modal=true], [role=alertdialog][aria-modal=true]";
const EDITOR_SELECTOR: &str =
    "input, textarea, select, [role=textbox], [role=searchbox], [role=combobox], [role=spinbutton]";
const STYLE: &str = r#"
[data-mikui-sidebar-scope] { display: flex; }
.mikui-sidebar-slot {
    flex: 0 0 var(--sidebar-width, 16rem);
    min-width: 0;
    order: 1;
    background: var(--sidebar, var(--background, white));
    color: var(--sidebar-foreground, var(--foreground, #111));
}
.mikui-sidebar-slot[hidden] { display: none; }
.mikui-sidebar-slot[data-side=left]:dir(ltr),
.mikui-sidebar-slot[data-side=right]:dir(rtl) { order: -1; }
.mikui-sidebar-slot[data-side=left] { border-right: 1px solid var(--sidebar-border, var(--border, #ddd)); }
.mikui-sidebar-slot[data-side=right] { border-left: 1px solid var(--sidebar-border, var(--border, #ddd)); }
.mikui-sidebar-modal[open] {
    position: fixed;
    top: 0;
    bottom: 0;
    box-sizing: border-box;
    width: min(100%, var(--sidebar-width-mobile, 18rem));
    height: 100dvh;
    max-width: none;
    max-height: none;
    margin: 0;
    padding: 1rem;
    overflow: auto;
    border: 0;
    background: var(--sidebar, var(--background, white));
    color: var(--sidebar-foreground, var(--foreground, #111));
}
.mikui-sidebar-modal[data-side=left] { left: 0; right: auto; }
.mikui-sidebar-modal[data-side=right] { right: 0; left: auto; }
.mikui-sidebar-nav :focus-visible,
.mikui-sidebar-modal > [data-dialog-close]:focus-visible {
    outline: 2px solid var(--sidebar-ring, var(--ring, #2463eb));
    outline-offset: 2px;
}
"#;

type Listener = (EventTarget, &'static str, Closure<dyn Fn(Event)>);

struct Projection {
    document: Document,
    scope: Element,
    trigger: HtmlButtonElement,
    nav: HtmlElement,
    desktop_slot: HtmlElement,
    mobile_slot: Element,
    dialog: WebDialog,
    media: MediaQueryList,
    state: RefCell<State>,
}

struct State {
    model: Sidebar,
    disposed: bool,
    mode_generation: u64,
    revision: u64,
}

impl Projection {
    fn live(&self) -> bool {
        !self.state.borrow().disposed && self.scope.is_connected()
    }

    fn current(&self, revision: u64) -> bool {
        self.live() && self.state.borrow().revision == revision
    }

    fn current_mode(&self, generation: u64) -> bool {
        self.live() && self.state.borrow().mode_generation == generation
    }

    fn mobile_open(&self) -> bool {
        self.dialog.element().matches(":modal").unwrap_or(false)
    }

    fn sync_trigger(&self) -> Result<(), JsValue> {
        if !self.live() {
            return Ok(());
        }
        let (mode, open, revision) = {
            let state = self.state.borrow();
            (state.model.mode(), state.model.is_open(), state.revision)
        };
        let open = match mode {
            SidebarMode::Mobile => {
                if self.trigger.get_attribute("aria-haspopup").as_deref() != Some("dialog") {
                    self.trigger.set_attribute("aria-haspopup", "dialog")?;
                }
                self.mobile_open()
            }
            SidebarMode::Desktop => {
                if self.trigger.has_attribute("aria-haspopup") {
                    self.trigger.remove_attribute("aria-haspopup")?;
                }
                open
            }
        };
        if self.current(revision) {
            let value = if open { "true" } else { "false" };
            if self.trigger.get_attribute("aria-expanded").as_deref() != Some(value) {
                self.trigger.set_attribute("aria-expanded", value)?;
            }
        }
        Ok(())
    }

    fn settle_mobile(&self, revision: u64) {
        if self.current(revision) {
            let open = self.mobile_open();
            self.state.borrow_mut().model.set_open(open);
        }
    }

    fn dialog_closed(&self) -> Result<(), JsValue> {
        if self.live() && !self.mobile_open() {
            {
                let mut state = self.state.borrow_mut();
                if state.model.mode() == SidebarMode::Mobile {
                    state.model.set_open(false);
                    state.revision += 1;
                }
            }
            self.sync_trigger()?;
        }
        Ok(())
    }

    fn trigger_available(&self) -> bool {
        self.trigger.closest(SCOPE_SELECTOR).ok().flatten().as_ref() == Some(&self.scope)
            && focusable(&self.trigger)
            && exposed_in_details(&self.trigger)
            && self
                .trigger
                .closest("[hidden], [aria-disabled=true]")
                .is_ok_and(|ancestor| ancestor.is_none())
    }

    fn active(&self) -> Option<HtmlElement> {
        self.document.active_element()?.dyn_into().ok()
    }

    fn restore_trigger(&self) {
        if self.trigger_available() {
            let _ = self.trigger.focus();
        }
    }

    fn show_desktop(&self, visible: bool) -> Result<(), JsValue> {
        self.desktop_slot.set_hidden(!visible);
        self.desktop_slot
            .toggle_attribute_with_force("inert", !visible)?;
        Ok(())
    }

    fn uncovered(&self) -> Result<bool, JsValue> {
        if !self.dialog.is_uncovered() {
            return Ok(false);
        }
        let modals = self.document.query_selector_all("dialog:modal")?;
        let own = self.dialog.element();
        Ok((0..modals.length()).all(|i| modals.item(i).as_ref() == Some(own.as_ref())))
    }

    fn update_mode(&self) -> Result<(), JsValue> {
        if !self.live() {
            return Ok(());
        }
        let mobile = self.media.matches();
        let mode = if mobile {
            SidebarMode::Mobile
        } else {
            SidebarMode::Desktop
        };
        let (generation, revision) = {
            let mut state = self.state.borrow_mut();
            if !state.model.set_mode(mode) {
                drop(state);
                return self.sync_trigger();
            }
            state.mode_generation += 1;
            state.revision += 1;
            (state.mode_generation, state.revision)
        };
        let active = self.active();
        let nav_focus = active.as_ref().filter(|e| self.nav.contains(Some(e)));
        let modal_focus = active
            .as_ref()
            .is_some_and(|e| self.dialog.element().contains(Some(e)));

        // Reparenting and native dialog methods may call back into the owner.
        // A toggle can change visibility while the current breakpoint still
        // needs to finish arranging its DOM.
        if mobile {
            self.mobile_slot.append_child(&self.nav)?;
            if !self.current_mode(generation) {
                return Ok(());
            }
            self.show_desktop(false)?;
            let open = self.state.borrow().model.is_open();
            if self.current(revision) && open && self.uncovered()? {
                self.open_mobile(revision)?;
            }
        } else {
            self.dialog.close();
            if !self.current_mode(generation) {
                return Ok(());
            }
            self.desktop_slot.append_child(&self.nav)?;
            if !self.current_mode(generation) {
                return Ok(());
            }
            let open = self.state.borrow().model.is_open();
            self.show_desktop(open)?;
        }
        self.sync_trigger()?;
        if self.current(revision) && self.uncovered()? {
            let visible = if mobile {
                self.mobile_open()
            } else {
                self.state.borrow().model.is_open()
            };
            if let Some(target) =
                nav_focus.filter(|e| visible && focusable(e) && exposed_in_details(e))
            {
                let _ = target.focus();
            } else if nav_focus.is_some() || (!mobile && modal_focus) {
                self.restore_trigger();
            }
        }
        Ok(())
    }

    fn open_mobile(&self, revision: u64) -> Result<bool, JsValue> {
        let result = if self.trigger_available() {
            self.dialog.open_from(&self.trigger)
        } else {
            self.dialog.open()
        };
        self.settle_mobile(revision);
        self.sync_trigger()?;
        result
    }

    fn toggle(&self) -> Result<bool, JsValue> {
        if !self.live() || !self.trigger_available() || !self.uncovered()? {
            return Ok(false);
        }
        let mobile_open = self.mobile_open();
        let (mode, open, revision) = {
            let mut state = self.state.borrow_mut();
            let mode = state.model.mode();
            let open = match mode {
                SidebarMode::Desktop => !state.model.is_open(),
                SidebarMode::Mobile => !mobile_open,
            };
            state.revision += 1;
            if mode == SidebarMode::Desktop {
                state.model.set_open(open);
            }
            (mode, open, state.revision)
        };
        if mode == SidebarMode::Mobile {
            if open {
                return self.open_mobile(revision);
            }
            let changed = self.dialog.close();
            self.settle_mobile(revision);
            self.sync_trigger()?;
            return Ok(changed);
        }
        let restore = !open && self.active().is_some_and(|e| self.nav.contains(Some(&e)));
        self.show_desktop(open)?;
        self.sync_trigger()?;
        if restore && self.current(revision) {
            self.restore_trigger();
        }
        Ok(true)
    }

    fn shortcut(&self, event: Event) -> Result<(), JsValue> {
        let Some(key) = event.dyn_ref::<KeyboardEvent>() else {
            return Ok(());
        };
        if key.default_prevented()
            || key.repeat()
            || key.is_composing()
            || key.key_code() == 229
            || key.alt_key()
            || key.shift_key()
            || key.ctrl_key() == key.meta_key()
            || !key.key().eq_ignore_ascii_case("b")
            || !self.dialog.matches_input_snapshot(&event)
        {
            return Ok(());
        }
        let Some(target) = event.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
            return Ok(());
        };
        let dialog: Element = self.dialog.element().into();
        if target.closest(SCOPE_SELECTOR)?.as_ref() != Some(&self.scope)
            || target
                .closest(MODAL_SELECTOR)?
                .is_some_and(|modal| modal != dialog)
        {
            return Ok(());
        }
        let origin = event
            .composed_path()
            .iter()
            .find_map(|node| node.dyn_into::<Element>().ok());
        if let Some(origin) = origin {
            if origin.closest(EDITOR_SELECTOR)?.is_some()
                || origin
                    .dyn_ref::<HtmlElement>()
                    .is_some_and(HtmlElement::is_content_editable)
            {
                return Ok(());
            }
        }
        if self.toggle()? {
            event.prevent_default();
        }
        Ok(())
    }
}

/// A labelled navigation panel and a scoped button. The scope becomes a flex
/// row; give its main content `flex: 1; min-width: 0` to fill released space.
/// Each scope owns one Sidebar. Use the document's shared Dialog layer.
///
/// The supplied content is transferred into a single `nav`, which moves
/// between an in-flow desktop slot and a native modal below 768 CSS pixels.
/// Keep the owner alive while mounted. Drop detaches the navigation, closes
/// the modal, removes listeners and restores the trigger's original attributes.
pub struct WebSidebar {
    projection: Rc<Projection>,
    listeners: Vec<Listener>,
    style: Element,
    trigger_attributes: [(&'static str, Option<String>); 4],
}

impl WebSidebar {
    pub fn new(
        layer: &WebDialogLayer,
        scope: &Element,
        trigger: HtmlButtonElement,
        label: &str,
        content: Element,
        mut model: Sidebar,
    ) -> Result<Self, JsValue> {
        let document = scope
            .owner_document()
            .ok_or_else(|| JsValue::from_str("Sidebar requires a document"))?;
        let trigger_element: &Element = trigger.as_ref();
        if label.trim().is_empty()
            || !scope.is_connected()
            || scope.has_attribute(SCOPE)
            || scope == trigger_element
            || !scope.contains(Some(&trigger))
            || trigger
                .closest(SCOPE_SELECTOR)?
                .is_some_and(|parent| scope.contains(Some(&parent)))
            || content.owner_document().as_ref() != Some(&document)
            || content.contains(Some(&trigger))
            || content.contains(Some(scope))
        {
            return Err(JsValue::from_str("Sidebar requires a label, a dedicated mounted scope, its own button and separate content"));
        }
        let media = document
            .default_view()
            .ok_or_else(|| JsValue::from_str("Sidebar requires a window"))?
            .match_media("(width < 768px)")?
            .ok_or_else(|| JsValue::from_str("Sidebar requires matchMedia"))?;
        let head = document
            .head()
            .ok_or_else(|| JsValue::from_str("Sidebar requires document.head"))?;
        let style = document.create_element("style")?;
        style.set_text_content(Some(STYLE));
        let nav: HtmlElement = document.create_element("nav")?.dyn_into()?;
        thread_local! { static NEXT: Cell<u64> = const { Cell::new(0) }; }
        let id = NEXT.with(|next| loop {
            let serial = next.get().checked_add(1).expect("Sidebar id exhausted");
            next.set(serial);
            let id = format!("mikui-sidebar-{serial}");
            if document.get_element_by_id(&id).is_none() {
                break id;
            }
        });
        nav.set_id(&id);
        nav.set_class_name("mikui-sidebar-nav");
        nav.set_attribute("aria-label", label)?;
        let desktop_slot: HtmlElement = document.create_element("div")?.dyn_into()?;
        desktop_slot.set_class_name("mikui-sidebar-slot");
        let mobile_slot = document.create_element("div")?;
        let dialog = WebDialog::new(layer, label, None, mobile_slot.clone(), None)?;
        let modal = dialog.element();
        modal.class_list().add_1("mikui-sidebar-modal")?;
        modal.remove_attribute("style")?;
        let side = match model.panel_side() {
            SidebarSide::Left => "left",
            SidebarSide::Right => "right",
        };
        desktop_slot.set_attribute("data-side", side)?;
        modal.set_attribute("data-side", side)?;
        model.set_mode(SidebarMode::Desktop);
        let mut owner = Self {
            projection: Rc::new(Projection {
                document,
                scope: scope.clone(),
                trigger: trigger.clone(),
                nav: nav.clone(),
                desktop_slot: desktop_slot.clone(),
                mobile_slot,
                dialog,
                media: media.clone(),
                state: RefCell::new(State {
                    model,
                    disposed: false,
                    mode_generation: 0,
                    revision: 0,
                }),
            }),
            listeners: Vec::new(),
            style,
            trigger_attributes: ["type", "aria-controls", "aria-expanded", "aria-haspopup"]
                .map(|name| (name, trigger.get_attribute(name))),
        };
        head.append_child(&owner.style)?;
        scope.set_attribute(SCOPE, "")?;
        trigger.set_type("button");
        trigger.set_attribute("aria-controls", &id)?;
        nav.append_child(&content)?;
        desktop_slot.append_child(&nav)?;
        if side == "left" {
            scope.insert_before(&desktop_slot, scope.first_child().as_ref())?;
        } else {
            scope.append_child(&desktop_slot)?;
        }
        scope.append_child(&modal)?;
        let p = &owner.projection;
        let open = p.state.borrow().model.is_open();
        p.show_desktop(open)?;
        let weak = Rc::downgrade(p);
        p.dialog.on_close(move |_| {
            if let Some(p) = weak.upgrade() {
                if let Err(error) = p.dialog_closed() {
                    web_sys::console::error_1(&error);
                }
            }
        });
        owner.listen(trigger.as_ref(), "click", |p, event| {
            if !event.default_prevented() {
                p.toggle()?;
            }
            Ok(())
        })?;
        owner.listen(scope.as_ref(), "keydown", Projection::shortcut)?;
        owner.listen(media.as_ref(), "change", |p, _| p.update_mode())?;
        owner.projection.update_mode()?;
        Ok(owner)
    }

    fn listen(
        &mut self,
        target: &EventTarget,
        kind: &'static str,
        handler: impl Fn(&Projection, Event) -> Result<(), JsValue> + 'static,
    ) -> Result<(), JsValue> {
        let weak = Rc::downgrade(&self.projection);
        let closure = Closure::wrap(Box::new(move |event: Event| {
            if let Some(projection) = weak.upgrade() {
                if let Err(error) = handler(&projection, event) {
                    web_sys::console::error_1(&error);
                }
            }
        }) as Box<dyn Fn(Event)>);
        target.add_event_listener_with_callback(kind, closure.as_ref().unchecked_ref())?;
        self.listeners.push((target.clone(), kind, closure));
        Ok(())
    }

    pub fn element(&self) -> HtmlElement {
        self.projection.nav.clone()
    }
}

impl Drop for WebSidebar {
    fn drop(&mut self) {
        let p = &self.projection;
        p.state.borrow_mut().disposed = true;
        for (target, kind, closure) in self.listeners.drain(..) {
            let _ =
                target.remove_event_listener_with_callback(kind, closure.as_ref().unchecked_ref());
        }
        p.dialog.unmount();
        if p.active().is_some_and(|e| p.nav.contains(Some(&e))) {
            p.restore_trigger();
        }
        p.nav.remove();
        p.desktop_slot.remove();
        self.style.remove();
        for (name, value) in &self.trigger_attributes {
            if let Some(value) = value {
                let _ = p.trigger.set_attribute(name, value);
            } else {
                let _ = p.trigger.remove_attribute(name);
            }
        }
        let _ = p.scope.remove_attribute(SCOPE);
    }
}
