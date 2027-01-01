//! Badge examples from the pinned Base UI reference (MIT, viewer-reference/LICENSE.md).

use mikui_core::components::{Badge, BadgeVariant, ButtonIconPosition, View};

use super::{
    viewer_icons::{document, BADGE_CHECK, BOOKMARK},
    viewer_rows::Rows,
    viewer_rtl::localized,
};

use BadgeVariant::{Default, Destructive, Outline, Secondary};
use ButtonIconPosition::{End, Start};

mod colors;
mod demo;
mod icon;
mod link;
mod spinner;
mod variants;

use colors::colors;
use demo::demo;
use icon::icon;
use link::link;
use spinner::spinner;
use variants::variants;

pub(super) fn badge(label: &str, variant: BadgeVariant) -> Badge {
    Badge::new(label).variant(variant).nova()
}

fn across() -> View {
    View::new().class("w-full flex flex-wrap items-center justify-center gap-2")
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

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-badge-rows.json"))
        .sample("demo", demo())
        .sample("variants", variants())
        .sample("icon", icon())
        .sample("spinner", spinner())
        .sample("link", link())
        .sample("colors", colors())
        .sample("rtl", rtl())
        .finish()
}
