//! A transparent native `<input>` or `<textarea>` over each canvas editor.
//! The focused editor's one holds DOM focus, so an input method composes in it
//! and a tool finds, reads and writes it; the tree stays the text's owner.

use super::{fire_action_reports, links, CanvasApp};
use crate::render::{self, NativeEditor, NativeTextField};
use mikui_core::text_access::{edit_text, select_clusters, TextAccess};
use mikui_graphics::{Composing, Rect, Size};
use mikui_runtime::view_geometry::ElementAttributes;
use mikui_runtime::{AppTree, FieldSlot, NodeId, NodeKind, TextFieldKind};
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::{HashMap, HashSet},
    rc::{Rc, Weak},
};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Element, Event, EventTarget, HtmlCanvasElement, HtmlElement};

const PROXY: &str = "data-mikui-canvas-text-input";

#[derive(Default)]
pub(super) struct CanvasTextInputs {
    layer: Option<HtmlElement>,
    proxies: HashMap<NodeId, Proxy>,
    /// The sentinels around the canvas, closed to Tab while focus is inside.
    pub(super) sentinels: Sentinels,
    /// Code that holds the app borrowed asks here for DOM focus on the canvas,
    /// which moves once the borrow has ended: `focus()` runs listeners at once.
    pub(super) focus_canvas: bool,
    /// Set while DOM focus is moved from here.
    moving: Rc<Cell<bool>>,
}

struct Proxy {
    editor: NativeEditor,
    listeners: Vec<(&'static str, Listener)>,
    /// A composition is open in the browser and in the tree.
    open: bool,
    /// Escape was pressed during it.
    escaped: bool,
    /// The text that the element held when it started.
    start: (String, usize, Option<usize>),
    /// What the input method last left in the element during it.
    composed: (String, usize, Option<usize>),
    /// The tree's text and selection when the element last showed them.
    shown: RefCell<Option<(String, usize, Option<usize>)>>,
    /// The editor takes no focus, whatever the tree names as focused.
    disabled: bool,
}

type Listener = Closure<dyn FnMut(Event)>;

type Sentinels = Rc<OnceCell<[HtmlElement; 2]>>;

/// Which elements Tab may stop at, given whether a proxy has DOM focus.
fn set_tab_stops(canvas: &HtmlCanvasElement, sentinels: &Sentinels, on_proxy: bool) {
    for sentinel in sentinels.get().into_iter().flatten() {
        sentinel.set_tab_index(if on_proxy { -1 } else { 0 });
    }
    // Shift+Tab from a proxy must pass the canvas, which would send it back.
    canvas.set_tab_index(if on_proxy { -1 } else { 0 });
}

impl CanvasTextInputs {
    pub(super) fn owns(&self, target: &EventTarget) -> bool {
        self.proxies
            .values()
            .any(|proxy| target == proxy.editor.element().as_ref())
    }

