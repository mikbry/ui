//! Browser smoke fixture using only the public web API and CSS recipe.
use mikui_core::components::{Button, Card, Text, View};
use wasm_bindgen::prelude::*;

mod aspect_ratio;
mod contrast;
mod forced_colors;
mod phone_flow;
#[cfg(all(target_arch = "wasm32", feature = "worker-webgpu"))]
mod worker_canvas;
mod worker_ingress;
mod worker_ingress_model;

mod plain_font;

#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    let document = web_sys::window().unwrap().document().unwrap();
    if document.get_element_by_id("plain-font-proof").is_some() {
        return plain_font::run();
    }
    if document.get_element_by_id("contrast-proof").is_some() {
        return contrast::run();
    }
    if document.get_element_by_id("phone-flow").is_some() {
        return phone_flow::run();
    }
    if document.get_element_by_id("worker-ingress").is_some() {
        // The separate host module owns worker startup and disposal.
        return Ok(());
    }
    if document.get_element_by_id("aspect-ratio-smoke").is_some() {
        return aspect_ratio::run();
    }
    if document.get_element_by_id("forced-colors-smoke").is_some() {
        return forced_colors::run();
    }
    let style = document.create_element("style")?;
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    document.head().unwrap().append_child(&style)?;
    mikui_web::Mikui::new()?
        .child(Card::new().child(Text::new("Default card")))
        .child(
            Card::new()
                .class("consumer-card")
                .child(Text::new("Override card")),
        )
        .child(
            View::new()
                .class("overlap")
                .child(
                    Button::new("Enabled below")
                        .class("under")
                        .on_press(|| record("enabled")),
                )
                .child(
                    Button::new("Disabled above")
                        .class("over")
                        .disabled(true)
                        .on_press(|| record("disabled")),
                ),
        )
        .run()
}

fn record(name: &str) {
    let document = web_sys::window().unwrap().document().unwrap();
    let log = document.get_element_by_id("events").unwrap();
    log.set_text_content(Some(&format!(
        "{}{};",
        log.text_content().unwrap_or_default(),
        name
    )));
}
