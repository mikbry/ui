//! The real Select in the document: a trigger button, a hidden input for the
//! form and, while it is open, a modal list in the browser's top layer. The
//! list and its rules are Core's; this measures, draws and drives them as
//! `@base-ui/react/select` 1.6.0 does.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
};

use mikui_core::components::{
    overlay::{self, Bounds},
    select::{
        self,
        position::{scroll_list, ListHold, ListInput, ListPlacement, ListSide},
        ListMetrics,
    },
};
use mikui_runtime::{ActionId, AppTree, Direction, FieldSlot, NodeId, NodeKind};
use mikui_style::measured::shadcn_nova::select_list;
use serde_json::Value;
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{
    Document, Element, Event, HtmlElement, HtmlInputElement, KeyboardEvent, MouseEvent, Node,
    PointerEvent,
};

use super::{
    view_geometry,
    windowed::{self, AttachedListener},
};

/// Time between two steps while the pointer rests on a scroll arrow.
const ARROW_STEP_MS: i32 = 40;
/// Scroll distances up to this count as the end.
const EDGE: f64 = 1.;
/// A closing animation that never reports its end is given this much longer.
const LEAVE_GRACE_MS: f64 = 100.;
/// A touch list this close to the window's width locks the page's scroll.
const TOUCH_GUTTER: f32 = 20.;

const CHEVRON_DOWN: &str = "m6 9 6 6 6-6";
const CHEVRON_UP: &str = "m18 15-6-6-6 6";

thread_local! {
    static HOSTS: RefCell<Vec<Weak<Host>>> = const { RefCell::new(Vec::new()) };
    static NEXT: Cell<u64> = const { Cell::new(0) };
    static SCROLL_LOCK: RefCell<ScrollLock> = RefCell::default();
}

#[derive(Default)]
struct ScrollLock {
    count: u32,
    saved: Option<(HtmlElement, Vec<Declaration>)>,
}

/// A property of an inline style: its name, value and priority.
type Declaration = (&'static str, String, String);

fn lock_scroll(document: &Document) {
    SCROLL_LOCK.with_borrow_mut(|lock| {
        lock.count += 1;
        if lock.count > 1 {
            return;
        }
        let Some(root) = document
            .document_element()
            .and_then(|root| root.dyn_into::<HtmlElement>().ok())
        else {
            return;
        };
        let scrollbar = document.default_view().is_some_and(|window| {
            window
                .inner_width()
                .ok()
                .and_then(|width| width.as_f64())
                .is_some_and(|width| width > f64::from(root.client_width()))
        });
        let style = root.style();
        let read = |name: &'static str| {
            let value = style.get_property_value(name).unwrap_or_default();
            (name, value, style.get_property_priority(name))
        };
        // Written with a variable, only the shorthand reads back; written apart,
        // the axes may read back only by themselves.
        let overflow = read("overflow");
        let mut own = match overflow.1.is_empty() {
            true => vec![read("overflow-x"), read("overflow-y")],
            false => vec![overflow],
        };
        own.push(read("scrollbar-gutter"));
        lock.saved = Some((root, own));
        // Keep the width of the page when its scrollbar goes away.
        if scrollbar {
            let _ = style.set_property("scrollbar-gutter", "stable");
        }
        let _ = style.set_property("overflow", "hidden");
    });
}

fn unlock_scroll() {
    SCROLL_LOCK.with_borrow_mut(|lock| {
        lock.count = lock.count.saturating_sub(1);
        if lock.count > 0 {
            return;
        }
        if let Some((root, own)) = lock.saved.take() {
            let style = root.style();
            // What the lock wrote; the shorthand takes both axes with it.
            for name in ["overflow", "scrollbar-gutter"] {
                let _ = style.remove_property(name);
            }
            for (name, value, priority) in own {
                if !value.is_empty() {
                    let _ = style.set_property_with_priority(name, &value, &priority);
                }
            }
        }
    });
}

/// Whether `root` wraps a real Select and its list.
pub(super) fn parts(tree: &AppTree, root: NodeId) -> Option<(NodeId, NodeId)> {
    overlay::parts(tree, root).filter(|&(_, panel)| select::is_list_panel(tree, panel))
}

/// Bring every mounted list of `owner` up to date with its tree.
pub(crate) fn refresh(owner: &Rc<RefCell<AppTree>>) {
    let hosts = HOSTS.with_borrow_mut(|hosts| {
        hosts.retain(|host| host.strong_count() > 0);
        hosts.iter().filter_map(Weak::upgrade).collect::<Vec<_>>()
    });
    for host in hosts {
        if Rc::ptr_eq(&host.owner, owner) {
            host.sync();
        }
    }
}

/// What the list keeps only while it is shown.
#[derive(Default)]
struct Shown {
    open: bool,
    placement: Option<ListPlacement>,
    input: Option<ListInput>,
    /// The list was opened by touch, or could not be aligned.
    plain: bool,
    touch: bool,
    locked: bool,
    listeners: Vec<AttachedListener>,
}

/// The mouse or finger between a press and its release.
#[derive(Default)]
struct Press {
    /// The button that opened the list is still down.
    opening: bool,
    /// When the button went down, by the event's own clock: a page that is busy
    /// with the list handles a quick release late.
    pressed_ms: f64,
    travel: f32,
    item: Option<select::ListItem>,
    touch: bool,
}

struct Host {
    owner: Rc<RefCell<AppTree>>,
    document: Document,
    root: NodeId,
    id: NodeId,
    panel_id: NodeId,
    list_id: String,
    wrapper: Element,
    button: HtmlElement,
    value: Element,
    input: HtmlInputElement,
    backdrop: HtmlElement,
    positioner: HtmlElement,
    panel: HtmlElement,
    arrows: [HtmlElement; 2],
    /// The elements of the list's nodes.
    nodes: RefCell<HashMap<NodeId, Element>>,
    shown: RefCell<Shown>,
    press: RefCell<Press>,
    /// The input holds a choice, which a form submits.
    chosen: Cell<bool>,
    /// A reset leaves it with one.
    built_chosen: Cell<bool>,
    /// The input had a name when the reset under way began.
    named_at_reset: Cell<bool>,
    /// The highlight that focus last followed, while the list is open.
    focused: Cell<Option<Option<usize>>>,
    classes: RefCell<String>,
    name: RefCell<Option<String>>,
    syncing: Cell<bool>,
    again: Cell<bool>,
    /// Which closing is in progress; an opening ends it.
    leaving: Cell<u32>,
    arrow_timer: Cell<Option<i32>>,
    /// The pointer, not a key, was what moved last.
    by_pointer: Cell<bool>,
}

fn element(document: &Document, tag: &str, class: &str) -> Result<HtmlElement, JsValue> {
    let element = document.create_element(tag)?.dyn_into::<HtmlElement>()?;
    if !class.is_empty() {
        element.set_class_name(class);
    }
    Ok(element)
}

