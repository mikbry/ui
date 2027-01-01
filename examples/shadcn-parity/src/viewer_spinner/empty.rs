use mikui::{Button, ButtonSize, ButtonVariant, Empty, Spinner};

pub fn empty() -> Empty {
    Empty::new("Processing your request")
        .media(Spinner::new())
        .description("Please wait while we process your request. Do not refresh the page.")
        .action(
            Button::new("Cancel")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm)
                .on_press(|| {}),
        )
        .class("w-full")
}
