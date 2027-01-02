//! The eight Spinner examples, composed from the shared `Spinner` and the
//! Item, Button, Badge, InputGroup and Empty components that hold it.
use mikui_core::components::{Item, ItemVariant, Spinner, Text, View};

use super::{viewer_rows::Rows, viewer_rtl::localized};

mod badge;
mod button;
mod custom;
mod demo;
mod empty;
mod input_group;
mod size;

use badge::badge;
use button::button;
use custom::custom;
use demo::demo;
use empty::empty;
use input_group::input_group;
use size::size;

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

fn rtl() -> View {
    localized(|language| match language {
        "en" => payment("Processing payment...", "$100.00"),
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