    pub(super) fn is_moving_focus(&self) -> bool {
        self.moving.get()
    }
}

impl Drop for CanvasTextInputs {
    fn drop(&mut self) {
        self.proxies.clear();
        if let Some(layer) = &self.layer {
            layer.remove();
        }
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        let element = self.editor.element();
        for (kind, listener) in &self.listeners {
            let _ = element
                .remove_event_listener_with_callback(kind, listener.as_ref().unchecked_ref());
        }
        element.remove();
    }
}

/// What the proxy of an editor says about it.
struct Described {
    multiline: bool,
    kind: &'static str,
    name: String,
    disabled: bool,
    read_only: bool,
    required: bool,
    invalid: bool,
}

fn describe(tree: &AppTree, id: NodeId) -> Option<Described> {
    let node = tree.get(id)?;
    let (multiline, kind, dom_id, placeholder, disabled, required, invalid) = match &node.kind {
        NodeKind::TextField(field) if field.kind != TextFieldKind::File => (
            false,
            // Other types change the value or have no selection.
            if field.kind == TextFieldKind::Password {
                "password"
            } else {
                "text"
            },
            field.id.as_deref(),
            field.placeholder.as_str(),
            field.disabled,
            field.required,
            field.invalid,
        ),
        NodeKind::Custom { type_name, props } if type_name == "textarea" => (
            true,
            "",
            props["id"].as_str(),
            props["placeholder"].as_str().unwrap_or(""),
            props["disabled"] == true,
            props["required"] == true,
            props["invalid"] == true,
        ),
        _ => return None,
    };
    let field = std::iter::successors(node.parent, |&id| tree.get(id)?.parent)
        .find(|&id| matches!(tree.field_slot(id), Some(FieldSlot::Field { .. })));
    let (in_required, in_invalid) = match field.and_then(|id| tree.field_slot(id)) {
        Some(FieldSlot::Field {
            required, invalid, ..
        }) => (required, invalid),
        _ => (false, false),
    };
    // A control with no id of its own is named by its Field's caption.
    let caption = field
        .and_then(|field| mikui_core::components::field::field_part(tree, field, FieldSlot::Label))
        .and_then(|label| match &tree.get(label)?.kind {
            NodeKind::Text(text) if !text.content.trim().is_empty() => Some(text.content.trim()),
            _ => None,
        });
    let fallback = caption.unwrap_or("Text field");
    let placeholder = if caption.is_some() { "" } else { placeholder };
    Some(Described {
        multiline,
        kind,
        name: tree
            // A component's own control, such as a one-time code.
            .presentation::<ElementAttributes>(id)
            .and_then(|attrs| attrs.0.iter().find(|(name, _)| *name == "aria-label"))
            .map_or_else(
                || super::file_input::name(tree, id, dom_id, placeholder, fallback),
                |(_, name)| name.clone(),
            ),
        disabled: disabled || tree.inherits_disabled(id),
        read_only: node
            .class
            .raw()
            .split_whitespace()
            .any(|token| token == "readonly"),
        required: required || in_required,
        invalid: invalid || in_invalid,
    })
}

fn set_attribute(element: &Element, name: &str, value: Option<&str>) {
    if element.get_attribute(name).as_deref() != value {
        let _ = match value {
            Some(value) => element.set_attribute(name, value),
            None => element.remove_attribute(name),
        };
    }
}

/// The text, caret and anchor that the element shows, in bytes.
fn read(editor: &NativeEditor) -> Option<(String, usize, Option<usize>)> {
    let (value, selection) = match editor {
        NativeEditor::Input(input, native) => (
            native.read_value(input).ok()?,
            native.read_selection(input).ok()?,
        ),
        NativeEditor::Area(area) => (area.value(), render::read_textarea_selection(area).ok()?),
    };
    let (caret, anchor) = selection.whole_characters(&value).byte_offsets(&value);
    Some((value, caret, anchor))
}

fn text_of(tree: &AppTree, id: NodeId) -> Option<(&str, usize, Option<usize>)> {
    match &tree.get(id)?.kind {
        NodeKind::TextField(field) => Some((&field.value, field.caret, field.anchor)),
        NodeKind::Custom { props, .. } => {
            let offset = |key: &str| props[key].as_u64().map(|at| at as usize);
            Some((
                props["value"].as_str().unwrap_or(""),
                offset("caret").unwrap_or(0),
                offset("anchor"),
            ))
        }
        _ => None,
    }
}

fn show(editor: &NativeEditor, tree: &AppTree, id: NodeId) {
    if let Err(error) = editor.show(tree, id) {
        web_sys::console::error_1(&error);
    }
}

impl Proxy {
    /// Whether the tree still says what it said when the element last showed it.
    fn has_shown(&self, tree: &AppTree, id: NodeId) -> bool {
        matches!(
            (&*self.shown.borrow(), text_of(tree, id)),
            (Some((text, caret, anchor)), Some(now)) if (text.as_str(), *caret, *anchor) == now
        )
    }

    /// Whether the element's value is the tree's text.
    fn holds_text(&self, value: &str, text: &str) -> bool {
        match self.editor {
            NativeEditor::Input(..) => value == text,
            // It counts each line break once.
            NativeEditor::Area(_) => value == render::normalize_newlines(text),
        }
    }

    /// [`show`], unless there is nothing new to show: a selection that differs
    /// then is a tool's, whose event is still to come.
    fn show(&self, tree: &AppTree, id: NodeId) {
        let unchanged = self.has_shown(tree, id)
            && read(&self.editor)
                .zip(text_of(tree, id))
                .is_some_and(|((value, ..), (text, ..))| self.holds_text(&value, text));
        if !unchanged {
            show(&self.editor, tree, id);
            *self.shown.borrow_mut() =
                text_of(tree, id).map(|(text, caret, anchor)| (text.to_owned(), caret, anchor));
        }
    }
}

/// The part of `text` that replaced the selection of `start`, or more where an
/// input method composes over text around it.
fn composed_range(start: (&str, usize, Option<usize>), text: &str) -> (usize, usize) {
    let (start, caret, anchor) = start;
    let anchor = anchor.unwrap_or(caret);
    let same = |a: &mut dyn Iterator<Item = (u8, u8)>| a.take_while(|(a, b)| a == b).count();
    let mut from = same(&mut start.bytes().zip(text.bytes())).min(caret.min(anchor));
    while !text.is_char_boundary(from) {
        from -= 1;
    }
    let tail = start.len().saturating_sub(caret.max(anchor));
    let tail = same(&mut start.bytes().rev().zip(text.bytes().rev()))
        .min(tail)
        .min(text.len() - from);
    let mut to = text.len() - tail;
    while !text.is_char_boundary(to) {
        to += 1;
    }
    (from, to)
}

impl CanvasApp {
    /// Whether DOM focus is on the canvas or on one of its text proxies.
    pub(super) fn holds_focus(&self) -> bool {
        crate::live_update::focused_element(&self.canvas).is_some_and(|active| {
            active == **self.canvas
                || self.inputs.owns(active.as_ref())
                || super::sliders::is_proxy(active.as_ref())
        })
    }

