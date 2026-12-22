//! Base UI Alert Dialog examples (MIT, see viewer-reference/LICENSE.md).
use mikui_core::components::{alert_dialog::AlertDialogSize, AlertDialog, Icon, IconLabel, View};
use mikui_core::headless::ButtonVariant;

use super::{viewer_icons::*, viewer_rows::Rows, viewer_rtl::localized};

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-alert-dialog-rows.json"))
        .sample("demo", demo())
        .sample("basic", basic())
        .sample("small", small())
        .sample("media", media())
        .sample("small-with-media", small_with_media())
        .sample("destructive", destructive())
        .sample("rtl", rtl())
        .finish()
}

fn dialog(trigger: &str, size: AlertDialogSize) -> AlertDialog {
    AlertDialog::new(trigger)
        .size(size)
        .trigger_variant(ButtonVariant::Outline)
        .cancel_variant(ButtonVariant::Outline)
        .action_variant(ButtonVariant::Primary)
        .cancel_label("Cancel")
        .action_label("Continue")
        // The pinned AlertDialogAction is a Button. Only Cancel closes.
        .action_closes(false)
}

fn icon(paths: &str) -> Icon {
    Icon::from_document(document(paths), IconLabel::Decorative)
}

fn demo() -> AlertDialog {
    dialog("Show Dialog", AlertDialogSize::Default)
        .title("Are you absolutely sure?")
        .description("This action cannot be undone. This will permanently delete your account from our servers.")
}

fn basic() -> AlertDialog {
    demo().description("This action cannot be undone. This will permanently delete your account and remove your data from our servers.")
}

fn small() -> AlertDialog {
    dialog("Show Dialog", AlertDialogSize::Sm)
        .title("Allow accessory to connect?")
        .description("Do you want to allow the USB accessory to connect to this device?")
        .cancel_label("Don't allow")
        .action_label("Allow")
}

fn media() -> AlertDialog {
    dialog("Share Project", AlertDialogSize::Default)
        .title("Share this project?")
        .description("Anyone with the link will be able to view and edit this project.")
        .media(icon(SHARE))
        .action_label("Share")
}

fn small_with_media() -> AlertDialog {
    small().media(icon(BLUETOOTH))
}

fn destructive() -> AlertDialog {
    dialog("Delete Chat", AlertDialogSize::Sm)
        .trigger_variant(ButtonVariant::Destructive)
        .title("Delete chat?")
        .description_link(
            "This will permanently delete this chat conversation. View ",
            "Settings",
            "#",
            " delete any memories saved during this chat.",
        )
        .media(icon(TRASH))
        .media_destructive(true)
        .action_variant(ButtonVariant::Destructive)
        .action_label("Delete")
}

fn rtl() -> View {
    localized(|language| {
        let (regular, compact) = match language {
            "ar" => (
                dialog("إظهار الحوار", AlertDialogSize::Default)
                    .title("هل أنت متأكد تمامًا؟")
                    .description(
                        "لا يمكن التراجع عن هذا الإجراء. سيؤدي هذا إلى حذف حسابك نهائيًا من خوادمنا.",
                    )
                    .cancel_label("إلغاء")
                    .action_label("متابعة"),
                dialog("إظهار الحوار (صغير)", AlertDialogSize::Sm)
                    .title("السماح للملحق بالاتصال؟")
                    .description("هل تريد السماح لملحق USB بالاتصال بهذا الجهاز؟")
                    .cancel_label("عدم السماح")
                    .action_label("السماح"),
            ),
            "he" => (
                dialog("הצג דיאלוג", AlertDialogSize::Default)
                    .title("האם אתה בטוח לחלוטין?")
                    .description(
                        "פעולה זו לא ניתנת לביטול. זה ימחק לצמיתות את החשבון שלך מהשרתים שלנו.",
                    )
                    .cancel_label("ביטול")
                    .action_label("המשך"),
                dialog("הצג דיאלוג (קטן)", AlertDialogSize::Sm)
                    .title("לאפשר להתקן להתחבר?")
                    .description("האם אתה רוצה לאפשר להתקן USB להתחבר למכשיר זה?")
                    .cancel_label("אל תאפשר")
                    .action_label("אפשר"),
            ),
            _ => (
                demo(),
                dialog("Show Dialog (sm)", AlertDialogSize::Sm)
                    .title("Allow accessory to connect?")
                    .description(
                        "Do you want to allow the USB accessory to connect to this device?",
                    )
                    .cancel_label("Don't allow")
                    .action_label("Allow"),
            ),
        };
        View::new()
            .class("flex gap-4")
            .child(regular)
            .child(compact.media(icon(BLUETOOTH)))
    })
}