fn chevron(document: &Document, class: &str, path: &str) -> Result<Element, JsValue> {
    let svg = Some("http://www.w3.org/2000/svg");
    let icon = document.create_element_ns(svg, "svg")?;
    for (name, value) in [
        ("viewBox", "0 0 24 24"),
        ("width", "16"),
        ("height", "16"),
        ("fill", "none"),
        ("stroke", "currentColor"),
        ("stroke-width", "2"),
        ("stroke-linecap", "round"),
        ("stroke-linejoin", "round"),
        ("aria-hidden", "true"),
        ("focusable", "false"),
    ] {
        icon.set_attribute(name, value)?;
    }
    if !class.is_empty() {
        icon.set_attribute("class", class)?;
    }
    let line = document.create_element_ns(svg, "path")?;
    line.set_attribute("d", path)?;
    icon.append_child(&line)?;
    Ok(icon)
}

pub(super) fn render(
    tree: &AppTree,
    root: NodeId,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let (id, panel_id) =
        parts(tree, root).ok_or_else(|| JsValue::from_str("Select without a list"))?;
    let node = tree
        .get(id)
        .ok_or_else(|| JsValue::from_str("stale Select"))?;
    let serial = NEXT.with(|next| {
        next.set(next.get() + 1);
        next.get()
    });
    let list_id = format!("mikui-select-list-{serial}");

    let wrapper: Element = element(document, "div", "select-root")?.into();
    let button = element(document, "button", node.class.raw())?;
    button.set_attribute("type", "button")?;
    let value = element(document, "span", "select-value")?;
    value.set_attribute("data-slot", "select-value")?;
    button.append_child(&value)?;
    button.append_child(&chevron(document, "select-icon", CHEVRON_DOWN)?.into())?;
    if let Some(NodeKind::Custom { props, .. }) = tree.get(id).map(|node| &node.kind) {
        if let Some(id) = props["id"].as_str() {
            button.set_id(id);
        }
    }

    let input = document
        .create_element("input")?
        .dyn_into::<HtmlInputElement>()?;
    input.set_class_name("select-input");
    input.set_tab_index(-1);
    input.set_attribute("aria-hidden", "true")?;
    input.set_attribute("data-slot", "select-input")?;

    let backdrop = element(document, "div", "select-backdrop")?;
    backdrop.set_attribute("role", "presentation")?;
    backdrop.set_attribute("popover", "manual")?;
    let positioner = element(document, "div", "select-positioner")?;
    positioner.set_attribute("popover", "manual")?;
    let panel = element(document, "div", "select-content")?;
    positioner.append_child(&panel)?;
    let arrows = [("up", CHEVRON_UP), ("down", CHEVRON_DOWN)].map(|(side, path)| {
        let arrow = element(document, "div", &format!("select-scroll-{side}"))?;
        arrow.set_attribute("aria-hidden", "true")?;
        arrow.set_attribute("data-slot", &format!("select-scroll-{side}-button"))?;
        arrow.append_child(&chevron(document, "", path)?.into())?;
        Ok::<_, JsValue>(arrow)
    });
    let [up, down] = arrows;

    wrapper.append_child(&button)?;
    wrapper.append_child(&positioner)?;
    wrapper.append_child(&input)?;
    wrapper.append_child(&backdrop)?;

    let host = Rc::new(Host {
        owner: owner.clone(),
        document: document.clone(),
        root,
        id,
        panel_id,
        list_id,
        wrapper: wrapper.clone(),
        button,
        value: value.into(),
        input,
        backdrop,
        positioner,
        panel,
        arrows: [up?, down?],
        nodes: RefCell::default(),
        shown: RefCell::default(),
        press: RefCell::default(),
        chosen: Cell::new(false),
        built_chosen: Cell::new(false),
        named_at_reset: Cell::new(false),
        focused: Cell::new(None),
        classes: RefCell::new(node.class.raw().to_owned()),
        name: RefCell::default(),
        syncing: Cell::new(false),
        again: Cell::new(false),
        leaving: Cell::new(0),
        arrow_timer: Cell::new(None),
        by_pointer: Cell::new(true),
    });
    host.project(tree)?;
    view_geometry::project(tree, id, &host.button)?;
    crate::live_update::record_node(owner, root, &wrapper);
    crate::live_update::record_node(owner, id, &host.button);
    host.wire()?;
    HOSTS.with_borrow_mut(|hosts| hosts.push(Rc::downgrade(&host)));
    Ok(wrapper)
}

/// What one event is about.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Trigger,
    Item(usize),
    Arrow(usize),
    Backdrop,
    List,
    Input,
    Outside,
}

impl Host {
    /// The listeners that live as long as the mounted Select. One of them
    /// keeps the host.
    fn wire(self: &Rc<Self>) -> Result<(), JsValue> {
        let wrapper = self.wrapper.clone();
        for name in [
            "pointerdown",
            "mousedown",
            "click",
            "pointermove",
            "pointerout",
            "keydown",
            "keyup",
            "focusout",
            "focusin",
            "change",
            "scroll",
        ] {
            let host = Rc::clone(self);
            let listener = Closure::<dyn Fn(Event)>::new(move |event: Event| host.on(name, &event));
            // Scrolling does not bubble.
            windowed::listen_for_element(&wrapper, &wrapper, name, name == "scroll", listener)?;
        }
        let window = self.document.default_view();
        let document: &web_sys::EventTarget = self.document.as_ref();
        let targets = [
            Some(("click", document, true)),
            Some(("reset", document, true)),
            // After the form's own listeners, which may cancel.
            window
                .as_ref()
                .map(|window| ("reset", window.as_ref(), false)),
        ];
        for (name, target, capture) in targets.into_iter().flatten() {
            let weak = Rc::downgrade(self);
            let listener = Closure::<dyn Fn(Event)>::new(move |event: Event| {
                if let Some(host) = weak.upgrade() {
                    match name {
                        "reset" if capture => host.reset(&event),
                        "reset" => host.reset_name(&event),
                        _ => host.label_press(&event),
                    }
                }
            });
            windowed::listen_for_element(&wrapper, target, name, capture, listener)?;
        }
        Ok(())
    }

    fn disabled(&self) -> bool {
        self.button.matches(":disabled").unwrap_or(false)
    }

    fn part(&self, event: &Event) -> Part {
        let Some(target) = event
            .target()
            .and_then(|target| target.dyn_into::<Node>().ok())
        else {
            return Part::Outside;
        };
        if self.button.contains(Some(&target)) {
            return Part::Trigger;
        }
        if self.input.is_same_node(Some(&target)) {
            return Part::Input;
        }
        if self.backdrop.is_same_node(Some(&target)) {
            return Part::Backdrop;
        }
        for (at, arrow) in self.arrows.iter().enumerate() {
            if arrow.contains(Some(&target)) {
                return Part::Arrow(at);
            }
        }
        if !self.positioner.contains(Some(&target)) {
            return Part::Outside;
        }
        let item = target
            .dyn_ref::<Element>()
            .cloned()
            .or_else(|| target.parent_element())
            .and_then(|element| element.closest("[role=option]").ok().flatten())
            .and_then(|option| self.items().iter().position(|item| *item == option));
        item.map_or(Part::List, Part::Item)
    }

    fn items(&self) -> Vec<Element> {
        let mut items = Vec::new();
        if let Ok(found) = self.panel.query_selector_all("[role=option]") {
            for at in 0..found.length() {
                if let Some(item) = found.item(at).and_then(|n| n.dyn_into::<Element>().ok()) {
                    items.push(item);
                }
            }
        }
        items
    }

