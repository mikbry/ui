//! Public Sheet-only DOM fixture. Ordinary DOM content; no canvas/walker.
use mikui_core::{headless::Sheet, overlay::Side};
use mikui_web::sheet::WebSheet;
use std::cell::RefCell;
use wasm_bindgen::{prelude::*, JsCast};
thread_local! { static OWNERS: RefCell<Vec<WebSheet>> = const { RefCell::new(Vec::new()) }; }

#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    let document = web_sys::window().unwrap().document().unwrap();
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
        owners.push(owner);
    }
    OWNERS.with(|o| *o.borrow_mut() = owners);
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
    OWNERS.with(|o| o.borrow_mut().clear());
}
