//! Native retained Toast overlays live outside the walker's flow and clip stack.

use std::collections::HashMap;
use std::time::{Duration, Instant};

#[cfg(winit_shell)]
use crate::platform::WindowEvent;
use crate::platform::{DeviceId, ElementState, MouseButton, Touch, TouchPhase};
use mikui_core::components::{alert_dialog, ToastViewport};
use mikui_core::headless::toast::{ToastId, ToastVariant};
use mikui_runtime::{AppTree, NodeId};

use super::{LeftPress, WgpuApp};
use crate::toast::{ToastPress, WgpuToastAction, WgpuToastStack};
use crate::{rect_contains, Point, Scene, WgpuTheme};

// Surface acquisition can keep timing out. Give the event loop time to sleep
// between attempts even when there are no remaining row deadlines.
const RETRY_DELAY: Duration = Duration::from_millis(100);

#[derive(Default)]
pub(super) struct RetainedToasts {
    // First use determines paint order. Hit test the same list in reverse.
    stacks: Vec<WgpuToastStack>,
    // A rebuild can precede presentation by several events or skipped frames.
    painted: Vec<ToastPress>,
    presented: Vec<ToastPress>,
    presented_scale: f64,
    pub(super) retry_at: Option<Instant>,
    modal: bool,
    press: Option<Gesture>,
    touches: HashMap<(DeviceId, u64), Option<ToastPress>>,
}

struct Gesture {
    device: DeviceId,
    // Cancellation still owns the release, even across unmount and remount.
    armed: Option<ToastPress>,
}

impl RetainedToasts {
    /// The stacks in paint order.
    #[allow(dead_code)] // Read where an accessibility host is compiled.
    pub(super) fn stacks(&self) -> &[WgpuToastStack] {
        &self.stacks
    }

    pub(super) fn holding_mouse(&self) -> bool {
        self.press.is_some()
    }

    fn cancel_mouse(&mut self) -> bool {
        self.press
            .as_mut()
            .is_some_and(|press| press.armed.take().is_some())
    }

    pub(super) fn cancel(&mut self) -> bool {
        let mut cancelled = self.cancel_mouse();
        for armed in self.touches.values_mut() {
            cancelled |= armed.take().is_some();
        }
        cancelled
    }

    pub(super) fn suspend(&mut self) {
        self.cancel_mouse();
        self.touches.clear();
        self.retry_at = None;
    }

    // The host can still inspect history and unmount the viewport after
    // run_app returns. Only displayed pixels and capture die with the window.
    pub(super) fn clear_presentation(&mut self) {
        self.press = None;
        self.presented.clear();
    }

    pub(super) fn skipped(&mut self, scale: f64, now: Instant) {
        if self.painted != self.presented
            || (!self.presented.is_empty() && scale != self.presented_scale)
        {
            self.retry_at.get_or_insert(now + RETRY_DELAY);
        } else {
            self.retry_at = None;
        }
    }

    fn refresh(&mut self, tree: &AppTree, now: Instant) -> bool {
        let count = self.stacks.len();
        let mut changed = false;
        self.stacks.retain_mut(|stack| {
            if !stack.mounted(tree) {
                return false;
            }
            changed |= stack.expire(now);
            true
        });
        changed || self.stacks.len() != count
    }

    pub(super) fn paint(
        &mut self,
        tree: &AppTree,
        scene: &mut Scene,
        theme: &WgpuTheme,
        drawer_open: bool,
        backdrop: crate::types::Color,
        now: Instant,
    ) {
        self.painted.clear();
        if self.stacks.is_empty() && self.presented.is_empty() {
            return;
        }
        self.refresh(tree, now);
        // The walker already painted the modal surface. Keep expiring rows
        // while it owns the window, without painting over it or taking hits.
        self.modal = drawer_open || !alert_dialog::open_trigger_ids(tree).is_empty();
        for stack in &mut self.stacks {
            if self.modal {
                stack.clear_hits();
            } else {
                let from = scene.primitives.len();
                stack.paint(tree, scene, theme);
                // #1240: `WgpuApp`-only, after the walk; its own `Linear`
                // blend over its walk root `backdrop`.
                crate::theme::resolve_border_tokens_native(scene, from, theme, backdrop);
                self.painted.extend(
                    stack
                        .layout()
                        .hit_regions
                        .iter()
                        .map(|hit| stack.press(hit)),
                );
            }
        }
        if let Some(gesture) = &mut self.press {
            gesture.armed.take_if(|armed| !self.painted.contains(armed));
        }
        for armed in self.touches.values_mut() {
            armed.take_if(|armed| !self.painted.contains(armed));
        }
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.stacks
            .iter()
            .filter_map(WgpuToastStack::next_deadline)
            .min()
    }

