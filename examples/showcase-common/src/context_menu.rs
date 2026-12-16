use mikui_core::components::{Card, ContextMenu, Text, View};
use mikui_core::headless::TextVariant;

pub fn recipe() -> View {
    View::new()
        .class("flex flex-col gap-2")
        .child(
            ContextMenu::new("Document")
                .item_disabled("Cut")
                .item("Copy")
                .item_disabled("Paste")
                .item("Duplicate")
                .on_select(|index| {
                    let message = format!("Context command {index}");
                    #[cfg(all(feature = "web", target_arch = "wasm32"))]
                    web_sys::console::log_1(&message.into());
                    #[cfg(not(all(feature = "web", target_arch = "wasm32")))]
                    println!("{message}");
                }),
        )
        .child(Text::new("Right-click or Shift+F10").variant(TextVariant::Caption))
}

pub fn section() -> Card {
    Card::new()
        .class("p-6")
        .child(Text::new("Context Menu").variant(TextVariant::Heading2))
        .child(recipe())
}
