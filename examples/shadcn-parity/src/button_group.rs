//! Shared by the grouped showcases and the standalone components catalogue.
use mikui_core::components::{Button, ButtonGroup, ButtonGroupOrientation, View};
use mikui_core::headless::ButtonVariant;

pub fn preview(activate: fn(&'static str)) -> View {
    let action = |name| {
        Button::new(name)
            .class("h-9 px-4")
            .on_press(move || activate(name))
    };
    let outline = |name| action(name).variant(ButtonVariant::Outline);
    View::new()
        .class("flex flex-col gap-4")
        .child(
            ButtonGroup::new()
                .label("History")
                .child(outline("Undo"))
                .child(outline("Redo").disabled(true))
                .child(outline("Reset")),
        )
        .child(
            ButtonGroup::new()
                .label("Zoom")
                .orientation(ButtonGroupOrientation::Vertical)
                .child(outline("Zoom in"))
                .child(outline("Zoom out")),
        )
        .child(
            ButtonGroup::new()
                .label("Delivery")
                .child(action("Send"))
                .separator()
                .child(action("Schedule")),
        )
}