    fn hit(hits: &[ToastPress], cursor: Point) -> Option<&ToastPress> {
        hits.iter()
            .rev()
            .find(|hit| rect_contains(hit.rect, cursor))
    }
}

impl WgpuApp {
    pub(super) fn present_toasts(&mut self) {
        self.toasts.retry_at = None;
        if self.toasts.painted.is_empty() && self.toasts.presented.is_empty() {
            return;
        }
        let was_covered = self.over_toast();
        self.toasts.presented.clone_from(&self.toasts.painted);
        self.toasts.presented_scale = self.cursor_scale_factor();
        // Reconcile a stationary cursor when coverage changes without movement.
        if was_covered != self.over_toast() {
            if self.update_navigation_hover() | self.update_hovered_node() {
                self.request_redraw();
            }
            self.update_cursor_icon();
        }
    }

    pub(super) fn cancel_toast_on_escape(&mut self) -> bool {
        // A modal can open between the down event and the next paint.
        self.toasts.cancel() && self.sidebar_modal().is_none() && !self.has_open_alert_dialog()
    }

    /// Push onto a [`ToastViewport`]
    /// lowered in this app's tree. The first push binds the viewport. Removing
    /// its node drops its rows and timers on the next update. Returns `None`
    /// for a stale or non-Toast mount, or for a scene-only app.
    ///
    /// The native event loop wakes at the earliest deadline. Embedded hosts
    /// drive expiry through [`Self::update_frame`]. Call on the owner thread
    /// outside any borrow of the core tree.
    pub fn push_toast(
        &mut self,
        mount: NodeId,
        variant: ToastVariant,
        message: impl Into<String>,
        deadline: Option<Instant>,
    ) -> Option<ToastId> {
        let core = self.core.as_ref()?;
        let id = {
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            ToastViewport::placement(tree, mount)?;
            self.toasts.refresh(tree, self.clock.now());
            let stacks = &mut self.toasts.stacks;
            let stack = match stacks.iter_mut().find(|stack| stack.mount == mount) {
                Some(stack) => stack,
                None => {
                    stacks.push(WgpuToastStack::new(tree, mount)?);
                    stacks.last_mut()?
                }
            };
            tree.mark_dirty();
            stack.push(variant, message, deadline)
        };
        self.request_redraw();
        Some(id)
    }

    /// The current owner and last painted hit regions for this live mount.
    pub fn toast_stack(&self, mount: NodeId) -> Option<&WgpuToastStack> {
        let core = self.core.as_ref()?.borrow();
        self.toasts
            .stacks
            .iter()
            .find(|stack| stack.mount == mount && stack.mounted(core.tree()))
    }

    /// Apply a [`WgpuToastStack::action`] and schedule a repaint. A queued
    /// action for a removed or replaced owner is a no-op, even with reused IDs.
    pub fn apply_toast(&mut self, action: WgpuToastAction) -> bool {
        let Some(core) = &self.core else { return false };
        let changed = self.toasts.stacks.iter_mut().any(|stack| {
            action.belongs_to(stack)
                && stack.mounted(core.borrow().tree())
                && stack.apply(action.target)
        });
        if changed {
            core.borrow_mut().tree_mut().mark_dirty();
            self.request_redraw();
        }
        changed
    }

    pub(super) fn refresh_toasts(&mut self, now: Instant) -> bool {
        if self.toasts.stacks.is_empty() {
            return false;
        }
        let Some(core) = &self.core else { return false };
        let mut core = core.borrow_mut();
        if self.toasts.refresh(core.tree(), now) {
            core.tree_mut().mark_dirty();
            return true;
        }
        false
    }

    fn toast_hit(&self, point: Point) -> Option<&ToastPress> {
        if self.toasts.modal {
            return None;
        }
        RetainedToasts::hit(&self.toasts.presented, point)
    }

    // Only the same topmost hit in both frames can activate. Outgoing pixels
    // still swallow input, even if expiry exposed a different Toast underneath.
    fn live_toast_hit(&self, point: Point) -> Option<&ToastPress> {
        let presented = self.toast_hit(point)?;
        if self.cursor_scale_factor() != self.toasts.presented_scale {
            return None;
        }
        RetainedToasts::hit(&self.toasts.painted, point).filter(|hit| *hit == presented)
    }

    fn toast_cursor(&self) -> Option<Point> {
        if self.toasts.presented.is_empty() || !self.pointer.is_cursor_present() {
            return None;
        }
        self.pointer.cursor_logical(self.toasts.presented_scale)
    }

    fn release_toast(&mut self, armed: Option<ToastPress>, point: Option<Point>) {
        if let Some(press) = armed {
            if point.and_then(|point| self.live_toast_hit(point)) == Some(&press) {
                self.apply_toast(press.action);
            }
        }
    }