    fn now(&self) -> f64 {
        self.document
            .default_view()
            .and_then(|window| window.performance())
            .map_or(0., |performance| performance.now())
    }

    fn highlighted(&self) -> Option<usize> {
        let tree = self.owner.try_borrow().ok()?;
        match &tree.get(self.id)?.kind {
            NodeKind::Custom { props, .. } => props["highlighted"].as_u64().map(|at| at as usize),
            _ => None,
        }
    }

    fn open(&self) -> bool {
        self.shown.borrow().open
    }

    /// Change the tree, show the change and then tell the application.
    fn change(self: &Rc<Self>, change: impl FnOnce(&mut AppTree) -> Option<ActionId>) {
        let before = (self.chosen.get(), self.input.value());
        let action = {
            let Ok(mut tree) = self.owner.try_borrow_mut() else {
                return;
            };
            change(&mut tree)
        };
        self.sync();
        // Other lists and overlays may have closed for this one.
        refresh(&self.owner);
        if let Err(error) = super::overlay::refresh_after_input(&self.owner) {
            web_sys::console::error_1(&error);
        }
        if let Some(action) = action {
            super::fire_action(&self.owner, action.index(), action.generation());
        }
        // As a form control says that the user changed it.
        if (self.chosen.get(), self.input.value()) != before {
            for name in ["input", "change"] {
                let init = web_sys::EventInit::new();
                init.set_bubbles(true);
                if let Ok(event) = Event::new_with_event_init_dict(name, &init) {
                    let _ = self.input.dispatch_event(&event);
                }
            }
        }
    }

    fn on(self: &Rc<Self>, name: &str, event: &Event) {
        let part = self.part(event);
        match name {
            "pointerdown" => self.pointer_down(event, part),
            "mousedown" => self.mouse_down(event, part),
            "click" => self.click(event, part),
            "pointermove" => self.pointer_move(event, part),
            "pointerout" => self.pointer_out(event, part),
            "keydown" => self.key(event, part),
            // A space released on the trigger would press it once more.
            "keyup" => {
                let space = event
                    .dyn_ref::<KeyboardEvent>()
                    .is_some_and(|key| key.key() == " ");
                if space && part == Part::Trigger {
                    event.prevent_default();
                }
            }
            "focusin" => {
                if part == Part::Input && !self.disabled() {
                    let _ = self.button.focus();
                }
            }
            "focusout" => self.focus_out(event),
            "change" => {
                if part == Part::Input {
                    self.autofill();
                }
            }
            "scroll" => self.scrolled(),
            _ => {}
        }
    }

    fn list_item(&self, at: usize) -> Option<select::ListItem> {
        let tree = self.owner.try_borrow().ok()?;
        select::list_item(&tree, self.id, at)
    }

    /// Whether another option now stands where the press found its own.
    fn moved_away(&self, pressed: &select::ListItem) -> bool {
        self.list_item(pressed.index).as_ref() != Some(pressed)
    }

    fn pointer_down(self: &Rc<Self>, event: &Event, part: Part) {
        let Some(pointer) = event.dyn_ref::<PointerEvent>() else {
            return;
        };
        let item = match part {
            Part::Item(at) => self.list_item(at),
            _ => None,
        };
        let mut press = self.press.borrow_mut();
        press.touch = pointer.pointer_type() == "touch";
        press.item = item;
    }

    fn mouse_down(self: &Rc<Self>, event: &Event, part: Part) {
        let Some(mouse) = event.dyn_ref::<MouseEvent>() else {
            return;
        };
        if mouse.button() != 0 {
            return;
        }
        match part {
            Part::Trigger if !self.disabled() => {
                // Focus goes to the list, or stays on the trigger, from here.
                event.prevent_default();
                let was_open = self.open();
                let touch = self.press.borrow().touch;
                if !was_open {
                    let _ = self.button.focus();
                    self.shown.borrow_mut().touch = touch;
                    let mut press = self.press.borrow_mut();
                    press.opening = true;
                    press.pressed_ms = event.time_stamp();
                    press.travel = 0.;
                    press.item = None;
                }
                let id = self.id;
                self.change(|tree| select::toggle(tree, id));
            }
            // A finger closes the list with its tap, a mouse with its press.
            Part::Backdrop => {
                event.prevent_default();
                if !self.press.borrow().touch {
                    self.close();
                }
            }
            // The list keeps the focus where it is.
            Part::Arrow(_) => event.prevent_default(),
            _ => {}
        }
    }

    fn close(self: &Rc<Self>) {
        let id = self.id;
        self.change(|tree| select::close(tree, id));
    }

    fn click(self: &Rc<Self>, event: &Event, part: Part) {
        let Some(mouse) = event.dyn_ref::<MouseEvent>() else {
            return;
        };
        // A keyboard, an assistive technology or a script, which press nothing.
        let virtual_click = mouse.detail() == 0;
        match part {
            Part::Trigger => {
                if virtual_click && !self.disabled() {
                    self.shown.borrow_mut().touch = false;
                    let id = self.id;
                    self.change(|tree| select::toggle(tree, id));
                }
            }
            Part::Input => {}
            _ => {
                // The list may stand inside a `<label>` or a clickable card.
                event.prevent_default();
                event.stop_propagation();
                match part {
                    Part::Item(at) => {
                        let pressed = self.press.borrow_mut().item.take();
                        let held =
                            pressed.is_some_and(|item| item.index == at && !self.moved_away(&item));
                        if held || virtual_click {
                            let id = self.id;
                            self.change(|tree| select::select(tree, id, at));
                        }
                    }
                    Part::Backdrop => self.close(),
                    _ => {}
                }
            }
        }
    }

    fn pointer_move(self: &Rc<Self>, event: &Event, part: Part) {
        let Some(pointer) = event.dyn_ref::<PointerEvent>() else {
            return;
        };
        if !self.open() || pointer.pointer_type() == "touch" {
            return;
        }
        self.by_pointer.set(true);
        match part {
            Part::Item(at) => {
                if pointer.buttons() & 1 != 0 {
                    self.press.borrow_mut().travel += pointer.movement_y() as f32;
                }
                if self.highlighted() != Some(at) {
                    let id = self.id;
                    self.change(|tree| {
                        select::hover(tree, id, Some(at));
                        None
                    });
                }
            }
            Part::Arrow(at)
                if (pointer.movement_x() != 0 || pointer.movement_y() != 0)
                    && self.arrow_timer.get().is_none() =>
            {
                self.clear_highlight();
                self.arm_arrow(at);
            }
            _ => {}
        }
    }

    fn clear_highlight(self: &Rc<Self>) {
        if self.highlighted().is_some() {
            let id = self.id;
            self.change(|tree| {
                select::hover(tree, id, None);
                None
            });
        }
    }

