//! Native browser interaction for link-styled canvas controls. The scene
//! still paints the complete control. An anchor follows its measured hit
//! rectangle so the browser owns activation and the link context menu.

#[path = "canvas/link_clip.rs"]
mod clip;
use super::{CanvasApp, PendingKeyOp};
use crate::render;
use clip::{rectangle, silhouette, uncovered, Polygon};
use mikui_core::components::overlay;
use mikui_graphics::{HitTestEntry, Point, Rect, Size};
use mikui_runtime::{AppTree, NodeId, NodeKind};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Event, HtmlAnchorElement, HtmlElement, PointerEvent};

type Listener = Closure<dyn FnMut(Event)>;

#[derive(Default)]
pub(super) struct CanvasLinks {
    layer: Option<HtmlElement>,
    anchors: HashMap<NodeId, Anchor>,
    pub(super) hovered: Option<NodeId>,
    pressed: Option<(NodeId, i32)>,
    touch_scroll: Option<(NodeId, i32)>,
    suppress_touch_click: Option<(NodeId, i32)>,
}

struct Anchor {
    element: HtmlAnchorElement,
    /// Whether this anchor claims a swipe from the browser. See
    /// [`Anchor::claim_swipes`].
    claims_swipes: bool,
    listeners: Vec<(&'static str, Listener)>,
}

pub(super) struct Link<'a> {
    href: &'a str,
    name: &'a str,
    new_tab: bool,
    disabled: bool,
}

pub(super) fn control_link(tree: &AppTree, id: NodeId) -> Option<Link<'_>> {
    match &tree.get(id)?.kind {
        NodeKind::View(_) => {
            let link = tree.binding::<mikui_core::headless::link::Link>(id)?;
            Some(Link {
                href: &link.href,
                name: &link.name,
                new_tab: link.new_tab,
                disabled: tree.inherits_disabled(id),
            })
        }
        NodeKind::Button(button) => {
            let details = button.details.as_ref()?;
            Some(Link {
                href: details.href.as_deref()?,
                name: details.accessible_name.as_deref().unwrap_or(&button.label),
                new_tab: details.link_new_tab,
                disabled: button.disabled,
            })
        }
        NodeKind::Custom { type_name, props } if type_name == "badge" => Some(Link {
            href: props["href"].as_str()?,
            name: props["label"].as_str().unwrap_or("badge"),
            new_tab: false,
            disabled: false,
        }),
        _ => None,
    }
}

impl CanvasLinks {
    pub(super) fn anchor(&self, id: NodeId) -> Option<&HtmlAnchorElement> {
        self.anchors
            .get(&id)
            .map(|anchor| &anchor.element)
            .filter(|element| element.has_attribute("href"))
    }

    pub(super) fn armed(&self) -> Option<NodeId> {
        self.pressed
            .map(|(node, _)| node)
            .filter(|&node| self.hovered == Some(node))
    }
}

