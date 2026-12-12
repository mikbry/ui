//! Isolated #583 case; does not use or edit the #687 parity fixture.
use mikui_core::components::{AspectRatio, Button, Text, View};
use wasm_bindgen::JsValue;

pub fn run() -> Result<(), JsValue> {
    let mut app = mikui_web::Mikui::new()?;
    for (width, height) in [(16, 9), (1, 1), (9, 16)] {
        app = app.child(
            View::new().class("max-w-80").child(
                AspectRatio::new()
                    .ratio(width, height)
                    .class("bg-card")
                    .child(Text::new(format!("{width}:{height}")))
                    .child(Button::new("Play").on_press(|| {
                        let doc = web_sys::window().unwrap().document().unwrap();
                        doc.get_element_by_id("events")
                            .unwrap()
                            .set_text_content(Some("played"));
                    })),
            ),
        );
    }
    app.run()
}
