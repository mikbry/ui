use mikui_core::components::{
    AspectRatio, Badge, BadgeVariant, Button, ButtonSize, Card, CardContent, CardFooter,
    CardHeader, Image, Label, TextField, TextFieldKind, View,
};
use mikui_core::headless::ButtonVariant;

use super::{viewer_rows::Rows, viewer_rtl::localized};

mod demo;
mod edge_to_edge;
mod small;
mod spacing;

use demo::demo;
use edge_to_edge::edge_to_edge;
use small::small;
use spacing::spacing;

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-card-rows.json"))
        .sample("demo", demo())
        .sample("small", small())
        .sample("spacing", spacing())
        .sample("edge-to-edge", edge_to_edge())
        .sample("image", image())
        .sample("rtl", rtl())
        .finish()
}

struct Copy {
    title: &'static str,
    description: &'static str,
    sign_up: &'static str,
    email: &'static str,
    password: &'static str,
    forgot_password: &'static str,
    login: &'static str,
    google: &'static str,
}

const ENGLISH: Copy = Copy {
    title: "Login to your account",
    description: "Enter your email below to login to your account",
    sign_up: "Sign Up",
    email: "Email",
    password: "Password",
    forgot_password: "Forgot your password?",
    login: "Login",
    google: "Login with Google",
};

const ARABIC: Copy = Copy {
    title: "تسجيل الدخول إلى حسابك",
    description: "أدخل بريدك الإلكتروني أدناه لتسجيل الدخول إلى حسابك",
    sign_up: "إنشاء حساب",
    email: "البريد الإلكتروني",
    password: "كلمة المرور",
    forgot_password: "نسيت كلمة المرور؟",
    login: "تسجيل الدخول",
    google: "تسجيل الدخول باستخدام Google",
};

const HEBREW: Copy = Copy {
    title: "התחבר לחשבון שלך",
    description: "הזן את האימייל שלך למטה כדי להתחבר לחשבון שלך",
    sign_up: "הירשם",
    email: "אימייל",
    password: "סיסמה",
    forgot_password: "שכחת את הסיסמה?",
    login: "התחבר",
    google: "התחבר עם Google",
};

fn action(label: &str, variant: ButtonVariant, size: ButtonSize) -> Button {
    Button::new(label)
        .variant(variant)
        .size(size)
        .on_press(|| {})
}

fn login(copy: &Copy, email: &str, password: &str) -> Card {
    Card::new()
        .class("w-full max-w-96")
        .heading(CardHeader::new(copy.title, copy.description).action(action(
            copy.sign_up,
            ButtonVariant::Link,
            ButtonSize::Default,
        )))
        .content(
            CardContent::new()
                .class("gap-6")
                .child(
                    View::new()
                        .class("flex flex-col gap-2")
                        .child(Label::new(copy.email).for_id(email).class("leading-none"))
                        .child(
                            TextField::new("")
                                .kind(TextFieldKind::Email)
                                .required(true)
                                .placeholder("m@example.com")
                                .id(email)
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
                                    Label::new(copy.password)
                                        .for_id(password)
                                        .class("leading-none"),
                                )
                                .child(
                                    Button::new(copy.forgot_password)
                                        .variant(ButtonVariant::Link)
                                        .size(ButtonSize::Sm)
                                        .link("#"),
                                ),
                        )
                        .child(
                            TextField::new("")
                                .kind(TextFieldKind::Password)
                                .required(true)
                                .id(password)
                                .class("w-full h-8"),
                        ),
                ),
        )
        .footer(
            CardFooter::new()
                .class("flex-col gap-2")
                .child(
                    action(copy.login, ButtonVariant::Primary, ButtonSize::Default).class("w-full"),
                )
                .child(
                    action(copy.google, ButtonVariant::Outline, ButtonSize::Default)
                        .class("w-full"),
                ),
        )
}

fn image() -> Card {
    // The pinned cover uses brightness-60, dark:brightness-40 and a
    // black/35 overlay. A black overlay multiplies the remaining luminance.
    let brightness = if super::viewer_aspect_ratio::dark_theme() {
        0.4
    } else {
        0.6
    };
    let cover = Image::from_monochrome(
        include_bytes!("../assets/shadcn1.png"),
        brightness * (1.0 - 0.35),
    )
    .expect("bundled cover")
    .alt("Event cover")
    .fit(mikui_core::components::ImageFit::Cover);
    Card::new()
        .class("w-full max-w-96")
        .cover(AspectRatio::new().ratio(16, 9).image(cover))
        .heading(
            CardHeader::new(
                "Design systems meetup",
                "A practical talk on component APIs, accessibility, and shipping faster.",
            )
            .action(
                Badge::new("Featured")
                    .variant(BadgeVariant::Secondary)
                    .nova(),
            ),
        )
        .footer(CardFooter::new().class("flex-col").child(
            action("View Event", ButtonVariant::Primary, ButtonSize::Default).class("w-full"),
        ))
}

pub(super) fn rtl() -> View {
    localized(|language| {
        let copy = match language {
            "he" => &HEBREW,
            "ar" => &ARABIC,
            _ => &ENGLISH,
        };
        View::new()
            .class("w-full flex flex-col items-center")
            .child(login(copy, "email-rtl", "password-rtl"))
    })
}
