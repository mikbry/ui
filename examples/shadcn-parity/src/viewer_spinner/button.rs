use mikui::{Button, ButtonIconPosition, ButtonSize, ButtonVariant, View};

pub fn button() -> View {
    [
        ("Loading...", ButtonVariant::Primary),
        ("Please wait", ButtonVariant::Outline),
        ("Processing", ButtonVariant::Secondary),
    ]
    .into_iter()
    .fold(
        View::new().class("flex flex-col items-center gap-4"),
        |column, (label, variant)| {
            column.child(
                Button::new(label)
                    .variant(variant)
                    .size(ButtonSize::Sm)
                    .loading(ButtonIconPosition::Start)
                    .disabled(true),
            )
        },
    )
}
