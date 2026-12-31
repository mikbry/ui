use mikui::{
    Button, ButtonSize, ButtonVariant, Card, CardContent, CardFooter, CardHeader, Label, TextField,
    TextFieldKind, View,
};

pub fn spacing() -> Card {
    Card::new()
        .class("w-full max-w-96")
        .heading(
            CardHeader::new(
                "Login to your account",
                "Enter your email below to login to your account",
            )
            .action(
                Button::new("Sign Up")
                    .variant(ButtonVariant::Link)
                    .size(ButtonSize::Default)
                    .on_press(|| {}),
            ),
        )
        .content(
            CardContent::new()
                .class("gap-6")
                .child(
                    View::new()
                        .class("flex flex-col gap-2")
                        .child(
                            Label::new("Email")
                                .for_id("email-spacing")
                                .class("leading-none"),
                        )
                        .child(
                            TextField::new("")
                                .kind(TextFieldKind::Email)
                                .required(true)
                                .placeholder("m@example.com")
                                .id("email-spacing")
                                .class("w-full h-8"),
                        ),
                )
                .child(
                    View::new()
                        .class("flex flex-col gap-2")
                        .child(
                            View::new()
                                .class("flex items-center justify-between gap-2")
                                .child(
                                    Label::new("Password")
                                        .for_id("password-spacing")
                                        .class("leading-none"),
                                )
                                .child(
                                    Button::new("Forgot your password?")
                                        .variant(ButtonVariant::Link)
                                        .size(ButtonSize::Sm)
                                        .link("#"),
                                ),
                        )
                        .child(
                            TextField::new("")
                                .kind(TextFieldKind::Password)
                                .required(true)
                                .id("password-spacing")
                                .class("w-full h-8"),
                        ),
                ),
        )
        .footer(
            CardFooter::new()
                .class("flex-col gap-2")
                .child(
                    Button::new("Login")
                        .variant(ButtonVariant::Primary)
                        .size(ButtonSize::Default)
                        .on_press(|| {})
                        .class("w-full"),
                )
                .child(
                    Button::new("Login with Google")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Default)
                        .on_press(|| {})
                        .class("w-full"),
                ),
        )
        .spacing_picker([4, 5, 6, 8])
}
