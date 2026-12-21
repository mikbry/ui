use super::CanvasApp;
use mikui_core::components::carousel::{navigate, trigger, Navigation};
use mikui_graphics::{rect_contains, Point};
use mikui_runtime::{Direction, NodeId};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{closure::Closure, JsCast};

impl CanvasApp {
    pub(super) fn carousel_press(&mut self, point: Point, pointer: i32) {
        self.slide_drag = self.layouts.iter().rev().find_map(|layout| {
            if !rect_contains(layout.rect, point) {
                return None;
            }
            let parent = self.core.tree().get(layout.node)?.parent?;
            self.core.tree().carousel(parent)?;
            (self.core.tree().get(parent)?.children.get(1) == Some(&layout.node))
                .then_some((parent, point, pointer))
        });
    }

    pub(super) fn carousel_release(&mut self, point: Point, pointer: i32) -> bool {
        let Some((id, start, owner)) = self.slide_drag else {
            return false;
        };
        if pointer != owner {
            return false;
        }
        self.slide_drag = None;
        let Some(state) = self.core.tree().carousel(id) else {
            return false;
        };
        let delta = if state.vertical {
            point.y - start.y
        } else if self.core.tree().direction(id) == Direction::Rtl {
            start.x - point.x
        } else {
            point.x - start.x
        };
        if delta.abs() < 24.0 {
            return false;
        }
        let action = if delta < 0.0 {
            Navigation::Next
        } else {
            Navigation::Previous
        };
        navigate(self.core.tree_mut(), id, action, self.logical_size.0)
    }

    pub(super) fn carousel_control(&mut self, button: NodeId, key: Option<&str>) -> bool {
        let Some((root, action)) = trigger(self.core.tree(), button) else {
            return false;
        };
        navigate(
            self.core.tree_mut(),
            root,
            key.map_or(action, Navigation::Key),
            self.logical_size.0,
        )
    }

    pub(super) fn resize_carousels(&mut self) {
        for &root in &self.carousels {
            navigate(
                self.core.tree_mut(),
                root,
                Navigation::Resize,
                self.logical_size.0,
            );
        }
    }
}

pub(super) fn start(app: &Rc<RefCell<CanvasApp>>) {
    let ids = app
        .borrow()
        .core
        .tree()
        .nodes()
        .map(|n| n.id)
        .collect::<Vec<_>>();
    let Some(window) = web_sys::window() else {
        return;
    };
    for id in ids {
        let Some(state) = app.borrow().core.tree().carousel(id).cloned() else {
            continue;
        };
        app.borrow_mut().carousels.push(id);
        let Some(ms) = state.autoplay_ms else {
            continue;
        };
        let weak = Rc::downgrade(app);
        let tick = Closure::<dyn FnMut()>::new(move || {
            let Some(owner) = weak.upgrade() else { return };
            CanvasApp::update(&owner, |app| {
                if !app.canvas.is_connected() || app.confirm_dialog.is_open() {
                    return;
                }
                let hovered = app
                    .pointer
                    .cursor_logical(app.device_pixel_ratio)
                    .is_some_and(|p| {
                        app.layouts
                            .iter()
                            .any(|l| l.node == id && rect_contains(l.rect, p))
                    });
                let focused = app
                    .focused_node
                    .and_then(|n| trigger(app.core.tree(), n))
                    .is_some_and(|(root, _)| root == id);
                if !hovered
                    && !focused
                    && navigate(
                        app.core.tree_mut(),
                        id,
                        Navigation::Autoplay,
                        app.logical_size.0,
                    )
                {
                    app.rebuild_and_render();
                }
            });
        });
        if window
            .set_interval_with_callback_and_timeout_and_arguments_0(
                tick.as_ref().unchecked_ref(),
                ms as i32,
            )
            .is_ok()
        {
            tick.forget();
        }
    }
    let mut host = app.borrow_mut();
    if !host.carousels.is_empty() {
        host.resize_carousels();
        host.rebuild_and_render();
    }
}

impl super::CanvasHandle {
    /// Diagnostic view of the same selected window and button positions used for input.
    pub fn debug_carousels(&self) -> String {
        let app = self.inner.borrow();
        let tree = app.core.tree();
        let center = |node| {
            app.layouts.iter().find(|l| l.node == node).map(|layout| {
            let r = layout.rect;
            serde_json::json!({"x": r.origin.x + r.size.width / 2.0, "y": r.origin.y + r.size.height / 2.0})
        })
        };
        let result = app
            .carousels
            .iter()
            .filter_map(|&root| {
                let state = tree.carousel(root)?;
                let [back, track, next, ..] = tree.get(root)?.children.as_slice() else {
                    return None;
                };
                let visible = tree
                    .get(*track)?
                    .children
                    .iter()
                    .filter(|slide| center(**slide).is_some())
                    .count();
                Some(
                    serde_json::json!({"back": center(*back), "next": center(*next),
                "track": center(*track), "visible": visible, "index": state.selected}),
                )
            })
            .collect::<Vec<_>>();
        serde_json::to_string(&result).unwrap()
    }
}
