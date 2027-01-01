//! Browser input for the core overlay stack. Panel geometry and transitions
//! come from core. This adapter keeps DOM pointer ownership and focus.

use super::{ancestor_scroll_areas, focus_order, sync_text_field_focus_for_tab, CanvasApp};
use mikui_core::components::overlay::{self, Bounds, Layer};
use mikui_graphics::types::{rect_contains_rounded, CornerRadii};
use mikui_graphics::{hit_test, HitTestEntry, NodeLayout, Point, Rect, ScrollState, Size};
use mikui_runtime::{tree_access_semantics, AccessRole, AppTree, NodeId, NodeKind};
use std::{cell::RefCell, collections::HashSet, rc::Rc, time::Duration};
use wasm_bindgen::{closure::Closure, JsCast};

#[derive(Default)]
pub(super) struct Input {
    layers: Vec<Layer>,
    viewport: Option<Rect>,
    gesture: Option<Gesture>,
    escape_held: bool,
    activation_keys: HashSet<String>,
    touch_action: Option<(String, String)>,
    /// The canvas's `touchmove` listener while a panel is open.
    swipe_claim: Option<Closure<dyn FnMut(web_sys::Event)>>,
    restore_trigger: Option<NodeId>,
    hovered_control: Option<NodeId>,
    clock: Option<Wakeup>,
    /// Where the page's focus goes at the end of [`CanvasApp::update`], and
    /// whether the pointer asked.
    page_focus: Option<(NodeId, bool)>,
}

/// One cancellable browser wakeup per canvas. The transition and its
/// deadline belong to Core. An idle canvas has no running timer.
struct Wakeup {
    window: web_sys::Window,
    callback: Closure<dyn FnMut()>,
    escape: Closure<dyn FnMut(web_sys::KeyboardEvent)>,
    handle: Option<i32>,
    previews: overlay::Previews,
}

impl Wakeup {
    fn schedule(&mut self, delay: Option<Duration>) {
        if let Some(handle) = self.handle.take() {
            self.window.clear_timeout_with_handle(handle);
        }
        if let Some(delay) = delay {
            let ms = (delay.as_secs_f64() * 1000.)
                .ceil()
                .clamp(1., i32::MAX as f64) as i32;
            self.handle = self
                .window
                .set_timeout_with_callback_and_timeout_and_arguments_0(
                    self.callback.as_ref().unchecked_ref(),
                    ms,
                )
                .ok();
        }
    }
}

impl Drop for Wakeup {
    fn drop(&mut self) {
        self.schedule(None);
        let _ = self
            .window
            .remove_event_listener_with_callback("keydown", self.escape.as_ref().unchecked_ref());
    }
}

pub(super) fn start_clock(app: &Rc<RefCell<CanvasApp>>) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let weak = Rc::downgrade(app);
    let callback = Closure::<dyn FnMut()>::new(move || {
        let Some(owner) = weak.upgrade() else {
            return;
        };
        CanvasApp::update(&owner, |app| {
            if app.canvas.is_connected() {
                app.rebuild_and_render();
            }
        });
    });
    // Pointer hover can open a preview before the canvas acquires focus.
    // Listen only for unhandled Escape in this window. A focused canvas
    // routes the key through its existing overlay stack first.
    let weak = Rc::downgrade(app);
    let escape =
        Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(move |event: web_sys::KeyboardEvent| {
            if event.default_prevented()
                || event.key() != "Escape"
                || event.repeat()
                || event.is_composing()
                || event.alt_key()
                || event.ctrl_key()
                || event.meta_key()
            {
                return;
            }
            let Some(owner) = weak.upgrade() else {
                return;
            };
            let Ok(host) = owner.try_borrow() else {
                return;
            };
            let Some(top) = host.overlay.top() else {
                return;
            };
            if !host.canvas.is_connected() || !overlay::hover_anchor(host.core.tree(), top.trigger)
            {
                return;
            }
            drop(host);
            CanvasApp::update(&owner, |app| {
                if overlay::dismiss_hover_anchor(app.core.tree_mut(), top.trigger) {
                    event.prevent_default();
                    app.rebuild_and_render();
                }
            });
        });
    let _ = window.add_event_listener_with_callback("keydown", escape.as_ref().unchecked_ref());
    app.borrow_mut().overlay.clock = Some(Wakeup {
        window,
        callback,
        escape,
        handle: None,
        previews: Default::default(),
    });
}

struct Gesture {
    pointer: i32,
    press: Press,
}

