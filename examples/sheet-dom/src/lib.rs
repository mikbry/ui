//! Public Sheet-only DOM fixture. Ordinary DOM content; no canvas/walker.
use mikui_core::{headless::Sheet, overlay::Side};
use mikui_web::sheet::WebSheet;
use std::cell::RefCell;
use wasm_bindgen::{prelude::*, JsCast};
thread_local! { static OWNERS: RefCell<Vec<WebSheet>> = const { RefCell::new(Vec::new()) }; }
thread_local! { static RESIZE: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) }; }

fn responsive_extent(document: &web_sys::Document) -> f32 {
    let width = document.document_element().unwrap().client_width() as f32;
    // Pinned horizontal Sheet: w-3/4, sm:max-w-sm (640px / 384px).
    // Use the layout viewport so a host scrollbar never pushes the panel out.
    let extent = width * 0.75;
    if web_sys::window()
        .unwrap()
        .inner_width()
        .unwrap()
        .as_f64()
        .unwrap()
        >= 640.0
    {
        extent.min(384.0)
    } else {
        extent
    }
}

#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    let document = web_sys::window().unwrap().document().unwrap();
    let responsive = web_sys::window()
        .unwrap()
        .location()
        .search()?
        .trim_start_matches('?')
        .split('&')
        .any(|part| part == "presentation=responsive");
    let mut owners = Vec::new();
    for (id, side, extent, trigger_id) in [
        ("right", Side::Right, 320.0, Some("open-right")),
        ("left", Side::Left, 320.0, Some("open-left")),
        ("top", Side::Top, 280.0, Some("open-top")),
        ("bottom", Side::Bottom, 280.0, Some("open-bottom")),
        ("disabled", Side::Right, 320.0, Some("open-disabled")),
        ("absent", Side::Right, 320.0, None),
    ] {
        let content = document.create_element("div")?;
        let heading = document.create_element("h2")?;
        heading.set_text_content(Some(&format!("{id} settings")));
        content.append_child(&heading)?;
        let label = document.create_element("label")?;
        label.set_text_content(Some("Name "));
        let input = document.create_element("input")?;
        input.set_attribute("value", "Ada")?;
        input.set_id(&format!("{id}-input"));
        label.append_child(&input)?;
        content.append_child(&label)?;
        let action = document.create_element("button")?;
        action.set_text_content(Some("Keep editing"));
        action.set_id(&format!("{id}-action"));
        content.append_child(&action)?;
        let disabled = document.create_element("button")?;
        disabled.set_attribute("disabled", "")?;
        disabled.set_text_content(Some("Unavailable"));
        content.append_child(&disabled)?;
        // Force overflow to verify the panel scrolls within the viewport.
        let tall = document.create_element("p")?;
        tall.set_attribute("style", "height:1000px")?;
        tall.set_text_content(Some("Scrollable Sheet content"));
        content.append_child(&tall)?;
        let trigger = trigger_id
            .map(|id| document.get_element_by_id(id).unwrap().dyn_into())
            .transpose()?;
        let owner = WebSheet::new(
            &document,
            &format!("{id} settings"),
            Sheet::new().side(side).extent(extent),
            content,
            trigger,
        )?;
        owner.element().set_attribute("data-side", id)?;
        if responsive && matches!(id, "right" | "left") {
            owner.set_extent(responsive_extent(&document))?;
            let dialog = owner.element();
            dialog.class_list().add_1("sheet-responsive")?;
            let close = dialog.query_selector("[data-sheet-close]")?.unwrap();
            // Retain the owned native button, listener, name and DOM order.
            close.set_inner_html(r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg><span class="sheet-close-label">Close</span>"#);
        }
        owners.push(owner);
    }
    OWNERS.with(|o| *o.borrow_mut() = owners);
    if responsive {
        let resize = Closure::wrap(Box::new(move || {
            let extent = responsive_extent(&document);
            OWNERS.with(|o| {
                for owner in o.borrow().iter().take(2) {
                    if let Err(error) = owner.set_extent(extent) {
                        web_sys::console::error_1(&error);
                    }
                }
            });
        }) as Box<dyn FnMut()>);
        web_sys::window()
            .unwrap()
            .add_event_listener_with_callback("resize", resize.as_ref().unchecked_ref())?;
        RESIZE.with(|r| *r.borrow_mut() = Some(resize));
    }
    Ok(())
}
#[wasm_bindgen]
pub fn open(index: usize) -> Result<(), JsValue> {
    OWNERS.with(|o| o.borrow()[index].open())
}
#[wasm_bindgen]
pub fn close(index: usize) {
    OWNERS.with(|o| o.borrow()[index].close());
}
#[wasm_bindgen]
pub fn is_open(index: usize) -> bool {
    OWNERS.with(|o| o.borrow()[index].is_open())
}
#[wasm_bindgen]
pub fn disable(index: usize, disabled: bool) {
    OWNERS.with(|o| o.borrow()[index].set_trigger_disabled(disabled));
}
#[wasm_bindgen]
pub fn unmount() {
    RESIZE.with(|r| {
        if let Some(resize) = r.borrow_mut().take() {
            let _ = web_sys::window()
                .unwrap()
                .remove_event_listener_with_callback("resize", resize.as_ref().unchecked_ref());
        }
    });
    OWNERS.with(|o| o.borrow_mut().clear());
}