    fn pointer_out(self: &Rc<Self>, event: &Event, part: Part) {
        let Some(pointer) = event.dyn_ref::<PointerEvent>() else {
            return;
        };
        let into = pointer
            .related_target()
            .and_then(|target| target.dyn_into::<Node>().ok());
        if let Part::Arrow(at) = part {
            if !self.arrows[at].contains(into.as_ref()) {
                self.stop_arrow();
            }
        }
        if !self.open() || pointer.pointer_type() == "touch" {
            return;
        }
        if let Part::Item(at) = part {
            // As in the reference: a list that scrolls under a resting pointer
            // drops the highlight, one that a key scrolled keeps it. A move to
            // another item highlights that one right after.
            let within = self
                .items()
                .get(at)
                .is_some_and(|item| item.contains(into.as_ref()));
            let onto_item = self.items().iter().any(|item| {
                into.as_ref()
                    .is_some_and(|into| item.is_same_node(Some(into)))
            });
            if self.by_pointer.get() && !within && !onto_item {
                self.clear_highlight();
            }
        }
    }

    fn key(self: &Rc<Self>, event: &Event, part: Part) {
        let Some(key) = event.dyn_ref::<KeyboardEvent>() else {
            return;
        };
        if event.default_prevented()
            || key.is_composing()
            || key.ctrl_key()
            || key.meta_key()
            || key.alt_key()
            || matches!(part, Part::Outside | Part::Input)
            || self.disabled()
        {
            return;
        }
        self.by_pointer.set(false);
        let name = key.key();
        let open = self.open();
        let id = self.id;
        let consume = || {
            event.prevent_default();
            event.stop_propagation();
        };
        if name == "Tab" {
            if open {
                // From the trigger, the browser finds the next stop.
                let _ = self.button.focus();
                if key.shift_key() {
                    consume();
                }
                self.close();
            }
            return;
        }
        if key.repeat() && matches!(name.as_str(), "Enter" | " " | "Escape") {
            consume();
            return;
        }
        let mut characters = name.chars();
        if let (Some(character), None) = (characters.next(), characters.next()) {
            let mut found = None;
            let now = self.now();
            self.change(|tree| {
                found = select::typeahead(tree, id, character, now);
                found.flatten()
            });
            if found.is_some() {
                consume();
                return;
            }
        }
        let handled = match name.as_str() {
            "Enter" | " " | "ArrowDown" | "ArrowUp" => true,
            "Home" | "End" | "Escape" => open,
            _ => false,
        };
        if handled {
            consume();
            if !open {
                self.shown.borrow_mut().touch = false;
            }
            self.change(|tree| select::key_down(tree, id, &name));
        }
    }

    fn focus_out(self: &Rc<Self>, event: &Event) {
        let next = event
            .dyn_ref::<web_sys::FocusEvent>()
            .and_then(web_sys::FocusEvent::related_target)
            .and_then(|target| target.dyn_into::<Node>().ok());
        let Some(next) = next else { return };
        if self.wrapper.contains(Some(&next)) {
            return;
        }
        let id = self.id;
        if let Ok(mut tree) = self.owner.try_borrow_mut() {
            select::clear_typeahead(&mut tree, id);
        }
        if self.open() {
            self.close();
        }
    }

    /// A press on a label of the trigger focuses it, and opens nothing.
    fn label_press(self: &Rc<Self>, event: &Event) {
        let Some(target) = event
            .target()
            .and_then(|target| target.dyn_into::<Element>().ok())
        else {
            return;
        };
        if self.wrapper.contains(Some(&target)) {
            return;
        }
        let labels = js_sys::Reflect::get(&self.button, &"labels".into())
            .ok()
            .and_then(|labels| labels.dyn_into::<web_sys::NodeList>().ok());
        let Some(labels) = labels else { return };
        for at in 0..labels.length() {
            let Some(label) = labels.item(at).and_then(|n| n.dyn_into::<Element>().ok()) else {
                continue;
            };
            if !label.contains(Some(&target)) {
                continue;
            }
            // A link or another control in the label keeps its own press.
            let control = target
                .closest("a[href], button, input, select, textarea")
                .ok()
                .flatten();
            if control.is_some_and(|control| label.contains(Some(&control))) {
                return;
            }
            event.prevent_default();
            if !self.disabled() {
                let _ = self.button.focus();
            }
            return;
        }
    }

    // A form can acquire or lose this control without a change event, so
    // ownership is resolved at reset.
    fn reset(self: &Rc<Self>, event: &Event) {
        let Some(form) = self.input.form() else {
            return;
        };
        if event.target().as_ref() != Some(form.as_ref()) {
            return;
        }
        self.named_at_reset.set(self.input.has_attribute("name"));
        // A form's listener may keep the event from the window. One added to the
        // form now runs after those it already has.
        let weak = Rc::downgrade(self);
        let at_form = Closure::<dyn Fn(Event)>::new(move |event: Event| {
            if let Some(host) = weak.upgrade() {
                host.reset_name(&event);
            }
        });
        let _ = form.add_event_listener_with_callback("reset", at_form.as_ref().unchecked_ref());
        let weak = Rc::downgrade(self);
        let event = event.clone();
        // A task, so that the form's own listeners can still cancel.
        let restore = Closure::once_into_js(move || {
            // Also when the event never reached the form.
            let _ =
                form.remove_event_listener_with_callback("reset", at_form.as_ref().unchecked_ref());
            let Some(host) = weak.upgrade() else { return };
            if event.default_prevented() || host.input.form().as_ref() != Some(&form) {
                // Cancelled after the name was set for the reset.
                host.sync();
                return;
            }
            if let Ok(mut tree) = host.owner.try_borrow_mut() {
                select::reset(&mut tree, host.id);
            }
            host.sync();
        });
        if let Some(window) = self.document.default_view() {
            let _ = window
                .set_timeout_with_callback_and_timeout_and_arguments_0(restore.unchecked_ref(), 0);
        }
    }

    /// The browser restores the value in the reset itself, but not the name,
    /// which only a choice has. A later listener may still cancel.
    fn reset_name(&self, event: &Event) {
        let form = self.input.form();
        if event.target() == form.map(Into::into) {
            let chosen = match event.default_prevented() {
                true => &self.named_at_reset,
                false => &self.built_chosen,
            };
            let _ = self.project_name(chosen.get());
        }
    }

    /// Without a choice the input has no name, so the form sends nothing, and
    /// `required` still holds.
    fn project_name(&self, chosen: bool) -> Result<(), JsValue> {
        match self.name.borrow().as_deref() {
            Some(name) if chosen => self.input.set_name(name),
            _ => self.input.remove_attribute("name")?,
        }
        Ok(())
    }

    /// The browser filled the hidden input, by its value or by its label.
    fn autofill(self: &Rc<Self>) {
        let typed = self.input.value().to_lowercase();
        let found = {
            let Ok(tree) = self.owner.try_borrow() else {
                return;
            };
            let Some(NodeKind::Custom { props, .. }) = tree.get(self.id).map(|node| &node.kind)
            else {
                return;
            };
            if select::selected_value(props).unwrap_or_default() == self.input.value() {
                return;
            }
            let count = props["options"].as_array().map_or(0, Vec::len);
            let same = |value: &Value| value.as_str().is_some_and(|v| v.to_lowercase() == typed);
            (0..count)
                .find(|&at| same(&props["option_meta"][at]["value"]))
                .or_else(|| (0..count).find(|&at| same(&props["options"][at])))
        };
        match found {
            Some(at) => {
                let id = self.id;
                self.change(|tree| select::select(tree, id, at));
            }
            None => self.sync(),
        }
    }

