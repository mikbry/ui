use showcase_common::item::{items, READY};
use wasm_bindgen::JsValue;

pub(super) fn mount() -> Result<(), JsValue> {
    let Some(status) = mikui_web::document().get_element_by_id("item-status") else {
        return Ok(());
    };
    status.set_text_content(Some(READY));
    mikui_web::Mikui::new_in("item-example")?
        .child(items(move |message| {
            status.set_text_content(Some(&message))
        }))
        .run()
}
