use mikui_core::components::{Select, SelectOption, Text, View};
use mikui_core::headless::TextVariant;

/// Shared grouped recipe for the browser, terminal and retained catalogue.
pub fn native_select_examples() -> View {
    let fruit = Select::native("Fruit")
        .name("fruit")
        .required(true)
        .placeholder("Choose a fruit")
        .group(
            "Orchard",
            [
                SelectOption::new("apple", "Apple"),
                SelectOption::new("pear", "Pear").disabled(true),
                SelectOption::new("plum", "Plum"),
            ],
        )
        .group(
            "Citrus",
            [
                SelectOption::new("lemon", "Lemon"),
                SelectOption::new("orange", "Orange"),
            ],
        );
    #[cfg(all(feature = "web", target_arch = "wasm32"))]
    let fruit =
        fruit.on_value_change(|value| web_sys::console::log_1(&format!("Fruit: {value}").into()));

    View::new()
        .class("flex flex-col gap-3")
        .child(Text::new("Fruit").variant(TextVariant::Label))
        .child(fruit)
        .child(Text::new("Delivery").variant(TextVariant::Label))
        .child(
            Select::native("Delivery")
                .small(true)
                .name("delivery")
                .item(SelectOption::new("standard", "Standard"))
                .item(SelectOption::new("express", "Express"))
                .selected(1),
        )
        .child(Text::new("Region").variant(TextVariant::Label))
        .child(
            Select::native("Region")
                .name("region")
                .item(SelectOption::new("eu", "Europe"))
                .disabled(true),
        )
}
