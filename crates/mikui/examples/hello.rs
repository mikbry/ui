use mikui::prelude::*;

fn main() -> Result<(), MikuiError> {
    Application::new()?
        .window(
            Window::new().title("Hello").child(
                View::new()
                    .class("flex-1 items-center justify-center")
                    .child(Text::new("Hello World!").class("text-xl font-bold"))
                    .child(
                        Button::new("Press me")
                            .variant(ButtonVariant::Primary)
                            .on_press(|| println!("Button pressed!")),
                    ),
            ),
        )
        .run()
}
