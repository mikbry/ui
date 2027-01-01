//! Position browser-owned file inputs on the corresponding canvas element bounds.

use super::{links, CanvasApp};
use crate::render::{self, file_input};
use mikui_graphics::{HitTestEntry, Point, Rect, Size};
use mikui_runtime::{
    AppTree, FieldSlot, Node, NodeId, NodeKind, TextFieldKind, TextFieldProps, TextVariant,
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::{Rc, Weak},
};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Event, HtmlElement, HtmlInputElement};

#[derive(Default)]
pub(super) struct CanvasFiles {
    layer: Option<HtmlElement>,
    controls: HashMap<NodeId, FileInput>,
}

type Listener = Closure<dyn FnMut(Event)>;

struct FileInput {
    element: HtmlInputElement,
    listeners: Vec<(&'static str, Listener)>,
}

impl CanvasFiles {
    pub(super) fn retained_input(&self, id: NodeId) -> Option<&HtmlInputElement> {
        let element = &self.controls.get(&id)?.element;
        element.is_connected().then_some(element)
    }

    pub(super) fn focusable_input(&self, id: NodeId) -> Option<HtmlInputElement> {
        self.retained_input(id)
            .filter(|element| !element.disabled() && !element.hidden())
            .cloned()
    }
}

impl Drop for CanvasFiles {
    fn drop(&mut self) {
        if let Some(layer) = &self.layer {
            layer.remove();
        }
    }
}

pub(super) fn props(node: &Node) -> Option<&TextFieldProps> {
    match &node.kind {
        NodeKind::TextField(field) if field.kind == TextFieldKind::File => Some(field),
        _ => None,
    }
}

/// The accessible name of a native control: its own, its labels', or else its
/// placeholder. Never its value.
pub(super) fn name(
    tree: &AppTree,
    id: NodeId,
    dom_id: Option<&str>,
    placeholder: &str,
    fallback: &str,
) -> String {
    if let Some(name) = mikui_runtime::explicit_accessible_name(tree, id) {
        return name.to_owned();
    }
    let labels: Vec<_> = tree
        .nodes()
        .filter_map(|node| match &node.kind {
            NodeKind::Text(text)
                if text.variant == TextVariant::Label
                    && dom_id.is_some()
                    && text.for_id.as_deref() == dom_id
                    && !text.content.trim().is_empty() =>
            {
                Some(text.content.trim())
            }
            _ => None,
        })
        .collect();
    if !labels.is_empty() {
        labels.join(" ")
    } else if placeholder.trim().is_empty() {
        fallback.into()
    } else {
        placeholder.into()
    }
}

pub(super) fn description(tree: &AppTree, id: NodeId) -> Option<&str> {
    let parents = std::iter::successors(tree.get(id)?.parent, |id| tree.get(*id)?.parent);
    let field = parents
        .into_iter()
        .find(|&id| matches!(tree.field_slot(id), Some(FieldSlot::Field { .. })))?;
    let help = mikui_core::components::field::field_part(tree, field, FieldSlot::Description)?;
    match &tree.get(help)?.kind {
        NodeKind::Text(text) => Some(&text.content),
        _ => None,
    }
}

impl CanvasApp {
    pub(super) fn sync_native_files(&mut self, viewport: Size) {
        let tree = self.core.tree();
        let Some(document) = self.canvas.owner_document() else {
            return;
        };
        let fg = self.interaction.focused_node;
        let prev_focused = fg.is_some_and(|id| self.files.controls.contains_key(&id));
        let hits = &self.hit_tests;
        let entries = self
            .layouts
            .iter()
            .filter_map(|layout| {
                let node = tree.get(layout.node)?;
                let field = props(node)?;
                if !self.overlay_node_allowed(node.id) {
                    return None;
                }
                let hit = hits
                    .iter()
                    .find(|hit| hit.node == node.id && hit.rect == layout.rect);
                let bars: Vec<Rect> = self.scroll_model().tracks_over(node.id).collect();
                Some((node, field, hit, bars))
            })
            .collect::<Vec<_>>();
        let layer = &mut self.files.layer;
        let controls = &mut self.files.controls;
        controls.retain(|&id, input| {
            let Some(node) = tree.get(id) else {
                return false;
            };
            let Some(field) = props(node) else {
                return false;
            };
            // Keep native constraints current even when layout omits this field.
            let _ = file_input::update(&input.element, node, field);
            true
        });
        let mut shown = HashSet::new();
        let dialog = mikui_core::components::alert_dialog::open_trigger_ids(tree)
            .into_iter()
            .next();
        let bounds = self.canvas.get_bounding_client_rect();
        let Some(parent) = self.canvas.parent_node() else {
            return;
        };
        for (node, field, hit, bars) in entries {
            let layer = if let Some(layer) = layer.as_ref() {
                layer
            } else {
                let Ok(element) = document
                    .create_element("div")
                    .and_then(|el| Ok(el.dyn_into::<HtmlElement>()?))
                else {
                    continue;
                };
                if element.set_attribute("style", "position:absolute;inset:0 auto auto 0;width:0;height:0;pointer-events:none").is_err()
                    || parent.insert_before(&element, self.canvas.next_sibling().as_ref()).is_err()
                {
                    continue;
                }
                layer.insert(element)
            };
            let binding = match controls.entry(node.id) {
                std::collections::hash_map::Entry::Occupied(slot) => slot.into_mut(),
                std::collections::hash_map::Entry::Vacant(slot) => {
                    let Ok(input) = FileInput::new(layer, node, field, &self.self_weak) else {
                        continue;
                    };
                    slot.insert(input)
                }
            };
            let input = &binding.element;
            let label = name(
                tree,
                node.id,
                field.id.as_deref(),
                &field.placeholder,
                "Choose file",
            );
            let _ = file_input::set_attribute(input, "aria-label", Some(&label));
            let _ =
                file_input::set_attribute(input, "aria-description", description(tree, node.id));
            let Some((hit, visible)) = hit
                .and_then(|hit| links::visible_rect(hit, viewport).map(|visible| (hit, visible)))
            else {
                continue;
            };
            // A bar painted over the input keeps its own strip.
            let visible = bars.into_iter().fold(visible, beside);
            if self.confirm_dialog.is_open()
                || self.dropdowns.covers_link(visible)
                || !self.overlay.allows_anchor(tree, node.id, visible)
                || dialog.is_some_and(|trigger| {
                    mikui_core::components::alert_dialog::trigger_for(tree, node.id)
                        != Some(trigger)
                })
            {
                continue;
            }
            let origin = layer.get_bounding_client_rect();
            let style = positioned(
                hit,
                visible,
                bounds.left() - origin.left(),
                bounds.top() - origin.top(),
            );
            if file_input::set_attribute(input, "style", Some(&style)).is_ok() {
                shown.insert(node.id);
            }
        }
        // Keep the native element while clipped or covered so returning to
        // the field preserves the browser's FileList for this node identity.
        for (&id, binding) in controls.iter() {
            let hidden = !shown.contains(&id);
            if binding.element.hidden() != hidden {
                binding.element.set_hidden(hidden);
            }
        }
        if prev_focused && fg.is_some_and(|id| self.files.focusable_input(id).is_none()) {
            self.set_focused_node(None);
        }
    }
}

impl FileInput {
    fn new(
        layer: &HtmlElement,
        node: &Node,
        field: &TextFieldProps,
        owner: &Weak<RefCell<CanvasApp>>,
    ) -> Result<Self, JsValue> {
        let document = layer.owner_document().ok_or(JsValue::NULL)?;
        let element = file_input::render(&document, node, field)?;
        element.set_attribute("data-mikui-canvas-file-input", "")?;
        element.set_hidden(true);
        element.set_tab_index(-1);
        let mut input = Self {
            element,
            listeners: Vec::new(),
        };
        let id = node.id;
        input.listen("focus", owner, move |app, _| {
            let Ok(state) = app.try_borrow() else { return };
            let enabled = state.files.focusable_input(id).is_some();
            drop(state);
            if enabled {
                CanvasApp::update(app, |state| {
                    state.reveal.native_focus(id);
                    state.on_canvas_focus(id);
                });
            }
        })?;
        input.listen("blur", owner, move |app, event| {
            let Ok(state) = app.try_borrow() else { return };
            let to_canvas = event
                .dyn_ref::<web_sys::FocusEvent>()
                .and_then(|event| event.related_target())
                .is_some_and(|target| {
                    target == *state.canvas.as_ref() || state.inputs.owns(&target)
                });
            let clear = state.interaction.focused_node == Some(id) && !to_canvas;
            drop(state);
            if let Ok(mut state) = app.try_borrow_mut() {
                state.reveal.release(id);
            }
            if clear {
                CanvasApp::update(app, CanvasApp::on_canvas_blur);
            }
        })?;
        input.listen("keydown", owner, move |app, event| {
            let Some(event) = event.dyn_ref::<web_sys::KeyboardEvent>() else {
                return;
            };
            match event.key().as_str() {
                "Tab" => {
                    if let Some(target) = CanvasApp::tab_target(app, Some(id), event.shift_key()) {
                        if CanvasApp::tab_to(app, target) {
                            event.prevent_default();
                        }
                    } else if app.borrow().overlay_modal_open() {
                        event.prevent_default();
                    } else {
                        let canvas = app.borrow().canvas.clone();
                        let _ = canvas.focus_with_options(&render::in_place());
                    }
                }
                "Escape" => {
                    CanvasApp::update(app, |state| state.on_key_down(event));
                }
                _ => {}
            }
        })?;
        input.listen("pointerdown", owner, move |app, _| {
            if let Ok(mut state) = app.try_borrow_mut() {
                state.reveal.press(id);
            }
        })?;
        input.listen("click", owner, move |app, event| {
            let Some(mouse) = event
                .dyn_ref::<web_sys::MouseEvent>()
                .filter(|event| event.detail() > 0)
            else {
                return;
            };
            let Ok(state) = app.try_borrow() else { return };
            let canvas = state.canvas.get_bounding_client_rect();
            let point = Point::new(
                (f64::from(mouse.client_x()) - canvas.left()) as f32,
                (f64::from(mouse.client_y()) - canvas.top()) as f32,
            );
            if !state.overlay_hit_allowed(id, point)
                || mikui_graphics::hit_test(&state.hit_tests, point)
                    .is_none_or(|hit| hit.node != id)
            {
                event.prevent_default();
            }
        })?;
        input.listen("wheel", owner, |app, event| {
            if let Some(wheel) = event.dyn_ref::<web_sys::WheelEvent>() {
                if super::attachment::wheel_event(app, wheel) {
                    event.prevent_default();
                }
            }
        })?;
        layer.append_child(&input.element)?;
        Ok(input)
    }

