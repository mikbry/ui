use mikui_core::error::MikuiError;
use std::collections::HashMap;

#[cfg(winit_shell)]
use crate::platform::WindowEvent;
use crate::platform::{
    DeviceId, ElementState, Key, ModifiersState, MouseButton, NamedKey, PhysicalKey,
    PhysicalPosition, Touch, TouchPhase,
};
use mikui_core::headless::Resizable;
use mikui_runtime::NodeId;

use super::WgpuApp;
use crate::{
    components::{
        resizable::retained::{ResizePointer, TYPE_NAME},
        WgpuResizable,
    },
    pointer::hit_test,
    Point, Rect, Scene, WgpuTheme,
};

#[derive(Default)]
pub(super) struct ResizableInput {
    pub(super) press: Option<(NodeId, ResizePointer)>,
    cursor_device: Option<DeviceId>,
    modifiers: ModifiersState,
    keys: HashMap<PhysicalKey, NodeId>,
}

impl ResizableInput {
    /// Forget the dividers of a replaced tree. The mouse over the window and
    /// the held modifiers have not changed.
    pub(super) fn tree_replaced(&mut self) {
        self.press = None;
        self.keys.clear();
    }
}

impl WgpuApp {
    /// Mount a two-panel split in this app's retained tree. Give the node a
    /// definite height with its layout class. Its panel callback receives the
    /// full logical bounds and paints within the panel's clip. Keep the
    /// panel content's state in the callback's owner.
    ///
    /// The normal native window routes mouse, touch and keyboard input to the
    /// divider. Remove the node from the tree to unmount it.
    pub fn mount_resizable(
        &mut self,
        parent: NodeId,
        class: impl Into<String>,
        model: Resizable,
        reversed: bool,
        paint: impl Fn(&mut Scene, &WgpuTheme, usize, Rect) + 'static,
    ) -> Result<NodeId, MikuiError> {
        self.bind_interaction();
        let (Some(core), Some(registry)) = (&self.core, &mut self.registry) else {
            return Err(MikuiError::initialization(
                "Resizable requires a retained app tree",
            ));
        };
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        if tree.get(parent).is_none() {
            return Err(MikuiError::initialization("Resizable parent is missing"));
        }
        let mounts = registry.resizable.clone();
        let node = mounts
            .mount(
                tree,
                parent,
                class,
                WgpuResizable::new(model, reversed),
                paint,
            )
            .map_err(|error| MikuiError::initialization(error.to_string()))?;
        if !registry.has_renderer_for(TYPE_NAME) {
            registry.register(mounts);
        }
        Ok(node)
    }

    /// The current primary and secondary percentages of a mounted split,
    /// including any active drag preview.
    pub fn resizable_sizes(&self, node: NodeId) -> Option<[f64; 2]> {
        self.core.as_ref()?.borrow().tree().get(node)?;
        self.registry.as_ref()?.resizable.sizes(node)
    }

    fn with_resizable(
        &self,
        node: NodeId,
        f: impl FnOnce(&mut WgpuResizable<ResizePointer>) -> bool,
    ) -> bool {
        self.registry
            .as_ref()
            .is_some_and(|registry| registry.resizable.with_split(node, f))
    }

    pub(super) fn begin_resizable_drag(&mut self, pointer: ResizePointer, cursor: Point) -> bool {
        if self.resizable_input.press.is_some() {
            return true;
        }
        if self.pointer.armed().is_some()
            || self.slider_drag.is_some()
            || self.scroll_drag.is_some()
            || self.over_combobox_popup(cursor)
        {
            return false;
        }
        let Some(hit) = hit_test(&self.hit_tests, cursor) else {
            return false;
        };
        if self.resizable_sizes(hit.node).is_none()
            || !self.mouse_input_allowed_given_open_alert_dialog(cursor)
            || !self.with_resizable(hit.node, |split| split.pointer_down(pointer, cursor))
        {
            return false;
        }

        self.resizable_input.press = Some((hit.node, pointer));
        self.pointer.cancel();
        self.cancel_pending_activation_key();
        self.handle_text_field_focus_click(None);
        self.note_focus_input(Some(Some(hit.node)));
        self.sync_focused_node_on_click(Some(hit.node));
        self.repaint_resizable();
        true
    }

    pub(super) fn move_resizable_drag(&mut self, pointer: ResizePointer, cursor: Point) -> bool {
        let Some((node, owner)) = self.resizable_input.press else {
            return false;
        };
        if owner == pointer
            && self.with_resizable(node, |split| split.pointer_moved(&pointer, cursor))
        {
            self.repaint_resizable();
        }
        true
    }

    pub(super) fn end_resizable_drag(&mut self, pointer: ResizePointer, cancelled: bool) -> bool {
        let Some((node, owner)) = self.resizable_input.press else {
            return false;
        };
        if owner == pointer {
            self.resizable_input.press = None;
            self.with_resizable(node, |split| {
                if cancelled {
                    split.pointer_cancelled(&pointer)
                } else {
                    split.pointer_up(&pointer)
                }
            });
            self.repaint_resizable();
        }
        true
    }

