use mikui_core::components::{Card, Menubar, MenubarMenu, Text, View};
use mikui_core::headless::TextVariant;

pub(super) fn showcase() -> Card {
    Card::new().class("p-6").child(
        View::new()
            .class(if cfg!(feature = "web") {
                "flex flex-col items-start gap-4"
            } else {
                "flex flex-col gap-4"
            })
            .child(Text::new("Menubar").variant(TextVariant::Heading2))
            .child(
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
                        #[cfg(feature = "console")]
                        println!("Menu {}, item {}", selection.menu, selection.item);
                        #[cfg(feature = "web")]
                        web_sys::console::log_1(
                            &format!("Menu {}, item {}", selection.menu, selection.item).into(),
                        );
                    }),
            ),
    )
}
