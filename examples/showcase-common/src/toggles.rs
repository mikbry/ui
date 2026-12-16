//! Shared Actions previews. Short legends fit beside the native sidebar.
use mikui_core::components::{Text, Toggle, ToggleGroup, ToggleGroupItem, View};

pub fn toggle() -> View {
    View::new()
        .class("flex flex-col gap-3")
        .child(Toggle::new().label("Bold").pressed(false))
        .child(Toggle::new().label("Italic").pressed(true).disabled(true))
}

pub fn group() -> View {
    View::new()
        .class("flex flex-col gap-3")
        .child(Text::new("Single"))
        .child(
            ToggleGroup::single("Alignment")
                .item(
                    ToggleGroupItem::new("L")
                        .aria_label("Align left")
                        .pressed(true),
                )
                .item(
                    ToggleGroupItem::new("C")
                        .aria_label("Align center")
                        .disabled(true),
                )
                .item(ToggleGroupItem::new("R").aria_label("Align right")),
        )
        .child(Text::new("Multiple"))
        .child(
            ToggleGroup::multiple("Formatting")
                .item(ToggleGroupItem::new("B").aria_label("Bold").pressed(true))
                .item(ToggleGroupItem::new("I").aria_label("Italic"))
                .item(ToggleGroupItem::new("U").aria_label("Underline")),
        )
}
