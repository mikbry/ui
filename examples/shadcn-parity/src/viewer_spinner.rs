//! The eight Spinner examples, composed from the shared `Spinner` and the
//! Item, Button, Badge, InputGroup and Empty components that hold it.
use mikui_core::components::{
    Badge, Button, ButtonIconPosition, ButtonSize, Empty, InputGroup, InputGroupAlign, Item,
    ItemVariant, Spinner, Text, TextField, Textarea, View,
};
use mikui_core::{components::BadgeVariant, headless::ButtonVariant};

use super::{viewer_icons::document, viewer_rows::Rows, viewer_rtl::localized};

const ARROW_UP: &str = r#"<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>"#;

fn payment(title: &str, amount: &str) -> View {
    View::new()
        .class("flex w-full max-w-xs flex-col gap-4")
        .child(
            Item::new(title)
                .variant(ItemVariant::Muted)
                .media_component(Spinner::new())
                .action_content(Text::new(amount).class("text-sm")),
        )
}

fn demo() -> View {
    payment("Processing payment...", "$100.00")
}

/// `Spinner` cannot replace its glyph, so this is the standard one.
fn custom() -> View {
    View::new()
        .class("flex items-center gap-4")
        .child(Spinner::new())
}

fn size() -> View {
    ["size-3", "size-4", "size-6", "size-8"]
        .into_iter()
        .fold(View::new().class("flex items-center gap-6"), |row, size| {
            row.child(Spinner::new().class(size))
        })
}

fn button() -> View {
    [
        ("Loading...", ButtonVariant::Primary),
        ("Please wait", ButtonVariant::Outline),
        ("Processing", ButtonVariant::Secondary),
    ]
    .into_iter()
    .fold(
        View::new().class("flex flex-col items-center gap-4"),
        |column, (label, variant)| {
            column.child(
                Button::new(label)
                    .variant(variant)
                    .size(ButtonSize::Sm)
                    .loading(ButtonIconPosition::Start)
                    .disabled(true),
            )
        },
    )
}

fn badge() -> View {
    [
        ("Syncing", BadgeVariant::Default),
        ("Updating", BadgeVariant::Secondary),
        ("Processing", BadgeVariant::Outline),
    ]
    .into_iter()
    .fold(
        View::new().class("flex items-center gap-4"),
        |row, (label, variant)| {
            row.child(
                Badge::new(label)
                    .variant(variant)
                    .nova()
                    .spinner(ButtonIconPosition::Start),
            )
        },
    )
}

fn input_group() -> View {
    let send = Button::new("")
        .accessible_name("Send")
        .variant(ButtonVariant::Primary)
        .size(ButtonSize::IconXs)
        .icon(ButtonIconPosition::Start, document(ARROW_UP))
        .on_press(|| {});
    View::new()
        .class("flex w-full max-w-md flex-col gap-4")
        .child(
            InputGroup::new(
                TextField::new("")
                    .placeholder("Send a message...")
                    .accessible_name("Message")
                    .disabled(true),
            )
            .addon_content(InputGroupAlign::InlineEnd, Spinner::new()),
        )
        .child(
            InputGroup::textarea(
                Textarea::new("")
                    .placeholder("Send a message...")
                    .accessible_name("Long message")
                    .disabled(true),
            )
            .addon_content(InputGroupAlign::BlockEnd, Spinner::new())
            .addon(InputGroupAlign::BlockEnd, "Validating...")
            .addon_end_action(InputGroupAlign::BlockEnd, send),
        )
}

fn empty() -> Empty {
    Empty::new("Processing your request")
        .media(Spinner::new())
        .description("Please wait while we process your request. Do not refresh the page.")
        .action(
            Button::new("Cancel")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm)
                .on_press(|| {}),
        )
        .class("w-full")
}

fn rtl() -> View {
    localized(|language| match language {
        "en" => demo(),
        "he" => payment("מעבד תשלום...", "$100.00"),
        _ => payment("جاري معالجة الدفع...", "١٠٠.٠٠ دولار"),
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-spinner-rows.json"))
        .sample("demo", demo())
        .sample("custom", custom())
        .sample("size", size())
        .sample("button", button())
        .sample("badge", badge())
        .sample("input-group", input_group())
        .sample("empty", empty())
        .sample("rtl", rtl())
        .finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn the_examples_mount_shared_spinners() {
        let app = Mikui::new().child(examples());
        let spinners = app
            .tree()
            .nodes()
            .filter(|node| {
                matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == Spinner::TYPE_NAME)
            })
            .count();
        // One in each plain row, four sizes and two input groups; Buttons and
        // Badges own theirs.
        assert!(spinners >= 10, "{spinners}");
    }
}
