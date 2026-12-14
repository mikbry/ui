use mikui_core::components::{Card, Menubar, MenubarMenu, Text, View};
use mikui_core::headless::TextVariant;

/// Shared command bar fixture for the DOM, Console and native showcases.
pub fn menubar_section() -> Card {
    // The native layout starts the strip at the leading edge by default.
    let classes = if cfg!(any(feature = "web", feature = "console")) {
        "flex flex-col items-start gap-4"
    } else {
        "flex flex-col gap-4"
    };
    Card::new().class("p-6").child(
        View::new()
            .class(classes)
            .child(Text::new("Menubar").variant(TextVariant::Heading2))
            .child(document_menubar()),
    )
}

/// The same command groups and action indices in the standalone catalogue.
pub fn document_menubar() -> Menubar {
    Menubar::new("Document commands")
        .menu(
            MenubarMenu::new("File")
                .item("New")
                .item("Open")
                .item_disabled("Save"),
        )
        .menu(MenubarMenu::new("Edit").item("Undo").item("Redo"))
        .menu(MenubarMenu::new("Share").disabled(true).item("Copy link"))
        .menu(MenubarMenu::new("View").item("Zoom in").item("Zoom out"))
        .on_select(|selection| {
            let message = format!("Menu {}, item {}", selection.menu, selection.item);
            #[cfg(all(feature = "web", target_arch = "wasm32"))]
            web_sys::console::log_1(&message.into());
            #[cfg(not(all(feature = "web", target_arch = "wasm32")))]
            println!("{message}");
        })
}
