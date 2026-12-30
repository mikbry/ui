//! The canvas's accessible sliders: a native range input that shows nothing
//! over each painted thumb. The pointer goes to the canvas; assistive
//! technology and the focus of Tab go to the input.

use super::{key_down, CanvasApp};
use mikui_core::components::slider;
use mikui_graphics::Size;
use mikui_runtime::NodeId;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Element, Event, HtmlElement, HtmlInputElement};

const MARK: &str = "data-mikui-canvas-slider";

type Listener = Closure<dyn FnMut(Event)>;
type Handler = fn(&Rc<RefCell<CanvasApp>>, &HtmlInputElement, NodeId, &Event);

#[derive(Default)]
pub(super) struct CanvasSliders {
    layer: Option<HtmlElement>,
    thumbs: HashMap<NodeId, Proxy>,
}

struct Proxy {
    element: HtmlInputElement,
    listeners: Vec<(&'static str, Listener)>,
}

/// Whether `element` is one of these inputs.
pub(super) fn is_proxy(element: &web_sys::EventTarget) -> bool {
    element
        .dyn_ref::<Element>()
        .is_some_and(|element| element.has_attribute(MARK))
}

fn set_attribute(element: &Element, name: &str, value: Option<&str>) {
    if element.get_attribute(name).as_deref() == value {
        return;
    }
    let result = match value {
        Some(value) => element.set_attribute(name, value),
        None => element.remove_attribute(name),
    };
    if let Err(error) = result {
        web_sys::console::error_1(&error);
    }
}

impl CanvasSliders {
    pub(super) fn element(&self, id: NodeId) -> Option<&HtmlInputElement> {
        self.thumbs.get(&id).map(|proxy| &proxy.element)
    }