    /// The one place that decides which element has DOM focus: the focused
    /// editor's proxy, or else the canvas. A focused thumb's input keeps it.
    /// It also ends the browser's session of a composition that the program
    /// confirmed or cancelled.
    pub(super) fn follow_focus(owner: &RefCell<Self>) {
        let Ok(mut app) = owner.try_borrow_mut() else {
            return;
        };
        let app_ref = &mut *app;
        if app_ref.inputs.moving.get() {
            return;
        }
        let requested = std::mem::take(&mut app_ref.inputs.focus_canvas);
        let tree = app_ref.core.tree();
        let mut ended = Vec::new();
        for (&id, proxy) in &mut app_ref.inputs.proxies {
            if proxy.open && !tree.is_composing(id) {
                proxy.open = false;
                ended.push((id, proxy.editor.clone()));
            }
        }
        let active = crate::live_update::focused_element(&app_ref.canvas);
        let canvas: &Element = &app_ref.canvas;
        let on_proxy = active
            .as_ref()
            .is_some_and(|active| app_ref.inputs.owns(active.as_ref()));
        let on_canvas = active.as_ref() == Some(canvas);
        // A thumb's input keeps DOM focus only while its thumb has the focus.
        let left_thumb = active.as_ref().is_some_and(|active| {
            app_ref.sliders.holds(active)
                && app_ref
                    .interaction
                    .focused_node
                    .and_then(|id| app_ref.sliders.element(id))
                    .is_none_or(|input| active != input.unchecked_ref::<Element>())
        });
        let mut target = None;
        if requested || on_canvas || on_proxy || left_thumb {
            let editor = tree
                .focused_text_field()
                .filter(|_| !app_ref.confirm_dialog.is_open())
                .and_then(|id| app_ref.inputs.proxies.get(&id))
                .filter(|proxy| !proxy.disabled)
                .map(|proxy| proxy.editor.element());
            match editor {
                Some(editor) if active.as_ref() != Some(editor) => {
                    target = Some(editor.clone().unchecked_into::<HtmlElement>());
                }
                None if on_proxy || left_thumb || requested && !on_canvas => {
                    target = Some(app_ref.canvas.clone().unchecked_into());
                }
                _ => {}
            }
        }
        let disabling: Vec<Element> = app_ref
            .inputs
            .proxies
            .values()
            .filter(|proxy| proxy.disabled)
            .map(|proxy| proxy.editor.element())
            .filter(|element| !element.has_attribute("disabled"))
            .cloned()
            .collect();
        if target.is_none() && ended.is_empty() && disabling.is_empty() {
            return;
        }
        let moving = app_ref.inputs.moving.clone();
        drop(app);
        moving.set(true);
        for (_, editor) in &ended {
            if let Err(error) = editor.end_native_composition() {
                web_sys::console::error_1(&error);
            }
        }
        if let Some(target) = target {
            let _ = target.focus_with_options(&render::in_place());
        }
        for element in &disabling {
            if crate::live_update::focused_element(element).as_ref() != Some(element) {
                set_attribute(element, "disabled", Some(""));
            }
        }
        moving.set(false);
        if let Ok(app) = owner.try_borrow() {
            app.show_ended(&ended);
        }
    }

    /// Show the tree again after the browser's own end of a composition, which
    /// can move the caret once the proxy has shown it.
    fn show_ended(&self, ended: &[(NodeId, NativeEditor)]) {
        for (id, _) in ended {
            if let Some(proxy) = self.inputs.proxies.get(id) {
                proxy.shown.take();
            }
        }
        self.show_proxies(ended);
    }

    fn show_proxies(&self, ended: &[(NodeId, NativeEditor)]) {
        for (id, _) in ended {
            if let Some(proxy) = self.inputs.proxies.get(id) {
                proxy.show(self.core.tree(), *id);
            }
        }
    }

    /// A press writes the caret at once, so a composition ends before it.
    pub(super) fn end_compositions(owner: &RefCell<Self>) {
        if !owner
            .borrow()
            .inputs
            .proxies
            .values()
            .any(|proxy| proxy.open)
        {
            return;
        }
        let ended = Self::update(owner, |app| {
            let mut ended = Vec::new();
            for (&id, proxy) in &mut app.inputs.proxies {
                if proxy.open {
                    proxy.open = false;
                    ended.push((id, proxy.editor.clone()));
                }
            }
            for (id, _) in &ended {
                app.core.tree_mut().end_text_composition(*id);
            }
            if !ended.is_empty() {
                app.edited();
            }
            ended
        });
        let Ok(app) = owner.try_borrow() else { return };
        let moving = app.inputs.moving.clone();
        drop(app);
        moving.set(true);
        for (_, editor) in &ended {
            if let Err(error) = editor.end_native_composition() {
                web_sys::console::error_1(&error);
            }
        }
        moving.set(false);
        if let Ok(app) = owner.try_borrow() {
            app.show_ended(&ended);
        }
    }