    fn listen(
        &mut self,
        kind: &'static str,
        owner: &Weak<RefCell<CanvasApp>>,
        mut handler: impl FnMut(&Rc<RefCell<CanvasApp>>, Event) + 'static,
    ) -> Result<(), JsValue> {
        let owner = owner.clone();
        let listener = Closure::new(move |event: Event| {
            if let Some(app) = owner.upgrade() {
                handler(&app, event);
            }
        });
        self.element
            .add_event_listener_with_callback(kind, listener.as_ref().unchecked_ref())?;
        self.listeners.push((kind, listener));
        Ok(())
    }
}

impl Drop for FileInput {
    fn drop(&mut self) {
        for (kind, listener) in &self.listeners {
            let _ = self
                .element
                .remove_event_listener_with_callback(kind, listener.as_ref().unchecked_ref());
        }
        self.element.remove();
    }
}

/// `rect` without the strip of a bar along one of its edges.
fn beside(mut rect: Rect, bar: Rect) -> Rect {
    let shared = rect.intersect(bar);
    if shared.size.width <= 0.0 || shared.size.height <= 0.0 {
        return rect;
    }
    if bar.size.height > bar.size.width {
        if bar.center().x > rect.center().x {
            rect.size.width = shared.origin.x - rect.origin.x;
        } else {
            rect.size.width = rect.width_end() - shared.width_end();
            rect.origin.x = shared.width_end();
        }
    } else {
        rect.size.height = shared.origin.y - rect.origin.y;
    }
    rect
}

fn positioned(hit: &HitTestEntry, visible: Rect, left: f64, top: f64) -> String {
    let rect = hit.rect;
    let clip = if let Some(transform) = hit.transform {
        // Measure the native input in local pixels, then apply the same
        // affine transform and screen-space clip as its canvas element.
        let inverse = transform.inverse().expect("visible geometry is invertible");
        let origin = transform.apply(rect.origin);
        let corners = [
            visible.origin,
            Point::new(visible.width_end(), visible.origin.y),
            Point::new(visible.width_end(), visible.height_end()),
            Point::new(visible.origin.x, visible.height_end()),
        ];
        let coordinates = corners.map(|point| {
            let local = inverse.apply(point);
            format!(
                "{}px {}px",
                local.x - rect.origin.x,
                local.y - rect.origin.y
            )
        });
        format!(
            "transform-origin:0 0;transform:matrix({},{},{},{},{},{});clip-path:polygon({});",
            transform.a,
            transform.b,
            transform.c,
            transform.d,
            origin.x - rect.origin.x,
            origin.y - rect.origin.y,
            coordinates.join(",")
        )
    } else if visible == rect {
        String::new()
    } else {
        format!(
            "clip-path:inset({}px {}px {}px {}px);",
            visible.origin.y - rect.origin.y,
            rect.width_end() - visible.width_end(),
            rect.height_end() - visible.height_end(),
            visible.origin.x - rect.origin.x
        )
    };
    format!("position:absolute;box-sizing:border-box;pointer-events:auto;left:{}px;top:{}px;width:{}px;height:{}px;{clip}", left + f64::from(rect.origin.x), top + f64::from(rect.origin.y), rect.size.width, rect.size.height)
}