enum Press {
    Backdrop,
    Swipe { root: NodeId, start: Point },
    Scroll(TouchScroll),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PanAxis {
    Pending,
    Vertical,
    Other,
}

enum ScrollTarget {
    Area { layer: NodeId, area: NodeId },
    Choice(mikui_graphics::pointer::ChoiceScroll),
}

struct TouchScroll {
    target: ScrollTarget,
    start: Point,
    offset: f32,
    axis: PanAxis,
}

impl TouchScroll {
    /// Resolve intent once, after a small CSS-pixel slop. Keep the original
    /// offset so resizes and clamping cannot accumulate rounding errors.
    fn offset_at(&mut self, point: Point) -> Option<f32> {
        const TOUCH_SLOP: f32 = 6.0;
        let dx = point.x - self.start.x;
        let dy = point.y - self.start.y;
        if self.axis == PanAxis::Pending && dx.hypot(dy) >= TOUCH_SLOP {
            self.axis = if dy.abs() > dx.abs() {
                PanAxis::Vertical
            } else {
                PanAxis::Other
            };
        }
        (self.axis == PanAxis::Vertical).then_some(self.offset - dy)
    }
}

/// Tell the browser that a swipe which scrolls a panel is taken. The canvas
/// moves the panel itself, so without this the browser still sees a fling where
/// a quick swipe ends, and spends the next tap on stopping it: a link under that
/// tap gets no click. `touch-action` does not prevent it.
///
/// Called at `touchmove`. `pointermove` comes first, so the direction is already
/// decided. A tap that trembles, a sideways pan and a pinch stay the browser's.
///
/// Register it only if [`swipes_can_be_claimed`].
pub(super) fn claim_swipe(app: &RefCell<CanvasApp>, event: &web_sys::Event) {
    let one_finger = event
        .dyn_ref::<web_sys::TouchEvent>()
        .is_some_and(|event| event.touches().length() == 1);
    if one_finger
        && event.cancelable()
        && app
            .try_borrow()
            .is_ok_and(|app| app.overlay.scrolls_vertically())
    {
        event.prevent_default();
    }
}

/// Whether a claimed swipe leaves the browser's pinch alone. WebKit holds back
/// its pan and its pinch on the same `touchmove` answer, so a claim could stop a
/// pinch whose second finger lands late. Only WebKit has `GestureEvent`.
pub(super) fn swipes_can_be_claimed() -> bool {
    !js_sys::Reflect::has(&js_sys::global(), &"GestureEvent".into()).unwrap_or(false)
}

/// Keep native control ownership even when the hit is a disabled blocker.
fn press_hit(hits: &[HitTestEntry], point: Point) -> Option<&HitTestEntry> {
    hits.iter().rev().find(|hit| {
        if hit.disabled {
            let active = HitTestEntry {
                disabled: false,
                ..(*hit).clone()
            };
            hit_test(std::slice::from_ref(&active), point).is_some()
        } else {
            hit_test(std::slice::from_ref(hit), point).is_some()
        }
    })
}

fn press_role(tree: &AppTree, hit: Option<&HitTestEntry>) -> (bool, bool) {
    let Some(hit) = hit else {
        return (false, false);
    };
    let Some(node) = tree.get(hit.node) else {
        return (false, false);
    };
    let semantics = tree_access_semantics(tree, node);
    let direct = matches!(
        semantics.role,
        AccessRole::TextField | AccessRole::Textarea | AccessRole::Slider
    );
    let control = direct
        || hit.disabled
        || hit.action.is_some()
        || matches!(node.kind, NodeKind::Button(_))
        || mikui_core::components::view_input::ViewInput::interactive(tree, node.id)
        || crate::canvas::links::control_link(tree, node.id).is_some()
        || (!matches!(semantics.role, AccessRole::ScrollView)
            && (semantics.focusable || !semantics.actions.is_empty()));
    (control, direct)
}

fn bounds(rect: Rect) -> Bounds {
    Bounds {
        x: rect.origin.x,
        y: rect.origin.y,
        width: rect.size.width,
        height: rect.size.height,
    }
}

fn rect(layer: Layer) -> Rect {
    Rect::new(
        Point::new(layer.rect.x, layer.rect.y),
        Size::new(layer.rect.width, layer.rect.height),
    )
}

fn is_visible(rect: Rect) -> bool {
    rect.size.width > 0.0 && rect.size.height > 0.0
}

fn contains_point(layer: Layer, point: Point) -> bool {
    let panel = rect(layer);
    is_visible(panel) && rect_contains_rounded(panel, CornerRadii::all(layer.radius), point)
}

impl Input {
    /// Reconcile the DOM gesture against the core stack snapshot. Keep
    /// consuming a disappearing layer's held press until its real release.
    fn set_layers(
        &mut self,
        tree: &AppTree,
        layers: Vec<Layer>,
        focused: Option<NodeId>,
        width: f32,
    ) -> bool {
        if let Some(removed) = self.layers.iter().find(|old| {
            !overlay::hover_anchor(tree, old.trigger)
                && !layers.iter().any(|layer| layer.root == old.root)
                && focused.is_none_or(|id| {
                    tree.get(id).is_none()
                        || tree.is_hidden_at_viewport(id, width)
                        || overlay::contains(tree, old.panel, id)
                })
        }) {
            self.restore_trigger = Some(removed.trigger);
        }
        let interrupted = self.gesture.as_mut().is_some_and(|gesture| {
            let owner = match &gesture.press {
                Press::Backdrop => None,
                Press::Swipe { root, .. } => Some(*root),
                Press::Scroll(pan) => match pan.target {
                    ScrollTarget::Area { layer, .. } => Some(layer),
                    ScrollTarget::Choice(_) => None,
                },
            };
            if owner.is_some_and(|root| !layers.iter().any(|layer| layer.root == root)) {
                gesture.press = Press::Backdrop;
                true
            } else {
                false
            }
        });
        self.layers = layers;
        if self.anchored_branch(tree).is_empty() {
            self.hovered_control = None;
        }
        interrupted
    }

    fn anchored_branch(&self, tree: &AppTree) -> &[Layer] {
        let mut start = self.layers.len();
        if self
            .top()
            .is_none_or(|layer| !overlay::anchored(tree, layer.panel))
        {
            return &self.layers[start..];
        }
        start -= 1;
        while start > 0 {
            let child = self.layers[start];
            let parent = self.layers[start - 1];
            if !overlay::anchored(tree, parent.panel)
                || !overlay::contains(tree, parent.panel, child.trigger)
            {
                break;
            }
            start -= 1;
        }
        &self.layers[start..]
    }

    fn is_outside(&self, tree: &AppTree, point: Point, hit: Option<NodeId>) -> bool {
        let branch = self.anchored_branch(tree);
        if branch.is_empty() {
            return self
                .top()
                .is_some_and(|layer| !contains_point(layer, point) && hit != Some(layer.trigger));
        }
        !branch.iter().any(|&layer| {
            contains_point(layer, point)
                || hit == Some(layer.trigger)
                || hit.is_some_and(|id| overlay::peer_triggers(tree, layer.trigger, id))
        })
    }

    pub(super) fn clear_hovered_control(&mut self) {
        self.hovered_control = None;
    }

    fn restore_target(
        &mut self,
        tree: &AppTree,
        layouts: &[NodeLayout],
        focused: Option<NodeId>,
        visible: impl Fn(&Self, NodeId, Rect) -> bool,
    ) -> Option<Option<NodeId>> {
        let trigger = self.restore_trigger.take()?;
        let order = focus_order(tree, layouts);
        let parent = self
            .owner(tree, trigger)
            .map(|index| self.layers[index].panel)
            .filter(|&panel| overlay::anchored(tree, panel));
        let parent_controls = layouts.iter().map(|layout| layout.node).filter(|&id| {
            parent.is_some_and(|panel| {
                overlay::contains(tree, panel, id)
                    && overlay::routed(tree, id)
                    && super::view_input::attribute_ref(tree, id, "aria-disabled") != Some("true")
            })
        });
        Some(
            [Some(trigger), focused]
                .into_iter()
                .flatten()
                .filter(|id| order.contains(id))
                .chain(parent_controls)
                .chain(order.iter().copied())
                .filter(|&id| self.permits_node(tree, id))
                .find(|&id| {
                    layouts
                        .iter()
                        .any(|layout| layout.node == id && visible(self, id, layout.rect))
                }),
        )
    }

    // A disabled-only popup has no routed focus stop. Tab still closes
    // the chain before continuing from the trigger in document order.
    pub(super) fn tab_from_panel(&self, tree: &mut AppTree, focused: NodeId) -> Option<NodeId> {
        let layer = self.top()?;
        if layer.panel != focused || !overlay::anchored(tree, layer.panel) {
            return None;
        }
        overlay::dismiss(tree, true)
    }

    pub(super) fn top(&self) -> Option<Layer> {
        self.layers.last().copied()
    }

    fn modal_index(&self) -> Option<usize> {
        self.layers.iter().rposition(|layer| layer.modal)
    }

    pub(super) fn modal(&self) -> Option<Layer> {
        self.modal_index().map(|index| self.layers[index])
    }

