use super::CanvasApp;
use mikui_core::components::carousel::{
    autoplay_delay, navigate, parts, root_for_track, selection, trigger, Navigation,
};
use mikui_graphics::{rect_contains, Point};
use mikui_runtime::NodeId;
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{closure::Closure, JsCast};

impl CanvasApp {
    pub(super) fn carousel_press(&mut self, point: Point, pointer: i32) {
        self.slide_drag = self.layouts.iter().rev().find_map(|layout| {
            if !rect_contains(layout.rect, point) {
                return None;
            }
            root_for_track(self.core.tree(), layout.node).map(|root| (root, point, pointer))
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
        navigate(
            self.core.tree_mut(),
            id,
            Navigation::Swipe {
                dx: point.x - start.x,
                dy: point.y - start.y,
            },
            self.logical_size.0,
        )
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
        if parts(app.borrow().core.tree(), id).is_none() {
            continue;
        }
        app.borrow_mut().carousels.push(id);
        let Some(delay) = autoplay_delay(app.borrow().core.tree(), id) else {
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
                delay.as_millis() as i32,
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
                let parts = parts(tree, root)?;
                let visible = tree
                    .get(parts.track)?
                    .children
                    .iter()
                    .filter(|slide| center(**slide).is_some())
                    .count();
                Some(serde_json::json!({
                    "back": center(parts.previous), "next": center(parts.next),
                    "track": center(parts.track), "visible": visible, "index": selection(tree, root)
                }))
            })
            .collect::<Vec<_>>();
        serde_json::to_string(&result).unwrap()
    }
}
