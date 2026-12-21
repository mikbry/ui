//! Shared compositions for the pinned Base UI Item examples.

use mikui_core::components::{
    dropdown_menu::{MenuEntry, MenuWidth},
    item::{ItemSpacing, ItemWidth},
    Avatar, AvatarGroup, AvatarSize, Button, ButtonIconPosition, ButtonSize, DropdownMenu, Icon,
    IconLabel, Image, Item, ItemGroup, ItemMedia, ItemSize, ItemVariant, View,
};
use mikui_core::headless::ButtonVariant;

use super::{
    viewer_button::PLUS,
    viewer_icons::{document, BADGE_CHECK},
    viewer_rows::Rows,
    viewer_rtl::localized,
};

// Lucide glyphs from the pinned viewer reference (ISC).
const CHEVRON_RIGHT: &str = r#"<path d="m9 18 6-6-6-6"/>"#;
const CHEVRON_DOWN: &str = r#"<path d="m6 9 6 6 6-6"/>"#;
const INBOX: &str = r#"<polyline points="22 12 16 12 14 15 10 15 8 12 2 12"/><path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"/>"#;
const SHIELD_ALERT: &str = r#"<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="M12 8v4"/><path d="M12 16h.01"/>"#;
const EXTERNAL_LINK: &str = r#"<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>"#;

const SHADCN: &[u8] = include_bytes!("../assets/avatar/shadcn.png");
const MAXLEITER: &[u8] = include_bytes!("../assets/avatar/maxleiter.png");
const EVILRABBIT: &[u8] = include_bytes!("../assets/avatar/evilrabbit.png");

const PEOPLE: [(&str, &str, &str, &[u8]); 3] = [
    ("shadcn", "shadcn@vercel.com", "s", SHADCN),
    ("maxleiter", "maxleiter@vercel.com", "m", MAXLEITER),
    ("evilrabbit", "evilrabbit@vercel.com", "e", EVILRABBIT),
];

const SONGS: [(&str, &str, &str, &str, &[u8]); 3] = [
    (
        "Midnight City Lights",
        "Neon Dreams",
        "Electric Nights",
        "3:45",
        include_bytes!("../viewer-reference/assets/item/midnight-city-lights.png"),
    ),
    (
        "Coffee Shop Conversations",
        "The Morning Brew",
        "Urban Stories",
        "4:05",
        include_bytes!("../viewer-reference/assets/item/coffee-shop-conversations.png"),
    ),
    (
        "Digital Rain",
        "Cyber Symphony",
        "Binary Beats",
        "3:30",
        include_bytes!("../viewer-reference/assets/item/digital-rain.png"),
    ),
];

const MODELS: [(&str, &str, &[u8]); 3] = [
    (
        "v0-1.5-sm",
        "Everyday tasks and UI generation.",
        include_bytes!("../viewer-reference/assets/item/v0-1.5-sm.webp"),
    ),
    (
        "v0-1.5-lg",
        "Advanced thinking or reasoning.",
        include_bytes!("../viewer-reference/assets/item/v0-1.5-lg.webp"),
    ),
    (
        "v0-2.0-mini",
        "Open Source model for everyone.",
        include_bytes!("../viewer-reference/assets/item/v0-2.0-mini.webp"),
    ),
];

struct Copy {
    title: &'static str,
    description: &'static str,
    action: &'static str,
    verified: &'static str,
}

const ENGLISH: Copy = Copy {
    title: "Basic Item",
    description: "A simple item with title and description.",
    action: "Action",
    verified: "Your profile has been verified.",
};
const ARABIC: Copy = Copy {
    title: "عنصر أساسي",
    description: "عنصر بسيط يحتوي على عنوان ووصف.",
    action: "إجراء",
    verified: "تم التحقق من ملفك الشخصي.",
};
const HEBREW: Copy = Copy {
    title: "פריט בסיסי",
    description: "פריט פשוט עם כותרת ותיאור.",
    action: "פעולה",
    verified: "הפרופיל שלך אומת.",
};

fn glyph(paths: &str) -> Icon {
    Icon::from_document(document(paths), IconLabel::Decorative)
}

fn outline_action(label: &str) -> Button {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Sm)
}