    fn owner(&self, tree: &AppTree, id: NodeId) -> Option<usize> {
        self.layers
            .iter()
            .rposition(|layer| overlay::contains(tree, layer.panel, id))
    }

    fn at(&self, point: Point) -> Option<usize> {
        self.layers
            .iter()
            .rposition(|&layer| contains_point(layer, point))
            .filter(|&index| self.modal_index().is_none_or(|modal| index >= modal))
    }

    fn permits_node(&self, tree: &AppTree, id: NodeId) -> bool {
        self.modal_index()
            .is_none_or(|modal| self.owner(tree, id).is_some_and(|index| index >= modal))
    }

    fn scroll_parent(&self, tree: &AppTree, target: NodeId, parent: NodeId) -> bool {
        self.owner(tree, target)
            .is_none_or(|index| overlay::contains(tree, self.layers[index].panel, parent))
    }

    pub(super) fn permits_position(&self, point: Point) -> bool {
        self.modal().is_none() || self.at(point).is_some()
    }

    fn permits_hit(&self, tree: &AppTree, id: NodeId, point: Point) -> bool {
        self.permits_position(point) && self.owner(tree, id) == self.at(point)
    }

    pub(super) fn allows_anchor(&self, tree: &AppTree, id: NodeId, bounds: Rect) -> bool {
        let start = self.owner(tree, id).map_or(0, |index| index + 1);
        self.layers[start..]
            .iter()
            .filter(|layer| layer.rect.width > 0.0 && layer.rect.height > 0.0)
            .all(|&layer| {
                let other = rect(layer);
                bounds.width_end() <= other.origin.x
                    || other.width_end() <= bounds.origin.x
                    || bounds.height_end() <= other.origin.y
                    || other.height_end() <= bounds.origin.y
            })
    }

    pub(super) fn owns(&self, pointer: i32) -> bool {
        self.gesture.as_ref().is_some_and(|g| g.pointer == pointer)
    }

    /// Whether a finger is moving a panel up or down, also at its end.
    fn scrolls_vertically(&self) -> bool {
        matches!(
            self.gesture.as_ref().map(|g| &g.press),
            Some(Press::Scroll(TouchScroll {
                axis: PanAxis::Vertical,
                ..
            }))
        )
    }

    pub(super) fn scrolling_choices(&self) -> bool {
        matches!(
            self.gesture.as_ref().map(|g| &g.press),
            Some(Press::Scroll(TouchScroll {
                target: ScrollTarget::Choice(_),
                ..
            }))
        )
    }

    pub(super) fn accepts_press(&self, pointer: i32) -> bool {
        self.gesture.as_ref().is_none_or(|g| g.pointer == pointer)
    }

    pub(super) fn cancel(&mut self, pointer: i32) -> bool {
        if self.owns(pointer) {
            self.gesture.take();
            return true;
        }
        false
    }

    pub(super) fn reset(&mut self) -> Option<i32> {
        self.escape_held = false;
        self.activation_keys.clear();
        self.gesture.take().map(|gesture| gesture.pointer)
    }

    pub(super) fn release_escape(&mut self) -> bool {
        std::mem::take(&mut self.escape_held)
    }

    pub(super) fn hold_activation(&mut self, key: String) {
        self.activation_keys.insert(key);
    }

    pub(super) fn owns_activation(&self, key: &str) -> bool {
        self.activation_keys.contains(key)
    }

    pub(super) fn release_activation(&mut self, key: &str) -> bool {
        self.activation_keys.remove(key)
    }

    pub(super) fn release_backdrop(&mut self, pointer: i32) -> bool {
        self.owns(pointer)
            && matches!(
                self.gesture.as_ref().map(|g| &g.press),
                Some(Press::Backdrop)
            )
            && self.cancel(pointer)
    }

    fn timed_target(
        &self,
        tree: &AppTree,
        link: Option<NodeId>,
        cursor: Option<Point>,
        hit: Option<NodeId>,
    ) -> Option<NodeId> {
        // The native link proxy receives pointer events instead of the canvas.
        // Its hover state is authoritative even when the canvas has no cursor.
        if let Some(id) = link {
            return self
                .permits_node(tree, id)
                .then(|| overlay::hover_trigger_for(tree, id))
                .flatten();
        }
        let cursor = cursor?;
        // A nested control wins over the containing panel. Empty panel space
        // still holds its own anchor open.
        hit.filter(|&id| self.permits_hit(tree, id, cursor))
            .and_then(|id| overlay::hover_trigger_for(tree, id))
            .or_else(|| {
                let panel = self.layers[self.at(cursor)?].panel;
                overlay::hover_trigger_for(tree, panel)
            })
    }
}

impl CanvasApp {
    fn refresh_timed_anchors(&mut self) {
        let Some(mut previews) = self.overlay.clock.as_ref().map(|clock| clock.previews) else {
            return;
        };
        let tree = self.core.tree();
        let cursor = self.pointer.cursor_logical(self.device_pixel_ratio);
        let hit = cursor
            .and_then(|pos| hit_test(&self.hit_tests, pos))
            .map(|hit| hit.node);
        let pointer = self
            .overlay
            .timed_target(tree, self.links.hovered, cursor, hit);
        let viewport = self.visible_viewport();
        let input = overlay::PreviewInput {
            pointer,
            focus: self.interaction.focused_node,
            ring: self.interaction.ring_focus(tree),
            now: Duration::from_secs_f64(super::now_ms() / 1000.),
            viewport: bounds(viewport),
        };
        let (_, next) = previews.drive(self.core.tree_mut(), input, |tree, trigger| {
            !self.confirm_dialog.is_open()
                && self.overlay.permits_node(tree, trigger)
                && self
                    .layouts
                    .iter()
                    .any(|l| l.node == trigger && is_visible(l.rect.intersect(viewport)))
        });
        if let Some(clock) = &mut self.overlay.clock {
            clock.previews = previews;
            clock.schedule(next);
        }
    }

    pub(super) fn cancel_timed_anchors(&mut self) -> bool {
        if let Some(clock) = &mut self.overlay.clock {
            clock.schedule(None);
            // Keep the previous target until the blur redraw delivers its
            // inactive transition. This clears Escape suppression on leave.
        }
        let mut changed = false;
        for trigger in overlay::hover_triggers(self.core.tree()) {
            changed |= overlay::dismiss_hover_anchor(self.core.tree_mut(), trigger);
        }
        changed
    }

