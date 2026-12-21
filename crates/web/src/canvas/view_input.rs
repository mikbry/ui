use super::CanvasApp;
use mikui_core::components::view_input::{ViewEvent, ViewInput};
use mikui_graphics::{rect_contains, Point};
use mikui_runtime::NodeId;
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{closure::Closure, JsCast};

pub(super) struct Interval {
    window: web_sys::Window,
    handle: i32,
    _tick: Closure<dyn FnMut()>,
}

impl Drop for Interval {
    fn drop(&mut self) {
        self.window.clear_interval_with_handle(self.handle);
    }
}

impl CanvasApp {
    pub(super) fn begin_swipe(&mut self, point: Point, pointer: i32) {
        self.swipe_start = self.layouts.iter().rev().find_map(|layout| {
            if !rect_contains(layout.rect, point) {
                return None;
            }
            ViewInput::owner(self.core.tree(), layout.node, true).map(|root| (root, point, pointer))
        });
    }

    pub(super) fn end_swipe(&mut self, point: Point, pointer: i32) -> bool {
        let Some((id, start, owner)) = self.swipe_start else {
            return false;
        };
        if pointer != owner {
            return false;
        }
        self.swipe_start = None;
        ViewInput::dispatch(
            self.core.tree_mut(),
            id,
            ViewEvent::Swipe {
                dx: point.x - start.x,
                dy: point.y - start.y,
            },
            self.logical_size.0,
        )
    }

    pub(super) fn dispatch_view_control(&mut self, button: NodeId, key: Option<&str>) -> bool {
        let Some(root) = ViewInput::owner(self.core.tree(), button, false) else {
            return false;
        };
        ViewInput::dispatch(
            self.core.tree_mut(),
            root,
            key.map_or(ViewEvent::Activate(button), |key| {
                ViewEvent::Key(button, key)
            }),
            self.logical_size.0,
        )
    }

    pub(super) fn resize_input_views(&mut self) {
        for &root in &self.input_views {
            ViewInput::dispatch(
                self.core.tree_mut(),
                root,
                ViewEvent::Resize,
                self.logical_size.0,
            );
        }
    }
}

pub(super) fn start(app: &Rc<RefCell<CanvasApp>>) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let inputs = {
        let host = app.borrow();
        let tree = host.core.tree();
        tree.nodes()
            .filter_map(|node| Some((node.id, tree.binding::<ViewInput>(node.id)?.interval)))
            .collect::<Vec<_>>()
    };
    for (id, interval) in inputs {
        app.borrow_mut().input_views.push(id);
        let Some(delay) = interval else { continue };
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
                let focused = std::iter::successors(app.focused_node, |&node| {
                    app.core.tree().get(node)?.parent
                })
                .any(|node| node == id);
                if !hovered
                    && !focused
                    && ViewInput::dispatch(
                        app.core.tree_mut(),
                        id,
                        ViewEvent::Tick,
                        app.logical_size.0,
                    )
                {
                    app.rebuild_and_render();
                }
            });
        });
        if let Ok(handle) = window.set_interval_with_callback_and_timeout_and_arguments_0(
            tick.as_ref().unchecked_ref(),
            delay.as_millis() as i32,
        ) {
            app.borrow_mut().input_intervals.push(Interval {
                window: window.clone(),
                handle,
                _tick: tick,
            });
        }
    }
    let mut host = app.borrow_mut();
    if !host.input_views.is_empty() {
        host.resize_input_views();
        host.rebuild_and_render();
    }
}
