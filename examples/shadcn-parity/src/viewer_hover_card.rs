//! Shared compositions for the pinned Base UI Hover Card examples.

use std::time::Duration;

use mikui_core::components::{hover_card::HoverCardSide, ButtonSize, HoverCard, View};
use mikui_core::{headless::ButtonVariant, layout::Direction};

use super::{viewer_button::button, viewer_rows::Rows, viewer_rtl::localized};

fn hover_card(label: &str, variant: ButtonVariant, delay_ms: u64) -> HoverCard {
    HoverCard::with_trigger(button(label, variant, ButtonSize::Default))
        .open_delay(Duration::from_millis(delay_ms))
        .close_delay(Duration::from_millis(100))
}

fn profile() -> HoverCard {
    hover_card("Hover Here", ButtonVariant::Link, 10)
        .title("@nextjs")
        .content("The React Framework – created and maintained by @vercel.")
        .detail("Joined December 2021")
}

fn demo() -> HoverCard {
    profile()
}

fn basic() -> HoverCard {
    profile()
}

const SIDES: [HoverCardSide; 4] = [
    HoverCardSide::Left,
    HoverCardSide::Top,
    HoverCardSide::Bottom,
    HoverCardSide::Right,
];
const LOGICAL_SIDES: [HoverCardSide; 2] = [HoverCardSide::InlineStart, HoverCardSide::InlineEnd];

fn sides() -> View {
    SIDES
        .into_iter()
        .zip(["Left", "Top", "Bottom", "Right"])
        .fold(trigger_row(), |row, (side, label)| {
            row.child(
                hover_card(label, ButtonVariant::Outline, 100)
                    .side(side)
                    .heading("Hover Card")
                    .content(format!(
                        "This hover card appears on the {} side of the trigger.",
                        label.to_ascii_lowercase()
                    )),
            )
        })
}

struct ProductCopy {
    name: &'static str,
    price: &'static str,
    physical: [&'static str; 4],
    logical: [&'static str; 2],
    direction: Direction,
}

const ENGLISH: ProductCopy = ProductCopy {
    name: "Wireless Headphones",
    price: "$99.99",
    physical: ["Left", "Top", "Bottom", "Right"],
    logical: ["Inline Start", "Inline End"],
    direction: Direction::Ltr,
};
const ARABIC: ProductCopy = ProductCopy {
    name: "سماعات لاسلكية",
    price: "٩٩.٩٩ $",
    physical: ["يسار", "أعلى", "أسفل", "يمين"],
    logical: ["بداية السطر", "نهاية السطر"],
    direction: Direction::Rtl,
};
const HEBREW: ProductCopy = ProductCopy {
    name: "אוזניות אלחוטיות",
    price: "99.99 $",
    physical: ["שמאל", "למעלה", "למטה", "ימין"],
    logical: ["תחילת השורה", "סוף השורה"],
    direction: Direction::Rtl,
};

fn trigger_row() -> View {
    View::new()
        .direction(Direction::Ltr)
        .class("flex flex-wrap justify-center gap-2")
}

fn product_sides<const N: usize>(
    copy: &ProductCopy,
    sides: [HoverCardSide; N],
    labels: [&str; N],
) -> View {
    sides
        .into_iter()
        .zip(labels)
        .fold(trigger_row(), |row, (side, label)| {
            row.child(
                hover_card(label, ButtonVariant::Outline, 10)
                    .direction(copy.direction)
                    .side(side)
                    .title(copy.name)
                    .muted_content(copy.price),
            )
        })
}

fn rtl() -> View {
    localized(|language| {
        let copy = match language {
            "he" => &HEBREW,
            "en" => &ENGLISH,
            _ => &ARABIC,
        };
        View::new()
            .class("flex flex-col items-center gap-4")
            .child(product_sides(copy, SIDES, copy.physical))
            .child(product_sides(copy, LOGICAL_SIDES, copy.logical))
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-hover-card-rows.json"))
        .sample("demo", demo())
        .sample("basic", basic())
        .sample("sides", sides())
        .sample("rtl", rtl())
        .finish()
}

#[test]
fn shared_examples_mount_all_preview_triggers_closed() {
    use mikui_core::components::{overlay, Mikui};

    let app = Mikui::new().child(examples());
    let tree = app.tree();
    assert_eq!(
        tree.nodes()
            .filter(|node| overlay::hover_anchor(tree, node.id))
            .count(),
        12
    );
    assert!(overlay::navigation_panel(tree).is_none());
}
