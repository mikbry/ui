//! Shared compositions for the pinned Base UI Popover examples.
use mikui_core::components::{
    overlay::AnchorSide,
    popover::layout::{spaced_triggers, trigger_row, trigger_stack, FormWidth},
    ButtonSize, Field, Popover, PopoverAlign, PopoverContent, TextField, View,
};
use mikui_core::{headless::ButtonVariant, layout::Direction};

use super::{viewer_button::button, viewer_rows::Rows, viewer_rtl::localized};

fn popover(label: &str, size: ButtonSize) -> PopoverContent {
    Popover::with_trigger(button(label, ButtonVariant::Outline, size))
}

fn dimensions(label: &str) -> PopoverContent {
    popover(label, ButtonSize::Default)
        .title("Dimensions")
        .description("Set the dimensions for the layer.")
}

fn editor(id: &str, label: &str, value: &str) -> Field {
    Field::new(label, TextField::new(value).id(id))
}

fn demo() -> PopoverContent {
    dimensions("Open popover")
        .spacious()
        .reset_fields_on_open()
        .fields(
            FormWidth::Wide,
            [
                editor("popover-demo-width", "Width", "100%"),
                editor("popover-demo-max-width", "Max. width", "300px"),
                editor("popover-demo-height", "Height", "25px"),
                editor("popover-demo-max-height", "Max. height", "none"),
            ],
        )
}

fn basic() -> PopoverContent {
    dimensions("Open Popover").align(PopoverAlign::Start)
}

fn alignments() -> View {
    [
        ("Start", PopoverAlign::Start, "Aligned to start"),
        ("Center", PopoverAlign::Center, "Aligned to center"),
        ("End", PopoverAlign::End, "Aligned to end"),
    ]
    .into_iter()
    .fold(spaced_triggers(), |row, (label, align, text)| {
        row.child(
            popover(label, ButtonSize::Sm)
                .align(align)
                .short_message(text),
        )
    })
}

fn form() -> PopoverContent {
    dimensions("Open Popover")
        .align(PopoverAlign::Start)
        .reset_fields_on_open()
        .fields(
            FormWidth::Narrow,
            [
                editor("popover-form-width", "Width", "100%"),
                editor("popover-form-height", "Height", "25px"),
            ],
        )
}

fn rtl() -> View {
    use AnchorSide::{Bottom, InlineEnd, InlineStart, Left, Right, Top};
    localized(|language| {
        let (direction, title, description, physical, logical) = match language {
            "he" => (
                Direction::Rtl,
                "מימדים",
                "הגדר את המימדים לשכבה.",
                ["שמאל", "למעלה", "למטה", "ימין"],
                ["תחילת השורה", "סוף השורה"],
            ),
            "en" => (
                Direction::Ltr,
                "Dimensions",
                "Set the dimensions for the layer.",
                ["Left", "Top", "Bottom", "Right"],
                ["Inline Start", "Inline End"],
            ),
            _ => (
                Direction::Rtl,
                "الأبعاد",
                "تعيين الأبعاد للطبقة.",
                ["يسار", "أعلى", "أسفل", "يمين"],
                ["بداية السطر", "نهاية السطر"],
            ),
        };
        let row = |sides: &[AnchorSide], labels: &[&str]| {
            sides
                .iter()
                .zip(labels)
                .fold(trigger_row(), |row, (&side, label)| {
                    row.child(
                        popover(label, ButtonSize::Default)
                            .side(side)
                            .direction(direction)
                            .title(title)
                            .description(description),
                    )
                })
        };
        trigger_stack()
            .child(row(&[Left, Top, Bottom, Right], &physical))
            .child(row(&[InlineStart, InlineEnd], &logical))
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-popover-rows.json"))
        .sample("demo", demo())
        .sample("basic", basic())
        .sample("alignments", alignments())
        .sample("form", form())
        .sample("rtl", rtl())
        .finish()
}

#[test]
fn all_panels_mount_closed_with_independent_editors() {
    use mikui_core::components::{overlay, Mikui};
    use mikui_runtime::NodeKind;
    let app = Mikui::new().child(examples());
    let tree = app.tree();
    assert_eq!(
        tree.nodes()
            .filter(|n| overlay::anchored(tree, n.id))
            .count(),
        // Twelve popovers and the list of the language picker.
        13
    );
    let ids = tree
        .nodes()
        .filter_map(|n| match &n.kind {
            NodeKind::TextField(f) => f.id.as_deref(),
            _ => None,
        })
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(ids.len(), 6);
    assert!(overlay::navigation_panel(tree).is_none());
}
