//! Owned default-DOM Generic Dialog using the shared headless lifecycle.
//! Native `showModal` supplies top-layer modality; this layer supplies local
//! Tab traversal, exact DOM identity, topmost routing and gesture ownership.
use crate::drawer::{drawer_handle, layout_panel, Drag, WebDrawerClosed};
use crate::modal_focus::{editing_host, exposed_in_details, focusable, tabbable};
use crate::utils::event_path;
use mikui_core::{
    geometry::{Point, Rect, Size},
    headless::{
        Dialog, DialogCloseRequest, DialogClosed, DialogOpenReason, DialogOpened, Drawer,
        DrawerDrag, DrawerDragSettled,
    },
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
    Document, Element, Event, EventTarget, HtmlDialogElement, HtmlElement, KeyboardEvent,
    MutationObserver, MutationObserverInit, PointerEvent,
};

type Listener = (EventTarget, &'static str, Closure<dyn Fn(Event)>, bool);
type Observer = (MutationObserver, Closure<dyn Fn()>);
type Identity = (NodeId, HtmlElement);
type CloseCallback = Rc<dyn Fn(WebDrawerClosed)>;
type Identify = Box<dyn FnMut(&HtmlElement) -> NodeId>;
fn remove_listeners(listeners: &mut Vec<Listener>) {
    for (target, name, callback, capture) in listeners.drain(..) {
        let _ = target.remove_event_listener_with_callback_and_bool(
            name,
            callback.as_ref().unchecked_ref(),
            capture,
        );
    }
}
fn consume(event: &Event) {
    event.prevent_default();
    event.stop_immediate_propagation();
}
fn usable(element: &HtmlElement) -> bool {
    focusable(element)
        && exposed_in_details(element)
        && !element
            .matches("[hidden], [hidden] *, [aria-disabled=true] *")
            .unwrap_or(true)
        && (element.tab_index() >= 0
            || element.has_attribute("tabindex")
            || editing_host(element)
            || element
                .matches("button,input,select,textarea,a[href],summary,iframe,dialog[open]")
                .unwrap_or(false))
}
fn native_modal(element: &Element) -> Option<Element> {
    element.closest("dialog:modal").ok().flatten()
}

pub(crate) fn modal_in_path(event: &Event) -> Option<Element> {
    event_path(event)
        .filter_map(|node| node.dyn_into::<Element>().ok())
        .find(|element| element.matches("dialog:modal").unwrap_or(false))
}

thread_local! {
    static CLAIMED_BACKDROPS: js_sys::WeakSet = js_sys::WeakSet::new();
}

pub(crate) fn pointer_point(pointer: &PointerEvent) -> Option<Point> {
    // Stable web-sys MouseEvent getters truncate to i32. Keep the same
    // subpixel precision as rect() for both popup claims and dismissal.
    let coordinate = |key: &str| js_sys::Reflect::get(pointer, &key.into()).ok()?.as_f64();
    Some(Point::new(
        coordinate("clientX")? as f32,
        coordinate("clientY")? as f32,
    ))
}

/// Child projections install their capture listeners before their container.
/// Leave the claim intact until the Dialog takes over the rest of the gesture.
pub(crate) fn popup_claimed_backdrop(event: &Event) -> bool {
    CLAIMED_BACKDROPS.with(|claims| claims.has(event.unchecked_ref()))
}

/// A popup in this modal gets first refusal on its backdrop. The Dialog
/// listener retains the rest of the gesture using its normal pointer guard.
pub(crate) fn claim_popup_backdrop(event: &Event, popup: &Element) -> bool {
    let Some(pointer) = event
        .dyn_ref::<PointerEvent>()
        .filter(|pointer| pointer.is_primary() && pointer.button() == 0)
    else {
        return false;
    };
    if event.default_prevented() {
        return false;
    }
    let Some(dialog) = event_path(event)
        .next()
        .and_then(|node| node.dyn_into::<HtmlDialogElement>().ok())
        .filter(|dialog| dialog.matches("dialog:modal").unwrap_or(false))
    else {
        return false;
    };
    let Some(point) = pointer_point(pointer) else {
        return false;
    };
    if rect(&dialog).contains(point) {
        return false;
    }

    if popup_modal(popup).as_ref() != Some(dialog.as_ref()) {
        return false;
    }
    CLAIMED_BACKDROPS.with(|claims| claims.add(event.unchecked_ref()));
    true
}

// Follow shadow hosts when looking for the popup's nearest modal.
pub(crate) fn popup_modal(popup: &Element) -> Option<Element> {
    let mut element = popup.clone();
    loop {
        if let Some(modal) = native_modal(&element) {
            return Some(modal);
        }
        element = element
            .get_root_node()
            .dyn_into::<web_sys::ShadowRoot>()
            .ok()?
            .host();
    }
}

fn set_expanded(trigger: Option<&HtmlElement>, open: bool) {
    if let Some(trigger) = trigger {
        let value = if open { "true" } else { "false" };
        if trigger.get_attribute("aria-expanded").as_deref() != Some(value) {
            let _ = trigger.set_attribute("aria-expanded", value);
        }
    }
}

fn rect(dialog: &HtmlDialogElement) -> Rect {
    let r = dialog.get_bounding_client_rect();
    Rect::new(
        Point::new(r.x() as f32, r.y() as f32),
        Size::new(r.width() as f32, r.height() as f32),
    )
}
struct Mount {
    dialog: HtmlDialogElement,
    owner: Weak<RefCell<Projection>>,
}

struct Layer {
    document: Document,
    stack: Rc<RefCell<OverlayStack>>,
    allocate: RefCell<Identify>,
    mounts: RefCell<HashMap<NodeId, Mount>>,
    listeners: RefCell<Vec<Listener>>,
    observer: RefCell<Option<Observer>>,
    style: Element,
    restoring: Cell<bool>,
    escape_held: Cell<bool>,
    pointer: Cell<Option<i32>>,
    dispatch_top: js_sys::WeakMap,
}
impl Layer {
    fn owners(&self) -> Vec<Rc<RefCell<Projection>>> {
        self.mounts
            .borrow()
            .values()
            .filter_map(|mount| mount.owner.upgrade())
            .collect()
    }
    fn elements(&self) -> Vec<Identity> {
        let mut elements = Vec::new();
        for owner in self.owners() {
            if let Ok(p) = owner.try_borrow() {
                elements.extend(p.controls.clone());
                elements.push((p.node, p.dialog.clone().unchecked_into()));
                elements.extend(p.opener.clone());
            }
        }
        elements
    }
    fn identity(&self, element: &HtmlElement, known: &[Identity]) -> NodeId {
        known
            .iter()
            .find(|(_, e)| e == element)
            .map_or_else(|| (self.allocate.borrow_mut())(element), |(id, _)| *id)
    }
    fn top(&self) -> Option<Rc<RefCell<Projection>>> {
        let node = self.stack.borrow().top_node()?;
        self.mounts.borrow().get(&node)?.owner.upgrade()
    }
    fn foreign_native_modal(&self, event: Option<&Event>, own: Option<&Element>) -> bool {
        let active = self.document.active_element();
        let event_modal = event.and_then(modal_in_path);
        let active_modal = active.as_ref().and_then(native_modal);
        if event_modal.as_ref().is_some_and(|modal| Some(modal) != own)
            || active_modal
                .as_ref()
                .is_some_and(|modal| Some(modal) != own)
        {
            return true;
        }
        // Focus may be on the document itself at a native Tab boundary.
        // Without a modal in the path or focus, yield to an unmanaged native
        // modal. The stack already orders managed modals. Keep their DOM
        // identities available even while refreshing a borrowed projection.
        (event_modal.is_none() && active_modal.is_none())
            && self
                .document
                .query_selector_all("dialog:modal")
                .is_ok_and(|modals| {
                    let mounts = self.mounts.borrow();
                    (0..modals.length())
                        .filter_map(|i| modals.item(i))
                        .any(|modal| {
                            !mounts
                                .values()
                                .any(|mount| modal.is_same_node(Some(mount.dialog.as_ref())))
                        })
                })
    }

    fn foreign_native_input(&self, event: &Event) -> bool {
        let dialog = self
            .top()
            .and_then(|owner| owner.try_borrow().ok().map(|p| p.dialog.clone()));
        self.foreign_native_modal(Some(event), dialog.as_ref().map(AsRef::as_ref))
    }

    fn matches_input_snapshot(&self, event: &Event) -> bool {
        let captured = self.dispatch_top.get(event.unchecked_ref());
        !captured.is_null() && captured.as_string() == self.token()
    }

    fn focus_effect(&self, effect: impl FnOnce()) {
        let restoring = self.restoring.replace(true);
        effect();
        self.restoring.set(restoring);
    }

    fn token(&self) -> Option<String> {
        let node = self.stack.borrow().top_node()?;
        let life = self
            .mounts
            .borrow()
            .get(&node)
            .and_then(|mount| mount.owner.upgrade())
            .and_then(|p| p.try_borrow().ok().map(|p| p.life));
        Some(format!("{}/{}/{life:?}", node.index(), node.generation()))
    }
    fn refresh(&self) {
        for owner in self.owners() {
            let detached = owner
                .try_borrow()
                .is_ok_and(|p| p.model.is_open() && !p.live());
            if detached {
                finish(&owner, DialogCloseRequest::Unmount, None);
            } else {
                let Ok(mut p) = owner.try_borrow_mut() else {
                    continue;
                };
                let was_open = p.model.is_open();
                let result = p.refresh();
                let expanded = (!was_open && p.model.is_open())
                    .then(|| p.trigger.clone())
                    .flatten();
                drop(p);
                set_expanded(expanded.as_ref(), true);
                match result {
                    Ok(Some(target)) => self.focus_effect(|| {
                        let _ = target.focus();
                    }),
                    Ok(None) => {}
                    Err(error) => web_sys::console::error_1(&error),
                }
            }
        }
    }
    fn cancel_drags(&self) {
        for owner in self.owners() {
            if let Ok(mut p) = owner.try_borrow_mut() {
                p.cancel_drag();
            }
        }
    }

    fn listen(
        self: &Rc<Self>,
        target: EventTarget,
        name: &'static str,
        capture: bool,
        handler: impl Fn(&Rc<Layer>, Event) + 'static,
    ) -> Result<(), JsValue> {
        let weak = Rc::downgrade(self);
        let callback = Closure::wrap(Box::new(move |event| {
            if let Some(layer) = weak.upgrade() {
                handler(&layer, event);
            }
        }) as Box<dyn Fn(Event)>);
        target.add_event_listener_with_callback_and_bool(
            name,
            callback.as_ref().unchecked_ref(),
            capture,
        )?;
        self.listeners
            .borrow_mut()
            .push((target, name, callback, capture));
        Ok(())
    }
}
impl Drop for Layer {
    fn drop(&mut self) {
        remove_listeners(self.listeners.get_mut());
        if let Some((observer, _)) = self.observer.get_mut().take() {
            observer.disconnect();
        }
        self.style.remove();
    }
}

/// What [`WebDialog::set_scrim`] takes.
pub use mikui_style::element::Scrim;

/// The properties a modal element sets to override its backdrop.
const BACKDROP_ALPHA: &str = "--mikui-overlay-backdrop";
const BACKDROP_FILTER: &str = "--mikui-overlay-filter";

/// A native modal's backdrop is its scrim: a dialog's by default, a floating
/// panel's for a drawer or where [`WebDialog::set_scrim`] says so.
fn native_style() -> String {
    let backdrop = |selector: &str, scrim: Scrim| {
        format!(
            "{selector}::backdrop{{background:rgb(0 0 0 / var({BACKDROP_ALPHA},{}));\
             backdrop-filter:var({BACKDROP_FILTER},blur({}px))}}",
            scrim.alpha, scrim.blur
        )
    };
    [
        backdrop(".mikui-dialog", Scrim::MODAL),
        backdrop(".mikui-drawer", Scrim::FLOATING_PANEL),
        ".mikui-dialog > [data-dialog-close]:focus-visible,.mikui-drawer [data-drawer-close]:focus-visible{outline:2px solid var(--ring,#2463eb);outline-offset:2px}".into(),
    ]
    .concat()
}

/// One routing scope per document, shared with surrounding overlays. The host
/// identity callback returns an element's existing host identity when present,
/// otherwise a fresh generational NodeId disjoint from all other stack IDs.
/// The layer caches identities while referenced. DOM elements are compared by object
/// identity, never by HTML id. Only mounted content and current openers are held.
/// Foreign top entries suspend input/focus repair; their host owns their focus.
#[derive(Clone)]
pub struct WebDialogLayer(Rc<Layer>);
impl WebDialogLayer {
    pub fn new(
        document: &Document,
        stack: Rc<RefCell<OverlayStack>>,
        allocate: impl FnMut(&HtmlElement) -> NodeId + 'static,
    ) -> Result<Self, JsValue> {
        let window = document
            .default_view()
            .ok_or_else(|| JsValue::from_str("Dialog requires a window"))?;
        let style = document.create_element("style")?;
        style.set_text_content(Some(&native_style()));
        document
            .head()
            .ok_or_else(|| JsValue::from_str("Dialog requires document.head"))?
            .append_child(&style)?;
        let layer = Rc::new(Layer {
            document: document.clone(),
            stack,
            allocate: RefCell::new(Box::new(allocate)),
            mounts: RefCell::new(HashMap::new()),
            listeners: RefCell::new(Vec::new()),
            observer: RefCell::new(None),
            style,
            restoring: Cell::new(false),
            escape_held: Cell::new(false),
            pointer: Cell::new(None),
            dispatch_top: js_sys::WeakMap::new(),
        });
        // Snapshot before descendant/foreign handlers can remove or reopen the
        // current top. Include its life so same-node reentry cannot inherit
        // input. Null marks a foreign native modal; undefined means no stack top.
        for name in ["keydown", "pointerdown", "click"] {
            layer.listen(window.clone().into(), name, true, move |layer, event| {
                if name == "pointerdown"
                    && event
                        .dyn_ref::<PointerEvent>()
                        .is_some_and(PointerEvent::is_primary)
                {
                    layer.pointer.set(None);
                    CLAIMED_BACKDROPS.with(|claims| claims.delete(event.unchecked_ref()));
                }
                if layer.foreign_native_input(&event) {
                    layer
                        .dispatch_top
                        .set(event.unchecked_ref(), &JsValue::NULL);
                    return;
                }
                if let Some(key) = event.dyn_ref::<KeyboardEvent>() {
                    if key.key() == "Escape"
                        && !key.is_composing()
                        && !key.ctrl_key()
                        && !key.alt_key()
                        && !key.meta_key()
                        && !key.shift_key()
                    {
                        if layer.escape_held.get() || (key.repeat() && layer.top().is_some()) {
                            consume(&event);
                            return;
                        }
                        if layer.top().is_some() {
                            layer.escape_held.set(true);
                        }
                    }
                }
                layer.dispatch_top.set(
                    event.unchecked_ref(),
                    &layer
                        .token()
                        .map_or(JsValue::UNDEFINED, |t| JsValue::from_str(&t)),
                );
            })?;
        }
        layer.listen(window.clone().into(), "keyup", true, |layer, event| {
            if event
                .dyn_ref::<KeyboardEvent>()
                .is_some_and(|k| k.key() == "Escape")
                && layer.escape_held.replace(false)
                && !layer.foreign_native_input(&event)
            {
                consume(&event);
            }
        })?;
        // Retain the whole backdrop gesture across synchronous close/reopen.
        for name in [
            "pointerup",
            "pointercancel",
            "mousedown",
            "mouseup",
            "click",
        ] {
            layer.listen(window.clone().into(), name, true, move |layer, event| {
                if let Some(pointer) = layer.pointer.get() {
                    let same = event
                        .dyn_ref::<PointerEvent>()
                        .is_none_or(|p| p.pointer_id() == pointer);
                    if same {
                        consume(&event);
                        if matches!(name, "click" | "pointercancel") {
                            layer.pointer.set(None);
                        }
                    }
                }
            })?;
        }
        layer.listen(document.clone().into(), "keydown", false, |layer, event| {
            if layer.restoring.get()
                || event.default_prevented()
                || layer.dispatch_top.get(event.unchecked_ref()).as_string() != layer.token()
            {
                return;
            }
            let Some(key) = event.dyn_ref::<KeyboardEvent>() else {
                return;
            };
            if key.is_composing() || key.ctrl_key() || key.alt_key() || key.meta_key() {
                return;
            }
            let Some(owner) = layer.top() else { return };
            if layer.foreign_native_input(&event) {
                return;
            }
            if key.key() == "Escape" && !key.shift_key() {
                consume(&event);
                finish(&owner, DialogCloseRequest::Escape, None);
            } else if key.key() == "Tab" {
                consume(&event);
                let target = owner.borrow_mut().tab(key.shift_key());
                match target {
                    Ok(target) => layer.focus_effect(|| {
                        let _ = target.focus();
                    }),
                    Err(error) => web_sys::console::error_1(&error),
                }
            }
        })?;
        layer.listen(
            document.clone().into(),
            "pointerdown",
            false,
            |layer, event| {
                if event.default_prevented() {
                    return;
                }
                let Some(pointer) = event.dyn_ref::<PointerEvent>() else {
                    return;
                };
                if !pointer.is_primary()
                    || pointer.button() != 0
                    || layer.foreign_native_input(&event)
                {
                    return;
                }
                let Some(owner) = layer.top() else { return };
                let owns_press = layer.matches_input_snapshot(&event);
                let request = {
                    let Ok(mut p) = owner.try_borrow_mut() else {
                        return;
                    };
                    if p.refresh().is_err() {
                        return;
                    }
                    let mut path = event_path(&event);
                    let inside = path.next().is_some_and(|origin| {
                        !origin.is_same_node(Some(p.dialog.as_ref()))
                            && path.any(|node| node.is_same_node(Some(p.dialog.as_ref())))
                    });
                    let Some(point) = pointer_point(pointer) else {
                        return;
                    };
                    if inside || !layer.stack.borrow().outside_press_dismisses(point, None) {
                        return;
                    }
                    DialogCloseRequest::OutsidePress { point, hit: None }
                };
                // A foreign overlay can uncover this backdrop during the
                // press. Consume its follow-up events without granting the
                // newly exposed Dialog ownership of the original press.
                layer.pointer.set(Some(pointer.pointer_id()));
                consume(&event);
                let claimed = CLAIMED_BACKDROPS.with(|claims| claims.delete(event.unchecked_ref()));
                if owns_press && !claimed {
                    finish(&owner, request, None);
                }
            },
        )?;
        layer.listen(document.clone().into(), "focus", true, |layer, _| {
            layer.refresh();
        })?;
        layer.listen(window.clone().into(), "resize", false, |layer, _| {
            layer.cancel_drags();
            layer.refresh();
        })?;
        layer.listen(window.into(), "blur", false, |layer, _| {
            layer.cancel_drags();
            layer.escape_held.set(false);
            layer.pointer.set(None);
        })?;
        let weak = Rc::downgrade(&layer);
        let callback = Closure::wrap(Box::new(move || {
            if let Some(layer) = weak.upgrade() {
                layer.refresh();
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
enum Modal {
    Dialog(Dialog),
    Drawer { model: Drawer, side: Side },
}

impl Modal {
    fn is_open(&self) -> bool {
        match self {
            Self::Dialog(model) => model.is_open(),
            Self::Drawer { model, .. } => model.is_open(),
        }
    }

    fn open(
        &mut self,
        stack: &mut OverlayStack,
        reason: DialogOpenReason,
        bounds: Rect,
        owned: Vec<NodeId>,
    ) -> Option<DialogOpened> {
        match self {
            Self::Dialog(model) => model.open(stack, reason, bounds, owned, |_| true),
            Self::Drawer { model, .. } => model.open(stack, reason, bounds, owned, |_| true),
        }
    }

    fn refresh(&self, stack: &mut OverlayStack, bounds: Rect, owned: Vec<NodeId>) {
        match self {
            Self::Dialog(model) => model.refresh(stack, bounds, owned, |_| true),
            Self::Drawer { model, .. } => model.refresh(stack, bounds, owned, |_| true),
        };
    }

    fn close(
        &mut self,
        stack: &mut OverlayStack,
        request: DialogCloseRequest,
        eligible: impl Fn(NodeId) -> bool,
    ) -> Option<DialogClosed> {
        match self {
            Self::Dialog(model) => model.close(stack, request, eligible),
            Self::Drawer { model, .. } => model.close(stack, request, eligible),
        }
    }
}

enum Dismissal {
    Request(DialogCloseRequest),
    Drag(DrawerDrag),
}

struct Projection {
    layer: Rc<Layer>,
    node: NodeId,
    model: Modal,
    dialog: HtmlDialogElement,
    drag: Option<Drag>,
    close: HtmlElement,
    controls: Vec<Identity>,
    opener: Option<Identity>,
    trigger: Option<HtmlElement>,
    life: u64,
    opening: Option<DialogOpenReason>,
    disposed: bool,
    callback: Option<CloseCallback>,
}
impl Projection {
    fn live(&self) -> bool {
        self.dialog.is_connected()
            && self.dialog.owner_document().as_ref() == Some(&self.layer.document)
    }
    fn viewport(&self) -> Rect {
        let size = self
            .layer
            .document
            .document_element()
            .map_or(Size::ZERO, |root| {
                Size::new(root.client_width() as f32, root.client_height() as f32)
            });
        Rect::new(Point::ZERO, size)
    }

    fn bounds(&mut self) -> Result<Rect, JsValue> {
        let viewport = self.viewport();
        if self.drag.as_ref().is_some_and(|drag| {
            drag.viewport != viewport
                || drag.top_revision != self.layer.stack.borrow().top_revision()
                || !self.dialog.contains(Some(&drag.handle))
                || !drag.handle.has_pointer_capture(drag.pointer)
        }) {
            self.cancel_drag();
        }
        let Modal::Drawer { model, .. } = &self.model else {
            return Ok(rect(&self.dialog));
        };
        if let Some(panel) = model.panel_rect(viewport) {
            layout_panel(&self.dialog, panel)?;
        }
        Ok(viewport)
    }

    fn start_drag(&mut self, handle: &Element, pointer: &PointerEvent) -> bool {
        let stack = self.layer.stack.borrow();
        if !self.live()
            || !self.dialog.open()
            || !self.model.is_open()
            || stack.top_node() != Some(self.node)
            || self.drag.is_some()
            || !pointer.is_primary()
            || pointer.button() != 0
            || !pointer.is_trusted()
            || !self.dialog.contains(Some(handle))
            || handle.set_pointer_capture(pointer.pointer_id()).is_err()
        {
            return false;
        }
        self.drag = Some(Drag::new(
            handle,
            pointer,
            self.viewport(),
            stack.top_revision(),
        ));
        true
    }

    fn update_drag(&mut self, pointer: &PointerEvent, release: bool) -> Option<DrawerDrag> {
        let Modal::Drawer { side, .. } = self.model else {
            return None;
        };
        if pointer.pointer_type() == "mouse" {
            let primary_release = release && pointer.button() == 0 && pointer.buttons() == 0;
            if !primary_release && pointer.buttons() & 1 == 0 {
                // In a chord, releasing the primary button arrives as a move.
                self.cancel_drag();
                return None;
            }
            if release && !primary_release {
                return None;
            }
        }
        if !self.live() || !self.dialog.open() || self.bounds().is_err() {
            self.cancel_drag();
        }
        let drag = self.drag.as_mut()?;
        let outward = drag.sample(side, pointer);
        if release {
            let release = outward.map(|outward_distance| drag.release(outward_distance, pointer));
            self.cancel_drag();
            release
        } else {
            drag.translate(&self.dialog, side, outward);
            None
        }
    }

    fn cancel_drag(&mut self) {
        if let Some(drag) = self.drag.take() {
            let _ = self.dialog.style().remove_property("translate");
            let _ = drag.handle.release_pointer_capture(drag.pointer);
            self.layer.pointer.set(Some(drag.pointer));
        }
    }

    fn controls(&mut self) -> Result<(), JsValue> {
        let nodes = self.dialog.query_selector_all("*")?;
        let mut known = self.layer.elements();
        known.extend(self.controls.clone());
        let mut controls = Vec::new();
        for i in 0..nodes.length() {
            if let Some(element) = nodes
                .item(i)
                .and_then(|n| n.dyn_into::<HtmlElement>().ok())
                .filter(usable)
            {
                controls.push((self.layer.identity(&element, &known), element));
            }
        }
        // Stable DOM order for zero/negative tabindex; positive stops go first.
        controls.sort_by_key(|(_, e)| (e.tab_index() <= 0, e.tab_index().max(0)));
        self.controls = controls;
        Ok(())
    }
    fn refresh(&mut self) -> Result<Option<HtmlElement>, JsValue> {
        if self.opening.is_some() && !self.model.is_open() && self.dialog.matches(":modal")? {
            self.commit_open()?;
            return Ok(None);
        }
        if !self.model.is_open() {
            return Ok(None);
        }
        self.controls()?;
        let bounds = self.bounds()?;
        self.refresh_model(bounds);
        if self.opening.is_none()
            && !self.layer.restoring.get()
            && self.dialog.matches(":modal")?
            && self.layer.stack.borrow().top_node() == Some(self.node)
            && !self
                .layer
                .foreign_native_modal(None, Some(self.dialog.as_ref()))
        {
            let active = self.layer.document.active_element();
            if !active.as_ref().is_some_and(|e| {
                e == self.dialog.as_ref()
                    || self
                        .controls
                        .iter()
                        .any(|(_, control)| e == control.as_ref())
            }) {
                let first = self
                    .controls
                    .iter()
                    .find(|(_, e)| tabbable(e))
                    .map(|(_, e)| e.clone())
                    .unwrap_or_else(|| self.dialog.clone().unchecked_into());
                return Ok(Some(first));
            }
        }
        Ok(None)
    }
    fn tab(&mut self, reverse: bool) -> Result<HtmlElement, JsValue> {
        self.refresh()?;
        let stops: Vec<_> = self
            .controls
            .iter()
            .map(|(_, e)| e)
            .filter(|e| tabbable(e))
            .collect();
        let active = self.layer.document.active_element();
        let current = stops
            .iter()
            .position(|e| active.as_ref().is_some_and(|a| a == e.as_ref()));
        let next = match (current, reverse) {
            (_, _) if stops.is_empty() => return Ok(self.dialog.clone().unchecked_into()),
            (Some(i), true) => (i + stops.len() - 1) % stops.len(),
            (Some(i), false) => (i + 1) % stops.len(),
            (None, true) => stops.len() - 1,
            (None, false) => 0,
        };
        Ok(stops[next].clone())
    }
    fn prepare_open(&mut self, trigger: Option<HtmlElement>) -> Result<bool, JsValue> {
        if self.disposed || self.model.is_open() || self.opening.is_some() {
            return Ok(false);
        }
        if !self.live() {
            return Err(JsValue::from_str("Dialog must be mounted before opening"));
        }
        if trigger
            .as_ref()
            .is_some_and(|e| e.owner_document().as_ref() != Some(&self.layer.document))
        {
            return Ok(false);
        }
        let opener = trigger
            .clone()
            .or_else(|| self.layer.document.active_element()?.dyn_into().ok());
        let known = self.layer.elements();
        let opener = opener
            .filter(usable)
            .map(|e| (self.layer.identity(&e, &known), e));
        if trigger.is_some()
            && (opener.is_none()
                || self
                    .layer
                    .stack
                    .borrow()
                    .top()
                    .is_some_and(|top| !top.owned.contains(&opener.as_ref().unwrap().0)))
        {
            return Ok(false);
        }
        let reason = if trigger.is_some() {
            DialogOpenReason::Trigger(opener.as_ref().unwrap().0)
        } else {
            DialogOpenReason::Programmatic {
                return_focus: opener.as_ref().map(|(id, _)| *id),
            }
        };
        if matches!(self.model, Modal::Drawer { .. }) {
            self.bounds()?;
        }
        self.life = self.life.checked_add(1).expect("Dialog life exhausted");
        self.opening = Some(reason);
        self.opener = opener;
        Ok(true)
    }

    fn commit_open(&mut self) -> Result<bool, JsValue> {
        if self.model.is_open() {
            return Ok(true);
        }
        let Some(reason) = self.opening else {
            return Ok(false);
        };
        self.controls()?;
        let bounds = self.bounds()?;
        let opened = self.model.open(
            &mut self.layer.stack.borrow_mut(),
            reason,
            bounds,
            self.controls.iter().map(|(id, _)| *id).collect(),
        );
        Ok(opened.is_some())
    }

    fn initial_focus(&self) -> Option<HtmlElement> {
        (self.layer.stack.borrow().top_node() == Some(self.node)
            && !self
                .layer
                .foreign_native_modal(None, Some(self.dialog.as_ref())))
        .then(|| {
            self.controls
                .iter()
                .find(|(_, element)| element.has_attribute("autofocus"))
                .or_else(|| {
                    self.controls
                        .iter()
                        .find(|(_, element)| element.tab_index() >= 0)
                })
                .or_else(|| self.controls.first())
                .map(|(_, e)| e.clone())
                .unwrap_or_else(|| self.dialog.clone().unchecked_into())
        })
    }

    fn refresh_model(&self, bounds: Rect) {
        self.model.refresh(
            &mut self.layer.stack.borrow_mut(),
            bounds,
            self.controls.iter().map(|(id, _)| *id).collect(),
        );
    }

    fn prepare_close(&mut self, dismissal: Dismissal) -> Option<CloseEffect> {
        if !self.model.is_open() {
            return None;
        }
        // Refresh parent ownership first via Layer::refresh before reaching here.
        let _ = self.controls();
        if let Ok(bounds) = self.bounds() {
            self.refresh_model(bounds);
        }
        let mut elements = self.layer.elements();
        elements.extend(self.opener.clone());
        elements.extend(self.controls.clone());
        let active = self
            .layer
            .document
            .active_element()
            .and_then(|e| e.dyn_into::<HtmlElement>().ok());
        let was_top = self.layer.stack.borrow().top_node() == Some(self.node)
            && !self
                .layer
                .foreign_native_modal(None, Some(self.dialog.as_ref()));
        let closed = {
            let mut stack = self.layer.stack.borrow_mut();
            let eligible = |id| {
                elements.iter().any(|(node, e)| {
                    *node == id
                        && usable(e)
                        && (self.controls.iter().any(|(n, _)| *n == id)
                            || !self.dialog.contains(Some(e)))
                })
            };
            match dismissal {
                Dismissal::Request(request) => {
                    WebDrawerClosed::Dialog(self.model.close(&mut stack, request, eligible)?)
                }
                Dismissal::Drag(drag) => {
                    let Modal::Drawer { model, .. } = &mut self.model else {
                        return None;
                    };
                    let panel = self.dialog.unchecked_ref();
                    match model.settle_drag(&mut stack, self.node, drag, |id| {
                        if id == self.node {
                            usable(panel)
                        } else {
                            eligible(id)
                        }
                    })? {
                        DrawerDragSettled::Closed { refocus } => WebDrawerClosed::Drag { refocus },
                        DrawerDragSettled::Open => return None,
                    }
                }
            }
        };
        self.cancel_drag();
        self.opening = None;
        self.opener = None;
        self.controls.clear();
        let restore = closed
            .refocus()
            .and_then(|id| elements.into_iter().find(|(n, _)| *n == id))
            .map(|(_, element)| element);
        Some(CloseEffect {
            life: self.life,
            top_revision: self.layer.stack.borrow().top_revision(),
            disposed: self.disposed,
            layer: self.layer.clone(),
            dialog: self.dialog.clone(),
            trigger: self.trigger.clone(),
            callback: self.callback.clone(),
            closed,
            restore,
            covered_focus: (!was_top).then_some(active).flatten(),
            was_top,
        })
    }
}

struct CloseEffect {
    life: u64,
    top_revision: u64,
    disposed: bool,
    layer: Rc<Layer>,
    dialog: HtmlDialogElement,
    trigger: Option<HtmlElement>,
    callback: Option<CloseCallback>,
    closed: WebDrawerClosed,
    restore: Option<HtmlElement>,
    covered_focus: Option<HtmlElement>,
    was_top: bool,
}

impl CloseEffect {
    fn apply(self, owner: &Rc<RefCell<Projection>>) {
        let current = || {
            let p = owner.borrow();
            p.life == self.life && p.disposed == self.disposed
        };
        self.layer.focus_effect(|| self.dialog.close());
        if current() {
            set_expanded(self.trigger.as_ref(), false);
        }
        if current() && self.layer.stack.borrow().top_revision() == self.top_revision {
            self.layer.focus_effect(|| self.restore_focus());
        }
        if let Some(callback) = self.callback {
            callback(self.closed);
        }
    }

    fn restore_focus(&self) {
        let active = self.layer.document.active_element();
        // Native close may restore its cached opener even for covered removal.
        // If a foreign native modal owns current focus, let it keep it.
        if self.was_top
            && active.as_ref().and_then(native_modal).is_some_and(|modal| {
                self.layer
                    .top()
                    .is_none_or(|top| top.borrow().dialog.unchecked_ref::<Element>() != &modal)
            })
        {
            return;
        }
        let target = if self.was_top {
            self.restore.as_ref()
        } else {
            self.covered_focus
                .as_ref()
                .filter(|e| !self.dialog.contains(Some(*e)))
        };
        if let Some(target) = target.filter(|e| usable(e)) {
            let _ = target.focus();
        } else if self.was_top {
            // Native restoration may choose an opener the model rejected.
            // Keep focus on valid controls in a surviving modal.
            if let Some(active) = active.and_then(|e| e.dyn_into::<HtmlElement>().ok()) {
                let valid_survivor = usable(&active) && native_modal(&active).is_some();
                if !valid_survivor {
                    let _ = active.blur();
                }
            }
        }
    }
}

fn open(owner: &Rc<RefCell<Projection>>, trigger: Option<HtmlElement>) -> Result<bool, JsValue> {
    let layer = owner
        .try_borrow()
        .map_err(|_| JsValue::from_str("Dialog transition in progress"))?
        .layer
        .clone();
    layer.refresh();
    let (dialog, life) = {
        let mut p = owner
            .try_borrow_mut()
            .map_err(|_| JsValue::from_str("Dialog transition in progress"))?;
        if !p.prepare_open(trigger)? {
            return Ok(false);
        }
        (p.dialog.clone(), p.life)
    };
    // showModal adds this dialog to the native top layer before dispatching
    // focus. Leave the owner available so the focus listener, or a nested
    // open's layer refresh, can commit this entry before the nested entry.
    let shown = dialog.show_modal();
    let mut p = owner.borrow_mut();
    if p.life != life || p.opening.is_none() || p.disposed {
        return shown.map(|()| true);
    }
    let completed = shown.and_then(|()| {
        if !p.live() || !dialog.matches(":modal")? {
            return Ok(false);
        }
        p.commit_open()
    });
    if matches!(completed, Ok(true)) {
        p.opening = None;
        let trigger = p.trigger.clone();
        drop(p);
        set_expanded(trigger.as_ref(), true);
        let initial = {
            let p = owner.borrow();
            if p.life == life
                && !p.disposed
                && p.live()
                && p.model.is_open()
                && dialog.matches(":modal").unwrap_or(false)
            {
                p.initial_focus()
            } else {
                None
            }
        };
        if let Some(initial) = initial {
            layer.focus_effect(|| {
                let _ = initial.focus();
            });
        }
    } else if p.model.is_open() {
        let reason = if p.live() {
            DialogCloseRequest::Programmatic
        } else {
            DialogCloseRequest::Unmount
        };
        drop(p);
        finish(owner, reason, Some(life));
    } else {
        p.opening = None;
        p.opener = None;
        p.controls.clear();
        drop(p);
        // Leave any preexisting nonmodal native state alone if showModal threw.
        if dialog.matches(":modal").unwrap_or(false) {
            layer.focus_effect(|| dialog.close());
        }
    }
    completed
}

// All application notifications run after committing state, applying focus,
// and releasing RefCell borrows. Reentry gets a fresh life immediately.
fn finish(owner: &Rc<RefCell<Projection>>, request: DialogCloseRequest, life: Option<u64>) -> bool {
    finish_dismissal(owner, Dismissal::Request(request), life)
}

fn finish_dismissal(
    owner: &Rc<RefCell<Projection>>,
    dismissal: Dismissal,
    life: Option<u64>,
) -> bool {
    let result = {
        let Ok(mut p) = owner.try_borrow_mut() else {
            return false;
        };
        if life.is_some_and(|life| p.life != life) {
            return false;
        }
        p.prepare_close(dismissal)
    };
    if let Some(effect) = result {
        effect.apply(owner);
        true
    } else {
        false
    }
}

/// Explicit application close after validation. Enter/content clicks have no
/// implied confirmation. Control arguments must be live owned DOM elements.
pub enum WebDialogCloseRequest {
    CloseControl(HtmlElement),
    Cancel(HtmlElement),
    Confirm(HtmlElement),
    Programmatic,
}

/// Bounded browser-only modal. Owns the transferred content, visible heading,
/// optional description and native Close button. Keep this owner alive; Drop
/// unmounts and removes every owned listener. Use one layer per document.
/// No shared-tree walker, portal/SSR, animation or form-submit integration.
pub struct WebDialog {
    projection: Rc<RefCell<Projection>>,
    listeners: Vec<Listener>,
    trigger_attributes: Vec<(&'static str, Option<String>)>,
}
impl WebDialog {
    pub fn new(
        layer: &WebDialogLayer,
        title: &str,
        description: Option<&str>,
        content: Element,
        trigger: Option<HtmlElement>,
    ) -> Result<Self, JsValue> {
        Self::mount(layer, title, description, content, trigger, None)
    }

    pub(crate) fn new_drawer(
        layer: &WebDialogLayer,
        title: &str,
        description: Option<&str>,
        content: Element,
        trigger: Option<HtmlElement>,
        side: Side,
        extent: f32,
    ) -> Result<Self, JsValue> {
        Self::mount(
            layer,
            title,
            description,
            content,
            trigger,
            Some((side, extent)),
        )
    }

    /// Dim and blur the page behind this modal as `scrim` says, in place of
    /// its default. Removing the element's `style` attribute restores it.
    pub fn set_scrim(&self, scrim: Scrim) -> Result<(), JsValue> {
        let style = self.element().style();
        style.set_property(BACKDROP_ALPHA, &scrim.alpha.to_string())?;
        style.set_property(BACKDROP_FILTER, &format!("blur({}px)", scrim.blur))
    }
    fn mount(
        layer: &WebDialogLayer,
        title: &str,
        description: Option<&str>,
        content: Element,
        trigger: Option<HtmlElement>,
        drawer: Option<(Side, f32)>,
    ) -> Result<Self, JsValue> {
        if title.trim().is_empty() {
            return Err(JsValue::from_str("Dialog requires a nonempty heading"));
        }
        let document = &layer.0.document;
        if content.owner_document().as_ref() != Some(document)
            || trigger
                .as_ref()
                .is_some_and(|t| t.owner_document().as_ref() != Some(document))
        {
            return Err(JsValue::from_str(
                "Dialog content and trigger must belong to its document",
            ));
        }
        let dialog: HtmlDialogElement = document.create_element("dialog")?.dyn_into()?;
        let node = (layer.0.allocate.borrow_mut())(dialog.unchecked_ref());
        thread_local! { static NEXT: Cell<u64> = const { Cell::new(0) }; }
        let serial = NEXT.with(|n| {
            let next = n.get().checked_add(1).expect("Dialog id exhausted");
            n.set(next);
            next
        });
        let class = if drawer.is_some() {
            "mikui-drawer"
        } else {
            "mikui-dialog"
        };
        let id = format!("{class}-{serial}");
        dialog.set_id(&id);
        dialog.set_class_name(class);
        dialog.set_attribute("aria-modal", "true")?;
        dialog.set_attribute("tabindex", "-1")?;
        // The shared layer owns dismissal, including Escape while a foreign
        // overlay is above this native modal.
        dialog.set_attribute("closedby", "none")?;
        let (handle, body) = if let Some((side, _)) = drawer {
            let handle = drawer_handle(document, &dialog, side)?;
            let body = document.create_element("div")?;
            body.set_attribute("style", "padding:24px")?;
            dialog.append_child(&body)?;
            (Some(handle), body)
        } else {
            dialog.set_attribute("style", "box-sizing:border-box;width:min(512px,calc(100vw - 32px));max-width:calc(100vw - 32px);max-height:calc(100dvh - 32px);overflow:auto;padding:24px;border:1px solid var(--border,#ddd);border-radius:8px;background:var(--background,white);color:var(--foreground,#111)")?;
            (None, dialog.clone().unchecked_into())
        };
        let heading = document.create_element("h2")?;
        heading.set_id(&format!("{id}-title"));
        heading.set_text_content(Some(title));
        dialog.set_attribute("aria-labelledby", &heading.id())?;
        body.append_child(&heading)?;
        if let Some(description) = description.filter(|s| !s.trim().is_empty()) {
            let text = document.create_element("p")?;
            text.set_id(&format!("{id}-description"));
            text.set_text_content(Some(description));
            dialog.set_attribute("aria-describedby", &text.id())?;
            body.append_child(&text)?;
        }
        let close: HtmlElement = document.create_element("button")?.dyn_into()?;
        close.set_attribute("type", "button")?;
        close.set_attribute(
            if drawer.is_some() {
                "data-drawer-close"
            } else {
                "data-dialog-close"
            },
            "",
        )?;
        close.set_text_content(Some("Close"));
        body.append_child(&close)?;
        body.append_child(&content)?;
        let projection = Rc::new(RefCell::new(Projection {
            layer: layer.0.clone(),
            node,
            model: drawer.map_or_else(
                || Modal::Dialog(Dialog::new(node)),
                |(side, extent)| Modal::Drawer {
                    model: Drawer::new(node).side(side).extent(extent),
                    side,
                },
            ),
            drag: None,
            dialog: dialog.clone(),
            close: close.clone(),
            controls: Vec::new(),
            opener: None,
            trigger: trigger.clone(),
            life: 0,
            opening: None,
            disposed: false,
            callback: None,
        }));
        let mut owner = Self {
            projection,
            listeners: Vec::new(),
            trigger_attributes: Vec::new(),
        };
        if let Some(trigger) = &trigger {
            for (name, value) in [
                ("aria-haspopup", "dialog"),
                ("aria-controls", id.as_str()),
                ("aria-expanded", "false"),
            ] {
                owner
                    .trigger_attributes
                    .push((name, trigger.get_attribute(name)));
                trigger.set_attribute(name, value)?;
            }
            let trigger = trigger.clone();
            owner.listen(trigger.clone().into(), "click", move |p, event| {
                let layer = p.borrow().layer.clone();
                if !event.default_prevented()
                    && layer.dispatch_top.get(event.unchecked_ref()).as_string() == layer.token()
                {
                    if let Err(error) = open(p, Some(trigger.clone())) {
                        web_sys::console::error_1(&error);
                    }
                }
            })?;
        }
        owner.listen(close.clone().into(), "click", move |p, event| {
            let layer = p.borrow().layer.clone();
            if event.default_prevented()
                || layer.dispatch_top.get(event.unchecked_ref()).as_string() != layer.token()
                || layer.foreign_native_input(&event)
            {
                return;
            }
            let node = {
                let mut p = p.borrow_mut();
                let _ = p.refresh();
                p.controls
                    .iter()
                    .find(|(_, e)| e == &close)
                    .map(|(id, _)| *id)
            };
            if let Some(node) = node {
                finish(p, DialogCloseRequest::CloseControl(node), None);
            }
        })?;
        if let Some(handle) = handle {
            owner.listen(handle.clone().into(), "pointerdown", move |p, event| {
                let Some(pointer) = event.dyn_ref::<PointerEvent>() else {
                    return;
                };
                let layer = p.borrow().layer.clone();
                if !event.default_prevented()
                    && layer.dispatch_top.get(event.unchecked_ref()).as_string() == layer.token()
                    && event.target().as_ref() == Some(handle.as_ref())
                    && p.borrow_mut().start_drag(&handle, pointer)
                {
                    consume(&event);
                }
            })?;
        }
        if drawer.is_some() {
            for name in [
                "pointermove",
                "pointerup",
                "pointercancel",
                "lostpointercapture",
            ] {
                owner.listen(dialog.clone().into(), name, move |p, event| {
                    let Some(pointer) = event.dyn_ref::<PointerEvent>().filter(|p| p.is_trusted())
                    else {
                        return;
                    };
                    let mut projection = p.borrow_mut();
                    if !projection
                        .drag
                        .as_ref()
                        .is_some_and(|drag| drag.pointer == pointer.pointer_id())
                    {
                        return;
                    }
                    consume(&event);
                    if matches!(name, "pointercancel" | "lostpointercapture") {
                        projection.cancel_drag();
                        if name == "pointercancel" {
                            projection.layer.pointer.set(None);
                        }
                    } else if let Some(drag) = projection.update_drag(pointer, name == "pointerup")
                    {
                        let life = projection.life;
                        drop(projection);
                        finish_dismissal(p, Dismissal::Drag(drag), Some(life));
                    }
                })?;
            }
        }
        owner.listen(dialog.clone().into(), "cancel", |_, event| {
            // Fallback for browsers without closedby support.
            event.prevent_default();
        })?;
        owner.listen(dialog.clone().into(), "close", |p, _| {
            // A queued close event belongs to the old life; an open native
            // dialog proves it must not close a synchronous reopen.
            if !p.borrow().dialog.open() {
                finish(p, DialogCloseRequest::Programmatic, None);
            }
        })?;
        document
            .body()
            .ok_or_else(|| JsValue::from_str("Dialog requires document.body"))?
            .append_child(&dialog)?;
        layer.0.mounts.borrow_mut().insert(
            node,
            Mount {
                dialog,
                owner: Rc::downgrade(&owner.projection),
            },
        );
        Ok(owner)
    }
    fn listen(
        &mut self,
        target: EventTarget,
        name: &'static str,
        handler: impl Fn(&Rc<RefCell<Projection>>, Event) + 'static,
    ) -> Result<(), JsValue> {
        let weak = Rc::downgrade(&self.projection);
        let callback = Closure::wrap(Box::new(move |event| {
            if let Some(p) = weak.upgrade() {
                handler(&p, event);
            }
        }) as Box<dyn Fn(Event)>);
        target.add_event_listener_with_callback(name, callback.as_ref().unchecked_ref())?;
        self.listeners.push((target, name, callback, false));
        Ok(())
    }
    pub fn element(&self) -> HtmlDialogElement {
        self.projection.borrow().dialog.clone()
    }
    pub fn close_button(&self) -> HtmlElement {
        self.projection.borrow().close.clone()
    }
    pub fn is_open(&self) -> bool {
        self.projection.borrow().model.is_open()
    }

    pub(crate) fn is_uncovered(&self) -> bool {
        let p = self.projection.borrow();
        let top = p.layer.stack.borrow().top_node();
        top.is_none_or(|top| top == p.node)
    }

    pub(crate) fn matches_input_snapshot(&self, event: &Event) -> bool {
        self.projection.borrow().layer.matches_input_snapshot(event)
    }
    /// A life token for discarding pending application completions after reopen.
    pub fn generation(&self) -> Option<u64> {
        let p = self.projection.borrow();
        p.model.is_open().then_some(p.life)
    }
    pub fn open(&self) -> Result<bool, JsValue> {
        self.open_with(None)
    }
    pub fn open_from(&self, trigger: &HtmlElement) -> Result<bool, JsValue> {
        self.open_with(Some(trigger.clone()))
    }
    fn open_with(&self, trigger: Option<HtmlElement>) -> Result<bool, JsValue> {
        open(&self.projection, trigger)
    }
    /// Explicitly refresh after host content/eligibility changes. An observer
    /// also refreshes on DOM mutations; focus is repaired only at the top.
    pub fn refresh(&self) {
        let layer = self.projection.borrow().layer.clone();
        layer.refresh();
    }
    pub fn close(&self) -> bool {
        self.refresh();
        finish(&self.projection, DialogCloseRequest::Programmatic, None)
    }
    pub fn request_close(&self, generation: u64, request: WebDialogCloseRequest) -> bool {
        self.refresh();
        if matches!(request, WebDialogCloseRequest::Programmatic) {
            return finish(
                &self.projection,
                DialogCloseRequest::Programmatic,
                Some(generation),
            );
        }
        let request = {
            let p = self.projection.borrow();
            let (element, kind) = match request {
                WebDialogCloseRequest::Programmatic => unreachable!(),
                WebDialogCloseRequest::CloseControl(e) => (e, 0),
                WebDialogCloseRequest::Cancel(e) => (e, 1),
                WebDialogCloseRequest::Confirm(e) => (e, 2),
            };
            let Some((node, _)) = p.controls.iter().find(|(_, e)| e == &element) else {
                return false;
            };
            match kind {
                0 => DialogCloseRequest::CloseControl(*node),
                1 => DialogCloseRequest::Cancel(*node),
                _ => DialogCloseRequest::Confirm(*node),
            }
        };
        finish(&self.projection, request, Some(generation))
    }
    pub fn on_close(&self, callback: impl Fn(DialogClosed) + 'static) {
        self.on_modal_close(move |closed| {
            if let WebDrawerClosed::Dialog(closed) = closed {
                callback(closed);
            }
        });
    }

    pub(crate) fn on_modal_close(&self, callback: impl Fn(WebDrawerClosed) + 'static) {
        self.projection.borrow_mut().callback = Some(Rc::new(callback));
    }
    pub(crate) fn unmount(&self) {
        let (layer, node, dialog) = {
            let mut p = self.projection.borrow_mut();
            if p.disposed {
                return;
            }
            p.disposed = true;
            (p.layer.clone(), p.node, p.dialog.clone())
        };
        finish(&self.projection, DialogCloseRequest::Unmount, None);
        layer.mounts.borrow_mut().remove(&node);
        if dialog.matches(":modal").unwrap_or(false) {
            layer.focus_effect(|| dialog.close());
        }
        dialog.remove();
    }
}

impl Drop for WebDialog {
    fn drop(&mut self) {
        remove_listeners(&mut self.listeners);
        self.unmount();
        let trigger = self.projection.borrow().trigger.clone();
        if let Some(trigger) = trigger {
            for (name, value) in &self.trigger_attributes {
                if let Some(value) = value {
                    let _ = trigger.set_attribute(name, value);
                } else {
                    let _ = trigger.remove_attribute(name);
                }
            }
        }
    }
}