    pub(super) fn page_hover(&self, scale: f64) -> Option<NodeId> {
        // Nothing is hovered while a drag selects text.
        if self.over_toast() || self.dragging_text() || self.on_scroll_bar(scale) {
            return None;
        }
        self.pointer.hovered(&self.hit_tests, scale)
    }

    pub(super) fn over_toast(&self) -> bool {
        self.toast_cursor()
            .and_then(|point| self.toast_hit(point))
            .is_some()
    }

    // Touch coordinates belong to this contact, independent of the mouse
    // cursor. Only a start on displayed pixels can claim the sequence.
    pub(super) fn route_toast_touch(&mut self, touch: &Touch) -> bool {
        // Without a presented Toast there is no scale to read a place with.
        if self.toasts.presented.is_empty() && self.toasts.touches.is_empty() {
            return false;
        }
        let key = (touch.device_id, touch.id);
        match touch.phase {
            TouchPhase::Moved => return self.toasts.touches.contains_key(&key),
            TouchPhase::Cancelled => return self.toasts.touches.remove(&key).is_some(),
            TouchPhase::Ended if !self.toasts.touches.contains_key(&key) => return false,
            TouchPhase::Started => {
                // A contact ID can be reused after a lost cancellation.
                self.toasts.touches.remove(&key);
            }
            TouchPhase::Ended => {}
        }
        if self.update_frame() {
            self.request_redraw();
        }
        let position = touch
            .location
            .to_logical::<f32>(self.toasts.presented_scale);
        let point = Point::new(position.x, position.y);
        if touch.phase == TouchPhase::Started {
            if self.toast_hit(point).is_none() {
                return false;
            }
            let armed = self.live_toast_hit(point).cloned();
            self.toasts.touches.insert(key, armed);
        } else if let Some(armed) = self.toasts.touches.remove(&key) {
            self.release_toast(armed, Some(point));
        }
        true
    }

    #[cfg(winit_shell)]
    pub(super) fn route_toast(&mut self, event: &WindowEvent) -> bool {
        if self.toasts.presented.is_empty()
            && self.toasts.press.is_none()
            && self.toasts.touches.is_empty()
        {
            return false;
        }
        match event {
            WindowEvent::Touch(touch) => self.route_toast_touch(touch),
            WindowEvent::CursorLeft { .. } => {
                self.toasts.cancel_mouse();
                false
            }
            WindowEvent::Focused(false)
            | WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. } => {
                self.toasts.cancel();
                false
            }
            WindowEvent::MouseInput {
                device_id,
                button,
                state,
            } => {
                self.route_toast_mouse(*device_id, (*button == MouseButton::Left).then_some(*state))
            }
            WindowEvent::MouseWheel { .. } => self.route_toast_mouse(DeviceId::dummy(), None),
            _ => false,
        }
    }

    /// Mouse input for the Toast layer, shared by the winit and AppKit
    /// shells. `left` is the primary button's new state; `None` is any other
    /// button or a wheel turn, which only a Toast under the cursor swallows.
    pub(super) fn route_toast_mouse(
        &mut self,
        device_id: DeviceId,
        left: Option<ElementState>,
    ) -> bool {
        if self.toasts.presented.is_empty()
            && self.toasts.press.is_none()
            && self.toasts.touches.is_empty()
        {
            return false;
        }
        // An existing drag owns movement and release, even if a row appears.
        if self.resizable_input.press.is_some()
            || self.slider_drag.is_some()
            || self.scroll_drag.is_some()
            || self.interaction.text_field_drag.is_some()
            || self.interaction.text_field_click_gesture.is_some()
            || self.owns_text_release()
        {
            return false;
        }
        // A tree edit or deadline can move rows before the next OS redraw.
        if self.update_frame() {
            self.request_redraw();
        }
        let Some(state) = left else {
            return self.over_toast();
        };
        if self
            .toasts
            .press
            .as_ref()
            .is_some_and(|press| press.device != device_id)
        {
            return true;
        }
        let previous = self.toasts.press.take();
        let cursor = self.toast_cursor();
        if state == ElementState::Released {
            if let Some(press) = previous {
                self.release_toast(press.armed, cursor);
                return true;
            }
        }
        let Some(point) = cursor.filter(|&point| self.toast_hit(point).is_some()) else {
            return false;
        };
        if state == ElementState::Pressed {
            self.toasts.press = Some(Gesture {
                device: device_id,
                armed: self.live_toast_hit(point).cloned(),
            });
        }
        // This event won't reach handle_mouse_release. Retire a covered
        // page or popup press here so an old release cannot run it later.
        self.menubars.cancel_press();
        self.comboboxes.press = None;
        self.cancel_context_press();
        self.text_gesture = None;
        self.left_press = LeftPress::Idle;
        self.navigation_pointer_press = false;
        self.pointer.cancel();
        if self.update_armed_node() {
            self.request_redraw();
        }
        true
    }
}

#[cfg(test)]
#[cfg(winit_shell)]
mod tests;