fn plus_action(name: &str, variant: ButtonVariant, size: ButtonSize) -> Button {
    Button::new("")
        .accessible_name(name)
        .size(size)
        .rounded(true)
        .variant(variant)
        .icon(ButtonIconPosition::Start, document(PLUS))
}

fn portrait(bytes: &[u8], alt: &str, fallback: &str, grayscale: bool) -> Avatar {
    let image = if grayscale {
        Image::from_monochrome(bytes, 1.0)
    } else {
        Image::from_encoded(bytes)
    };
    Avatar::new(fallback).image(image.expect("valid pinned portrait").alt(alt))
}

fn items(width: ItemWidth, spacing: ItemSpacing) -> ItemGroup {
    ItemGroup::new()
        .width(width)
        .spacing(spacing)
        .separated(false)
}

fn preview(copy: &Copy) -> ItemGroup {
    items(ItemWidth::Md, ItemSpacing::Lg)
        .item(
            Item::new(copy.title)
                .variant(ItemVariant::Outline)
                .description(copy.description)
                .action(outline_action(copy.action)),
        )
        .item(
            Item::new(copy.verified)
                .variant(ItemVariant::Outline)
                .size(ItemSize::Sm)
                .link("#")
                .icon(glyph(BADGE_CHECK))
                .action_icon(glyph(CHEVRON_RIGHT)),
        )
}

fn demo() -> ItemGroup {
    preview(&ENGLISH)
}

fn inbox_item(title: &str, description: &str) -> Item {
    Item::new(title)
        .description(description)
        .icon_tile(glyph(INBOX))
}

fn row_variant() -> ItemGroup {
    items(ItemWidth::Md, ItemSpacing::Lg)
        .item(inbox_item(
            "Default Variant",
            "Transparent background with no border.",
        ))
        .item(
            inbox_item("Outline Variant", "Outlined style with a visible border.")
                .variant(ItemVariant::Outline),
        )
        .item(
            inbox_item("Muted Variant", "Muted background for secondary content.")
                .variant(ItemVariant::Muted),
        )
}

fn row_size() -> ItemGroup {
    items(ItemWidth::Md, ItemSpacing::Lg)
        .item(
            inbox_item("Default Size", "The standard size for most use cases.")
                .variant(ItemVariant::Outline),
        )
        .item(
            inbox_item("Small Size", "A compact size for dense layouts.")
                .variant(ItemVariant::Outline)
                .size(ItemSize::Sm),
        )
        .item(
            inbox_item("Extra Small Size", "The most compact size available.")
                .variant(ItemVariant::Outline)
                .size(ItemSize::Xs),
        )
}

fn row_icon() -> ItemGroup {
    items(ItemWidth::Lg, ItemSpacing::Lg).item(
        Item::new("Security Alert")
            .description("New login detected from unknown device.")
            .variant(ItemVariant::Outline)
            .icon_tile(glyph(SHIELD_ALERT))
            .action(outline_action("Review")),
    )
}

fn team() -> AvatarGroup {
    AvatarGroup::new()
        .compact_limit(1)
        .avatar(portrait(SHADCN, "@shadcn", "CN", true))
        .avatar(portrait(MAXLEITER, "@maxleiter", "LR", true))
        .avatar(portrait(EVILRABBIT, "@evilrabbit", "ER", true))
}

fn row_avatar() -> ItemGroup {
    items(ItemWidth::Lg, ItemSpacing::Lg)
        .item(
            Item::new("Evil Rabbit")
                .description("Last seen 5 months ago")
                .variant(ItemVariant::Outline)
                .media_component(portrait(EVILRABBIT, "", "ER", false).size(AvatarSize::Lg))
                .action(plus_action(
                    "Invite",
                    ButtonVariant::Outline,
                    ButtonSize::IconSm,
                )),
        )
        .item(
            Item::new("No Team Members")
                .description("Invite your team to collaborate on this project.")
                .variant(ItemVariant::Outline)
                .media_component(team())
                .action(outline_action("Invite")),
        )
}

fn row_image() -> ItemGroup {
    SONGS.into_iter().fold(
        items(ItemWidth::Md, ItemSpacing::Md),
        |group, (title, artist, album, duration, bytes)| {
            let cover = Image::from_monochrome(bytes, 1.0)
                .expect("valid pinned cover art")
                .alt(title);
            group.item(
                Item::new(title)
                    .title_detail(album)
                    .description(artist)
                    .variant(ItemVariant::Outline)
                    .media(ItemMedia::Image(cover))
                    .secondary(duration)
                    .link("#"),
            )
        },
    )
}