    /// What every change of a text owes, however it was made.
    fn edited(&mut self) {
        self.sync_date_picker_for_focused_input();
        fire_action_reports(self.core.tree_mut());
        self.restart_caret_blink();
        self.rebuild_and_render();
    }

    fn request_frame(&self) {
        let owner = self.self_weak.clone();
        let callback = Closure::once_into_js(move || {
            if let Some(owner) = owner.upgrade() {
                Self::update(&owner, Self::rebuild_and_render);
            }
        });
        let _ = crate::utils::window().request_animation_frame(callback.unchecked_ref());
    }

    /// Forget the mark of a composition that has ended.
    pub(super) fn retain_composing(&mut self) {
        let tree = self.core.tree();
        self.composing = self.composing.filter(|mark| tree.is_composing(mark.node));
    }

    /// The nearest element around `id` that takes room.
    fn shown_by(&self, id: NodeId, rects: &HashMap<NodeId, Rect>) -> Option<Rect> {
        let tree = self.core.tree();
        std::iter::successors(tree.get(id)?.parent, |id| tree.get(*id)?.parent)
            .filter_map(|id| rects.get(&id).copied())
            .find(|rect| rect.size.width > 0.0 && rect.size.height > 0.0)
    }

    /// Make, place and fill the proxies for the frame that was just laid out.
    pub(super) fn sync_text_inputs(&mut self, viewport: Size) {
        let Some(document) = self.canvas.owner_document() else {
            return;
        };
        let Some(parent) = self.canvas.parent_node() else {
            return;
        };
        let tree = self.core.tree();
        let focused = tree.focused_text_field();
        let dialog = mikui_core::components::alert_dialog::open_trigger_ids(tree)
            .into_iter()
            .next();
        let canvas = self.canvas.get_bounding_client_rect();
        let mut kept = Vec::new();
        // Built at the first editor: most frames have none. The first entry of
        // a node counts.
        let (hits, rects) = (OnceCell::new(), OnceCell::new());
        for layout in &self.layouts {
            let id = layout.node;
            let Some(described) = describe(tree, id) else {
                continue;
            };
            let hits = hits.get_or_init(|| {
                let mut hits = HashMap::new();
                for hit in &self.hit_tests {
                    hits.entry(hit.node).or_insert(hit);
                }
                hits
            });
            let hit = hits.get(&id).copied();
            // A component that paints its own text gives its control no width.
            let shown_by = (layout.rect.size.width <= 0.0)
                .then(|| {
                    let rects = rects.get_or_init(|| {
                        let mut rects = HashMap::new();
                        for layout in &self.layouts {
                            rects.entry(layout.node).or_insert(layout.rect);
                        }
                        rects
                    });
                    self.shown_by(id, rects)
                })
                .flatten();
            let visible = match shown_by {
                Some(rect) => {
                    Some(rect.intersect(Rect::new(mikui_graphics::Point::new(0.0, 0.0), viewport)))
                        .filter(|rect| rect.size.width > 0.0 && rect.size.height > 0.0)
                }
                None => hit.and_then(|hit| links::visible_rect(hit, viewport)),
            };
            let reachable = visible.is_some_and(|visible| {
                !self.confirm_dialog.is_open()
                    && self.overlay_node_allowed(id)
                    && !self.dropdowns.covers_link(visible)
                    && self.overlay.allows_anchor(tree, id, visible)
                    && dialog.is_none_or(|trigger| {
                        mikui_core::components::alert_dialog::trigger_for(tree, id) == Some(trigger)
                    })
            });
            // One that is in use stays, though scrolled away or covered.
            if reachable || focused == Some(id) || tree.is_composing(id) {
                let rect = hit.filter(|_| shown_by.is_none());
                let rect =
                    rect.map_or(shown_by.unwrap_or(layout.rect), |hit| match hit.transform {
                        Some(transform) => {
                            let (rect, end) =
                                (hit.rect, (hit.rect.width_end(), hit.rect.height_end()));
                            let corners = [
                                rect.origin,
                                mikui_graphics::Point::new(end.0, rect.origin.y),
                                mikui_graphics::Point::new(end.0, end.1),
                                mikui_graphics::Point::new(rect.origin.x, end.1),
                            ]
                            .map(|corner| transform.apply(corner));
                            let min = |pick: fn(&mikui_graphics::Point) -> f32| {
                                corners.iter().map(pick).fold(f32::MAX, f32::min)
                            };
                            let max = |pick: fn(&mikui_graphics::Point) -> f32| {
                                corners.iter().map(pick).fold(f32::MIN, f32::max)
                            };
                            let (x, y) = (min(|p| p.x), min(|p| p.y));
                            Rect::new(
                                mikui_graphics::Point::new(x, y),
                                Size::new(max(|p| p.x) - x, max(|p| p.y) - y),
                            )
                        }
                        None => hit.rect,
                    });
                kept.push((id, described, rect));
            }
        }

        let staying: HashSet<NodeId> = kept.iter().map(|(id, ..)| *id).collect();
        let gone: Vec<_> = self
            .inputs
            .proxies
            .keys()
            .copied()
            .filter(|id| !staying.contains(id))
            .collect();
        let mut ended = false;
        for id in gone {
            let Some(proxy) = self.inputs.proxies.remove(&id) else {
                continue;
            };
            let element = proxy.editor.element();
            let focused = crate::live_update::focused_element(element).as_ref() == Some(element);
            let open = proxy.open;
            // Its listeners go first, so that nothing runs under this borrow.
            drop(proxy);
            if focused {
                set_tab_stops(&self.canvas, &self.inputs.sentinels, false);
                // Focus stays in the canvas rather than falling to the page.
                self.inputs.focus_canvas = true;
            }
            if open {
                self.core.tree_mut().end_text_composition(id);
                fire_action_reports(self.core.tree_mut());
                // By id: a hidden field has lost the focus by now.
                self.sync_date_picker_for_input(id);
                ended = true;
            }
        }
        if ended {
            // This frame is laid out already: what `edited` would draw, and
            // the views that follow the text, take one more.
            self.request_frame();
        }

        // The reports above may have changed the tree.
        let tree = self.core.tree();
        if kept.is_empty() {
            return;
        }
        let layer = match &self.inputs.layer {
            Some(layer) => layer.clone(),
            None => {
                let Ok(layer) = document
                    .create_element("div")
                    .and_then(|el| Ok(el.dyn_into::<HtmlElement>()?))
                else {
                    return;
                };
                if layer
                    .set_attribute(
                        "style",
                        "position:absolute;inset:0 auto auto 0;width:0;height:0;pointer-events:none",
                    )
                    .is_err()
                    || parent
                        .insert_before(&layer, self.canvas.next_sibling().as_ref())
                        .is_err()
                {
                    return;
                }
                self.inputs.layer.insert(layer).clone()
            }
        };
        // Read once: after a style write below it would cost a layout each time.
        let origin = layer.get_bounding_client_rect();
        for (id, described, mut rect) in kept {
            let proxy = match self.inputs.proxies.entry(id) {
                std::collections::hash_map::Entry::Occupied(slot) => slot.into_mut(),
                std::collections::hash_map::Entry::Vacant(slot) => {
                    match Proxy::new(
                        &layer,
                        id,
                        &described,
                        &self.self_weak,
                        &self.canvas,
                        &self.inputs.sentinels,
                    ) {
                        Ok(proxy) => slot.insert(proxy),
                        Err(error) => {
                            web_sys::console::error_1(&error);
                            continue;
                        }
                    }
                }
            };
            let element = proxy.editor.element();
            let flag = |set: bool| set.then_some("");
            set_attribute(element, "aria-label", Some(&described.name));
            set_attribute(
                element,
                "aria-description",
                super::file_input::description(tree, id),
            );
            proxy.disabled = described.disabled;
            // Disabling the focused element drops focus with no `blur`: focus
            // leaves first, then the element is disabled.
            let holds = crate::live_update::focused_element(element).as_ref() == Some(element);
            if described.disabled && (holds || proxy.open) {
                self.inputs.focus_canvas = true;
            } else {
                set_attribute(element, "disabled", flag(described.disabled));
            }
            set_attribute(element, "readonly", flag(described.read_only));
            set_attribute(element, "required", flag(described.required));
            set_attribute(element, "aria-invalid", described.invalid.then_some("true"));
            if !described.multiline {
                set_attribute(element, "type", Some(described.kind));
            }

            // While composing, the candidate window opens at the caret.
            let composing = tree.is_composing(id);
            if composing && focused == Some(id) {
                if let Some(caret) = self.caret_rect {
                    rect = Rect::new(caret.origin, Size::new(1.0, caret.size.height));
                }
            }
            let style = format!(
                "position:absolute;box-sizing:border-box;margin:0;padding:0;border:0;\
                 min-width:0;min-height:0;opacity:0;pointer-events:none;resize:none;\
                 overflow:hidden;left:{}px;top:{}px;width:{}px;height:{}px;font-size:{}px",
                canvas.left() - origin.left() + f64::from(rect.origin.x),
                canvas.top() - origin.top() + f64::from(rect.origin.y),
                rect.size.width,
                rect.size.height,
                rect.size.height.min(24.0) * 0.7,
            );
            set_attribute(element, "style", Some(&style));
            // The element of a composition belongs to the input method.
            if !proxy.open && !composing {
                proxy.show(tree, id);
            }
        }
    }

