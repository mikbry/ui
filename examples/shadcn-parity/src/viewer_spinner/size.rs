use mikui::{Spinner, View};

pub fn size() -> View {
    ["size-3", "size-4", "size-6", "size-8"]
        .into_iter()
        .fold(View::new().class("flex items-center gap-6"), |row, size| {
            row.child(Spinner::new().class(size))
        })
}