impl CanvasApp {
    /// Returns true if a filtered link redirected opening focus and the scene
    /// needs to be rebuilt with the actual focused control.
    pub(super) fn sync_native_links(&mut self, viewport: Size) -> bool {
        let tree = self.core.tree();
        let modal = mikui_core::components::alert_dialog::open_trigger_ids(tree)
            .into_iter()
            .next();
        let mut current = HashSet::new();
        let mut pointer_targets = HashSet::new();
        // Graphics paints raised elements after their siblings. Respect that
        // order in native browser hit testing, including partial overlap.
        let raised = self
            .hit_tests
            .iter()
            .enumerate()
            .filter_map(|(index, hit)| {
                tree.presentation::<mikui_style::element::Raised>(hit.node)
                    .filter(|r| r.0)?;
                Some((index, hit, visible_rect(hit, viewport)?))
            })
            .collect::<Vec<_>>();
        for entry in &self.layouts {
            let Some(link) = control_link(tree, entry.node).filter(|link| !link.disabled) else {
                continue;
            };
            if self.confirm_dialog.is_open()
                || !self.overlay_node_allowed(entry.node)
                || modal.is_some_and(|trigger| {
                    mikui_core::components::alert_dialog::trigger_for(tree, entry.node)
                        != Some(trigger)
                })
            {
                continue;
            }
            current.insert(entry.node);
            let Some(parent) = self.canvas.parent_node() else {
                continue;
            };
            let Some(document) = self.canvas.owner_document() else {
                continue;
            };
            // The first hit is the painted silhouette. Subsequent hits of
            // the same node are only the enlarged touch-target strips.
            let hit = self
                .hit_tests
                .iter()
                .enumerate()
                .find(|(_, hit)| hit.node == entry.node && hit.rect == entry.rect);
            let visible = hit.and_then(|(_, hit)| visible_rect(hit, viewport));
            let scroll_at_link = visible.is_some_and(|rect| {
                self.overlay_scroll_area_at(rect.center()).is_some()
                    && !self.pans_drawn_area(rect.center())
            });
            let bars: Vec<Rect> = self.scroll_model().tracks_over(entry.node).collect();
            // The plane has no layout size. Sharing the canvas's DOM parent
            // lets it follow ordinary page scrolling without a scroll handler.
            let layer = if let Some(layer) = &self.links.layer {
                layer
            } else {
                let Ok(element) = document.create_element("div").and_then(|el| {
                    let element = el.dyn_into::<HtmlElement>()?;
                    element.set_attribute(
                        "style",
                        "position:absolute;inset:0 auto auto 0;width:0;height:0;pointer-events:none",
                    )?;
                    parent.insert_before(&element, self.canvas.next_sibling().as_ref())?;
                    Ok(element)
                }) else {
                    continue;
                };
                self.links.layer.insert(element)
            };
            let anchor = match self.links.anchors.entry(entry.node) {
                std::collections::hash_map::Entry::Occupied(anchor) => anchor.into_mut(),
                std::collections::hash_map::Entry::Vacant(slot) => {
                    let Ok(anchor) = Anchor::new(layer, entry.node, &self.self_weak) else {
                        continue;
                    };
                    slot.insert(anchor)
                }
            };
            if scroll_at_link && super::overlay::swipes_can_be_claimed() {
                anchor.claim_swipes(&self.self_weak);
            }
            anchor.update_metadata(link.href, link.name, link.new_tab);
            let current = tree
                .presentation::<mikui_runtime::view_geometry::ElementAttributes>(entry.node)
                .and_then(|attrs| attrs.0.iter().find(|(key, _)| *key == "aria-current"));
            if let Some((_, value)) = current {
                set_attribute(&anchor.element, "aria-current", value);
            } else if anchor.element.has_attribute("aria-current") {
                let _ = anchor.element.remove_attribute("aria-current");
            }
            let style = if anchor.element.has_attribute("href") {
                hit.zip(visible).map(|((index, hit), visible)| {
                    let canvas = self.canvas.get_bounding_client_rect();
                    let origin = layer.get_bounding_client_rect();
                    let mut occlusion = attachment_actions(
                        tree,
                        entry.node,
                        &self.layouts,
                        &self.hit_tests,
                        viewport,
                    );
                    occlusion.extend(bars.iter().map(|&bar| rectangle(bar)));
                    occlusion.extend(raised.iter().filter_map(|&(order, raised_hit, bounds)| {
                        let overlap = visible.intersect(bounds);
                        (order > index && overlap.size.width > 0. && overlap.size.height > 0.)
                            .then(|| silhouette(raised_hit, bounds))
                    }));
                    let pieces = (hit.transform.is_some() || !occlusion.is_empty())
                        .then(|| uncovered(visible, &occlusion));
                    let pointer_enabled = pieces.as_ref().is_none_or(|parts| !parts.is_empty())
                        && !self.dropdowns.covers_link(visible)
                        && self.overlay.allows_anchor(tree, entry.node, visible);
                    if pointer_enabled {
                        pointer_targets.insert(entry.node);
                    }
                    let mut style = anchor_style(
                        hit,
                        visible,
                        canvas.left() - origin.left(),
                        canvas.top() - origin.top(),
                        pointer_enabled,
                        pieces.as_deref(),
                    );
                    if pointer_enabled && scroll_at_link {
                        style.push_str("touch-action:pan-x pinch-zoom;");
                    }
                    style
                })
            } else {
                None
            };
            set_attribute(
                &anchor.element,
                "style",
                style.as_deref().unwrap_or("display:none"),
            );
        }

        let had_link_focus = self
            .interaction
            .focused_node
            .is_some_and(|id| self.links.anchors.contains_key(&id));
        self.links.anchors.retain(|id, _| current.contains(id));
        if self
            .links
            .hovered
            .is_some_and(|id| !pointer_targets.contains(&id))
        {
            self.links.hovered = None;
        }
        if self
            .links
            .pressed
            .is_some_and(|(id, _)| !pointer_targets.contains(&id))
        {
            self.links.pressed = None;
        }
        if let Some((_, pointer)) = self
            .links
            .touch_scroll
            .filter(|(id, _)| !current.contains(id))
        {
            self.overlay.cancel(pointer);
            self.links.touch_scroll = None;
        }
        if self.reconcile_overlay_link_focus() {
            return true;
        }
        // Removing a focused element can suppress its blur event.
        if had_link_focus
            && self
                .interaction
                .focused_node
                .is_some_and(|id| self.links.anchor(id).is_none())
        {
            self.set_focused_node(None);
        }
        if let (Some(trigger), Some(id)) = (modal, self.interaction.focused_node) {
            let is_modal_link = mikui_core::components::alert_dialog::description_link_id(
                self.core.tree(),
                trigger,
            ) == Some(id);
            if is_modal_link
                && self
                    .links
                    .anchor(id)
                    .is_some_and(|anchor| !anchor.matches(":focus").unwrap_or(false))
            {
                self.request_page_focus(id);
            }
        }
        false
    }

