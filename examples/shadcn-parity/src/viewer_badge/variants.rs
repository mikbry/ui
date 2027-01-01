use mikui::{Badge, BadgeVariant, View};

pub fn variants() -> View {
    View::new()
        .class("flex flex-wrap gap-2")
        .child(Badge::new("Default").variant(BadgeVariant::Default).nova())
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
        .child(Badge::new("Ghost").variant(BadgeVariant::Ghost).nova())
}
