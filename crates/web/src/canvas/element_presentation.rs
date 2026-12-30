use super::CanvasApp;
use mikui_core::components::element_command::{self, Animation, CopyRequest};
use mikui_graphics::{rect_contains, NodeLayout, Point};
use mikui_runtime::{AppTree, NodeId};
use mikui_style::element::PreformattedText;
use wasm_bindgen::{closure::Closure, JsCast};

impl CanvasApp {
    pub(super) fn element_command(&mut self, button: NodeId) {
        use mikui_core::headless::form::{submit, Submission};
        if let Some(result) = submit(self.core.tree(), button, |id, field| {
            if field.kind == mikui_runtime::TextFieldKind::File {
                return self
                    .files
                    .retained_input(id)
                    .map_or(!field.required, web_sys::HtmlInputElement::check_validity);
            }
            // Ask the browser to apply its native type and required constraints.
            // The input stays detached and no value is submitted over the network.
            let Ok(el) = crate::utils::document().create_element("input") else {
                return false;
            };
            let input: web_sys::HtmlInputElement = el.unchecked_into();
            crate::render::configure_text_input(&input, field);
            if field.kind == mikui_runtime::TextFieldKind::Number {
                // Chrome takes a comma the user types for the point. Set from
                // here, a text that is no number leaves the input empty.
                input.set_value(&field.value.replace(',', "."));
                if !field.value.is_empty() && input.value().is_empty() {
                    return false;
                }
            } else {
                input.set_value(&field.value);
            }
            input.check_validity()
        }) {
            match result {
                Submission::Focus(id) => {
                    self.apply_tab_press(id);
                    if self
                        .core
                        .tree()
                        .get(id)
                        .and_then(super::file_input::props)
                        .is_some()
                    {
                        self.rebuild_and_render();
                        if let Some(input) = self.files.focusable_input(id) {
                            let _ = input.report_validity();
                        }
                    }
                }
                Submission::Valid(Some(action)) => self.fire_action_id(action),
                Submission::Valid(None) => {}
            }
        }
        if let Some(result) = element_command::dispatch(self.core.tree_mut(), button) {
            if let Some(node) = result.changed {
                self.interaction.text_offsets.remove(&node);
            }
            if let Some(animation) = crate::render::element_presentation::platform_effect(
                result.effect,
                |text, request| self.copy_button_feedback(&text, request),
            ) {
                self.animate_element(animation);
            }
        }
    }

    fn copy_button_feedback(&self, text: &str, request: CopyRequest) {
        let owner = self.self_weak.clone();
        self.platform_host.copy_to_clipboard_then(
            text,
            Box::new(move |result| {
                if result.is_err() {
                    return;
                }
                // A host may finish synchronously while the input handler owns
                // the canvas borrow. Commit the result on the next microtask.
                wasm_bindgen_futures::spawn_local(async move {
                    let Some(canvas) = owner.upgrade() else {
                        return;
                    };
                    let changed = Self::update(&canvas, |app| {
                        if !app.canvas.is_connected()
                            || !element_command::confirm_copy(app.core.tree_mut(), request)
                        {
                            return false;
                        }
                        app.rebuild_and_render();
                        true
                    });
                    if changed {
                        crate::render::element_presentation::expire_copy_later(move || {
                            if let Some(canvas) = owner.upgrade() {
                                Self::update(&canvas, |app| {
                                    if element_command::expire_copy(app.core.tree_mut(), request)
                                        && app.canvas.is_connected()
                                    {
                                        app.rebuild_and_render();
                                    }
                                });
                            }
                        });
                    }
                });
            }),
        );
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
                .interaction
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
            self.interaction.text_offsets.insert(layout.node, next);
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

    /// Test/debug: change the tree as a view or a host of the program does.
    #[doc(hidden)]
    pub fn debug_edit_tree(&self, edit: impl FnOnce(&mut AppTree)) {
        CanvasApp::update(&self.inner, |app| {
            edit(app.core.tree_mut());
            super::fire_action_reports(app.core.tree_mut());
            app.rebuild_and_render();
        });
    }

    /// The current offset of a preformatted Text element.
    pub fn text_scroll_offset(&self, id: NodeId) -> [f32; 2] {
        self.inner
            .borrow()
            .interaction
            .text_offsets
            .get(&id)
            .copied()
            .unwrap_or_default()
    }
}