    pub(super) fn cancel_resizable_drag(&mut self) {
        if let Some((node, _)) = self.resizable_input.press {
            if self.with_resizable(node, WgpuResizable::cancel_drag) {
                self.repaint_resizable();
            }
        }
        // Keep the initiating release owned even after invalidating geometry.
    }

    pub(super) fn reset_resizable_input(&mut self) {
        self.cancel_resizable_drag();
        self.resizable_input = ResizableInput::default();
    }

    pub(super) fn resizable_key(
        &mut self,
        physical: PhysicalKey,
        logical: &Key,
        state: ElementState,
        repeat: bool,
    ) -> bool {
        if state == ElementState::Released {
            return self.resizable_input.keys.remove(&physical).is_some();
        }
        let owner = self.resizable_input.keys.get(&physical).copied();
        let Some(node) = self.interaction.focused_node.filter(|&node| {
            (if repeat {
                owner == Some(node)
            } else {
                owner.is_none()
            }) && self.resizable_input.modifiers.is_empty()
                && self.hit_tests.iter().any(|hit| hit.node == node)
        }) else {
            return owner.is_some();
        };
        let key = match logical {
            Key::Named(NamedKey::ArrowLeft) => "ArrowLeft",
            Key::Named(NamedKey::ArrowRight) => "ArrowRight",
            Key::Named(NamedKey::ArrowUp) => "ArrowUp",
            Key::Named(NamedKey::ArrowDown) => "ArrowDown",
            Key::Named(NamedKey::Home) => "Home",
            Key::Named(NamedKey::End) => "End",
            _ => return owner.is_some(),
        };
        if self.with_resizable(node, |split| split.key_down(key, false)) {
            self.resizable_input.keys.insert(physical, node);
            self.note_focus_input(None);
            self.repaint_resizable();
            return true;
        }
        owner.is_some()
    }

    pub(super) fn resizable_point(&self, position: PhysicalPosition<f64>) -> Point {
        let scale = self.cursor_scale_factor();
        Point::new((position.x / scale) as f32, (position.y / scale) as f32)
    }

    fn repaint_resizable(&mut self) {
        self.rebuild_scene_from_tree();
        self.request_redraw();
    }

    #[cfg(native_shell)]
    pub(super) fn route_resizable_touch(&mut self, touch: &Touch) -> bool {
        let pointer = ResizePointer::Touch(touch.device_id, touch.id);
        let cursor = self.resizable_point(touch.location);
        match touch.phase {
            TouchPhase::Started => self.begin_resizable_drag(pointer, cursor),
            TouchPhase::Moved => self.move_resizable_drag(pointer, cursor),
            TouchPhase::Ended => {
                self.move_resizable_drag(pointer, cursor);
                self.end_resizable_drag(pointer, false)
            }
            TouchPhase::Cancelled => self.end_resizable_drag(pointer, true),
        }
    }

    #[cfg(winit_shell)]
    pub(super) fn route_resizable(&mut self, event: &WindowEvent) -> bool {
        match event {
            WindowEvent::CursorMoved {
                device_id,
                position,
            } => {
                self.resizable_input.cursor_device = Some(*device_id);
                if self.resizable_input.press.is_some() {
                    self.pointer.update_cursor(*position);
                }
                self.move_resizable_drag(
                    ResizePointer::Mouse(*device_id),
                    self.resizable_point(*position),
                )
            }
            WindowEvent::CursorLeft { .. } => {
                self.resizable_input.cursor_device = None;
                false
            }
            WindowEvent::MouseInput {
                device_id,
                button: MouseButton::Left,
                state,
            } => {
                let pointer = ResizePointer::Mouse(*device_id);
                if *state == ElementState::Released {
                    return self.end_resizable_drag(pointer, false);
                }
                self.resizable_input.press.is_some()
                    || (self.resizable_input.cursor_device == Some(*device_id)
                        && self
                            .pointer
                            .cursor_logical(self.cursor_scale_factor())
                            .is_some_and(|cursor| self.begin_resizable_drag(pointer, cursor)))
            }
            WindowEvent::MouseInput { .. } if self.resizable_input.press.is_some() => true,
            WindowEvent::Touch(touch) => self.route_resizable_touch(touch),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => {
                if event.logical_key == Key::Named(NamedKey::Escape)
                    && event.state == ElementState::Pressed
                {
                    self.cancel_resizable_drag();
                }
                self.resizable_key(
                    event.physical_key,
                    &event.logical_key,
                    event.state,
                    event.repeat,
                )
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.resizable_input.modifiers = modifiers.state();
                false
            }
            WindowEvent::Focused(false) => {
                self.reset_resizable_input();
                false
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.resizable_input.cursor_device = None;
                self.cancel_resizable_drag();
                false
            }
            _ => false,
        }
    }
}

#[cfg(test)]
#[cfg(winit_shell)]
mod tests;
