//! Shared Empty examples for the grouped showcases and native catalogue.

use mikui_core::components::{Button, Empty, Icon, IconLabel, Text, View};
use mikui_core::headless::{ButtonVariant, TextVariant};

/// An at sign drawn as two circles, stroked with the text colour.
const AT_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="4"/><circle cx="12" cy="12" r="9"/></svg>"#;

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
                .icon(Icon::from_document(
                    mikui_svg::icon_document(AT_SVG).unwrap(),
                    IconLabel::Decorative,
                ))
                .description("Mentions will appear here.")
                .class("bg-card border"),
        )
        .child(
            Empty::new("No projects")
                .description("Create or import a project.")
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
