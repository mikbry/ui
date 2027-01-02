use mikui::{Separator, SeparatorOrientation, Text, View};

pub fn vertical() -> View {
    View::new()
        .class("flex h-5 items-center gap-4 text-sm")
        .child(Text::new("Blog"))
        .child(Separator::new().orientation(SeparatorOrientation::Vertical))
        .child(Text::new("Docs"))
        .child(Separator::new().orientation(SeparatorOrientation::Vertical))
        .child(Text::new("Source"))
}