    /// Share the visible CSS-pixel viewport, including its canvas-local
    /// offset, between core input and Graphics layout.
    pub(super) fn refresh_overlay_layers(&mut self) -> Option<Rect> {
        let full = Rect::new(
            Point::new(0.0, 0.0),
            Size::new(self.logical_size.0, self.logical_size.1),
        );
        self.refresh_timed_anchors();
        overlay::reconcile(self.core.tree_mut(), bounds(full));
        let mut layers = overlay::layers(self.core.tree(), bounds(full));
        let visible = (!layers.is_empty()).then(|| self.visible_viewport());
        if let Some(viewport) = visible {
            if viewport != full {
                layers = overlay::layers(self.core.tree(), bounds(viewport));
            }
            for layer in layers
                .iter_mut()
                .filter(|layer| overlay::anchored(self.core.tree(), layer.panel))
            {
                if let Some(trigger) = self
                    .layouts
                    .iter()
                    .find(|layout| layout.node == layer.trigger)
                {
                    overlay::place(
                        self.core.tree(),
                        layer,
                        bounds(viewport),
                        bounds(trigger.rect),
                    );
                }
            }
        }

        if self.overlay.set_layers(
            self.core.tree(),
            layers,
            self.interaction.focused_node,
            full.size.width,
        ) {
            self.pointer.cancel();
        }
        self.overlay.viewport = visible;
        self.project_overlay_touch_action();
        self.listen_for_swipes();
        visible
    }

    /// Returns whether closing unplaced branches invalidated the layout.
    pub(super) fn project_overlay_panel_bounds(&mut self, layouts: &[NodeLayout]) -> bool {
        if overlay::reconcile_anchors(self.core.tree_mut(), |panel| {
            layouts
                .iter()
                .any(|layout| layout.node == panel && is_visible(layout.rect))
        }) {
            return true;
        }
        let width = self.logical_size.0;
        let mut resized = false;
        for layer in &mut self.overlay.layers {
            let sized = overlay::is_content_sized(self.core.tree(), layer.panel, width);
            if sized || overlay::anchored(self.core.tree(), layer.panel) {
                if let Some(panel) = layouts.iter().find(|layout| layout.node == layer.panel) {
                    layer.rect = bounds(panel.rect);
                    if sized {
                        resized |= overlay::record_extent(
                            self.core.tree_mut(),
                            layer.panel,
                            panel.rect.size.height,
                        );
                    }
                }
            }
        }
        // A new height moves what input, swipes and stacking see.
        resized
    }

    pub(super) fn hover_overlay_control(&mut self, cursor: Point) {
        if self.overlay.anchored_branch(self.core.tree()).is_empty() {
            return;
        }
        let target = hit_test(&self.hit_tests, cursor)
            .map(|hit| hit.node)
            .filter(|&id| {
                self.overlay_hit_allowed(id, cursor) && overlay::routed(self.core.tree(), id)
            });
        if target == self.overlay.hovered_control {
            return;
        }
        self.overlay.hovered_control = target;
        if let Some(control) = target {
            self.route_overlay(control, overlay::Input::Hover);
        }
    }

    pub(super) fn close_anchored_overlays_on_blur(&mut self) -> bool {
        let branch_len = self.overlay.anchored_branch(self.core.tree()).len();
        if branch_len == 0 || overlay::dismiss(self.core.tree_mut(), true).is_none() {
            return false;
        }
        // Native focus has left the canvas, so the closed chain no longer
        // participates in overlay focus restoration.
        self.overlay
            .layers
            .truncate(self.overlay.layers.len() - branch_len);
        self.overlay.clear_hovered_control();
        true
    }

    pub(super) fn close_overlay_on_tab(&mut self, target: NodeId) -> bool {
        let Some(focused) = self.interaction.focused_node else {
            return false;
        };
        let tree = self.core.tree();
        let trigger = self
            .overlay
            .anchored_branch(tree)
            .iter()
            .find(|layer| {
                overlay::focus_scope(tree, layer.trigger).is_some_and(|scope| {
                    overlay::contains(tree, scope, focused)
                        && !overlay::contains(tree, scope, target)
                })
            })
            .map(|layer| layer.trigger);
        trigger.is_some_and(|trigger| overlay::dismiss_on_focus_exit(self.core.tree_mut(), trigger))
    }

    pub(super) fn route_overlay(&mut self, control: NodeId, event: overlay::Input<'_>) -> bool {
        if !self.overlay_node_allowed(control)
            || !overlay::routed(self.core.tree(), control)
            || !self.layouts.iter().any(|layout| layout.node == control)
        {
            return false;
        }
        let viewport = bounds(
            self.overlay
                .viewport
                .unwrap_or_else(|| self.visible_viewport()),
        );
        let by_key = matches!(event, overlay::Input::Key(_));
        let Some(focus) = overlay::route(self.core.tree_mut(), control, event, viewport) else {
            return false;
        };
        if by_key {
            self.reveal_list_item_after_layout(focus);
        }
        self.focus_overlay_target(focus);
        true
    }

    /// Let [`claim_swipe`] see the swipes that start on the canvas itself. The
    /// browser waits for this listener before it moves the page, so the canvas
    /// has it only while a panel is open.
    fn listen_for_swipes(&mut self) {
        let open = self.overlay.top().is_some() && swipes_can_be_claimed();
        if open == self.overlay.swipe_claim.is_some() {
            return;
        }
        if let Some(listener) = self.overlay.swipe_claim.take() {
            let _ = self.canvas.remove_event_listener_with_callback(
                "touchmove",
                listener.as_ref().unchecked_ref(),
            );
            return;
        }
        let owner = self.self_weak.clone();
        let listener = Closure::new(move |event: web_sys::Event| {
            if let Some(app) = owner.upgrade() {
                claim_swipe(&app, &event);
            }
        });
        let added = self
            .canvas
            .add_event_listener_with_callback("touchmove", listener.as_ref().unchecked_ref());
        self.overlay.swipe_claim = added.is_ok().then_some(listener);
    }

    fn project_overlay_touch_action(&mut self) {
        let owns_touch = self.overlay.modal().is_some()
            || self
                .overlay
                .top()
                .is_some_and(|layer| layer.swipe.is_some());
        if owns_touch == self.overlay.touch_action.is_some() {
            return;
        }
        let style = self.canvas.style();
        if owns_touch {
            let value = style.get_property_value("touch-action").unwrap_or_default();
            let priority = style.get_property_priority("touch-action");
            if style.set_property("touch-action", "none").is_ok() {
                self.overlay.touch_action = Some((value, priority));
            }
        } else if let Some((value, priority)) = self.overlay.touch_action.take() {
            let _ = style.set_property_with_priority("touch-action", &value, &priority);
        }
    }

    /// Inert regions (including disabled actions) do not arm a click. A
    /// release inside a popup should keep its current keyboard destination.
    pub(super) fn inside_focused_anchor(&self, point: Point) -> bool {
        let tree = self.core.tree();
        let Some(focus) = self.interaction.focused_node else {
            return false;
        };
        self.overlay.anchored_branch(tree).iter().any(|&layer| {
            contains_point(layer, point) && overlay::contains(tree, layer.panel, focus)
        })
    }