fn row_group() -> ItemGroup {
    PEOPLE.into_iter().fold(
        items(ItemWidth::Sm, ItemSpacing::Md),
        |group, (name, email, fallback, bytes)| {
            group.item(
                Item::new(name)
                    .description(email)
                    .variant(ItemVariant::Outline)
                    .media_component(portrait(bytes, "", fallback, true).size(AvatarSize::Default))
                    .action(plus_action(
                        &format!("Add {name}"),
                        ButtonVariant::Ghost,
                        ButtonSize::Icon,
                    )),
            )
        },
    )
}

fn row_header() -> ItemGroup {
    MODELS.into_iter().fold(
        items(ItemWidth::Xl, ItemSpacing::Md).columns(3),
        |group, (name, description, bytes)| {
            group.item(
                Item::new(name)
                    .description(description)
                    .variant(ItemVariant::Outline)
                    .header_image(
                        Image::from_encoded(bytes)
                            .expect("valid pinned photo")
                            .alt(name),
                    ),
            )
        },
    )
}

fn row_link() -> ItemGroup {
    items(ItemWidth::Md, ItemSpacing::Md)
        .item(
            Item::new("Visit our documentation")
                .description("Learn how to get started with our components.")
                .action_icon(glyph(CHEVRON_RIGHT))
                .link("#"),
        )
        .item(
            Item::new("External resource")
                .description("Opens in a new tab with security attributes.")
                .variant(ItemVariant::Outline)
                .action_icon(glyph(EXTERNAL_LINK))
                .link_in_new_tab("#"),
        )
}

fn dropdown() -> DropdownMenu {
    DropdownMenu::new(
        Button::new("Select")
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Default)
            .icon(ButtonIconPosition::End, document(CHEVRON_DOWN)),
    )
    .align_end(true)
    .width(MenuWidth::Large)
    .entries(PEOPLE.into_iter().map(|(name, email, fallback, bytes)| {
        MenuEntry::new(name).content(
            Item::new(name)
                .description(email)
                .size(ItemSize::Xs)
                .compact_description()
                .flush()
                .media_component(portrait(bytes, "", fallback, true).size(AvatarSize::Sm)),
        )
    }))
}

fn rtl() -> View {
    localized(|language| {
        let copy = match language {
            "en" => &ENGLISH,
            "he" => &HEBREW,
            _ => &ARABIC,
        };
        View::new().child(preview(copy))
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-item-rows.json"))
        .sample("demo", demo())
        .sample("variant", row_variant())
        .sample("size", row_size())
        .sample("icon", row_icon())
        .sample("avatar", row_avatar())
        .sample("image", row_image())
        .sample("group", row_group())
        .sample("header", row_header())
        .sample("link", row_link())
        .sample("dropdown", dropdown())
        .sample("rtl", rtl())
        .finish()
}

#[test]
fn shared_item_examples_mount_links_and_pinned_images() {
    use mikui_core::{components::Mikui, headless::link::Link};
    use mikui_runtime::NodeKind;

    let app = Mikui::new().child(examples());
    let tree = app.tree();
    assert_eq!(
        tree.nodes()
            .filter(|node| node
                .class
                .raw()
                .split_whitespace()
                .any(|token| token == "sample-row"))
            .count(),
        11,
    );
    let links = tree
        .nodes()
        .filter_map(|node| tree.binding::<Link>(node.id))
        .collect::<Vec<_>>();
    assert_eq!(links.len(), 7);
    assert_eq!(links.iter().filter(|link| link.new_tab).count(), 1);
    assert!(links.iter().all(|link| link.href == "#"));
    for name in [
        "Midnight City Lights",
        "Coffee Shop Conversations",
        "Digital Rain",
        "v0-1.5-sm",
        "v0-1.5-lg",
        "v0-2.0-mini",
    ] {
        assert!(tree.nodes().any(|node| matches!(
            &node.kind, NodeKind::Image(image) if image.alt.as_deref() == Some(name)
        )));
    }
}
