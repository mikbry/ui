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

/// The reference has its plain Label here, not the Field's taller one, and its
/// Input is `h-8` at every width.
fn field(label: &str, value: &str) -> Field {
    Field::new(label, TextField::new(value).class("h-8")).label_class("leading-none")
}

fn profile_fields(name: &str, username: &str) -> FieldGroup {
    FieldGroup::new()
        .child(field(name, "Pedro Duarte"))
        .child(field(username, "@peduarte"))
}

fn profile(copy: [&str; 7]) -> Dialog {
    let [trigger, title, description, name, username, cancel, save] = copy;
    Dialog::new(trigger, title)
        .description(description)
        .child(profile_fields(name, username))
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
                .class("w-full h-8")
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
        view.child(Text::new(LOREM).class("mb-4 text-sm leading-normal"))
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

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::Mikui;
    use mikui_graphics::{walk_app_tree, BlendSpace, Size, WalkOptions, WgpuRendererRegistry};

    /// Two fields of a 14 px label, 8 px and an `h-8` Input, 20 px apart, as in
    /// the reference below and above its 768 px breakpoint.
    #[test]
    fn the_fields_of_the_profile_have_the_references_height() {
        let app = Mikui::new().child(profile_fields("Name", "Username"));
        let tree = app.tree();
        let group = tree.get(tree.root()).unwrap().children[0];
        let text = mikui_text::BitmapTextSystem::new();
        for width in [320.0, 448.0, 640.0, 800.0] {
            let options = WalkOptions {
                viewport: Size::new(width, 820.0),
                theme: crate::light_theme(),
                text_system: &text,
                slug_font_id: None,
                slug_font_id_bold: None,
                slug_font_id_medium: None,
                caret_visible: false,
                focus_ring_fade_delta: 1.0,
                scroll_offsets: &Default::default(),
                hovered_node: None,
                armed_node: None,
                focused_node: None,
                root_backdrop: None,
                blend_space: BlendSpace::Linear,
            };
            let output = walk_app_tree(tree, &WgpuRendererRegistry::with_defaults(), &options);
            let layouts = output.unwrap().layouts;
            let rect = layouts.iter().find(|layout| layout.node == group);
            assert_eq!(rect.unwrap().rect.size.height, 128.0, "{width}");
        }
    }
}
