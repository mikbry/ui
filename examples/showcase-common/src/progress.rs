use mikui_core::components::{Progress, Text, View};

/// Console already paints the accessible name and percentage inline.
pub fn rows(inline_labels: bool) -> View {
    let mut rows = View::new().class("flex flex-col gap-4");
    for (name, label, value, disabled) in [
        ("Upload", "Upload (60%)", Some(3.0), false),
        ("Processing", "Processing", None, false),
        ("Download", "Download (paused at 40%)", Some(2.0), true),
    ] {
        let bar = Progress::new(name).max(5.0).value(value).disabled(disabled);
        rows = if inline_labels {
            rows.child(bar)
        } else {
            rows.child(
                View::new()
                    .class("flex flex-col gap-1")
                    .child(Text::new(label))
                    .child(bar),
            )
        };
    }
    rows
}