    fn start_composition(&mut self, id: NodeId) {
        let Some(proxy) = self.inputs.proxies.get_mut(&id).filter(|proxy| !proxy.open) else {
            return;
        };
        // Open from here on: nothing below may rewrite the element, or the
        // input method loses its composition.
        proxy.open = true;
        proxy.escaped = false;
        // The input method moves the selection: the end writes it anew.
        proxy.shown.take();
        proxy.start = read(&proxy.editor).unwrap_or_default();
        proxy.composed = proxy.start.clone();
        if self.core.tree().focused_text_field() != Some(id) {
            self.on_canvas_focus(id);
        }
        // A closed popup would show nothing of the composing text.
        if self.comboboxes.open_popup(self.core.tree_mut(), id) {
            self.rebuild_and_render();
        }
        let described = describe(self.core.tree(), id);
        let Some(proxy) = self.inputs.proxies.get_mut(&id) else {
            return;
        };
        if described.is_some_and(|editor| !editor.disabled && !editor.read_only) {
            self.core.tree_mut().begin_text_composition(id);
        }
        proxy.open = self.core.tree().is_composing(id);
        if !proxy.open {
            proxy.show(self.core.tree(), id);
        }
    }

    /// Write the composing text of the proxy into the tree.
    fn write_composing(&mut self, id: NodeId) {
        let Some(proxy) = self.inputs.proxies.get_mut(&id) else {
            return;
        };
        let editor = proxy.editor.clone();
        let Some((mut value, mut caret, mut anchor)) = read(&editor) else {
            return;
        };
        proxy.composed = (value.clone(), caret, anchor);
        // A popup that opened for this composition shows its query, not what
        // the element holds: put what was composed in place of its selection.
        if let (NativeEditor::Input(..), Some((text, at, from))) =
            (&editor, self.core.tree().text_composition_start(id))
        {
            if text != proxy.start.0 {
                let own = (proxy.start.0.as_str(), proxy.start.1, proxy.start.2);
                let (begin, end) = composed_range(own, &value);
                let (first, last) = (at.min(from.unwrap_or(at)), at.max(from.unwrap_or(at)));
                let moved = |offset: usize| first + offset.clamp(begin, end) - begin;
                (caret, anchor) = (moved(caret), anchor.map(moved));
                value = [&text[..first], &value[begin..end], &text[last..]].concat();
            }
        }
        match &editor {
            NativeEditor::Input(..) => {
                self.core
                    .tree_mut()
                    .edit_text_field(id, &value, caret, anchor);
            }
            NativeEditor::Area(_) => {
                let tree = self.core.tree_mut();
                let start = tree.text_composition_start(id).map(|(t, ..)| t.to_owned());
                render::edit_native_textarea(tree, id, value, caret, anchor, start);
            }
        }
        let tree = self.core.tree();
        self.composing = tree.text_composition_start(id).zip(text_of(tree, id)).map(
            |(start, (text, caret, anchor))| Composing {
                node: id,
                range: composed_range(start, text),
                selection: anchor.map(|anchor| (anchor.min(caret), anchor.max(caret))),
                show_caret: true,
            },
        );
    }

