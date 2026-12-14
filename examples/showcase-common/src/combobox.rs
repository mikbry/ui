use mikui_core::components::{Combobox, Text, View};
use mikui_core::headless::TextVariant;

pub(super) fn example() -> View {
    View::new()
        .class("flex flex-col gap-2")
        .child(Text::new("Combobox").variant(TextVariant::Heading3))
        .child(
            Combobox::new("Project framework")
                .placeholder("Search frameworks…")
                .item("Leptos")
                .item_disabled("Dioxus")
                .item("Yew")
                .item("Sycamore"),
        )
}
