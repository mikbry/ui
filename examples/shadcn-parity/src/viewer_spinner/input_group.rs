use mikui::{
    parse_svg, Button, ButtonIconPosition, ButtonSize, ButtonVariant, InputGroup, InputGroupAlign,
    Spinner, TextField, Textarea, View,
};

pub fn input_group() -> View {
    // Icon "arrow-up": Lucide, ISC.
    const ARROW_UP: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m5 12 7-7 7 7"/><path d="M12 19V5"/></svg>"#;
    let send = Button::new("")
        .accessible_name("Send")
        .variant(ButtonVariant::Primary)
        .size(ButtonSize::IconXs)
        .icon(
            ButtonIconPosition::Start,
            parse_svg(ARROW_UP).expect("a valid icon"),
        )
        .on_press(|| {});
    View::new()
        .class("flex w-full max-w-md flex-col gap-4")
        .child(
            InputGroup::new(
                TextField::new("")
                    .placeholder("Send a message...")
                    .accessible_name("Message")
                    .disabled(true),
            )
            .addon_content(InputGroupAlign::InlineEnd, Spinner::new()),
        )
        .child(
            InputGroup::textarea(
                Textarea::new("")
                    .placeholder("Send a message...")
                    .accessible_name("Long message")
                    .disabled(true),
            )
            .addon_content(InputGroupAlign::BlockEnd, Spinner::new())
            .addon(InputGroupAlign::BlockEnd, "Validating...")
            .addon_end_action(InputGroupAlign::BlockEnd, send),
        )
}
