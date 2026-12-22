//! Shared Mik/ui examples for the Base UI Dropdown Menu page.

use mikui_core::components::{
    dropdown_menu::{MenuEntry, MenuWidth},
    Avatar, AvatarSize, Button, ButtonSize, DropdownMenu, Image, View,
};
use mikui_core::headless::ButtonVariant;

use super::{viewer_icons::document, viewer_rows::Rows, viewer_rtl::localized};

#[path = "viewer_dropdown_icons.rs"]
mod glyph;

fn menu(label: &str, entries: impl IntoIterator<Item = MenuEntry>) -> DropdownMenu {
    DropdownMenu::new(
        Button::new(label)
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Default),
    )
    .entries(entries)
}

fn icon(label: &str, paths: &str) -> MenuEntry {
    MenuEntry::new(label).icon(document(paths))
}

fn shortcut(label: &str, keys: &str) -> MenuEntry {
    MenuEntry::new(label).shortcut(keys)
}

fn demo() -> DropdownMenu {
    menu(
        "Open",
        [
            MenuEntry::label("My Account"),
            shortcut("Profile", "⇧⌘P"),
            shortcut("Billing", "⌘B"),
            shortcut("Settings", "⌘S"),
            MenuEntry::separator(),
            MenuEntry::new("Team"),
            MenuEntry::new("Invite users").submenu([
                MenuEntry::new("Email"),
                MenuEntry::new("Message"),
                MenuEntry::separator(),
                MenuEntry::new("More..."),
            ]),
            shortcut("New Team", "⌘+T"),
            MenuEntry::separator(),
            MenuEntry::new("GitHub"),
            MenuEntry::new("Support"),
            MenuEntry::new("API").disabled(true),
            MenuEntry::separator(),
            shortcut("Log out", "⇧⌘Q"),
        ],
    )
    .width(MenuWidth::Medium)
}

fn basic() -> DropdownMenu {
    menu(
        "Open",
        [
            MenuEntry::label("My Account"),
            MenuEntry::new("Profile"),
            MenuEntry::new("Billing"),
            MenuEntry::new("Settings"),
            MenuEntry::separator(),
            MenuEntry::new("GitHub"),
            MenuEntry::new("Support"),
            MenuEntry::new("API").disabled(true),
        ],
    )
}

fn submenu() -> DropdownMenu {
    menu(
        "Open",
        [
            MenuEntry::new("Team"),
            MenuEntry::new("Invite users").submenu([
                MenuEntry::new("Email"),
                MenuEntry::new("Message"),
                MenuEntry::new("More options").submenu([
                    MenuEntry::new("Calendly"),
                    MenuEntry::new("Slack"),
                    MenuEntry::separator(),
                    MenuEntry::new("Webhook"),
                ]),
                MenuEntry::separator(),
                MenuEntry::new("Advanced..."),
            ]),
            shortcut("New Team", "⌘+T"),
        ],
    )
}

fn shortcuts() -> DropdownMenu {
    menu(
        "Open",
        [
            MenuEntry::label("My Account"),
            shortcut("Profile", "⇧⌘P"),
            shortcut("Billing", "⌘B"),
            shortcut("Settings", "⌘S"),
            MenuEntry::separator(),
            shortcut("Log out", "⇧⌘Q"),
        ],
    )
}

fn icons() -> DropdownMenu {
    menu(
        "Open",
        [
            icon("Profile", glyph::USER),
            icon("Billing", glyph::CREDIT_CARD),
            icon("Settings", glyph::SETTINGS),
            MenuEntry::separator(),
            icon("Log out", glyph::LOG_OUT).destructive(),
        ],
    )
}

fn checkboxes() -> DropdownMenu {
    menu(
        "Open",
        [
            MenuEntry::label("Appearance"),
            MenuEntry::new("Status Bar").checkbox(true),
            MenuEntry::new("Activity Bar")
                .checkbox(false)
                .disabled(true),
            MenuEntry::new("Panel").checkbox(false),
        ],
    )
    .width(MenuWidth::Medium)
}

fn checkboxes_icons() -> DropdownMenu {
    menu(
        "Notifications",
        [
            MenuEntry::label("Notification Preferences"),
            icon("Email notifications", glyph::MAIL).checkbox(true),
            icon("SMS notifications", glyph::MESSAGE_SQUARE).checkbox(false),
            icon("Push notifications", glyph::BELL).checkbox(true),
        ],
    )
    .width(MenuWidth::Large)
}

fn radio_group() -> DropdownMenu {
    menu(
        "Open",
        [
            MenuEntry::label("Panel Position"),
            MenuEntry::new("Top").radio("position", false),
            MenuEntry::new("Bottom").radio("position", true),
            MenuEntry::new("Right").radio("position", false),
        ],
    )
}

fn radio_icons() -> DropdownMenu {
    menu(
        "Payment Method",
        [
            MenuEntry::label("Select Payment Method"),
            icon("Credit Card", glyph::CREDIT_CARD).radio("payment", true),
            icon("PayPal", glyph::WALLET).radio("payment", false),
            icon("Bank Transfer", glyph::BUILDING2).radio("payment", false),
        ],
    )
    .width(MenuWidth::ExtraLarge)
}