    /// `composing` is the event's own flag; `by_method` is also set for the
    /// events with which an input method ends a composition.
    fn on_proxy_input(&mut self, id: NodeId, composing: bool, by_method: bool) {
        let Some(proxy) = self.inputs.proxies.get(&id) else {
            return;
        };
        if proxy.open && by_method {
            self.write_composing(id);
            self.edited();
            self.caret_moved(id);
        } else if proxy.open {
            self.hold_from_tool(id);
        } else if composing {
            // What is left of a composition that has ended.
            proxy.show(self.core.tree(), id);
        } else {
            self.write_from_tool(id);
        }
    }

    /// A tool wrote the element's value during a composition: the write is
    /// held, and the element shows the composing text again, which the end of
    /// the composition reads.
    fn hold_from_tool(&mut self, id: NodeId) {
        let Some(proxy) = self.inputs.proxies.get(&id) else {
            return;
        };
        let (editor, composed) = (proxy.editor.clone(), proxy.composed.clone());
        let Some((value, caret, anchor)) = read(&editor) else {
            return;
        };
        // A tool may write what is composing: the last write wins.
        let rewrite = (value.as_str(), caret, anchor) != (&composed.0, composed.1, composed.2);
        let tree = self.core.tree_mut();
        if edit_text(tree, id, TextAccess::SetValue(&value)).is_ok() {
            let access = TextAccess::SetSelection {
                anchor: anchor.unwrap_or(caret),
                caret,
            };
            let _ = edit_text(tree, id, access);
        }
        // Writing what is there would only disturb the input method.
        if rewrite {
            let (value, caret, anchor) = composed;
            if let Err(error) = editor.write(&value, caret, anchor) {
                web_sys::console::error_1(&error);
            }
        }
    }

