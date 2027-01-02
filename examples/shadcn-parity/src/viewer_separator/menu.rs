use mikui::{Separator, SeparatorOrientation, Text, View};

fn entry(class: &str, title: &str, hint: &str) -> View {
    View::new()
        .class(class)
        .child(Text::new(title).class("font-medium"))
        .child(Text::new(hint).class("text-xs text-muted-foreground"))
}

pub fn menu() -> View {
    View::new()
        .class("flex items-center gap-2 text-sm md:gap-4")
        .child(entry(
            "flex flex-col gap-1",
            "Settings",
            "Manage preferences",
        ))
        .child(Separator::new().orientation(SeparatorOrientation::Vertical))
        .child(entry(
            "flex flex-col gap-1",
            "Account",
            "Profile & security",
        ))
        .child(
            Separator::new()
                .orientation(SeparatorOrientation::Vertical)
                .class("hidden md:block"),
        )
        .child(entry(
            "hidden flex-col gap-1 md:flex",
            "Help",
            "Support & docs",
        ))
}