    /// Bring the document up to date with the tree.
    fn sync(self: &Rc<Self>) {
        if self.syncing.replace(true) {
            self.again.set(true);
            return;
        }
        // A focus change on the way can ask for another pass.
        for _ in 0..4 {
            self.again.set(false);
            if let Err(error) = self.pass() {
                web_sys::console::error_1(&error);
            }
            if !self.again.get() {
                break;
            }
        }
        self.syncing.set(false);
    }

    fn pass(self: &Rc<Self>) -> Result<(), JsValue> {
        let Ok(tree) = self.owner.try_borrow() else {
            return Ok(());
        };
        if parts(&tree, self.root) != Some((self.id, self.panel_id)) {
            drop(tree);
            // The view no longer has this Select.
            self.hide(false);
            windowed::dispose_windowed_collections(&self.wrapper);
            self.wrapper.remove();
            return Ok(());
        }
        let open = self.project(&tree)?;
        view_geometry::project(&tree, self.id, &self.button)?;
        let focus = match &tree.get(self.id).map(|node| &node.kind) {
            Some(NodeKind::Custom { props, .. }) => {
                props["highlighted"].as_u64().map(|at| at as usize)
            }
            _ => None,
        };
        drop(tree);
        if !self.wrapper.is_connected() {
            return Ok(());
        }
        match (open, self.open()) {
            (true, false) => self.show()?,
            (false, true) => self.hide(true),
            (true, true) => self.update()?,
            (false, false) => {}
        }
        if self.open() {
            self.focus_in_list(focus);
        }
        Ok(())
    }

    /// Everything that needs no layout. Returns whether the list is open.
    fn project(&self, tree: &AppTree) -> Result<bool, JsValue> {
        let Some(node) = tree.get(self.id) else {
            return Ok(false);
        };
        let NodeKind::Custom { props, .. } = &node.kind else {
            return Ok(false);
        };
        let disabled = props["disabled"] == true || tree.inherits_disabled(self.id);
        let open = props["open"] == true && !disabled;

        let next = node.class.raw();
        if *self.classes.borrow() != next {
            let list = self.button.class_list();
            for class in self.classes.borrow().split_whitespace() {
                list.remove_1(class)?;
            }
            for class in next.split_whitespace() {
                list.add_1(class)?;
            }
            next.clone_into(&mut self.classes.borrow_mut());
        }
        super::set_hidden_display(&self.button, node.resolved.hidden)?;
        view_geometry::project_attributes(tree, self.id, &self.button)?;
        if open {
            self.button.set_attribute("aria-controls", &self.list_id)?;
        }
        if disabled {
            self.button.set_attribute("disabled", "")?;
            self.button.set_attribute("data-disabled", "")?;
        } else {
            self.button.remove_attribute("disabled")?;
            self.button.remove_attribute("data-disabled")?;
        }
        if tree.field_slot(self.id) == Some(FieldSlot::Control) {
            self.button.set_attribute("data-field-control", "")?;
        }
        let shown = select::trigger_label(props);
        if self.value.text_content().as_deref() != Some(shown) {
            self.value.set_text_content(Some(shown));
        }

        // A reset restores the input's default by itself: the built choice.
        let (built, built_chosen) = select::built_value(tree, self.id);
        self.input.set_default_value(&built);
        self.input
            .set_value(select::selected_value(props).unwrap_or_default());
        self.built_chosen.set(built_chosen);
        self.chosen.set(!select::is_placeholder(props));
        *self.name.borrow_mut() = props["name"].as_str().map(str::to_owned);
        self.project_name(self.chosen.get())?;
        self.input
            .set_required(props["required"] == true || select_required(tree, self.id));
        self.input.set_disabled(disabled);

        let dir = tree.direction(self.id);
        match tree.local_direction(self.root) {
            Some(dir) => self.wrapper.set_attribute("dir", dir.as_str())?,
            None => self.wrapper.remove_attribute("dir")?,
        }
        self.positioner.set_attribute("dir", dir.as_str())?;
        view_geometry::project_attributes(tree, self.panel_id, &self.panel)?;
        self.panel.set_attribute("dir", dir.as_str())?;
        self.panel.set_id(&self.list_id);
        let mut kept = Vec::new();
        self.draw(tree, self.panel_id, &self.panel, &mut kept)?;
        self.nodes.borrow_mut().retain(|id, element| {
            let keep = kept.contains(id);
            if !keep {
                element.remove();
            }
            keep
        });
        for arrow in &self.arrows {
            if arrow.parent_element().is_some() {
                // The arrows stay after the list's own nodes.
                self.panel.append_child(arrow)?;
            }
        }
        Ok(open)
    }

    /// The elements of the nodes below `id`, kept from one run to the next.
    fn draw(
        &self,
        tree: &AppTree,
        id: NodeId,
        parent: &Element,
        kept: &mut Vec<NodeId>,
    ) -> Result<(), JsValue> {
        let Some(node) = tree.get(id) else {
            return Ok(());
        };
        let mut at = 0;
        for &child in &node.children {
            let Some(node) = tree.get(child) else {
                continue;
            };
            if node.resolved.hidden {
                continue;
            }
            if let NodeKind::Text(text) = &node.kind {
                if parent.text_content().as_deref() != Some(&text.content) {
                    parent.set_text_content(Some(&text.content));
                }
                continue;
            }
            let known = self.nodes.borrow().get(&child).cloned();
            let element = match known {
                Some(element) => element,
                None => {
                    let element = match &node.kind {
                        NodeKind::Icon(icon) => {
                            super::icon::render_icon(tree, node, icon, &self.document)?
                        }
                        _ => self.document.create_element("div")?,
                    };
                    self.nodes.borrow_mut().insert(child, element.clone());
                    element
                }
            };
            kept.push(child);
            if !matches!(node.kind, NodeKind::Icon(_)) {
                let class = match &node.kind {
                    NodeKind::ScrollArea(_) => "select-viewport",
                    _ => node.class.raw(),
                };
                if element.get_attribute("class").as_deref() != Some(class) {
                    element.set_attribute("class", class)?;
                }
                view_geometry::project_attributes(tree, child, &element)?;
                self.draw(tree, child, &element, kept)?;
            }
            let current = parent.children().item(at);
            if current.as_ref() != Some(&element) {
                parent.insert_before(&element, current.as_ref().map(AsRef::as_ref))?;
            }
            at += 1;
        }
        Ok(())
    }

    fn viewport_element(&self) -> Option<HtmlElement> {
        self.panel
            .query_selector(":scope > .select-viewport")
            .ok()
            .flatten()?
            .dyn_into()
            .ok()
    }

    /// The element whose content moves: the viewport of a list laid over its
    /// trigger, else the panel.
    fn scroller(&self) -> HtmlElement {
        let aligned = matches!(
            self.shown.borrow().placement,
            Some(ListPlacement {
                side: ListSide::Aligned(_),
                ..
            })
        );
        match self.viewport_element() {
            Some(viewport) if aligned => viewport,
            _ => self.panel.clone(),
        }
    }

