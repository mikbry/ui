//! Shared compositions for the pinned Base UI Empty examples.

use mikui_core::components::{
    Avatar, AvatarGroup, AvatarSize, Button, ButtonIconPosition, ButtonSize, Empty, Icon,
    IconLabel, Image, InputGroup, InputGroupAlign, Kbd, TextField, View,
};
use mikui_core::headless::ButtonVariant;

use super::viewer_button::{button, with_icon, PLUS};
use super::viewer_empty_icons::{BELL, CLOUD, FOLDER_CODE, REFRESH, RTL_ARROW, SEARCH};
use super::viewer_icons::{document, ARROW_UP_RIGHT};
use super::viewer_rows::Rows;
use super::viewer_rtl::localized;

const SHADCN: &[u8] = include_bytes!("../assets/avatar/shadcn.png");
const MAXLEITER: &[u8] = include_bytes!("../assets/avatar/maxleiter.png");
const EVILRABBIT: &[u8] = include_bytes!("../assets/avatar/evilrabbit.png");

struct ProjectsCopy {
    title: &'static str,
    description: &'static str,
    create: &'static str,
    import: &'static str,
    learn_more: &'static str,
}

const ENGLISH: ProjectsCopy = ProjectsCopy {
    title: "No Projects Yet",
    description:
        "You haven't created any projects yet. Get started by creating your first project.",
    create: "Create Project",
    import: "Import Project",
    learn_more: "Learn More",
};

const ARABIC: ProjectsCopy = ProjectsCopy {
    title: "لا توجد مشاريع بعد",
    description: "لم تقم بإنشاء أي مشاريع بعد. ابدأ بإنشاء مشروعك الأول.",
    create: "إنشاء مشروع",
    import: "استيراد مشروع",
    learn_more: "تعرف على المزيد",
};

const HEBREW: ProjectsCopy = ProjectsCopy {
    title: "אין פרויקטים עדיין",
    description: "עדיין לא יצרת פרויקטים. התחל על ידי יצירת הפרויקט הראשון שלך.",
    create: "צור פרויקט",
    import: "ייבא פרויקט",
    learn_more: "למד עוד",
};

fn icon(paths: &str) -> Icon {
    Icon::from_document(document(paths), IconLabel::Decorative)
}

fn projects(copy: &ProjectsCopy, arrow: &str, keep_padding: bool) -> Empty {
    let mut details = with_icon(
        Button::new(copy.learn_more).link("#"),
        ButtonIconPosition::End,
        arrow,
    );
    if keep_padding {
        details = details.keep_text_padding();
    }
    Empty::new(copy.title)
        .icon(icon(FOLDER_CODE))
        .description(copy.description)
        .action(button(
            copy.create,
            ButtonVariant::Primary,
            ButtonSize::Default,
        ))
        .action(button(
            copy.import,
            ButtonVariant::Outline,
            ButtonSize::Default,
        ))
        .footer_link(details)
}

fn demo() -> Empty {
    projects(&ENGLISH, ARROW_UP_RIGHT, true)
}

fn outline() -> Empty {
    Empty::new("Cloud Storage Empty")
        .outline()
        .icon(icon(CLOUD))
        .description("Upload files to your cloud storage to access them anywhere.")
        .action(button(
            "Upload Files",
            ButtonVariant::Outline,
            ButtonSize::Sm,
        ))
}

fn background() -> Empty {
    Empty::new("No Notifications")
        .muted()
        .icon(icon(BELL))
        .description("You're all caught up. New notifications will appear here.")
        .action(with_icon(
            button("Refresh", ButtonVariant::Outline, ButtonSize::Default),
            ButtonIconPosition::Start,
            REFRESH,
        ))
}

fn portrait(bytes: &[u8], name: &str, fallback: &str) -> Avatar {
    let avatar = Avatar::new(fallback).size(AvatarSize::Xl);
    match Image::from_monochrome(bytes, 1.0) {
        Ok(image) => avatar.image(image.alt(name)),
        Err(_) => avatar,
    }
}

fn avatar() -> Empty {
    Empty::new("User Offline")
        .media(portrait(SHADCN, "@shadcn", "LR"))
        .description("This user is currently offline. You can leave a message to notify them or try again later.")
        .action(button("Leave Message", ButtonVariant::Primary, ButtonSize::Sm))
}

fn avatar_group() -> Empty {
    Empty::new("No Team Members")
        .media(
            AvatarGroup::new()
                .avatar(portrait(SHADCN, "@shadcn", "CN"))
                .avatar(portrait(MAXLEITER, "@maxleiter", "LR"))
                .avatar(portrait(EVILRABBIT, "@evilrabbit", "ER")),
        )
        .description("Invite your team to collaborate on this project.")
        .action(
            with_icon(
                button("Invite Members", ButtonVariant::Primary, ButtonSize::Sm),
                ButtonIconPosition::Start,
                PLUS,
            )
            .keep_text_padding(),
        )
}

fn input_group() -> Empty {
    Empty::new("404 - Not Found")
        .description(
            "The page you're looking for doesn't exist. Try searching for what you need below.",
        )
        .content(
            InputGroup::new(TextField::new("").placeholder("Try searching for pages..."))
                .addon_icon(InputGroupAlign::InlineStart, icon(SEARCH))
                .addon_kbd(InputGroupAlign::InlineEnd, Kbd::new("/")),
        )
        .support_link("Need help?", "Contact support", "#")
}

fn rtl() -> View {
    localized(|language| {
        let (copy, arrow) = match language {
            "ar" => (&ARABIC, RTL_ARROW),
            "he" => (&HEBREW, RTL_ARROW),
            _ => (&ENGLISH, ARROW_UP_RIGHT),
        };
        View::new().child(projects(copy, arrow, false))
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-empty-rows.json"))
        .sample("demo", demo())
        .sample("outline", outline())
        .sample("background", background())
        .sample("avatar", avatar())
        .sample("avatar-group", avatar_group())
        .sample("input-group", input_group())
        .sample("rtl", rtl())
        .finish()
}

#[test]
fn shared_empty_rows_mount_the_actual_controls() {
    use mikui_core::components::Mikui;
    use mikui_runtime::{view_geometry::ElementAttributes, NodeKind};
    let app = Mikui::new().child(examples());
    let tree = app.tree();
    assert_eq!(
        tree.nodes()
            .filter(|n| tree
                .presentation::<ElementAttributes>(n.id)
                .is_some_and(|a| a
                    .0
                    .iter()
                    .any(|(key, value)| *key == "data-slot" && value == "empty")))
            .count(),
        7
    );
    assert_eq!(
        tree.nodes()
            .filter(|n| matches!(n.kind, NodeKind::Image(_)))
            .count(),
        4
    );
    assert!(tree.nodes().any(
        |n| matches!(&n.kind, NodeKind::TextField(f) if f.placeholder=="Try searching for pages...")
    ));
}