    pub(super) fn overlay_modal_open(&self) -> bool {
        self.overlay.modal().is_some()
    }

    pub(super) fn overlay_node_allowed(&self, id: NodeId) -> bool {
        self.overlay.permits_node(self.core.tree(), id)
    }

    pub(super) fn overlay_hit_allowed(&self, id: NodeId, point: Point) -> bool {
        self.overlay.permits_hit(self.core.tree(), id, point)
    }

    /// The ScrollArea ancestors above an out-of-flow panel do not move
    /// its controls and should never scroll to reveal one. An open
    /// `AlertDialog` is such a panel too, but no layer of `self.overlay`.
    pub(super) fn overlay_scroll_parent(&self, target: NodeId, parent: NodeId) -> bool {
        use mikui_core::components::alert_dialog;
        let tree = self.core.tree();
        let dialog = alert_dialog::open_trigger_ids(tree)
            .into_iter()
            .next()
            .filter(|&trigger| {
                target != trigger && alert_dialog::trigger_for(tree, target) == Some(trigger)
            });
        self.overlay.scroll_parent(tree, target, parent)
            && dialog.is_none_or(|trigger| alert_dialog::trigger_for(tree, parent) == Some(trigger))
    }

    pub(super) fn focus_overlay_target(&mut self, target: NodeId) {
        self.set_focused_node(Some(target));
        let changed = sync_text_field_focus_for_tab(self.core.tree_mut(), target);
        self.restart_caret_blink_if_newly_focused(changed);
        self.sync_focus_ring_fade_anchor(changed);
        self.request_page_focus(target);
    }

    /// Moves the page's focus to `target`, a link's anchor or else the canvas,
    /// once the scene that holds it is there and the borrow of `self` is over:
    /// at the end of [`Self::update`], so that the next key finds it. Closing a
    /// panel removes a focused anchor, and until then keys go to the body.
    ///
    /// The next frame does it again: the browser focuses what was pressed after
    /// the handlers of that press.
    pub(super) fn request_page_focus(&mut self, target: NodeId) {
        // Noted now: other input may come before the focus moves.
        let by_pointer = !self.reveal.by_keys();
        self.overlay.page_focus = Some((target, by_pointer));
        let owner = self.self_weak.clone();
        let callback = Closure::once_into_js(move || {
            if let Some(owner) = owner.upgrade() {
                Self::move_page_focus(&owner, target, by_pointer);
            }
        });
        if let Some(window) = self
            .canvas
            .owner_document()
            .and_then(|doc| doc.default_view())
        {
            let _ = window.request_animation_frame(callback.unchecked_ref());
        }
    }

    pub(super) fn settle_page_focus(owner: &RefCell<Self>) {
        // Taken first: moving focus runs listeners that update again.
        let target = match owner.try_borrow_mut() {
            Ok(mut app) => app.overlay.page_focus.take(),
            Err(_) => return,
        };
        if let Some((target, by_pointer)) = target {
            Self::move_page_focus(owner, target, by_pointer);
        }
    }

    fn move_page_focus(owner: &RefCell<Self>, target: NodeId, by_pointer: bool) {
        let focus = Self::update(owner, |app| {
            if app.interaction.focused_node != Some(target) {
                return None;
            }
            if app.scroll_into_view(target) {
                app.rebuild_and_render();
                if app.interaction.focused_node != Some(target) {
                    return None;
                }
            }
            // The new scene can ask for the move that is under way here. Left
            // for the end of this update, it would start over instead.
            if app.overlay.page_focus.map(|(node, _)| node) == Some(target) {
                app.overlay.page_focus = None;
            }
            Some((app.links.anchor(target).cloned(), app.canvas.clone()))
        });
        let Some((anchor, canvas)) = focus else {
            return;
        };
        if let Some(anchor) = anchor {
            if !anchor.matches(":focus").unwrap_or(false) {
                // The anchor's focus listener reads this: no borrow is held.
                if by_pointer {
                    if let Ok(mut app) = owner.try_borrow_mut() {
                        app.reveal.hand(target);
                    }
                }
                let _ = anchor.focus_with_options(&crate::render::in_place());
                // A window in the background sends no focus event.
                if let Ok(mut app) = owner.try_borrow_mut() {
                    app.reveal.take_back();
                }
            }
        } else if !owner.borrow().holds_focus() {
            // A scroll here would move the canvas from under a held pointer.
            let _ = canvas.focus_with_options(&crate::render::in_place());
        }
    }

    pub(super) fn reconcile_overlay_focus(&mut self) {
        if !self.overlay_modal_open()
            || self
                .interaction
                .focused_node
                .is_some_and(|id| self.overlay_node_allowed(id))
        {
            return;
        }
        if let Some(layer) = self.overlay.top() {
            let focus = layer
                .focus
                .filter(|&id| {
                    !self
                        .core
                        .tree()
                        .is_hidden_at_viewport(id, self.logical_size.0)
                })
                .unwrap_or(layer.panel);
            self.focus_overlay_target(focus);
        }
    }

    /// Link proxies are available only after the open layer has been laid out.
    /// If the browser filtered the requested destination, follow the same live
    /// order as Tab, falling back to the panel for control-free content.
    pub(super) fn reconcile_overlay_link_focus(&mut self) -> bool {
        let Some(layer) = self.overlay.top() else {
            return false;
        };
        let Some(target) = layer.focus else {
            return false;
        };
        let tree = self.core.tree();
        if self.interaction.focused_node != Some(target)
            || target == layer.panel
            || super::links::control_link(tree, target).is_none()
            || self.links.anchor(target).is_some()
            || !overlay::contains(tree, layer.panel, target)
        {
            return false;
        }
        let next = self
            .tab_order()
            .into_iter()
            .find(|&id| overlay::contains(tree, layer.panel, id))
            .unwrap_or(layer.panel);
        self.focus_overlay_target(next);
        true
    }

    pub(super) fn restore_focus_after_overlay_reconcile(&mut self) -> bool {
        if self.overlay.restore_trigger.is_none() {
            return false;
        }
        let viewport = self.visible_viewport();
        let tree = self.core.tree();
        let Some(target) = self.overlay.restore_target(
            tree,
            &self.layouts,
            self.interaction.focused_node,
            |input, id, rect| {
                let mut visible = rect.intersect(viewport);
                for (parent, _) in ancestor_scroll_areas(tree, &self.scroll_areas, id) {
                    if let Some(clip) = self.scroll_viewports.get(&parent) {
                        if input.scroll_parent(tree, id, parent) {
                            visible = visible.intersect(clip.rect);
                        }
                    }
                }
                is_visible(visible)
            },
        ) else {
            return false;
        };
        if target == self.interaction.focused_node {
            return false;
        }
        if let Some(target) = target {
            self.focus_overlay_target(target);
        } else {
            self.set_focused_node(None);
        }
        true
    }

