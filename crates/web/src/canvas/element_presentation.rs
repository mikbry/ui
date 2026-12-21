use super::CanvasApp;
use mikui_core::components::element_command::{self, Animation};
use mikui_graphics::{rect_contains, NodeLayout, Point};
use mikui_runtime::{AppTree, NodeId};
use mikui_style::element::PreformattedText;
use wasm_bindgen::{closure::Closure, JsCast};

impl CanvasApp {
    pub(super) fn element_command(&mut self, button: NodeId) {
        if let Some(result) = element_command::dispatch(self.core.tree_mut(), button) {
            if let Some(node) = result.changed {
                self.text_offsets.remove(&node);
            }
            if let Some(animation) =
                crate::render::element_presentation::platform_effect(result.effect)
            {
                self.animate_element(animation);
            }
        }
    }

    fn animate_element(&self, animation: Animation) {
        let weak = self.self_weak.clone();
        let callback = Closure::once_into_js(move || {
            if let Some(owner) = weak.upgrade() {
                Self::update(&owner, |app| {
                    if app.canvas.is_connected()
                        && (animation.step)(app.core.tree_mut(), animation.owner)
                    {
                        app.rebuild_and_render();
                        app.animate_element(animation);
                    }
                });
            }
        });
        let _ = crate::utils::window().request_animation_frame(callback.unchecked_ref());
    }

    pub(super) fn scroll_preformatted(&mut self, cursor: Point, dx: f64, dy: f64) -> bool {
        for layout in self.layouts.iter().rev() {
            if !rect_contains(layout.rect, cursor) || !self.overlay_hit_allowed(layout.node, cursor)
            {
                continue;
            }
            let Some(text) = self
                .core
                .tree()
                .presentation::<PreformattedText>(layout.node)
            else {
                continue;
            };
            let viewport =
                mikui_graphics::preformatted_text_viewport(text, Some(layout.rect.size.width));
            let offset = self
                .text_offsets
                .get(&layout.node)
                .copied()
                .unwrap_or_default();
            let next = [
                (offset[0] + dx as f32).clamp(0.0, viewport.overflow[0]),
                (offset[1] + dy as f32).clamp(0.0, viewport.overflow[1]),
            ];
            if next == offset {
                return false;
            }
            self.text_offsets.insert(layout.node, next);
            self.rebuild_and_render();
            return true;
        }
        false
    }
}

impl super::CanvasHandle {
    /// Read the current element tree and its painted layout as one snapshot.
    pub fn inspect<R>(&self, read: impl FnOnce(&AppTree, &[NodeLayout]) -> R) -> R {
        let app = self.inner.borrow();
        read(app.core.tree(), &app.layouts)
    }

    /// The current offset of a preformatted Text element.
    pub fn text_scroll_offset(&self, id: NodeId) -> [f32; 2] {
        self.inner
            .borrow()
            .text_offsets
            .get(&id)
            .copied()
            .unwrap_or_default()
    }
}
