//! Native retained Toast overlays live outside the walker's flow and clip stack.

use std::time::Instant;

use mikui_core::components::{alert_dialog, ToastViewport};
use mikui_core::headless::toast::{ToastId, ToastTarget, ToastVariant};
use mikui_runtime::{AppTree, NodeId};
use winit::event::{DeviceId, ElementState, MouseButton, WindowEvent};

use super::WgpuApp;
use crate::toast::{ToastPress, WgpuToastStack};
use crate::{Point, Scene, WgpuTheme};

#[derive(Default)]
pub(super) struct RetainedToasts {
    // First use determines paint order. Hit test the same list in reverse.
    stacks: Vec<WgpuToastStack>,
    press: Option<Gesture>,
}

struct Gesture {
    device: DeviceId,
    // Cancellation still owns the release, even across unmount and remount.
    armed: Option<ToastPress>,
}

impl RetainedToasts {
    pub(super) fn cancel(&mut self) -> bool {
        self.press
            .as_mut()
            .is_some_and(|press| press.armed.take().is_some())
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

    pub(super) fn paint(&mut self, tree: &AppTree, scene: &mut Scene, theme: &WgpuTheme) {
        if self.stacks.is_empty() {
            return;
        }
        self.refresh(tree, Instant::now());
        // AlertDialog is painted inline by the retained walker. Keep the
        // overlay out of its way while the dialog owns the entire window.
        let modal = !alert_dialog::open_trigger_ids(tree).is_empty();
        for stack in &mut self.stacks {
            if modal {
                stack.clear_hits();
            } else {
                stack.paint(tree, scene, theme);
            }
        }
        if let Some(gesture) = &mut self.press {
            gesture.armed.take_if(|armed| {
                !self.stacks.iter().any(|stack| {
                    stack
                        .layout()
                        .hit_regions
                        .iter()
                        .any(|hit| armed.matches(stack, hit.target))
                })
            });
        }
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.stacks
            .iter()
            .filter_map(WgpuToastStack::next_deadline)
            .min()
    }

    fn hit(&self, cursor: Point) -> Option<(&WgpuToastStack, ToastTarget)> {
        self.stacks
            .iter()
            .rev()
            .find_map(|stack| Some((stack, stack.hit(cursor)?)))
    }
}

impl WgpuApp {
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
            self.toasts.refresh(tree, Instant::now());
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

    /// Apply a stable row action to its original mount and schedule a repaint.
    pub fn apply_toast(&mut self, mount: NodeId, target: ToastTarget) -> bool {
        let Some(core) = &self.core else { return false };
        let changed = self.toasts.stacks.iter_mut().any(|stack| {
            stack.mount == mount && stack.mounted(core.borrow().tree()) && stack.apply(target)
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

    fn toast_hit(&self) -> Option<(&WgpuToastStack, ToastTarget)> {
        if self.toasts.stacks.is_empty() || !self.pointer.is_cursor_present() {
            return None;
        }
        self.toasts
            .hit(self.pointer.cursor_logical(self.cursor_scale_factor())?)
    }

    pub(super) fn page_hover(&self, scale: f64) -> Option<NodeId> {
        if self.over_toast() {
            return None;
        }
        self.pointer.hovered(&self.hit_tests, scale)
    }

    pub(super) fn over_toast(&self) -> bool {
        self.toast_hit().is_some()
    }

    pub(super) fn route_toast(&mut self, event: &WindowEvent) -> bool {
        if self.toasts.stacks.is_empty() && self.toasts.press.is_none() {
            return false;
        }
        match event {
            WindowEvent::CursorLeft { .. }
            | WindowEvent::Focused(false)
            | WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. } => {
                self.toasts.cancel();
                return false;
            }
            WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } => {}
            _ => return false,
        }
        // An existing drag owns movement and release, even if a row appears.
        if self.resizable_input.press.is_some()
            || self.slider_drag.is_some()
            || self.scroll_drag.is_some()
            || self.text_field_drag.is_some()
            || self.text_field_click_gesture.is_some()
        {
            return false;
        }
        // A tree edit or deadline can move rows before the next OS redraw.
        if self.update_frame() {
            self.request_redraw();
        }
        let WindowEvent::MouseInput {
            device_id,
            button: MouseButton::Left,
            state,
        } = event
        else {
            return self.over_toast();
        };
        if self
            .toasts
            .press
            .as_ref()
            .is_some_and(|press| press.device != *device_id)
        {
            return true;
        }
        let previous = self.toasts.press.take();
        if *state == ElementState::Released {
            if let Some(press) = previous {
                if let (Some(armed), Some((stack, target))) = (press.armed, self.toast_hit()) {
                    if armed.matches(stack, target) {
                        self.apply_toast(stack.mount, target);
                    }
                }
                return true;
            }
        }
        let Some((stack, target)) = self.toast_hit() else {
            return false;
        };
        if *state == ElementState::Pressed {
            self.toasts.press = Some(Gesture {
                device: *device_id,
                armed: Some(ToastPress::new(stack, target)),
            });
        }
        // A newly covered page button must not fire or blur focus on release.
        self.pointer.cancel();
        if self.update_armed_node() {
            self.request_redraw();
        }
        true
    }
}

#[cfg(test)]
mod tests;