    fn show(self: &Rc<Self>) -> Result<(), JsValue> {
        self.leaving.set(self.leaving.get() + 1);
        self.hide_now()?;
        self.positioner.remove_attribute("inert")?;
        self.panel.remove_attribute("data-closed")?;
        for popup in [&self.backdrop, &self.positioner] {
            show_popover(popup)?;
        }
        {
            let mut shown = self.shown.borrow_mut();
            shown.open = true;
            shown.plain = shown.touch;
            shown.placement = None;
        }
        self.focused.set(None);
        self.listen_while_open()?;
        self.place(None)?;
        self.panel.set_attribute("data-open", "")?;

        let (touch, width) = {
            let shown = self.shown.borrow();
            (
                shown.touch,
                shown.placement.map_or(0., |placement| placement.rect.width),
            )
        };
        if !touch || width >= super::overlay::viewport(&self.document).width - TOUCH_GUTTER {
            lock_scroll(&self.document);
            self.shown.borrow_mut().locked = true;
        }
        Ok(())
    }

    /// Measure the list and its trigger, and put it where Core says. `keep`
    /// is the scroll offset to keep.
    fn place(self: &Rc<Self>, keep: Option<f64>) -> Result<(), JsValue> {
        let trigger = bounds(&self.button);
        let frame = super::overlay::viewport(&self.document);
        let plain = self.shown.borrow().plain;
        self.set_aligned(false)?;
        let style = self.positioner.style();
        style.set_property(
            "width",
            &format!("{}px", trigger.width.max(select_list::PANEL_MIN_WIDTH)),
        )?;
        style.set_property("height", "auto")?;
        self.panel.set_scroll_top(0);

        // A closed or opening panel is scaled, so measure it before it opens.
        let animated = self.panel.has_attribute("data-open");
        if animated {
            self.panel.style().set_property("animation", "none")?;
        }
        let panel = self.panel.get_bounding_client_rect();
        let (anchor, content_height, value) = {
            let Ok(tree) = self.owner.try_borrow() else {
                return Ok(());
            };
            let Some(NodeKind::Custom { props, .. }) = tree.get(self.id).map(|node| &node.kind)
            else {
                return Ok(());
            };
            (
                select::anchor_option(props),
                panel.height() as f32,
                bounds(&self.value),
            )
        };
        let text = anchor
            .and_then(|at| self.items().get(at).cloned())
            .and_then(|item| item.first_element_child())
            .map(|text| {
                let rect = bounds(&text);
                Bounds {
                    x: rect.x - panel.left() as f32,
                    y: rect.y - panel.top() as f32,
                    ..rect
                }
            });
        let (placement, rtl, align) = {
            let Ok(mut tree) = self.owner.try_borrow_mut() else {
                return Ok(());
            };
            select::set_list_metrics(
                &mut tree,
                self.id,
                ListMetrics {
                    value: Some(value),
                    text,
                    content_height,
                    touch: plain,
                },
            );
            let align = matches!(tree.get(self.id).map(|node| &node.kind),
                Some(NodeKind::Custom { props, .. }) if props["align_item"] == true);
            (
                select::list_placement(&tree, self.panel_id, frame, trigger),
                tree.direction(self.id) == Direction::Rtl,
                align && !plain,
            )
        };
        let Some(placement) = placement else {
            return Ok(());
        };
        let input = ListInput {
            viewport: frame,
            trigger,
            value: Some(value),
            text,
            width: placement.rect.width,
            content_height,
            rtl,
            align_item: align,
        };
        let aligned = matches!(placement.side, ListSide::Aligned(_));
        {
            let mut shown = self.shown.borrow_mut();
            // A list that could not be aligned stays so until it closes.
            shown.plain |= !aligned;
            shown.placement = Some(placement);
            shown.input = Some(input);
        }
        let (side, origin) = (
            match placement.side {
                ListSide::Bottom => "bottom",
                ListSide::Top => "top",
                ListSide::Aligned(_) => "none",
            },
            placement.origin,
        );
        self.panel.set_attribute("data-side", side)?;
        self.panel.set_attribute("data-align", "center")?;
        self.panel.style().set_property(
            "transform-origin",
            &format!("{}px {}px", origin.0, origin.1),
        )?;
        self.set_rect(placement.rect)?;
        self.set_aligned(aligned)?;
        let scroll = keep.unwrap_or(f64::from(placement.scroll));
        self.scroller().set_scroll_top(scroll.round() as i32);
        if animated {
            self.panel.style().remove_property("animation")?;
        }
        self.cut_backdrop(trigger)?;
        self.update_arrows()
    }

    fn set_rect(&self, rect: Bounds) -> Result<(), JsValue> {
        let style = self.positioner.style();
        for (name, value) in [
            ("left", rect.x),
            ("top", rect.y),
            ("width", rect.width),
            ("height", rect.height),
        ] {
            style.set_property(name, &format!("{value}px"))?;
        }
        Ok(())
    }

    fn set_aligned(&self, aligned: bool) -> Result<(), JsValue> {
        self.positioner
            .toggle_attribute_with_force("data-aligned", aligned)?;
        Ok(())
    }

    /// Leave the trigger reachable through the backdrop.
    fn cut_backdrop(&self, trigger: Bounds) -> Result<(), JsValue> {
        let (left, top) = (trigger.x, trigger.y);
        let (right, bottom) = (left + trigger.width, top + trigger.height);
        self.backdrop.style().set_property(
            "clip-path",
            &format!(
                "polygon(0% 0%, 100% 0%, 100% 100%, 0% 100%, 0% 0%, {left}px {top}px, \
                 {left}px {bottom}px, {right}px {bottom}px, {right}px {top}px, {left}px {top}px)"
            ),
        )
    }

    /// Follow a view that changed an open list.
    fn update(self: &Rc<Self>) -> Result<(), JsValue> {
        let (input, aligned) = {
            let shown = self.shown.borrow();
            (
                shown.input,
                shown
                    .placement
                    .is_some_and(|p| matches!(p.side, ListSide::Aligned(_))),
            )
        };
        let Some(input) = input else {
            return Ok(());
        };
        let content = match self.viewport_element() {
            Some(viewport) => viewport.scroll_height() as f32,
            None => input.content_height,
        };
        let rtl = self.positioner.get_attribute("dir").as_deref() == Some("rtl");
        let trigger = bounds(&self.button);
        // A grown list is shorter than its content by more than a rounding.
        let changed = (content - input.content_height).abs() >= 1.;
        if changed || rtl != input.rtl || (!aligned && trigger != input.trigger) {
            let top = f64::from(self.scroller().scroll_top());
            self.place(Some(top))?;
        }
        self.update_arrows()
    }