    /// Dictation, a dead key, autofill or a tool wrote the element's value.
    fn write_from_tool(&mut self, id: NodeId) {
        let Some(editor) = self.inputs.proxies.get(&id).map(|p| p.editor.clone()) else {
            return;
        };
        let Some((value, caret, anchor)) = read(&editor) else {
            return;
        };
        let unchanged = text_of(self.core.tree(), id).is_some_and(|(text, ..)| match &editor {
            NativeEditor::Input(..) => text == value,
            NativeEditor::Area(_) => text.replace("\r\n", "\n").replace('\r', "\n") == value,
        });
        if unchanged {
            return;
        }
        // A combobox filters only what is typed into the focused editor.
        if self.core.tree().focused_text_field() != Some(id)
            && super::combobox::is_editor(self.core.tree(), id)
        {
            self.on_canvas_focus(id);
        }
        let tree = self.core.tree_mut();
        // A number field takes a part of it, and the offsets move with that.
        let (value, caret, anchor) = tree
            .number_edit(id, &value, caret, anchor)
            .unwrap_or((value, caret, anchor));
        match edit_text(tree, id, TextAccess::SetValue(&value)) {
            Ok(_) => {
                let _ = edit_text(
                    tree,
                    id,
                    TextAccess::SetSelection {
                        anchor: anchor.unwrap_or(caret),
                        caret,
                    },
                );
                self.edited();
                self.caret_moved(id);
            }
            // The frame puts the element back.
            Err(_) => self.rebuild_and_render(),
        }
        self.show_proxies(&[(id, editor)]);
    }

    /// A selection that a tool or the user made in the element, focused or
    /// not. The browser sends the event late, and for the frame's own writes too.
    fn on_proxy_selection(&mut self, id: NodeId) {
        let Some(proxy) = self.inputs.proxies.get(&id).filter(|proxy| !proxy.open) else {
            return;
        };
        let editor = proxy.editor.clone();
        let Some((value, caret, anchor)) = read(&editor) else {
            return;
        };
        let tree = self.core.tree();
        // The tree has moved on since the element showed it: the event is older.
        if !proxy.has_shown(tree, id) {
            return;
        }
        let Some((text, ..)) = text_of(tree, id) else {
            return;
        };
        // Or it is of our own write.
        if !proxy.holds_text(&value, text) || editor.shows_selection(tree, id).unwrap_or(true) {
            return;
        }
        let area = matches!(editor, NativeEditor::Area(_));
        // A textarea counts each line break once.
        let offset = |at| {
            if area {
                render::raw_offset(text, at)
            } else {
                at
            }
        };
        let (anchor, caret) = (offset(anchor.unwrap_or(caret)), offset(caret));
        match select_clusters(self.core.tree_mut(), id, anchor, caret) {
            Ok(_) => {
                if self.core.tree().focused_text_field() == Some(id) {
                    self.restart_caret_blink();
                    // A selection by the pointer reveals nothing.
                    if self.reveal.by_keys() {
                        self.caret_moved(id);
                    }
                }
                self.rebuild_and_render();
                // Moved to clusters, maybe back to where the tree was.
                if !editor.shows_selection(self.core.tree(), id).unwrap_or(true) {
                    show(&editor, self.core.tree(), id);
                }
            }
            // Refused: the element shows the tree's selection again.
            Err(_) => show(&editor, self.core.tree(), id),
        }
    }

