//! `cargo run --locked -p mikui-console --example retained`
use mikui_console::prelude::*;

fn main() -> std::io::Result<()> {
    Mikui::new()?
        .child(Text::new("Retained console output"))
        .child(Toggle::new().label("Enabled"))
        .child(TextField::new("Edit me"))
        .child(Text::new("This sibling stays unchanged while you edit."))
        .run_retained()
}
