use mikui::{Item, ItemVariant, Spinner, Text, View};

pub fn demo() -> View {
    View::new()
        .class("flex w-full max-w-xs flex-col gap-4")
        .child(
            Item::new("Processing payment...")
                .variant(ItemVariant::Muted)
                .media_component(Spinner::new())
                .action_content(Text::new("$100.00").class("text-sm")),
        )
}