    pub(super) fn activate_overlay(&mut self, control: NodeId) -> bool {
        if matches!(
            self.core.tree().get(control).map(|node| &node.kind),
            Some(NodeKind::View(_))
        ) {
            return self.route_overlay(control, overlay::Input::Activate);
        }
        if !self.overlay_node_allowed(control)
            || (self.overlay.top().is_none() && !overlay::is_trigger(self.core.tree(), control))
        {
            return false;
        }
        let viewport = bounds(
            self.overlay
                .viewport
                .unwrap_or_else(|| self.visible_viewport()),
        );
        let Some(focus) = overlay::activate(self.core.tree_mut(), control, viewport) else {
            return false;
        };
        self.focus_overlay_target(focus);
        true
    }

    /// A modal blocks the entire outside gesture. A non-modal layer may
    /// close on the same press that begins an allowed background action.
    pub(super) fn overlay_outside_press(&mut self, point: Point, pointer: i32) -> bool {
        let Some(layer) = self.overlay.top() else {
            return false;
        };
        let blocked = !self.overlay.permits_position(point);
        let hit = hit_test(&self.hit_tests, point).map(|hit| hit.node);
        let outside = self.overlay.is_outside(self.core.tree(), point, hit);
        // As in the native window, a press beside an open list only closes it,
        // and the focus stays on the trigger.
        let beside_list = outside
            && mikui_core::components::select::is_list_panel(self.core.tree(), layer.panel)
            && hit != Some(layer.trigger);
        let blocked = blocked || beside_list;
        if outside && layer.dismiss_outside {
            if overlay::hover_anchor(self.core.tree(), layer.trigger) {
                overlay::dismiss_hover_anchor(self.core.tree_mut(), layer.trigger);
                self.rebuild_and_render();
            } else if let Some(focus) = overlay::dismiss(self.core.tree_mut(), true) {
                self.focus_overlay_target(focus);
                self.rebuild_and_render();
            }
        }
        if blocked {
            self.swallow_gesture(pointer);
        }
        blocked
    }

    /// Own this press so that its release does nothing.
    pub(super) fn swallow_gesture(&mut self, pointer: i32) {
        self.overlay.gesture = Some(Gesture {
            pointer,
            press: Press::Backdrop,
        });
        self.pointer.cancel();
        self.armed_pointer_id = Some(pointer);
        self.pointer_press_active = true;
        self.key_pressed_button = None;
        let _ = self.canvas.set_pointer_capture(pointer);
    }

    pub(super) fn begin_overlay_gesture(
        &mut self,
        point: Point,
        pointer: i32,
        touch: bool,
        capture: &web_sys::Element,
    ) {
        if touch {
            if let Some(popup) =
                mikui_graphics::pointer::ChoiceScroll::at(self.core.tree(), &self.hit_tests, point)
            {
                self.overlay.gesture = Some(Gesture {
                    pointer,
                    press: Press::Scroll(TouchScroll {
                        target: ScrollTarget::Choice(popup),
                        start: point,
                        offset: popup.offset,
                        axis: PanAxis::Pending,
                    }),
                });
                let _ = capture.set_pointer_capture(pointer);
                return;
            }
        }
        let Some(index) = self.overlay.at(point) else {
            return;
        };
        let layer = self.overlay.layers[index];
        let (control, direct) = press_role(self.core.tree(), press_hit(&self.hit_tests, point));
        if direct {
            return;
        }
        let scroll = self.overlay_scroll_area_at(point);
        // A drawn area is panned by its own rule, not as a panel's.
        if touch && scroll.is_some() && self.pans_drawn_area(point) {
            return;
        }
        let press = if let Some(area) = scroll.filter(|_| touch) {
            Press::Scroll(TouchScroll {
                target: ScrollTarget::Area {
                    layer: layer.root,
                    area,
                },
                start: point,
                offset: self
                    .interaction
                    .scroll_offsets
                    .get(&area)
                    .copied()
                    .unwrap_or_default(),
                axis: PanAxis::Pending,
            })
        } else if scroll.is_none()
            && !control
            && self.swipe_start.is_none()
            && self
                .overlay
                .top()
                .is_some_and(|top| top.root == layer.root && top.swipe.is_some())
        {
            Press::Swipe {
                root: layer.root,
                start: point,
            }
        } else {
            return;
        };
        self.overlay.gesture = Some(Gesture { pointer, press });
        let _ = capture.set_pointer_capture(pointer);
    }

    pub(super) fn overlay_scroll_area_at(&self, point: Point) -> Option<NodeId> {
        self.overlay.at(point)?;
        let tree = self.core.tree();
        let candidates = self.scroll_areas.iter().rev().filter_map(|&(id, _)| {
            let viewport = self.scroll_viewports.get(&id)?;
            let overflowing = self
                .scroll_content_lens
                .get(&id)
                .is_some_and(|len| *len > viewport.rect.size.height);
            (overflowing
                && self.overlay_hit_allowed(id, point)
                && rect_contains_rounded(
                    viewport.rect,
                    CornerRadii::all(viewport.corner_radius),
                    point,
                ))
            .then_some(id)
        });
        candidates.reduce(|front, next| {
            if overlay::contains(tree, front, next) {
                next
            } else {
                front
            }
        })
    }

    pub(super) fn move_overlay_scroll(&mut self, point: Point, pointer: i32) {
        let Some(Gesture {
            pointer: owner,
            press: Press::Scroll(pan),
        }) = &mut self.overlay.gesture
        else {
            return;
        };
        if *owner != pointer {
            return;
        }
        let offset = pan.offset_at(point);
        if pan.axis != PanAxis::Pending {
            self.pointer.cancel();
        }
        let Some(offset) = offset else { return };
        self.swipe_start = None;
        let (area, layer) = match pan.target {
            ScrollTarget::Area { area, layer } => (area, layer),
            ScrollTarget::Choice(popup) => {
                popup.scroll_to(self.core.tree_mut(), offset);
                return;
            }
        };
        if self
            .overlay
            .owner(self.core.tree(), area)
            .is_none_or(|index| self.overlay.layers[index].root != layer)
        {
            return;
        }
        if let (Some(viewport), Some(&content)) = (
            self.scroll_viewports.get(&area),
            self.scroll_content_lens.get(&area),
        ) {
            let mut scroll = ScrollState::new(content, viewport.rect.size.height);
            scroll.scroll_to(offset);
            self.interaction
                .scroll_offsets
                .insert(area, scroll.offset());
        }
    }