fn destructive() -> DropdownMenu {
    menu(
        "Actions",
        [
            icon("Edit", glyph::PENCIL),
            icon("Share", glyph::SHARE),
            MenuEntry::separator(),
            icon("Delete", glyph::TRASH).destructive(),
        ],
    )
}

fn avatar() -> DropdownMenu {
    let avatar = Avatar::new("LR").size(AvatarSize::Default);
    let avatar = match Image::from_encoded(include_bytes!("../assets/avatar/shadcn.png")) {
        Ok(image) => avatar.image(image.alt("shadcn")),
        Err(_) => avatar,
    };
    let trigger = Button::new("")
        .accessible_name("Account menu")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Icon)
        .rounded(true)
        .avatar_content(avatar);
    DropdownMenu::new(trigger).align_end(true).entries([
        icon("Account", glyph::BADGE_CHECK),
        icon("Billing", glyph::CREDIT_CARD),
        icon("Notifications", glyph::BELL),
        MenuEntry::separator(),
        icon("Sign Out", glyph::LOG_OUT),
    ])
}

fn complex() -> DropdownMenu {
    let recent = icon("Open Recent", glyph::FOLDER_OPEN)
        .submenu([
            MenuEntry::label("Recent Projects"),
            icon("Project Alpha", glyph::FILE_CODE),
            icon("Project Beta", glyph::FILE_CODE),
            icon("More Projects", glyph::MORE_HORIZONTAL).submenu([
                icon("Project Gamma", glyph::FILE_CODE),
                icon("Project Delta", glyph::FILE_CODE),
            ]),
            MenuEntry::separator(),
            icon("Browse...", glyph::FOLDER_SEARCH),
        ])
        .width(MenuWidth::Narrow);
    let theme = icon("Theme", glyph::PALETTE).submenu([
        MenuEntry::label("Appearance"),
        icon("Light", glyph::SUN).radio("theme", true),
        icon("Dark", glyph::MOON).radio("theme", false),
        icon("System", glyph::MONITOR).radio("theme", false),
    ]);
    let settings = icon("Settings", glyph::SETTINGS)
        .submenu([
            MenuEntry::label("Preferences"),
            icon("Keyboard Shortcuts", glyph::KEYBOARD),
            icon("Language", glyph::LANGUAGES),
            icon("Notifications", glyph::BELL)
                .submenu([
                    MenuEntry::label("Notification Types"),
                    icon("Push Notifications", glyph::BELL).checkbox(true),
                    icon("Email Notifications", glyph::MAIL)
                        .checkbox(true)
                        .check_key("email"),
                ])
                .width(MenuWidth::Wide),
            MenuEntry::separator(),
            icon("Privacy & Security", glyph::SHIELD),
        ])
        .width(MenuWidth::Medium);
    menu(
        "Complex Menu",
        [
            MenuEntry::label("File"),
            icon("New File", glyph::FILE).shortcut("⌘N"),
            icon("New Folder", glyph::FOLDER).shortcut("⇧⌘N"),
            recent,
            MenuEntry::separator(),
            icon("Save", glyph::SAVE).shortcut("⌘S"),
            icon("Export", glyph::DOWNLOAD).shortcut("⇧⌘E"),
            MenuEntry::separator(),
            MenuEntry::label("View"),
            icon("Show Sidebar", glyph::EYE)
                .checkbox(true)
                .check_key("email"),
            icon("Show Status Bar", glyph::LAYOUT).checkbox(false),
            theme,
            MenuEntry::separator(),
            MenuEntry::label("Account"),
            icon("Profile", glyph::USER).shortcut("⇧⌘P"),
            icon("Billing", glyph::CREDIT_CARD),
            settings,
            MenuEntry::separator(),
            icon("Help & Support", glyph::HELP_CIRCLE),
            icon("Documentation", glyph::FILE_TEXT),
            MenuEntry::separator(),
            icon("Sign Out", glyph::LOG_OUT)
                .destructive()
                .shortcut("⇧⌘Q"),
        ],
    )
    .width(MenuWidth::Wide)
}

struct Labels {
    open: &'static str,
    account: &'static str,
    profile: &'static str,
    billing: &'static str,
    settings: &'static str,
    logout: &'static str,
    team: &'static str,
    invite_users: &'static str,
    email: &'static str,
    message: &'static str,
    more: &'static str,
    calendar: &'static str,
    chat: &'static str,
    webhook: &'static str,
    advanced: &'static str,
    new_team: &'static str,
    view: &'static str,
    status_bar: &'static str,
    activity_bar: &'static str,
    panel: &'static str,
    position: &'static str,
    top: &'static str,
    bottom: &'static str,
    right: &'static str,
    left: &'static str,
}