    fn end_proxy_composition(&mut self, id: NodeId, data: Option<String>) {
        let Some(proxy) = self.inputs.proxies.get_mut(&id) else {
            return;
        };
        if !proxy.open {
            proxy.show(self.core.tree(), id);
            return;
        }
        proxy.open = false;
        let escaped = proxy.escaped;
        // The browser's own end, not ours for a field that loses the focus.
        let typed = data.is_some() && !self.pointer_press_active;
        let editor = proxy.editor.clone();
        let own = proxy.start.0.clone();
        // Nothing left, after Escape or back at the start, is a cancel.
        let cancel = data.is_some_and(|data| data.is_empty())
            && (escaped || read(&editor).is_some_and(|(value, ..)| value == own));
        if cancel {
            self.core.tree_mut().cancel_text_composition(id);
        } else {
            self.write_composing(id);
            self.core.tree_mut().end_text_composition(id);
        }
        self.composing = None;
        self.edited();
        if typed {
            self.caret_moved(id);
        }
        self.show_proxies(&[(id, editor)]);
    }
}

fn on_focus(app: &Rc<RefCell<CanvasApp>>, id: NodeId) {
    let Ok(state) = app.try_borrow() else { return };
    // Focus that a script or an assistive technology gave the proxy.
    let enter = !state.inputs.moving.get()
        && state.core.tree().focused_text_field() != Some(id)
        && state.overlay_node_allowed(id);
    drop(state);
    if enter {
        CanvasApp::update(app, |state| {
            state.reveal.native_focus(id);
            state.on_canvas_focus(id);
        });
    }
}

fn on_blur(app: &Rc<RefCell<CanvasApp>>, id: NodeId, event: &Event) {
    let related = event
        .dyn_ref::<web_sys::FocusEvent>()
        .and_then(|event| event.related_target());
    let Ok(state) = app.try_borrow() else { return };
    let to_canvas = related
        .as_ref()
        .is_some_and(|target| target == state.canvas.as_ref());
    let to_proxy = related
        .as_ref()
        .is_some_and(|target| state.inputs.owns(target));
    // The canvas, its links and its file inputs are one focus stop with it.
    let inside = to_canvas
        || to_proxy
        || related
            .and_then(|target| target.dyn_into::<Element>().ok())
            .is_some_and(|target| {
                target.has_attribute("data-mikui-canvas-link")
                    || target.has_attribute("data-mikui-canvas-file-input")
            });
    let open = state
        .inputs
        .proxies
        .get(&id)
        .is_some_and(|proxy| proxy.open);
    let leaves = !inside && !state.inputs.moving.get();
    drop(state);
    if open {
        CanvasApp::update(app, |state| {
            // A browser may send no `compositionend` to a field losing focus.
            state.end_proxy_composition(id, None);
        });
    }
    if leaves {
        CanvasApp::update(app, CanvasApp::on_canvas_blur);
    }
}

fn on_event(app: &Rc<RefCell<CanvasApp>>, id: NodeId, event: &Event) {
    let input_type = || {
        event
            .dyn_ref::<web_sys::InputEvent>()
            .map(|event| event.input_type())
            .unwrap_or_default()
    };
    match event.type_().as_str() {
        "focus" => on_focus(app, id),
        "blur" => on_blur(app, id, event),
        "keydown" => {
            let Some(key) = event.dyn_ref::<web_sys::KeyboardEvent>() else {
                return;
            };
            if key.key() == "Escape" || key.code() == "Escape" {
                if let Ok(mut state) = app.try_borrow_mut() {
                    if let Some(proxy) = state.inputs.proxies.get_mut(&id) {
                        proxy.escaped = true;
                    }
                }
            }
            super::key_down(app, key);
        }
        "keyup" => {
            if let Some(key) = event.dyn_ref::<web_sys::KeyboardEvent>() {
                CanvasApp::update(app, |state| state.on_key_up(key));
            }
        }
        "compositionstart" => CanvasApp::update(app, |state| state.start_composition(id)),
        "compositionend" => {
            let data = event
                .dyn_ref::<web_sys::CompositionEvent>()
                .and_then(web_sys::CompositionEvent::data);
            CanvasApp::update(app, |state| state.end_proxy_composition(id, data));
        }
        // The browser's undo would bring back a text behind the tree's back.
        "beforeinput" if input_type().starts_with("history") => event.prevent_default(),
        "input" => {
            let composing = event
                .dyn_ref::<web_sys::InputEvent>()
                .is_some_and(web_sys::InputEvent::is_composing);
            let kind = input_type();
            let history = kind.starts_with("history");
            // Safari can end a composition with events that are not `composing`.
            let by_method = composing
                || matches!(
                    kind.as_str(),
                    "insertCompositionText"
                        | "insertFromComposition"
                        | "deleteCompositionText"
                        | "deleteByComposition"
                );
            CanvasApp::update(app, |state| {
                if history {
                    state.rebuild_and_render();
                } else {
                    state.on_proxy_input(id, composing, by_method);
                }
            });
        }
        "selectionchange" => {
            // A write of the frame fires this too, while nothing differs.
            if app.try_borrow_mut().is_ok() {
                CanvasApp::update(app, |state| state.on_proxy_selection(id));
            }
        }
        _ => {}
    }
}

impl Proxy {
    fn new(
        layer: &HtmlElement,
        id: NodeId,
        described: &Described,
        owner: &Weak<RefCell<CanvasApp>>,
        canvas: &HtmlCanvasElement,
        sentinels: &Sentinels,
    ) -> Result<Self, JsValue> {
        let document = layer.owner_document().ok_or(JsValue::NULL)?;
        let editor = if described.multiline {
            NativeEditor::Area(document.create_element("textarea")?.dyn_into()?)
        } else {
            let input: web_sys::HtmlInputElement = document.create_element("input")?.dyn_into()?;
            input.set_type(described.kind);
            NativeEditor::Input(input, Rc::new(NativeTextField::new(&document)?))
        };
        let element = editor.element();
        element.set_attribute(PROXY, "")?;
        element.set_attribute("tabindex", "-1")?;
        element.set_attribute("spellcheck", "false")?;
        let mut proxy = Self {
            editor,
            listeners: Vec::new(),
            open: false,
            escaped: false,
            start: Default::default(),
            composed: Default::default(),
            shown: RefCell::new(None),
            disabled: false,
        };
        for kind in [
            "focus",
            "blur",
            "keydown",
            "keyup",
            "compositionstart",
            "compositionend",
            "beforeinput",
            "input",
            "selectionchange",
        ] {
            let owner = owner.clone();
            let (canvas, sentinels) = (canvas.clone(), sentinels.clone());
            let listener: Listener = Closure::new(move |event: Event| {
                match kind {
                    "focus" => set_tab_stops(&canvas, &sentinels, true),
                    // The focus listener of where it goes closes them again.
                    "blur" => set_tab_stops(&canvas, &sentinels, false),
                    _ => {}
                }
                if let Some(app) = owner.upgrade() {
                    on_event(&app, id, &event);
                }
            });
            proxy
                .editor
                .element()
                .add_event_listener_with_callback(kind, listener.as_ref().unchecked_ref())?;
            proxy.listeners.push((kind, listener));
        }
        layer.append_child(proxy.editor.element())?;
        Ok(proxy)
    }
}