    pub(super) fn finish_overlay_gesture(&mut self, point: Point, pointer: i32) -> bool {
        if !self.overlay.owns(pointer) {
            return false;
        }
        self.move_overlay_scroll(point, pointer);
        let Some(gesture) = self.overlay.gesture.take() else {
            return false;
        };
        let (root, start) = match gesture.press {
            Press::Swipe { root, start } => (root, start),
            Press::Scroll(pan) => return pan.axis == PanAxis::Vertical,
            Press::Backdrop => return true,
        };
        let Some(layer) = self.overlay.top().filter(|layer| layer.root == root) else {
            return false;
        };
        let viewport = bounds(self.visible_viewport());
        let Some(focus) = overlay::swipe(
            self.core.tree_mut(),
            point.x - start.x,
            point.y - start.y,
            viewport,
        ) else {
            return false;
        };
        self.pointer.cancel();
        if focus == layer.trigger
            || self
                .interaction
                .focused_node
                .is_none_or(|id| !overlay::contains(self.core.tree(), layer.panel, id))
        {
            self.focus_overlay_target(focus);
        }
        true
    }

    pub(super) fn escape_overlay(&mut self, event: &web_sys::KeyboardEvent) -> bool {
        if event.repeat() {
            return self.overlay.escape_held || self.overlay.top().is_some();
        }
        let Some(top) = self.overlay.top() else {
            return false;
        };
        let tree = self.core.tree();
        let focus_in_panel = self
            .interaction
            .focused_node
            .is_some_and(|id| overlay::contains(tree, top.panel, id));
        let routed = self
            .interaction
            .focused_node
            .filter(|&id| (id == top.trigger || focus_in_panel) && overlay::routed(tree, id));
        let routed = !event.alt_key()
            && !event.ctrl_key()
            && !event.meta_key()
            && !event.shift_key()
            && !event.is_composing()
            && routed.is_some_and(|id| self.route_overlay(id, overlay::Input::Key("Escape")));
        let focus = if routed {
            None
        } else if overlay::hover_anchor(self.core.tree(), top.trigger) {
            overlay::dismiss_hover_anchor(self.core.tree_mut(), top.trigger);
            focus_in_panel.then_some(top.trigger)
        } else {
            let Some(target) = overlay::dismiss(self.core.tree_mut(), false) else {
                return false;
            };
            Some(target)
        };
        self.overlay.escape_held = true;
        if let Some(gesture) = &mut self.overlay.gesture {
            gesture.press = Press::Backdrop;
        }
        if let Some(target) = focus {
            self.focus_overlay_target(target);
        }
        self.rebuild_and_render();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    fn view(tree: &mut AppTree, parent: NodeId) -> NodeId {
        tree.push_view(parent, "").unwrap()
    }

    fn layer(panel: NodeId, trigger: NodeId, x: f32, modal: bool) -> Layer {
        Layer {
            root: panel,
            trigger,
            panel,
            modal,
            dismiss_outside: true,
            rect: Bounds {
                x,
                y: 120.0,
                width: 120.0,
                height: 100.0,
            },
            scrim: mikui_style::element::Scrim::MODAL,
            radius: 0.0,
            swipe: Some(overlay::Edge::Bottom),
            focus: None,
        }
    }

    #[wasm_bindgen_test]
    fn native_link_and_nested_hits_keep_their_timed_ancestors_open() {
        use mikui_core::components::{Button, HoverCard, Mikui};

        let mut app = Mikui::new().child(
            HoverCard::with_trigger(Button::new("Profile").link("/profile"))
                .open_delay(Duration::ZERO)
                .close_delay(Duration::ZERO)
                .child(Button::new("Details").link("/details"))
                .child(
                    HoverCard::with_trigger(Button::new("Submenu"))
                        .open_delay(Duration::ZERO)
                        .content("Nested content"),
                ),
        );
        let tree = app.tree_mut();
        let root = tree.get(tree.root()).unwrap().children[0];
        let (outer, panel) = overlay::parts(tree, root).unwrap();
        let inner = overlay::hover_triggers(tree)
            .into_iter()
            .find(|&id| id != outer)
            .unwrap();
        let details = tree
            .nodes()
            .find(|node| matches!(&node.kind, NodeKind::Button(props) if props.label == "Details"))
            .unwrap()
            .id;
        let mut input = Input::default();
        let viewport = Bounds {
            x: 0.,
            y: 0.,
            width: 800.,
            height: 600.,
        };
        let target = input.timed_target(tree, Some(outer), None, None);
        assert_eq!(target, Some(outer));
        assert!(overlay::update_hover_anchor(tree, outer, true, Duration::ZERO, viewport).0);
        input.layers.push(layer(panel, outer, 40., false));
        assert_eq!(
            input.timed_target(tree, Some(details), None, None),
            Some(outer)
        );
        let cursor = Some(Point::new(56., 130.));
        assert_eq!(input.timed_target(tree, None, cursor, None), Some(outer));
        let nested = input.timed_target(tree, None, cursor, Some(inner));
        assert_eq!(nested, Some(inner));
        for trigger in [outer, inner] {
            let active = overlay::preview_active(tree, trigger, nested);
            assert!(active);
            overlay::update_hover_anchor(tree, trigger, active, Duration::from_secs(1), viewport);
        }
        assert_eq!(overlay::layers(tree, viewport).len(), 2);
        assert!(!overlay::preview_active(tree, outer, None));
    }

    #[wasm_bindgen_test]
    fn overlay_scope_filters_background_hits_and_keeps_nonmodal_outside_interactive() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let page = view(&mut tree, root);
        let trigger = view(&mut tree, root);
        let panel = view(&mut tree, root);
        let child = view(&mut tree, panel);
        let in_panel = Point::new(56.0, 130.0);
        let outside = Point::new(56.0, 80.0);

        let mut input = Input {
            layers: vec![layer(panel, trigger, 40.0, false)],
            ..Input::default()
        };
        assert!(input.permits_node(&tree, page));
        assert!(input.permits_hit(&tree, page, outside));
        assert!(input.permits_hit(&tree, child, in_panel));
        assert!(!input.permits_hit(&tree, page, in_panel));
        assert!(!input.allows_anchor(&tree, page, rect(input.layers[0])));

        input.layers[0].modal = true;
        assert!(!input.permits_node(&tree, page));
        assert!(!input.permits_position(outside));
        assert!(input.permits_hit(&tree, child, in_panel));
    }

