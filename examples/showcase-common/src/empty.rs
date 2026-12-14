//! Shared Empty examples for the grouped showcases and native catalogue.

use mikui_core::components::{Button, Empty, Text, View};
use mikui_core::headless::{ButtonVariant, TextVariant};

pub fn section() -> View {
    View::new()
        .class("flex flex-col gap-4 py-6")
        .child(
            Text::new("Empty")
                .variant(TextVariant::Heading2)
                .class("text-2xl font-semibold"),
        )
        .child(previews())
}

pub fn previews() -> View {
    View::new()
        .class("flex flex-col gap-4")
        .child(
            Empty::new("No results")
                .description("Try a different search.")
                .class("bg-card border"),
        )
        .child(
            Empty::new("No mentions")
                .icon("@")
                .description("Mentions will appear here.")
                .class("bg-card border"),
        )
        .child(
            Empty::new("No projects")
                .description("Start a project or import one.")
                .content(Text::new("Personal workspace").class("text-sm font-medium"))
                .action(
                    Button::new("New project")
                        .class("px-4 py-2")
                        .on_press(|| report("New project")),
                )
                .action(
                    Button::new("Import")
                        .class("px-4 py-2")
                        .variant(ButtonVariant::Outline)
                        .on_press(|| report("Import")),
                )
                .class("bg-card border"),
        )
}

fn report(action: &str) {
    #[cfg(feature = "web")]
    web_sys::console::log_1(&format!("Empty: {action}").into());
    #[cfg(not(feature = "web"))]
    println!("Empty: {action}");
}
