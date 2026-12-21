//! Route input for views that opt in to a core event binding.
use mikui_core::components::view_input::{ViewEvent, ViewInput};
use mikui_runtime::{AppTree, NodeId};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Element, Event, KeyboardEvent, PointerEvent};

use super::{
    live_view::{descendant, Output},
    windowed::{keep_listener, listen_for_element, on_row_dispose},
};

struct Projection {
    owner: Rc<RefCell<AppTree>>,
    id: NodeId,
    outputs: Vec<Output>,
    root: Element,
    start: Cell<Option<(i32, i32, i32)>>,
}

impl Projection {
    fn sync(&self, tree: &AppTree) -> Result<(), JsValue> {
        for output in &self.outputs {
            output.sync(tree)?;
        }
        Ok(())
    }

    fn change(&self, action: ViewEvent<'_>) -> bool {
        let width = crate::utils::window()
            .inner_width()
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or_default();
        let changed =
            ViewInput::dispatch(&mut self.owner.borrow_mut(), self.id, action, width as f32);
        if changed {
            if let Err(err) = self.sync(&self.owner.borrow()) {
                web_sys::console::error_1(&err);
            }
            if let ViewEvent::Activate(control) | ViewEvent::Key(control, _) = action {
                let target = {
                    let tree = self.owner.borrow();
                    ViewInput::focus_target(&tree, control)
                        .and_then(|id| descendant(&tree, self.id, &self.root, id))
                };
                if let Some(element) =
                    target.and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
                {
                    let _ = element.focus();
                }
            }
        }
        changed
    }
}

pub(super) fn wire(
    root: &Element,
    tree: &AppTree,
    owner: &Rc<RefCell<AppTree>>,
    id: NodeId,
) -> Result<(), JsValue> {
    let Some(input) = tree.binding::<ViewInput>(id) else {
        return Ok(());
    };
    let find = |target| {
        descendant(tree, id, root, target).ok_or_else(|| JsValue::from_str("View input missing"))
    };
    let outputs = input
        .outputs
        .iter()
        .copied()
        .map(|target| {
            Output::mount(tree, id, root, target)
                .ok_or_else(|| JsValue::from_str("View output missing"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let p = Rc::new(Projection {
        root: root.clone(),
        owner: owner.clone(),
        id,
        outputs,
        start: Cell::new(None),
    });
    let window = crate::utils::window();
    // Initial rendering holds an immutable tree borrow. Synchronize its
    // responsive stop count once that borrow has returned to the browser.
    let projection = p.clone();
    let initial = Closure::once_into_js(move || {
        if projection.root.is_connected() {
            projection.change(ViewEvent::Resize);
        }
    });
    window.request_animation_frame(initial.unchecked_ref())?;
    for &control in &input.controls {
        let element = find(control)?;
        let projection = p.clone();
        let listener = Closure::<dyn FnMut(Event)>::new(move |_| {
            projection.change(ViewEvent::Activate(control));
        });
        listen_for_element(root, &element, "click", false, listener)?;
        let projection = p.clone();
        let key = Closure::<dyn FnMut(KeyboardEvent)>::new(move |event: KeyboardEvent| {
            if event.ctrl_key()
                || event.alt_key()
                || event.meta_key()
                || event.target() != event.current_target()
            {
                return;
            }
            if projection.change(ViewEvent::Key(control, &event.key())) {
                event.prevent_default();
            }
        });
        listen_for_element(root, &element, "keydown", false, key)?;
    }
    if let Some(surface) = input.swipe_surface {
        let track = find(surface)?;
        // A clipped view is still selectable unless it owns a swipe gesture.
        let style = super::table_element_style(&track)?;
        style.set_property("user-select", "none")?;
        let vertical = tree
            .get(surface)
            .is_some_and(|node| node.resolved.flex_column);
        style.set_property("touch-action", if vertical { "pan-x" } else { "pan-y" })?;
        for kind in ["pointerdown", "pointerup", "pointercancel"] {
            let projection = p.clone();
            let pointer = Closure::<dyn FnMut(PointerEvent)>::new(move |event: PointerEvent| {
                if !event.is_primary() {
                    return;
                }
                if kind == "pointerdown" {
                    projection.start.set(Some((
                        event.pointer_id(),
                        event.client_x(),
                        event.client_y(),
                    )));
                    return;
                }
                let Some((id, x, y)) = projection.start.take() else {
                    return;
                };
                if kind != "pointercancel" && event.pointer_id() == id {
                    projection.change(ViewEvent::Swipe {
                        dx: (event.client_x() - x) as f32,
                        dy: (event.client_y() - y) as f32,
                    });
                }
            });
            listen_for_element(root, &track, kind, false, pointer)?;
        }
    }
    let projection = p.clone();
    let resize = Closure::<dyn FnMut(Event)>::new(move |_| {
        projection.change(ViewEvent::Resize);
    });
    listen_for_element(root, &window, "resize", false, resize)?;
    if let Some(delay) = input.interval {
        let timer = Closure::<dyn FnMut()>::new(move || {
            if p.root.is_connected() && !p.root.matches(":hover, :focus-within").unwrap_or(false) {
                p.change(ViewEvent::Tick);
            }
        });
        let handle = window.set_interval_with_callback_and_timeout_and_arguments_0(
            timer.as_ref().unchecked_ref(),
            delay.as_millis() as i32,
        )?;
        keep_listener(timer);
        on_row_dispose(move || window.clear_interval_with_handle(handle));
    }
    Ok(())
}