    /// Focus the highlighted item, or the list without one.
    fn focus_in_list(&self, highlighted: Option<usize>) {
        let first = self.focused.get().is_none();
        let target: HtmlElement = highlighted
            .and_then(|at| self.items().get(at).cloned())
            .and_then(|item| item.dyn_into().ok())
            .unwrap_or_else(|| self.panel.clone());
        let active = crate::live_update::focused_element(&self.wrapper);
        if self.focused.get() == Some(highlighted) && active.is_some() {
            return;
        }
        // Only take focus from the Select itself, or when it is being opened.
        let lost = self
            .document
            .active_element()
            .is_none_or(|element| element.tag_name() == "BODY");
        if !first && active.is_none() && !lost {
            return;
        }
        self.focused.set(Some(highlighted));
        let options = web_sys::FocusOptions::new();
        options.set_prevent_scroll(true);
        let _ = target.focus_with_options(&options);
        if target != self.panel {
            self.reveal(&target);
        }
    }

    /// Scroll the list, and nothing around it, to show `item`.
    fn reveal(&self, item: &HtmlElement) {
        let scroller = self.scroller();
        let outer = scroller.get_bounding_client_rect();
        let inner = item.get_bounding_client_rect();
        // An opening panel is scaled.
        let scale = match scroller.offset_height() {
            0 => 1.,
            height => outer.height() / f64::from(height),
        };
        if scale <= 0. {
            return;
        }
        let above = (inner.top() - outer.top()) / scale;
        let below = (inner.bottom() - outer.bottom()) / scale;
        let by = if above < 0. {
            above
        } else if below > 0. {
            below.min(above)
        } else {
            return;
        };
        scroller.set_scroll_top((f64::from(scroller.scroll_top()) + by).round() as i32);
    }

    /// An aligned list grows before its content moves.
    fn scrolled(self: &Rc<Self>) {
        if !self.open() {
            return;
        }
        let scroller = self.scroller();
        let next = {
            let shown = self.shown.borrow();
            match (shown.input, shown.placement) {
                (Some(input), Some(current))
                    if matches!(
                        current.side,
                        ListSide::Aligned(ListHold::Top | ListHold::Bottom)
                    ) =>
                {
                    Some((
                        current,
                        scroll_list(&input, current, scroller.scroll_top() as f32),
                    ))
                }
                _ => None,
            }
        };
        if let Some((current, next)) = next {
            self.shown.borrow_mut().placement = Some(next);
            if next.rect != current.rect {
                let _ = self.set_rect(next.rect);
                if (next.scroll - scroller.scroll_top() as f32).abs() > 1. {
                    scroller.set_scroll_top(next.scroll.round() as i32);
                }
            }
        }
        let _ = self.update_arrows();
    }

    /// The arrows of a list laid over its trigger, where there is more.
    fn update_arrows(&self) -> Result<(), JsValue> {
        let (aligned, touch) = {
            let shown = self.shown.borrow();
            (
                shown
                    .placement
                    .is_some_and(|p| matches!(p.side, ListSide::Aligned(_))),
                shown.touch,
            )
        };
        let scroller = self.scroller();
        let max = f64::from((scroller.scroll_height() - scroller.client_height()).max(0));
        let top = f64::from(scroller.scroll_top());
        for (at, arrow) in self.arrows.iter().enumerate() {
            let wanted = aligned
                && !touch
                && if at == 0 {
                    top > EDGE
                } else {
                    top < max - EDGE
                };
            if wanted && arrow.parent_element().is_none() {
                self.panel.append_child(arrow)?;
            } else if !wanted && arrow.parent_element().is_some() {
                arrow.remove();
                self.stop_arrow();
            }
        }
        Ok(())
    }

    fn stop_arrow(&self) {
        if let Some(timer) = self.arrow_timer.take() {
            if let Some(window) = self.document.default_view() {
                window.clear_timeout_with_handle(timer);
            }
        }
    }

    fn arm_arrow(self: &Rc<Self>, at: usize) {
        let weak = Rc::downgrade(self);
        let step = Closure::once_into_js(move || {
            if let Some(host) = weak.upgrade() {
                host.arrow_timer.set(None);
                if host.open() && host.arrows[at].parent_element().is_some() {
                    host.arrow_step(at);
                    if host.arrows[at].parent_element().is_some() {
                        host.arm_arrow(at);
                    }
                }
            }
        });
        if let Some(window) = self.document.default_view() {
            self.arrow_timer.set(
                window
                    .set_timeout_with_callback_and_timeout_and_arguments_0(
                        step.unchecked_ref(),
                        ARROW_STEP_MS,
                    )
                    .ok(),
            );
        }
    }

    /// Bring the next item out from under an arrow.
    fn arrow_step(self: &Rc<Self>, at: usize) {
        let up = at == 0;
        let scroller = self.scroller();
        let items: Vec<HtmlElement> = self
            .items()
            .into_iter()
            .filter_map(|item| item.dyn_into().ok())
            .collect();
        let arrow = f64::from(self.arrows[at].offset_height());
        let view = scroller.get_bounding_client_rect();
        let top = f64::from(scroller.scroll_top());
        let client = f64::from(scroller.client_height());
        let max = f64::from(scroller.scroll_height()) - client;
        // Each item's place in the scrolled content.
        let spans: Vec<(f64, f64)> = items
            .iter()
            .map(|item| {
                let rect = item.get_bounding_client_rect();
                let start = rect.top() - view.top() + top;
                (start, start + rect.height())
            })
            .collect();
        let target = if up {
            let first = spans
                .iter()
                .position(|span| span.0 >= top + arrow - EDGE)
                .unwrap_or(0);
            match first.checked_sub(1) {
                Some(before) => spans[before].0 - arrow,
                None => 0.,
            }
        } else {
            let bottom = top + client - arrow + EDGE;
            match spans.iter().position(|span| span.1 > bottom) {
                Some(next) => spans[next].1 - client + arrow,
                None => max,
            }
        };
        scroller.set_scroll_top(target.clamp(0., max.max(0.)).round() as i32);
        self.scrolled();
    }

    /// The listeners of an open list.
    fn listen_while_open(self: &Rc<Self>) -> Result<(), JsValue> {
        let window = self
            .document
            .default_view()
            .ok_or_else(|| JsValue::from_str("Select document has no window"))?;
        let mut listeners = Vec::new();
        for name in ["resize", "scroll", "mouseup", "click"] {
            let weak = Rc::downgrade(self);
            let listener = Closure::<dyn Fn(Event)>::new(move |event: Event| {
                if let Some(host) = weak.upgrade() {
                    host.outside(name, &event);
                }
            });
            listeners.push(AttachedListener::attach(
                window.as_ref(),
                name,
                name != "resize",
                listener,
            )?);
        }
        self.shown.borrow_mut().listeners = listeners;
        Ok(())
    }

