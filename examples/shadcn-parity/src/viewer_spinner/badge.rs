use mikui::{Badge, BadgeVariant, ButtonIconPosition, View};

pub fn badge() -> View {
    View::new()
        .class("flex items-center gap-4")
        .child(
            Badge::new("Syncing")
                .variant(BadgeVariant::Default)
                .nova()
                .spinner(ButtonIconPosition::Start),
        )
        .child(
            Badge::new("Updating")
                .variant(BadgeVariant::Secondary)
                .nova()
                .spinner(ButtonIconPosition::Start),
        )
        .child(
            Badge::new("Processing")
                .variant(BadgeVariant::Outline)
                .nova()
                .spinner(ButtonIconPosition::Start),
        )
}
