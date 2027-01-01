use mikui::{Badge, BadgeVariant, ButtonIconPosition, View};

pub fn spinner() -> View {
    View::new()
        .class("w-full flex flex-wrap items-center justify-center gap-2")
        .child(
            Badge::new("Deleting")
                .variant(BadgeVariant::Destructive)
                .nova()
                .spinner(ButtonIconPosition::Start),
        )
        .child(
            Badge::new("Generating")
                .variant(BadgeVariant::Secondary)
                .nova()
                .spinner(ButtonIconPosition::End),
        )
}