    /// Keep synthetic canvas Tab order while letting an anchor hold real
    /// browser focus for Enter, modifiers, and assistive technology.
    pub(super) fn tab_to(owner: &Rc<RefCell<Self>>, target: NodeId) -> bool {
        let (moved, anchor, canvas) = Self::update(owner, |app| {
            let moved = app.apply_tab_press(target);
            if moved {
                app.focus_view_member(target);
                app.rebuild_and_render();
            }
            let control = app
                .files
                .focusable_input(target)
                .map(|input| input.unchecked_into::<HtmlElement>())
                .or_else(|| {
                    app.sliders
                        .element(target)
                        .cloned()
                        .map(|input| input.unchecked_into::<HtmlElement>())
                })
                .or_else(|| {
                    app.links
                        .anchor(target)
                        .cloned()
                        .map(|anchor| anchor.unchecked_into::<HtmlElement>())
                });
            (moved, control, app.canvas.clone())
        });
        if let Some(anchor) = anchor {
            let _ = anchor.focus_with_options(&render::in_place());
        } else if moved && !owner.borrow().holds_focus() {
            let _ = canvas.focus_with_options(&render::in_place());
        }
        moved
    }

    pub(super) fn native_link_is_focus_visible(&self, id: NodeId) -> bool {
        self.links
            .anchor(id)
            .is_none_or(|anchor| anchor.matches(":focus-visible").unwrap_or(false))
    }
}

