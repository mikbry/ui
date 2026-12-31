//! Two text fields and a button in a window, to try typing, an input method
//! and resizing.
//!
//! `cargo run -p mikui --example text_input` opens the default window. On
//! macOS, `MIKUI_APPKIT=winit cargo run -p mikui --example text_input
//! --features macos-winit` runs it on winit instead.

use mikui::prelude::*;

fn main() -> Result<(), MikuiError> {
    Application::new()?
        .window(
            Window::new().title("Text input").child(
                View::new()
                    .class("flex-1 items-center justify-center gap-4")
                    .child(Text::new("Type here").class("text-xl font-bold"))
                    .child(TextField::new("").on_change(|text| println!("First: {text}")))
                    .child(TextField::new("").on_change(|text| println!("Second: {text}")))
                    .child(
                        Button::new("Press me")
                            .variant(ButtonVariant::Primary)
                            .on_press(|| println!("Button pressed!")),
                    ),
            ),
        )
        .run()
}
