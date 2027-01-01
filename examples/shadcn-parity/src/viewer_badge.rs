//! Badge examples from the pinned Base UI reference (MIT, viewer-reference/LICENSE.md).

use mikui_core::components::{Badge, BadgePalette, BadgeVariant, ButtonIconPosition, View};

use super::{
    viewer_icons::{document, ARROW_UP_RIGHT, BADGE_CHECK, BOOKMARK},
    viewer_rows::Rows,
    viewer_rtl::localized,
};

use BadgeVariant::{Default, Destructive, Ghost, Outline, Secondary};
use ButtonIconPosition::{End, Start};

pub(super) fn badge(label: &str, variant: BadgeVariant) -> Badge {
    Badge::new(label).variant(variant).nova()
}

fn across() -> View {
    View::new().class("w-full flex flex-wrap items-center justify-center gap-2")
}

fn standard(label: &str) -> View {
    across()
        .child(badge(label, Default))
        .child(badge("Secondary", Secondary))
        .child(badge("Destructive", Destructive))
        .child(badge("Outline", Outline))
}

fn icons() -> View {
    across()
        .child(badge("Verified", Secondary).icon(Start, document(BADGE_CHECK)))
        .child(badge("Bookmark", Outline).icon(End, document(BOOKMARK)))
}

fn spinners() -> View {
    across()
        .child(badge("Deleting", Destructive).spinner(Start))
        .child(badge("Generating", Secondary).spinner(End))
}

fn colors() -> View {
    across()
        .child(Badge::new("Blue").palette(BadgePalette::BLUE))
        .child(Badge::new("Green").palette(BadgePalette::GREEN))
        .child(Badge::new("Sky").palette(BadgePalette::SKY))
        .child(Badge::new("Purple").palette(BadgePalette::PURPLE))
        .child(Badge::new("Red").palette(BadgePalette::RED))
}

fn rtl() -> View {
    localized(|language| {
        let [base, secondary, destructive, outline, verified, bookmark] = match language {
            "ar" => ["شارة", "ثانوي", "مدمر", "مخطط", "متحقق", "إشارة مرجعية"],
            "he" => ["תג", "משני", "הרסני", "קווי מתאר", "מאומת", "סימנייה"],
            _ => [
                "Badge",
                "Secondary",
                "Destructive",
                "Outline",
                "Verified",
                "Bookmark",
            ],
        };
        across()
            .child(badge(base, Default))
            .child(badge(secondary, Secondary))
            .child(badge(destructive, Destructive))
            .child(badge(outline, Outline))
            .child(badge(verified, Secondary).icon(Start, document(BADGE_CHECK)))
            .child(badge(bookmark, Outline).icon(End, document(BOOKMARK)))
    })
}

fn demo() -> View {
    standard("Badge")
}

fn variants() -> View {
    standard("Default")
        .class("flex flex-wrap gap-2")
        .child(badge("Ghost", Ghost))
}

fn link() -> Badge {
    badge("Open Link", Default)
        .link("#link")
        .icon(End, document(ARROW_UP_RIGHT))
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-badge-rows.json"))
        .sample("demo", demo())
        .sample("variants", variants())
        .sample("icon", icons())
        .sample("spinner", spinners())
        .sample("link", link())
        .sample("colors", colors())
        .sample("rtl", rtl())
        .finish()
}
