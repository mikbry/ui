//! Dialog examples from the pinned Base Nova documentation.

use mikui_core::components::{
    Button, ButtonSize, Dialog, DialogWidth, Field, FieldGroup, Text, TextField, View,
};
use mikui_core::headless::ButtonVariant;

use super::{viewer_rows::Rows, viewer_rtl::localized};

const LOREM: &str = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor in reprehenderit in voluptate velit esse cillum dolore eu fugiat nulla pariatur. Excepteur sint occaecat cupidatat non proident, sunt in culpa qui officia deserunt mollit anim id est laborum.";

fn outline(label: &str) -> Button {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Default)
}

/// The reference has its plain Label here, not the Field's taller one.
fn field(label: &str, value: &str) -> Field {
    Field::new(label, TextField::new(value)).label_class("leading-none")
}

fn profile(copy: [&str; 7]) -> Dialog {
    let [trigger, title, description, name, username, cancel, save] = copy;
    Dialog::new(trigger, title)
        .description(description)
        .child(
            FieldGroup::new()
                .child(field(name, "Pedro Duarte"))
                .child(field(username, "@peduarte")),
        )
        .footer_close(outline(cancel))
        .footer_button(Button::new(save).size(ButtonSize::Default).on_press(|| {}))
}

const ENGLISH: [&str; 7] = [
    "Open Dialog",
    "Edit profile",
    "Make changes to your profile here. Click save when you're done.",
    "Name",
    "Username",
    "Cancel",
    "Save changes",
];

fn demo() -> Dialog {
    profile(ENGLISH)
}

fn close_button() -> Dialog {
    Dialog::new("Share", "Share link")
        .width(DialogWidth::Medium)
        .description("Anyone who has this link will be able to view this.")
        .child(
            TextField::new("https://ui.shadcn.com/docs/installation")
                .class("w-full")
                .read_only(true),
        )
        .footer_at_start(true)
        .footer_close(Button::new("Close").size(ButtonSize::Default))
}

fn no_close_button() -> Dialog {
    Dialog::new("No Close Button", "No Close Button")
        .description("This dialog doesn't have a close button in the top-right corner.")
        .show_close_button(false)
}

fn long_dialog(label: &str, description: &str) -> Dialog {
    let paragraphs = (0..10).fold(View::new().class("flex flex-col w-full"), |view, _| {
        view.child(Text::new(LOREM).class("text-sm leading-normal"))
    });
    Dialog::new(label, label)
        .description(description)
        .scrollable(true)
        .child(paragraphs)
}

fn sticky_footer() -> Dialog {
    long_dialog(
        "Sticky Footer",
        "This dialog has a sticky footer that stays visible while the content scrolls.",
    )
    .footer_close(outline("Close"))
}

fn scrollable_content() -> Dialog {
    long_dialog(
        "Scrollable Content",
        "This is a dialog with scrollable content.",
    )
}

fn rtl() -> View {
    localized(|language| {
        let copy = match language {
            "ar" => [
                "فتح الحوار",
                "تعديل الملف الشخصي",
                "قم بإجراء تغييرات على ملفك الشخصي هنا. انقر فوق حفظ عند الانتهاء.",
                "الاسم",
                "اسم المستخدم",
                "إلغاء",
                "حفظ التغييرات",
            ],
            "he" => [
                "פתח דיאלוג",
                "ערוך פרופיל",
                "בצע שינויים בפרופיל שלך כאן. לחץ על שמור כשתסיים.",
                "שם",
                "שם משתמש",
                "בטל",
                "שמור שינויים",
            ],
            _ => ENGLISH,
        };
        View::new()
            .class("flex flex-col items-center w-full")
            .child(profile(copy))
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-dialog-rows.json"))
        .sample("demo", demo())
        .sample("close-button", close_button())
        .sample("no-close-button", no_close_button())
        .sample("sticky-footer", sticky_footer())
        .sample("scrollable-content", scrollable_content())
        .sample("rtl", rtl())
        .finish()
}