impl Anchor {
    fn new(
        layer: &HtmlElement,
        node: NodeId,
        owner: &Weak<RefCell<CanvasApp>>,
    ) -> Result<Self, JsValue> {
        let document = layer
            .owner_document()
            .ok_or_else(|| JsValue::from_str("link layer has no document"))?;
        let element = document
            .create_element("a")?
            .dyn_into::<HtmlAnchorElement>()?;
        element.set_attribute("data-mikui-canvas-link", "")?;
        element.set_tab_index(-1);
        let mut anchor = Self {
            element,
            claims_swipes: false,
            listeners: Vec::new(),
        };
        anchor.listen("focus", owner, move |app, _| {
            if app.try_borrow().is_ok() {
                CanvasApp::update(app, |app| {
                    app.reveal.native_focus(node);
                    app.on_canvas_focus(node);
                });
            }
        })?;
        anchor.listen("blur", owner, move |app, event| {
            let Ok(state) = app.try_borrow() else { return };
            let to_canvas = event
                .dyn_ref::<web_sys::FocusEvent>()
                .and_then(|event| event.related_target())
                .is_some_and(|target| {
                    target == *state.canvas.as_ref() || state.inputs.owns(&target)
                });
            let clear = state.interaction.focused_node == Some(node) && !to_canvas;
            drop(state);
            if let Ok(mut state) = app.try_borrow_mut() {
                state.reveal.release(node);
            }
            if clear {
                CanvasApp::update(app, CanvasApp::on_canvas_blur);
            }
        })?;
        anchor.listen("keydown", owner, move |app, event| {
            let Some(event) = event.dyn_ref::<web_sys::KeyboardEvent>() else {
                return;
            };
            let key = event.key();
            // A disclosure can move focus from the canvas to this native
            // anchor before its activation key is released. Only a fresh
            // press should follow the link.
            if event.repeat() && matches!(key.as_str(), "Enter" | " ") {
                let state = app.borrow();
                if overlay::routed(state.core.tree(), node)
                    || super::button_activation_key(event)
                        .is_some_and(|code| state.overlay.owns_activation(&code))
                {
                    event.prevent_default();
                    return;
                }
            }
            if key == "Escape" {
                let canvas = CanvasApp::update(app, |state| {
                    if state.overlay.top().is_some()
                        || (state.interaction.focused_node == Some(node)
                            && overlay::routed(state.core.tree(), node))
                    {
                        state.on_key_down(event);
                        return None;
                    }
                    mikui_core::components::alert_dialog::trigger_for(state.core.tree(), node)?;
                    state.on_key_down(event);
                    Some(state.canvas.clone())
                });
                if let Some(canvas) = canvas {
                    let _ = canvas.focus_with_options(&render::in_place());
                }
                return;
            }
            if key != "Tab" {
                // Follow the shared overlay focus route between browser links
                // and canvas controls. The anchor owns native activation.
                if matches!(
                    key.as_str(),
                    "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown" | "Home" | "End"
                ) && !event.alt_key()
                    && !event.ctrl_key()
                    && !event.meta_key()
                    && !event.is_composing()
                {
                    CanvasApp::update(app, |state| {
                        state.reveal.keyboard();
                        if state.interaction.focused_node == Some(node)
                            && overlay::routed(state.core.tree(), node)
                            && !state.confirm_dialog.is_open()
                            && mikui_core::components::alert_dialog::open_trigger_ids(
                                state.core.tree(),
                            )
                            .is_empty()
                            && state.route_overlay(node, overlay::Input::Key(&key))
                        {
                            event.prevent_default();
                            state.rebuild_and_render();
                        }
                    });
                }
                return;
            }
            if !matches!(
                CanvasApp::update(app, |state| state.on_key_down(event)),
                Some(PendingKeyOp::Tab)
            ) {
                return;
            }
            let (current, trapped) = {
                let state = app.borrow();
                (state.interaction.focused_node, state.overlay_modal_open())
            };
            if let Some(target) = CanvasApp::tab_target(app, current, event.shift_key()) {
                if CanvasApp::tab_to(app, target) || trapped {
                    event.prevent_default();
                }
            } else if trapped {
                event.prevent_default();
            } else {
                // Leave from the canvas's native Tab position so its two
                // entry sentinels do not bounce focus back into the group.
                let canvas = app.borrow().canvas.clone();
                let _ = canvas.focus_with_options(&render::in_place());
            }
        })?;
        anchor.listen("keyup", owner, |app, event| {
            if let Some(event) = event.dyn_ref::<web_sys::KeyboardEvent>() {
                if event.key() == "Escape"
                    || super::button_activation_key(event)
                        .is_some_and(|code| app.borrow().overlay.owns_activation(&code))
                {
                    CanvasApp::update(app, |state| state.on_key_up(event));
                }
            }
        })?;
        for kind in [
            "pointerenter",
            "pointerleave",
            "pointerdown",
            "pointermove",
            "pointerup",
            "pointercancel",
            "lostpointercapture",
        ] {
            anchor.listen(kind, owner, move |app, event| {
                let Some(event) = event.dyn_ref::<PointerEvent>() else {
                    return;
                };
                CanvasApp::update(app, |app| {
                    let pointer = event.pointer_id();
                    let contact = Some((node, pointer));
                    match kind {
                        "pointerdown" => app.reveal.press(node),
                        "pointermove" => app.reveal.pointer(),
                        "pointercancel" => app.reveal.release(node),
                        _ => {}
                    }
                    match kind {
                        "pointerenter" => app.links.hovered = Some(node),
                        "pointerdown" if event.button() == 0 => {
                            let point = canvas_point(&app.canvas, event);
                            if app.overlay_outside_press(point, pointer) {
                                event.prevent_default();
                                return;
                            }
                            if app.pan_refuses(pointer) {
                                return;
                            }
                            if app.links.suppress_touch_click == contact {
                                app.links.suppress_touch_click = None;
                            }
                            app.links.pressed = contact;
                            if event.pointer_type() == "touch"
                                && app.links.touch_scroll.is_none()
                                && app.overlay.accepts_press(pointer)
                                && app.overlay_scroll_area_at(point).is_some()
                            {
                                if let Some(target) = event
                                    .current_target()
                                    .and_then(|target| target.dyn_into::<web_sys::Element>().ok())
                                {
                                    // Keep release on the anchor, so a tap
                                    // retains the browser's native click.
                                    app.begin_overlay_gesture(point, pointer, true, &target);
                                    if app.overlay.owns(pointer) {
                                        app.links.touch_scroll = contact;
                                    }
                                }
                            }
                            if event.pointer_type() == "touch" {
                                app.arm_pan(point, pointer);
                            }
                        }
                        "pointermove" if app.pan_to(canvas_point(&app.canvas, event), pointer) => {}
                        "pointermove" if app.links.touch_scroll == contact => {
                            app.move_overlay_scroll(canvas_point(&app.canvas, event), pointer);
                        }
                        "pointerleave" | "pointerup" | "pointercancel" | "lostpointercapture" => {
                            if kind == "pointerup" {
                                app.pan_to(canvas_point(&app.canvas, event), pointer);
                                if app.end_pan(pointer) {
                                    app.links.suppress_touch_click = contact;
                                }
                            } else if kind == "pointercancel" {
                                app.end_pan(pointer);
                            } else if kind == "lostpointercapture" {
                                app.keep_pan(pointer);
                            }
                            if kind != "pointerup" && app.links.hovered == Some(node) {
                                app.links.hovered = None;
                            }
                            if app.links.pressed == contact {
                                app.links.pressed = None;
                            }
                            if kind != "pointerleave" && app.links.touch_scroll == contact {
                                app.links.touch_scroll = None;
                                if kind == "pointerup" {
                                    if app.finish_overlay_gesture(
                                        canvas_point(&app.canvas, event),
                                        pointer,
                                    ) {
                                        app.links.suppress_touch_click = contact;
                                    }
                                } else {
                                    app.overlay.cancel(pointer);
                                }
                            }
                        }
                        _ => return,
                    }
                    app.rebuild_and_render();
                });
            })?;
        }
        anchor.listen("click", owner, move |app, event| {
            let Some(pointer) = event.dyn_ref::<PointerEvent>() else {
                return;
            };
            if pointer.pointer_type() == "touch" {
                let mut state = app.borrow_mut();
                if state.links.suppress_touch_click == Some((node, pointer.pointer_id())) {
                    state.links.suppress_touch_click = None;
                    event.prevent_default();
                    event.stop_propagation();
                }
            }
        })?;
        anchor.listen("touchmove", owner, |app, event| {
            super::scroll_input::claim_pan(app, &event);
        })?;
        anchor.listen("wheel", owner, |app, event| {
            let Some(event) = event.dyn_ref::<web_sys::WheelEvent>() else {
                return;
            };
            if super::attachment::wheel_event(app, event) {
                event.prevent_default();
            }
        })?;
        layer.append_child(&anchor.element)?;
        Ok(anchor)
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

    /// See [`super::overlay::claim_swipe`]. Only an anchor in a scrollable
    /// panel claims a panel's swipe, since the browser waits for this before it moves the page.
    fn claim_swipes(&mut self, owner: &Weak<RefCell<CanvasApp>>) {
        if !self.claims_swipes {
            self.claims_swipes = self
                .listen("touchmove", owner, |app, event| {
                    super::overlay::claim_swipe(app, &event);
                })
                .is_ok();
        }
    }

    fn update_metadata(&self, href: &str, name: &str, new_tab: bool) {
        if self.element.get_attribute("href").as_deref() != Some(href) {
            self.element.set_href(href);
            // Use the same resolved schemes as the DOM renderer.
            if !matches!(
                self.element.protocol().as_str(),
                "http:" | "https:" | "file:" | "mailto:" | "tel:"
            ) {
                let _ = self.element.remove_attribute("href");
            }
        }
        if new_tab {
            set_attribute(&self.element, "target", "_blank");
            set_attribute(&self.element, "rel", "noopener noreferrer");
        } else {
            let _ = self.element.remove_attribute("target");
            let _ = self.element.remove_attribute("rel");
        }
        set_attribute(&self.element, "aria-label", name);
    }
}

fn canvas_point(canvas: &web_sys::HtmlCanvasElement, event: &PointerEvent) -> Point {
    let origin = canvas.get_bounding_client_rect();
    Point::new(
        (f64::from(event.client_x()) - origin.left()) as f32,
        (f64::from(event.client_y()) - origin.top()) as f32,
    )
}

impl Drop for Anchor {
    fn drop(&mut self) {
        for (kind, listener) in &self.listeners {
            let _ = self
                .element
                .remove_event_listener_with_callback(kind, listener.as_ref().unchecked_ref());
        }
        self.element.remove();
    }
}

fn set_attribute(element: &HtmlAnchorElement, name: &str, value: &str) {
    if element.get_attribute(name).as_deref() != Some(value) {
        let _ = element.set_attribute(name, value);
    }
}

pub(super) fn visible_rect(hit: &HitTestEntry, viewport: Size) -> Option<Rect> {
    let bound = Rect::new(Point::new(0.0, 0.0), viewport);
    let clip = hit.clip_rect.map_or(bound, |clip| bound.intersect(clip));
    let rect = if let Some(transform) = hit.transform {
        transform.inverse()?;
        transform.transform_rect_bounds(hit.rect)
    } else {
        hit.rect
    };
    let visible = rect.intersect(clip);
    (visible.size.width > 0.0 && visible.size.height > 0.0).then_some(visible)
}

fn attachment_actions(
    tree: &AppTree,
    trigger: NodeId,
    layouts: &[mikui_graphics::NodeLayout],
    hits: &[HitTestEntry],
    viewport: Size,
) -> Vec<Polygon> {
    use mikui_runtime::conversation::ConversationSlot as Slot;

    let Some(node) = tree
        .get(trigger)
        .filter(|node| node.class.conversation() == Some(Slot::AttachmentTrigger))
    else {
        return Vec::new();
    };
    let Some(attachment) = node.parent.and_then(|id| tree.get(id)) else {
        return Vec::new();
    };
    attachment
        .children
        .iter()
        .filter_map(|&id| tree.get(id))
        .filter(|node| node.class.conversation() == Some(Slot::AttachmentActions))
        .flat_map(|node| node.children.iter())
        .filter_map(|&id| layouts.iter().find(|layout| layout.node == id))
        .filter_map(|layout| {
            let action = hits
                .iter()
                .find(|hit| hit.node == layout.node && hit.rect == layout.rect)?;
            Some(silhouette(action, visible_rect(action, viewport)?))
        })
        .collect()
}

fn anchor_style(
    hit: &HitTestEntry,
    visible: Rect,
    left: f64,
    top: f64,
    pointer_enabled: bool,
    pieces: Option<&[Polygon]>,
) -> String {
    let rect = if hit.transform.is_some() {
        hit.rect
    } else {
        visible
    };
    let mut geometry = String::new();
    if let Some(transform) = hit.transform {
        let origin = transform.apply(rect.origin);
        geometry = format!(
            "transform-origin:0 0;transform:matrix({},{},{},{},{},{});",
            transform.a,
            transform.b,
            transform.c,
            transform.d,
            origin.x - rect.origin.x,
            origin.y - rect.origin.y,
        );
    }
    if let Some(pieces) = pieces.filter(|parts| !parts.is_empty()) {
        use std::fmt::Write;
        // The clip is measured in screen space. CSS expects the inverse
        // projection relative to the anchor's untransformed origin.
        let inverse = hit.transform.and_then(|transform| transform.inverse());
        let mut path = String::new();
        for part in pieces {
            for (index, &point) in part.iter().enumerate() {
                let cmd = if index == 0 { 'M' } else { 'L' };
                let p = inverse.map_or(point, |matrix| matrix.apply(point));
                let _ = write!(
                    path,
                    "{cmd} {} {} ",
                    p.x - rect.origin.x,
                    p.y - rect.origin.y
                );
            }
            path.push_str("Z ");
        }
        let _ = write!(geometry, "clip-path:path('{path}');");
    }
    let pointer_events = if pointer_enabled { "auto" } else { "none" };
    let mut radii = hit.corner_radii;
    if rect.origin.x > hit.rect.origin.x {
        radii.top_left = 0.0;
        radii.bottom_left = 0.0;
    }
    if rect.width_end() < hit.rect.width_end() {
        radii.top_right = 0.0;
        radii.bottom_right = 0.0;
    }
    if rect.origin.y > hit.rect.origin.y {
        radii.top_left = 0.0;
        radii.top_right = 0.0;
    }
    if rect.height_end() < hit.rect.height_end() {
        radii.bottom_left = 0.0;
        radii.bottom_right = 0.0;
    }
    format!(
        concat!(
            "position:absolute;display:block;pointer-events:{};cursor:pointer;outline:none;",
            "background:transparent;padding:0;border:0;",
            "left:{}px;top:{}px;width:{}px;height:{}px;",
            "border-radius:{}px {}px {}px {}px;{}"
        ),
        pointer_events,
        left + f64::from(rect.origin.x),
        top + f64::from(rect.origin.y),
        rect.size.width,
        rect.size.height,
        radii.top_left,
        radii.top_right,
        radii.bottom_right,
        radii.bottom_left,
        geometry,
    )
}
