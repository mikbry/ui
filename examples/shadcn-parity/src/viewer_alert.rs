//! Alert examples from the pinned Base UI reference (MIT, viewer-reference/LICENSE.md).
use mikui_core::components::{Alert, AlertVariant, Button, ButtonSize, View};

use super::{viewer_icons::*, viewer_rows::Rows, viewer_rtl::localized};

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-alert-rows.json"))
        .sample("demo", demo())
        .sample("basic", basic())
        .sample("destructive", destructive())
        .sample("action", action())
        .sample("custom-colors", custom_colors())
        .sample("rtl", rtl())
        .finish()
}

fn messages(payment: (&str, &str), feature: (&str, &str)) -> View {
    View::new()
        .class("w-full max-w-112 flex flex-col gap-4")
        .child(
            Alert::new(payment.0)
                .icon(document(CHECK))
                .description(payment.1),
        )
        .child(
            Alert::new(feature.0)
                .icon(document(INFO))
                .description(feature.1),
        )
}

fn demo() -> View {
    messages(
        ("Payment successful", "Your payment of $29.99 has been processed. A receipt has been sent to your email address."),
        ("New feature available", "We've added dark mode support. You can enable it in your account settings."),
    )
}

fn basic() -> Alert {
    Alert::new("Account updated successfully")
        .class("w-full max-w-112")
        .icon(document(CHECK))
        .description(
            "Your profile information has been saved. Changes will be reflected immediately.",
        )
}

fn destructive() -> Alert {
    Alert::new("Payment failed")
        .class("w-full max-w-112")
        .variant(AlertVariant::Destructive)
        .icon(document(ERROR))
        .description(
            "Your payment could not be processed. Please check your payment method and try again.",
        )
}

fn action() -> Alert {
    Alert::new("Dark mode is now available")
        .class("w-full max-w-112")
        .description("Enable it under your profile settings to get started.")
        .action(Button::new("Enable").size(ButtonSize::Xs).on_press(|| {}))
}

fn custom_colors() -> Alert {
    Alert::new("Your subscription will expire in 3 days.")
        .class("w-full max-w-112")
        .variant(AlertVariant::Warning)
        .icon(document(WARNING))
        .description("Renew now to avoid service interruption or upgrade to a paid plan to continue using the service.")
}

fn rtl() -> View {
    localized(|language| match language {
        "ar" => messages(
            (
                "تم الدفع بنجاح",
                "تمت معالجة دفعتك البالغة 29.99 دولارًا. تم إرسال إيصال إلى عنوان بريدك الإلكتروني.",
            ),
            (
                "ميزة جديدة متاحة",
                "لقد أضفنا دعم الوضع الداكن. يمكنك تفعيله في إعدادات حسابك.",
            ),
        ),
        "he" => messages(
            (
                "התשלום בוצע בהצלחה",
                "התשלום שלך בסך 29.99 דולר עובד. קבלה נשלחה לכתובת האימייל שלך.",
            ),
            (
                "תכונה חדשה זמינה",
                "הוספנו תמיכה במצב כהה. אתה יכול להפעיל אותו בהגדרות החשבון שלך.",
            ),
        ),
        _ => demo(),
    })
}
