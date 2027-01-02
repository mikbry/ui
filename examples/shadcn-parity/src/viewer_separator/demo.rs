use mikui::{Separator, Text, View};

pub fn demo() -> View {
    View::new()
        .class("flex flex-col max-w-96 gap-4 text-sm")
        .child(
            View::new()
                .class("flex flex-col gap-1.5")
                .child(Text::new("shadcn/ui").class("leading-none font-medium"))
                .child(
                    Text::new("The Foundation for your Design System")
                        .class("text-muted-foreground"),
                ),
        )
        .child(Separator::new())
        .child(Text::new(
            "A set of beautifully designed components that you can customize, extend, and build on.",
        ))
}