    fn outside(self: &Rc<Self>, name: &str, event: &Event) {
        if !self.open() {
            return;
        }
        // A host that removed the mount without disposing it.
        if !self.wrapper.is_connected() {
            self.close();
            self.hide(false);
            return;
        }
        let part = self.part(event);
        match name {
            "resize" => {
                let aligned = self
                    .shown
                    .borrow()
                    .placement
                    .is_some_and(|p| matches!(p.side, ListSide::Aligned(_)));
                if aligned {
                    self.close();
                } else {
                    let _ = self.place(None);
                }
            }
            "scroll" => {
                let inside = event
                    .target()
                    .and_then(|target| target.dyn_into::<Node>().ok())
                    .is_some_and(|target| self.positioner.contains(Some(&target)));
                if !inside {
                    let _ = self.update();
                }
            }
            "mouseup" => {
                let Some(mouse) = event.dyn_ref::<MouseEvent>() else {
                    return;
                };
                let (opening, held, travel, pressed, touch) = {
                    let mut press = self.press.borrow_mut();
                    let opening = std::mem::take(&mut press.opening);
                    (
                        opening,
                        event.time_stamp() - press.pressed_ms,
                        press.travel,
                        press.item.clone(),
                        press.touch,
                    )
                };
                if mouse.button() != 0 || touch {
                    return;
                }
                match part {
                    // Dragged here from somewhere else.
                    Part::Item(at)
                        if pressed
                            .as_ref()
                            .is_none_or(|item| item.index != at && !self.moved_away(item)) =>
                    {
                        let id = self.id;
                        self.change(|tree| select::release_on_item(tree, id, at, held, travel));
                    }
                    Part::Outside | Part::Backdrop if opening => {
                        let id = self.id;
                        let point = (mouse.client_x() as f32, mouse.client_y() as f32);
                        let trigger = bounds(&self.button);
                        self.change(|tree| {
                            select::release_outside(tree, id, point, trigger);
                            None
                        });
                    }
                    _ => {}
                }
            }
            // A press that reached another control without the pointer. A
            // press released elsewhere in the Select clicks what holds both.
            "click"
                if part == Part::Outside
                    && !event
                        .target()
                        .and_then(|target| target.dyn_into::<Node>().ok())
                        .is_some_and(|target| self.wrapper.contains(Some(&target))) =>
            {
                self.close()
            }
            _ => {}
        }
    }

    /// Start the closing: focus returns at once, the panel leaves after its
    /// animation.
    fn hide(self: &Rc<Self>, restore: bool) {
        let (listeners, locked) = {
            let mut shown = self.shown.borrow_mut();
            if !std::mem::take(&mut shown.open) {
                return;
            }
            (
                std::mem::take(&mut shown.listeners),
                std::mem::take(&mut shown.locked),
            )
        };
        drop(listeners);
        if locked {
            unlock_scroll();
        }
        self.stop_arrow();
        self.press.borrow_mut().opening = false;
        let held = crate::live_update::focused_element(&self.wrapper)
            .is_some_and(|active| self.positioner.contains(Some(&active)))
            || self
                .document
                .active_element()
                .is_none_or(|element| element.tag_name() == "BODY");
        let _ = self.backdrop.set_attribute("hidden", "");
        let _ = self.positioner.set_attribute("inert", "");
        let _ = self.panel.remove_attribute("data-open");
        let _ = self.panel.set_attribute("data-closed", "");
        if restore && held && !self.disabled() {
            let options = web_sys::FocusOptions::new();
            options.set_prevent_scroll(true);
            let _ = self.button.focus_with_options(&options);
        }

        let token = self.leaving.get() + 1;
        self.leaving.set(token);
        let longest = longest_animation(&self.panel);
        if !restore || longest <= 0. {
            let _ = self.hide_now();
            return;
        }
        let weak = Rc::downgrade(self);
        let done = Closure::once_into_js(move || {
            if let Some(host) = weak.upgrade() {
                if host.leaving.get() == token {
                    let _ = host.hide_now();
                }
            }
        });
        let Some(window) = self.document.default_view() else {
            return;
        };
        // The end of the animation, or a timer when it never runs.
        let _ = self
            .panel
            .add_event_listener_with_callback_and_add_event_listener_options(
                "animationend",
                done.unchecked_ref(),
                &{
                    let options = web_sys::AddEventListenerOptions::new();
                    options.set_once(true);
                    options
                },
            );
        let fallback = self.leaving.get();
        let weak = Rc::downgrade(self);
        let late = Closure::once_into_js(move || {
            if let Some(host) = weak.upgrade() {
                if host.leaving.get() == fallback {
                    let _ = host.hide_now();
                }
            }
        });
        let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
            late.unchecked_ref(),
            (longest + LEAVE_GRACE_MS) as i32,
        );
    }

    /// Take the closed list out of the page.
    fn hide_now(&self) -> Result<(), JsValue> {
        for popup in [&self.positioner, &self.backdrop] {
            hide_popover(popup)?;
        }
        self.backdrop.remove_attribute("hidden")?;
        for arrow in &self.arrows {
            arrow.remove();
        }
        Ok(())
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let shown = self.shown.get_mut();
        shown.listeners.clear();
        if std::mem::take(&mut shown.locked) {
            unlock_scroll();
        }
        if std::mem::take(&mut shown.open) {
            if let Ok(mut tree) = self.owner.try_borrow_mut() {
                select::close(&mut tree, self.id);
            }
            let _ = self.hide_now();
        }
    }
}

/// A Field keeps `required` to itself; its control's props do not have it.
fn select_required(tree: &AppTree, id: NodeId) -> bool {
    tree.presentation::<mikui_runtime::view_geometry::ElementAttributes>(id)
        .is_some_and(|attributes| {
            attributes
                .0
                .iter()
                .any(|(name, value)| *name == "aria-required" && value == "true")
        })
}

fn bounds(element: &Element) -> Bounds {
    let rect = element.get_bounding_client_rect();
    Bounds {
        x: rect.left() as f32,
        y: rect.top() as f32,
        width: rect.width() as f32,
        height: rect.height() as f32,
    }
}

fn has_popover(element: &HtmlElement) -> bool {
    js_sys::Reflect::get(element, &"showPopover".into()).is_ok_and(|method| method.is_function())
}

fn show_popover(element: &HtmlElement) -> Result<(), JsValue> {
    element.remove_attribute("hidden")?;
    if !has_popover(element) {
        element.remove_attribute("popover")?;
        return element.set_attribute("data-mikui-fixed-popup", "");
    }
    if !element.matches(":popover-open").unwrap_or(false) {
        element.show_popover()?;
    }
    Ok(())
}

fn hide_popover(element: &HtmlElement) -> Result<(), JsValue> {
    if element.has_attribute("data-mikui-fixed-popup") {
        element.remove_attribute("data-mikui-fixed-popup")?;
        return element.set_attribute("popover", "manual");
    }
    if element.is_connected() && element.matches(":popover-open").unwrap_or(false) {
        element.hide_popover()?;
    }
    Ok(())
}

/// The time the longest animation of `element` still has to run, in
/// milliseconds. Zero without one, as with reduced motion.
fn longest_animation(element: &Element) -> f64 {
    let get = |target: &JsValue, name: &str| js_sys::Reflect::get(target, &name.into()).ok();
    let call = |target: &JsValue, name: &str| {
        get(target, name)?
            .dyn_into::<js_sys::Function>()
            .ok()?
            .call0(target)
            .ok()
    };
    let Some(animations) = call(element, "getAnimations") else {
        return 0.;
    };
    js_sys::Array::from(&animations)
        .iter()
        .filter_map(|animation| {
            let name = get(&animation, "animationName")?;
            // Transitions of colours do not keep the panel.
            name.as_string()?;
            let effect = get(&animation, "effect")?;
            let timing = call(&effect, "getComputedTiming")?;
            get(&timing, "endTime")?.as_f64()
        })
        .fold(0., f64::max)
}