const EN: Labels = Labels {
    open: "Open",
    account: "Account",
    profile: "Profile",
    billing: "Billing",
    settings: "Settings",
    logout: "Log out",
    team: "Team",
    invite_users: "Invite users",
    email: "Email",
    message: "Message",
    more: "More",
    calendar: "Calendar",
    chat: "Chat",
    webhook: "Webhook",
    advanced: "Advanced...",
    new_team: "New Team",
    view: "View",
    status_bar: "Status Bar",
    activity_bar: "Activity Bar",
    panel: "Panel",
    position: "Position",
    top: "Top",
    bottom: "Bottom",
    right: "Right",
    left: "Left",
};

const AR: Labels = Labels {
    open: "افتح القائمة",
    account: "الحساب",
    profile: "الملف الشخصي",
    billing: "الفوترة",
    settings: "الإعدادات",
    logout: "تسجيل الخروج",
    team: "الفريق",
    invite_users: "دعوة المستخدمين",
    email: "البريد الإلكتروني",
    message: "رسالة",
    more: "المزيد",
    calendar: "تقويم",
    chat: "دردشة",
    webhook: "خطاف ويب",
    advanced: "متقدم...",
    new_team: "فريق جديد",
    view: "عرض",
    status_bar: "شريط الحالة",
    activity_bar: "شريط النشاط",
    panel: "اللوحة",
    position: "الموضع",
    top: "أعلى",
    bottom: "أسفل",
    right: "يمين",
    left: "يسار",
};

const HE: Labels = Labels {
    open: "פתח תפריט",
    account: "חשבון",
    profile: "פרופיל",
    billing: "חיוב",
    settings: "הגדרות",
    logout: "התנתק",
    team: "הצוות",
    invite_users: "הזמן משתמשים",
    email: "אימייל",
    message: "הודעה",
    more: "עוד",
    calendar: "יומן",
    chat: "צ'אט",
    webhook: "Webhook",
    advanced: "מתקדם...",
    new_team: "צוות חדש",
    view: "תצוגה",
    status_bar: "שורת סטטוס",
    activity_bar: "שורת פעילות",
    panel: "לוח",
    position: "מיקום",
    top: "למעלה",
    bottom: "למטה",
    right: "ימין",
    left: "שמאל",
};

fn rtl() -> View {
    localized(|language| {
        let labels = match language {
            "ar" => &AR,
            "he" => &HE,
            _ => &EN,
        };
        View::new().child(
            menu(
                labels.open,
                [
                    MenuEntry::new(labels.account)
                        .submenu([
                            icon(labels.profile, glyph::USER),
                            icon(labels.billing, glyph::CREDIT_CARD),
                            icon(labels.settings, glyph::SETTINGS),
                        ])
                        .width(MenuWidth::Narrow),
                    MenuEntry::separator(),
                    MenuEntry::label(labels.team),
                    MenuEntry::new(labels.team),
                    MenuEntry::new(labels.invite_users)
                        .submenu([
                            MenuEntry::new(labels.email),
                            MenuEntry::new(labels.message),
                            MenuEntry::new(labels.more).submenu([
                                MenuEntry::new(labels.calendar),
                                MenuEntry::new(labels.chat),
                                MenuEntry::separator(),
                                MenuEntry::new(labels.webhook),
                            ]),
                            MenuEntry::separator(),
                            MenuEntry::new(labels.advanced),
                        ])
                        .width(MenuWidth::Narrow),
                    shortcut(labels.new_team, "⌘+T"),
                    MenuEntry::separator(),
                    MenuEntry::label(labels.view),
                    MenuEntry::new(labels.status_bar).checkbox(true),
                    MenuEntry::new(labels.activity_bar).checkbox(false),
                    MenuEntry::new(labels.panel).checkbox(false),
                    MenuEntry::separator(),
                    MenuEntry::label(labels.position),
                    MenuEntry::new(labels.top).radio("position", false),
                    MenuEntry::new(labels.bottom).radio("position", true),
                    MenuEntry::new(labels.right).radio("position", false),
                    MenuEntry::new(labels.left).radio("position", false),
                    MenuEntry::separator(),
                    MenuEntry::new(labels.logout).destructive(),
                ],
            )
            .width(MenuWidth::Narrow)
            .align_end(language != "en"),
        )
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-dropdown-menu-rows.json"))
        .sample("demo", demo())
        .sample("basic", basic())
        .sample("submenu", submenu())
        .sample("shortcuts", shortcuts())
        .sample("icons", icons())
        .sample("checkboxes", checkboxes())
        .sample("checkboxes-icons", checkboxes_icons())
        .sample("radio-group", radio_group())
        .sample("radio-icons", radio_icons())
        .sample("destructive", destructive())
        .sample("avatar", avatar())
        .sample("complex", complex())
        .sample("rtl", rtl())
        .finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{overlay, Mikui};

    #[test]
    fn dropdown_menu_examples_lower_all_documented_triggers() {
        let app = Mikui::new().child(examples());
        let ordinary_triggers = app
            .tree()
            .nodes()
            .filter(|node| {
                overlay::is_trigger(app.tree(), node.id)
                    && matches!(node.kind, mikui_runtime::NodeKind::Button(_))
            })
            .count();
        assert_eq!(ordinary_triggers, 13);
    }
}
