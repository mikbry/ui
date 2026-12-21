use mikui_core::components::carousel::{navigate, Navigation};
use mikui_runtime::{AppTree, Direction, NodeId};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Element, Event, KeyboardEvent, PointerEvent};

use super::windowed::{keep_listener, listen_for_element, on_row_dispose};

struct Projection {
    owner: Rc<RefCell<AppTree>>,
    id: NodeId,
    root: Element,
    track: Element,
    back: Element,
    next: Element,
    start: Cell<Option<(i32, i32, i32)>>,
}

impl Projection {
    fn sync(&self, tree: &AppTree) -> Result<(), JsValue> {
        let Some(options) = tree.carousel(self.id) else {
            return Ok(());
        };
        let viewport = crate::utils::window()
            .inner_width()?
            .as_f64()
            .unwrap_or_default() as f32;
        let items = self.track.children();
        let count = items.length() as usize;
        let visible = options.visible_count(viewport, count);
        let first = options.first(viewport, count);
        let width = options.track_width(viewport, f32::MAX);
        let axis = if options.vertical {
            "vertical"
        } else {
            "horizontal"
        };
        self.root.set_attribute("data-orientation", axis)?;
        self.root
            .set_attribute("data-selected", &first.to_string())?;
        let style = self.root.unchecked_ref::<web_sys::HtmlElement>().style();
        style.set_property("--carousel-width", &format!("{width}px"))?;
        style.set_property("--carousel-gap", &format!("{}px", options.gap))?;
        style.set_property("--carousel-inset", &format!("{}px", options.inset))?;
        for index in 0..count {
            let item = items.item(index as u32).unwrap();
            item.set_attribute("role", "group")?;
            item.set_attribute("aria-roledescription", "slide")?;
            item.set_attribute("aria-label", &format!("{} of {count}", index + 1))?;
            super::set_hidden_display(&item, !(first..first + visible).contains(&index))?;
        }
        let last = count.saturating_sub(visible);
        for (button, boundary) in [(&self.back, first == 0), (&self.next, first == last)] {
            if last == 0 || (!options.looping && boundary) {
                button.set_attribute("disabled", "")?;
            } else {
                button.remove_attribute("disabled")?;
            }
        }
        if options.counter {
            if let Some(output) = self.next.next_element_sibling() {
                output.set_attribute("aria-live", "polite")?;
                output.set_text_content(Some(&format!(
                    "Slide {} of {}",
                    first + usize::from(count > 0),
                    last + usize::from(count > 0)
                )));
            }
        }
        Ok(())
    }

    fn change(&self, action: Navigation<'_>) -> bool {
        let width = crate::utils::window()
            .inner_width()
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or_default();
        let changed = navigate(&mut self.owner.borrow_mut(), self.id, action, width as f32);
        if changed {
            if let Err(err) = self.sync(&self.owner.borrow()) {
                web_sys::console::error_1(&err);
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
    let Some(state) = tree.carousel(id) else {
        return Ok(());
    };
    let children = root.children();
    let get = |i| {
        children
            .item(i)
            .ok_or_else(|| JsValue::from_str("Carousel child missing"))
    };
    let p = Rc::new(Projection {
        root: root.clone(),
        owner: owner.clone(),
        id,
        start: Cell::new(None),
        back: get(0)?,
        track: get(1)?,
        next: get(2)?,
    });
    root.set_attribute("role", "region")?;
    root.set_attribute("aria-roledescription", "carousel")?;
    root.set_attribute("aria-label", &state.label)?;
    root.set_attribute("data-slot", "carousel")?;
    p.back.set_attribute("data-slot", "carousel-previous")?;
    p.next.set_attribute("data-slot", "carousel-next")?;
    p.track.set_attribute("data-slot", "carousel-content")?;
    p.sync(tree)?;
    let window = crate::utils::window();
    for (element, action) in [(&p.back, Navigation::Previous), (&p.next, Navigation::Next)] {
        let projection = p.clone();
        let listener = Closure::<dyn FnMut(Event)>::new(move |_| {
            projection.change(action);
        });
        listen_for_element(root, element, "click", false, listener)?;
    }
    let projection = p.clone();
    let key = Closure::<dyn FnMut(KeyboardEvent)>::new(move |event: KeyboardEvent| {
        if event.ctrl_key() || event.alt_key() || event.meta_key() {
            return;
        }
        if event
            .target()
            .is_some_and(|t| t == *projection.next.as_ref() || t == *projection.back.as_ref())
            && projection.change(Navigation::Key(&event.key()))
        {
            event.prevent_default();
        }
    });
    listen_for_element(root, root, "keydown", false, key)?;
    for kind in ["pointerdown", "pointerup", "pointercancel"] {
        let projection = p.clone();
        let vertical = state.vertical;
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
            if kind == "pointercancel" || event.pointer_id() != id {
                return;
            }
            let delta = if vertical {
                event.client_y() - y
            } else if projection.owner.borrow().direction(projection.id) == Direction::Rtl {
                x - event.client_x()
            } else {
                event.client_x() - x
            };
            if delta.abs() >= 24 {
                projection.change(if delta < 0 {
                    Navigation::Next
                } else {
                    Navigation::Previous
                });
            }
        });
        listen_for_element(root, &p.track, kind, false, pointer)?;
    }
    let projection = p.clone();
    let resize = Closure::<dyn FnMut(Event)>::new(move |_| {
        projection.change(Navigation::Resize);
    });
    listen_for_element(root, &window, "resize", false, resize)?;
    if let Some(delay) = state.autoplay_ms {
        let timer = Closure::<dyn FnMut()>::new(move || {
            if p.root.is_connected() && !p.root.matches(":hover, :focus-within").unwrap_or(false) {
                p.change(Navigation::Autoplay);
            }
        });
        let handle = window.set_interval_with_callback_and_timeout_and_arguments_0(
            timer.as_ref().unchecked_ref(),
            delay as i32,
        )?;
        keep_listener(timer);
        on_row_dispose(move || window.clear_interval_with_handle(handle));
    }
    Ok(())
}