    #[wasm_bindgen_test]
    fn front_modal_suspends_parent_scope_and_backdrop_release_stays_owned() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let outer = view(&mut tree, root);
        let nested_trigger = view(&mut tree, outer);
        let nested = view(&mut tree, outer);
        let child = view(&mut tree, nested);
        let mut input = Input {
            layers: vec![
                layer(outer, root, 40.0, true),
                layer(nested, nested_trigger, 60.0, true),
            ],
            gesture: Some(Gesture {
                pointer: 7,
                press: Press::Backdrop,
            }),
            ..Input::default()
        };
        assert!(!input.permits_node(&tree, nested_trigger));
        assert!(input.permits_node(&tree, child));
        assert!(!input.permits_position(Point::new(45.0, 130.0)));
        input.layers.pop();
        assert!(input.permits_node(&tree, nested_trigger));
        assert!(!input.release_backdrop(9));
        assert!(input.release_backdrop(7));
        assert!(!input.release_backdrop(7));
    }
    #[wasm_bindgen_test]
    fn touch_pan_waits_for_vertical_intent_and_preserves_a_small_tap() {
        let tree = AppTree::new();
        let mut pan = TouchScroll {
            target: ScrollTarget::Area {
                layer: tree.root(),
                area: tree.root(),
            },
            start: Point::new(25.0, 40.0),
            offset: 15.0,
            axis: PanAxis::Pending,
        };
        assert_eq!(pan.offset_at(Point::new(26.0, 37.0)), None);
        assert!(pan.axis == PanAxis::Pending);
        assert_eq!(pan.offset_at(Point::new(25.0, 23.0)), Some(32.0));
        assert_eq!(pan.offset_at(Point::new(85.0, 20.0)), Some(35.0));
    }

    #[wasm_bindgen_test]
    fn hidden_layer_releases_pointer_ownership_and_restores_a_visible_focus_stop() {
        use mikui_core::components::{Button, Drawer, Mikui, View};

        let mut app = Mikui::new()
            .child(
                View::new().class("md:hidden").child(
                    Drawer::new(Button::new("Open"), "Details")
                        .dismiss_outside(false)
                        .close(Button::new("Close")),
                ),
            )
            .child(Button::new("Visible").on_press(|| {}));
        let tree = app.tree_mut();
        let trigger = tree
            .nodes()
            .find(|node| overlay::is_trigger(tree, node.id))
            .unwrap()
            .id;
        let fallback = tree.get(tree.root()).unwrap().children[1];
        let narrow = Bounds {
            x: 0.0,
            y: 0.0,
            width: 600.0,
            height: 800.0,
        };
        let wide = Bounds {
            width: 900.0,
            ..narrow
        };
        let focused = overlay::activate(tree, trigger, narrow).unwrap();
        let layers = overlay::layers(tree, narrow);
        let mut input = Input {
            gesture: Some(Gesture {
                pointer: 7,
                press: Press::Swipe {
                    root: layers[0].root,
                    start: Point::new(10.0, 20.0),
                },
            }),
            layers,
            ..Input::default()
        };

        assert!(overlay::reconcile(tree, wide));
        assert!(input.set_layers(tree, overlay::layers(tree, wide), Some(focused), wide.width));
        assert!(input.modal().is_none());
        assert!(!input.release_backdrop(9));
        assert!(input.release_backdrop(7));
        let layouts = [mikui_graphics::NodeLayout {
            node: fallback,
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 32.0)),
        }];
        assert_eq!(
            input.restore_target(tree, &layouts, None, |_, _, rect| is_visible(rect)),
            Some(Some(fallback)),
        );
        assert_eq!(
            input.restore_target(tree, &layouts, None, |_, _, rect| is_visible(rect)),
            None,
        );
    }
    #[wasm_bindgen_test]
    fn tab_from_a_disabled_only_panel_returns_its_trigger() {
        use mikui_core::components::{Button, DropdownMenu, MenuEntry, Mikui};
        let mut app = Mikui::new().child(
            DropdownMenu::new(Button::new("Open"))
                .entries([MenuEntry::new("Unavailable").disabled(true)]),
        );
        let tree = app.tree_mut();
        let trigger = tree
            .nodes()
            .find(|node| matches!(node.kind, NodeKind::Button(_)))
            .unwrap()
            .id;
        let viewport = Bounds {
            x: 0.,
            y: 0.,
            width: 380.,
            height: 240.,
        };
        let panel = overlay::activate(tree, trigger, viewport).unwrap();
        let input = Input {
            layers: overlay::layers(tree, viewport),
            ..Default::default()
        };
        assert_eq!(input.tab_from_panel(tree, panel), Some(trigger));
        assert!(overlay::layers(tree, viewport).is_empty());
    }

    #[wasm_bindgen_test]
    fn submenu_keeps_its_anchored_parent_and_root_trigger_inside_the_branch() {
        use mikui_core::components::{
            dropdown_menu::{DropdownMenu, MenuEntry},
            Button, Mikui,
        };

        let mut app = Mikui::new().child(DropdownMenu::new(Button::new("Open")).entries([
            MenuEntry::new("Send").submenu([MenuEntry::new("Email")]),
            MenuEntry::new("Settings"),
        ]));
        let tree = app.tree_mut();
        let trigger = tree
            .nodes()
            .find(|node| matches!(node.kind, NodeKind::Button(_)))
            .unwrap()
            .id;
        let viewport = Bounds {
            x: 0.0,
            y: 0.0,
            width: 400.0,
            height: 300.0,
        };
        assert!(overlay::activate(tree, trigger, viewport).is_some());
        let child_trigger = tree
            .nodes()
            .find(|node| node.id != trigger && overlay::is_trigger(tree, node.id))
            .unwrap()
            .id;
        assert!(overlay::route(tree, child_trigger, overlay::Input::Hover, viewport).is_some());
        let mut input = Input {
            layers: overlay::layers(tree, viewport),
            ..Input::default()
        };
        assert_eq!(input.layers.len(), 2);
        input.layers[0].rect = Bounds {
            x: 20.0,
            y: 40.0,
            width: 130.0,
            height: 100.0,
        };
        input.layers[1].rect = Bounds {
            x: 150.0,
            y: 40.0,
            width: 130.0,
            height: 100.0,
        };
        assert!(!input.is_outside(tree, Point::new(50.0, 60.0), None));
        assert!(!input.is_outside(tree, Point::new(190.0, 60.0), None));
        assert!(!input.is_outside(tree, Point::new(30.0, 10.0), Some(trigger)));
        assert!(input.is_outside(tree, Point::new(300.0, 60.0), None));

        // A clipped descendant is discarded from Core without dismissing
        // its still-visible parent.
        let parent = input.layers[0];
        assert!(overlay::reconcile_anchors(tree, |panel| panel == parent.panel));
        let retained = overlay::layers(tree, viewport);
        assert_eq!(retained.len(), 1);
        assert_eq!(retained[0].root, parent.root);
        input.set_layers(tree, vec![parent], None, viewport.width);
        assert!(input
            .at(Point::new(150.0, 40.0))
            .is_none_or(|index| index == 0));
        assert!(!input.is_outside(tree, Point::new(50.0, 60.0), None));

        assert!(overlay::route(tree, child_trigger, overlay::Input::Hover, viewport).is_some());
        assert!(overlay::reconcile_anchors(tree, |panel| panel != parent.panel));
        assert!(overlay::layers(tree, viewport).is_empty());
        assert!(!overlay::reconcile_anchors(tree, |_| false));
    }
}
