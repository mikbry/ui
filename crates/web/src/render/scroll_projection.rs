//! Measure scroll containers after mount, resize, native input and external commands.
use super::{
    live_view::{descendant, Output},
    windowed, ResizeObserverCallback,
};
use mikui_core::components::scroll_projection::{ScrollProjection, ScrollSample};
use mikui_runtime::{AppTree, NodeId};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Element, Event};

// offsetHeight rounds fractional CSS pixels. Over a long transcript that
// rounding error would scale with the distance to the requested row.
fn border_box_height(area: &Element) -> Option<f64> {
    let style = area
        .owner_document()?
        .default_view()?
        .get_computed_style(area)
        .ok()??;
    let px = |name: &str| {
        style
            .get_property_value(name)
            .ok()?
            .strip_suffix("px")?
            .parse::<f64>()
            .ok()
    };
    let mut height = px("height")?;
    if style.get_property_value("box-sizing").ok()? != "border-box" {
        for edge in [
            "padding-top",
            "padding-bottom",
            "border-top-width",
            "border-bottom-width",
        ] {
            height += px(edge)?;
        }
    }
    (height > 0.).then_some(height)
}

pub(super) fn wire(
    root: &Element,
    tree: &AppTree,
    owner: &Rc<RefCell<AppTree>>,
    id: NodeId,
) -> Result<(), JsValue> {
    let Some(binding) = tree.binding::<ScrollProjection>(id).cloned() else {
        return Ok(());
    };
    let missing = || JsValue::from_str("Missing scroll projection element");
    let resolve = |&target| descendant(tree, id, root, target).ok_or_else(missing);
    let area = super::scroll_area::children_holder(&resolve(&binding.viewport)?);
    let content = resolve(&binding.content)?;
    let items = binding
        .items
        .iter()
        .map(resolve)
        .collect::<Result<Vec<_>, _>>()?;
    let outputs = binding
        .outputs
        .iter()
        .map(|&target| Output::mount(tree, owner, id, root, target).ok_or_else(missing))
        .collect::<Result<Vec<_>, _>>()?;
    let wake = binding.wake.clone();
    let owner = Rc::downgrade(owner);
    let sync: Rc<dyn Fn()> = Rc::new({
        let area = area.clone();
        move || {
            let Some(owner) = owner.upgrade() else { return };
            if !area.is_connected() {
                return;
            }
            let offset = area.scroll_top() as f32;
            // Client rects include ancestor transforms. Scroll metrics stay
            // in local CSS pixels, so undo the vertical scale before combining them.
            let frame = area.get_bounding_client_rect();
            let Some(height) = border_box_height(&area) else {
                return;
            };
            if frame.height() <= 0. {
                return;
            }
            let scale = frame.height() / height;
            let top = frame.top() + f64::from(area.client_top()) * scale;
            let sample = ScrollSample {
                offset,
                viewport: area.client_height() as f32,
                width: area.client_width() as f32,
                extent: area.scroll_height() as f32,
                bounds: items
                    .iter()
                    .map(|item| {
                        let rect = item.get_bounding_client_rect();
                        (
                            ((rect.top() - top) / scale) as f32 + offset,
                            (rect.height() / scale) as f32,
                        )
                    })
                    .collect(),
            };
            let mut tree = owner.borrow_mut();
            let result = binding.observe(&mut tree, sample);
            if result.changed {
                for output in &outputs {
                    if let Err(error) = output.sync(&tree) {
                        web_sys::console::error_1(&error);
                    }
                }
            }
            if let Some(target) = result.target {
                area.set_scroll_top(target.round() as i32);
            }
        }
    });
    let notify: Rc<dyn Fn()> = Rc::new({
        let sync = Rc::downgrade(&sync);
        move || {
            let sync = sync.clone();
            wasm_bindgen_futures::spawn_local(async move {
                if let Some(sync) = sync.upgrade() {
                    sync();
                }
            });
        }
    });
    wake.subscribe(&notify);
    let scroll = Closure::<dyn FnMut(Event)>::new({
        let sync = sync.clone();
        move |_| sync()
    });
    windowed::listen_for_element(root, &area, "scroll", false, scroll)?;
    let resize: ResizeObserverCallback = Closure::new(move |_, _| sync());
    let observer = web_sys::ResizeObserver::new(resize.as_ref().unchecked_ref())?;
    observer.observe(&area);
    observer.observe(&content);
    windowed::on_row_dispose(move || {
        observer.disconnect();
        drop((notify, resize));
    });
    Ok(())
}