    /// Whether `element` is an input of this canvas, and not of another one.
    pub(super) fn holds(&self, element: &Element) -> bool {
        self.thumbs
            .values()
            .any(|proxy| element == proxy.element.unchecked_ref::<Element>())
    }
}

impl CanvasApp {
    pub(super) fn sync_native_sliders(&mut self, viewport: Size) {
        let tree = self.core.tree();
        let dialog = mikui_core::components::alert_dialog::open_trigger_ids(tree)
            .into_iter()
            .next();
        let (Some(parent), Some(document)) =
            (self.canvas.parent_node(), self.canvas.owner_document())
        else {
            return;
        };
        let canvas = self.canvas.get_bounding_client_rect();
        let mut shown = HashSet::new();
        for entry in &self.layouts {
            let id = entry.node;
            let Some(thumb) = slider::thumb(tree, id) else {
                continue;
            };
            if self.confirm_dialog.is_open()
                || tree.is_hidden_at_viewport(id, viewport.width)
                || !self.overlay_node_allowed(id)
                || dialog.is_some_and(|trigger| {
                    mikui_core::components::alert_dialog::trigger_for(tree, id) != Some(trigger)
                })
            {
                continue;
            }
            let layer = if let Some(layer) = &self.sliders.layer {
                layer
            } else {
                let Ok(element) = document.create_element("div").and_then(|element| {
                    let element = element.dyn_into::<HtmlElement>()?;
                    element.set_attribute(
                        "style",
                        "position:absolute;inset:0 auto auto 0;width:0;height:0;pointer-events:none",
                    )?;
                    parent.insert_before(&element, self.canvas.next_sibling().as_ref())?;
                    Ok(element)
                }) else {
                    continue;
                };
                self.sliders.layer.insert(element)
            };
            let proxy = match self.sliders.thumbs.entry(id) {
                std::collections::hash_map::Entry::Occupied(proxy) => proxy.into_mut(),
                std::collections::hash_map::Entry::Vacant(slot) => {
                    let Ok(proxy) = Proxy::new(layer, id, &self.self_weak) else {
                        continue;
                    };
                    slot.insert(proxy)
                }
            };
            shown.insert(id);
            let input = &proxy.element;
            // The limits come first: an input keeps its value inside them.
            set_attribute(input, "min", Some(&thumb.min.to_string()));
            set_attribute(input, "max", Some(&thumb.max.to_string()));
            // Not the step: the browser would move an end that is off its grid.
            set_attribute(input, "step", Some("any"));
            let value = thumb.value.to_string();
            if input.value() != value {
                input.set_value(&value);
            }
            set_attribute(input, "aria-label", thumb.name.as_deref());
            set_attribute(input, "aria-valuetext", thumb.text.as_deref());
            let orientation = if thumb.vertical {
                "vertical"
            } else {
                "horizontal"
            };
            set_attribute(input, "aria-orientation", Some(orientation));
            if input.disabled() != thumb.disabled {
                input.set_disabled(thumb.disabled);
            }
            let origin = layer.get_bounding_client_rect();
            let rect = entry.rect;
            let style = format!(
                "position:absolute;box-sizing:border-box;margin:0;padding:0;opacity:0;\
                 pointer-events:none;left:{}px;top:{}px;width:{}px;height:{}px",
                canvas.left() - origin.left() + f64::from(rect.origin.x),
                canvas.top() - origin.top() + f64::from(rect.origin.y),
                rect.size.width,
                rect.size.height,
            );
            set_attribute(input, "style", Some(&style));
        }
        // Removing a focused element can suppress its blur event.
        let lost = self.interaction.focused_node.is_some_and(|id| {
            !shown.contains(&id)
                && self.sliders.element(id).is_some_and(|input| {
                    crate::live_update::focused_element(&self.canvas)
                        .is_some_and(|active| &active == input.unchecked_ref::<Element>())
                })
        });
        self.sliders.thumbs.retain(|id, _| shown.contains(id));
        if lost {
            self.set_focused_node(None);
        }
    }
}

impl Proxy {
    fn new(
        layer: &HtmlElement,
        node: NodeId,
        owner: &Weak<RefCell<CanvasApp>>,
    ) -> Result<Self, JsValue> {
        let document = layer
            .owner_document()
            .ok_or_else(|| JsValue::from_str("slider layer has no document"))?;
        let element = document
            .create_element("input")?
            .dyn_into::<HtmlInputElement>()?;
        element.set_type("range");
        element.set_attribute(MARK, "")?;
        element.set_tab_index(-1);
        let mut proxy = Self {
            element,
            listeners: Vec::new(),
        };
        proxy.listen("input", node, owner, |app, input, node, _| {
            let value = input.value_as_number() as f32;
            CanvasApp::update(app, |state| state.set_slider_value(node, value));
        })?;
        proxy.listen("focus", node, owner, |app, _, node, _| {
            // The app's own focus of the input arrives while it is borrowed.
            let entering = app
                .try_borrow()
                .is_ok_and(|state| state.interaction.focused_node != Some(node));
            if entering {
                CanvasApp::update(app, |state| {
                    state.reveal.native_focus(node);
                    state.on_canvas_focus(node);
                });
            }
        })?;
        proxy.listen("blur", node, owner, |app, _, node, event| {
            let Ok(state) = app.try_borrow() else { return };
            let kept = event
                .dyn_ref::<web_sys::FocusEvent>()
                .and_then(|event| event.related_target())
                .is_some_and(|target| {
                    target == *state.canvas.as_ref()
                        || state.inputs.owns(&target)
                        || is_proxy(&target)
                });
            let clear = state.interaction.focused_node == Some(node) && !kept;
            drop(state);
            if clear {
                CanvasApp::update(app, CanvasApp::on_canvas_blur);
            }
        })?;
        proxy.listen("keydown", node, owner, |app, _, _, event| {
            let Some(event) = event.dyn_ref::<web_sys::KeyboardEvent>() else {
                return;
            };
            let key = event.key();
            // Tab goes on from the canvas, which the next control expects.
            if key == "Tab" {
                let canvas = app.borrow().canvas.clone();
                let _ = canvas.focus_with_options(&crate::render::in_place());
            }
            key_down(app, event);
            // The input's own keys do not know right-to-left or the neighbour.
            if key.starts_with("Arrow") || matches!(&*key, "Home" | "End" | "PageUp" | "PageDown") {
                event.prevent_default();
            }
        })?;
        layer.append_child(&proxy.element)?;
        Ok(proxy)
    }

    fn listen(
        &mut self,
        name: &'static str,
        node: NodeId,
        owner: &Weak<RefCell<CanvasApp>>,
        handler: Handler,
    ) -> Result<(), JsValue> {
        let owner = owner.clone();
        let input = self.element.clone();
        let listener = Closure::wrap(Box::new(move |event: Event| {
            if let Some(app) = owner.upgrade() {
                handler(&app, &input, node, &event);
            }
        }) as Box<dyn FnMut(Event)>);
        self.element
            .add_event_listener_with_callback(name, listener.as_ref().unchecked_ref())?;
        self.listeners.push((name, listener));
        Ok(())
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        for (name, listener) in &self.listeners {
            let _ = self
                .element
                .remove_event_listener_with_callback(name, listener.as_ref().unchecked_ref());
        }
        self.element.remove();
    }
}
