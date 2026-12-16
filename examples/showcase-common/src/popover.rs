use mikui_core::components::{Card, Checkbox, Label, Popover, Text, TextField, View};
use mikui_core::headless::TextVariant;

pub fn dimensions_popover() -> Popover {
    Popover::new("Open popover", "Dimensions")
        .child(Text::new("Set the dimensions for the layer."))
        .child(Label::new("Width").for_id("layer-width"))
        .child(TextField::new("100%").id("layer-width"))
        .child(Label::new("Keep proportions").for_id("layer-lock"))
        .child(Checkbox::new().id("layer-lock"))
        .child(
            Popover::new("More options", "Height").child(
                TextField::new("auto")
                    .id("layer-height")
                    .placeholder("Height"),
            ),
        )
}

pub fn popover_section() -> Card {
    Card::new().class("p-6").child(
        View::new()
            .class(if cfg!(feature = "web") {
                "flex flex-col items-start gap-4"
            } else {
                "flex flex-col gap-4"
            })
            .child(Text::new("Popover").variant(TextVariant::Heading2))
            .child(dimensions_popover()),
    )
}
