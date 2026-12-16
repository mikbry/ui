//! Shared by the grouped native catalogue and both showcase hosts.
use mikui_core::components::{Button, InputGroup, InputGroupAlign::*, TextField, Textarea, View};
use mikui_core::headless::ButtonVariant;

pub fn input_groups(on_action: impl Fn(&'static str) + Clone + 'static) -> View {
    let action = |name| {
        let on_action = on_action.clone();
        Button::new(name)
            .variant(ButtonVariant::Ghost)
            .on_press(move || on_action(name))
    };
    View::new()
        .class("flex flex-col gap-4")
        .child(
            InputGroup::new(
                TextField::new("")
                    .id("project-name")
                    .placeholder("Project name"),
            )
            .addon(InlineStart, "https://")
            .addon(InlineEnd, ".dev")
            .action(InlineEnd, action("Check")),
        )
        .child(
            InputGroup::textarea(Textarea::new("").placeholder("Message").rows(3))
                .addon(BlockStart, "Draft")
                .addon(BlockEnd, "Plain text")
                .action(BlockEnd, action("Send")),
        )
        .child(
            InputGroup::new(TextField::new("archive").placeholder("Archived project"))
                .addon(InlineStart, "@")
                .action(InlineEnd, action("Edit"))
                .disabled(true),
        )
        .child(
            // An explicit height stays explicit: the recipe's intrinsic
            // minimum applies only to textareas without one.
            InputGroup::textarea(Textarea::new("").placeholder("Short").class("h-8"))
                .action(InlineEnd, action("Go")),
        )
}
