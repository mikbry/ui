use mikui::{Badge, BadgeVariant, View};

pub fn demo() -> View {
    View::new()
        .class("w-full flex flex-wrap items-center justify-center gap-2")
        .child(Badge::new("Badge").variant(BadgeVariant::Default).nova())
        .child(
            Badge::new("Secondary")
                .variant(BadgeVariant::Secondary)
                .nova(),
        )
        .child(
            Badge::new("Destructive")
                .variant(BadgeVariant::Destructive)
                .nova(),
        )
        .child(Badge::new("Outline").variant(BadgeVariant::Outline).nova())
}
