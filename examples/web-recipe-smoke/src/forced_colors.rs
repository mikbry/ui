//! #204: real DOM controls, not hand-written approximations of the renderer.
use mikui_core::components::{SegmentedSelect, View};
use wasm_bindgen::JsValue;

pub fn run() -> Result<(), JsValue> {
    mikui_web::Mikui::new()?
        .child(
            View::new().class("author-font").child(
                SegmentedSelect::new()
                    .class("enabled")
                    .option("Map")
                    .option("Inventory")
                    .on_change(|index| record(&format!("enabled:{index};"))),
            ),
        )
        .child(
            View::new().class("hud-font").child(
                SegmentedSelect::new()
                    .class("disabled")
                    .option("HUD map")
                    .option("HUD inventory")
                    .selected(1)
                    .disabled(true)
                    .on_change(|_| record("disabled;")),
            ),
        )
        .run()
}

fn record(event: &str) {
    let document = web_sys::window().unwrap().document().unwrap();
    let log = document.get_element_by_id("events").unwrap();
    log.set_text_content(Some(&(log.text_content().unwrap_or_default() + event)));
}
