use mikui::{Separator, Text, View};

fn pair(term: &str, value: &str) -> View {
    View::new()
        .class("flex items-center justify-between")
        .child(Text::new(term))
        .child(Text::new(value).class("text-muted-foreground"))
}

pub fn list() -> View {
    View::new()
        .class("flex w-full max-w-96 flex-col gap-2 text-sm")
        .child(pair("Item 1", "Value 1"))
        .child(Separator::new())
        .child(pair("Item 2", "Value 2"))
        .child(Separator::new())
        .child(pair("Item 3", "Value 3"))
}
