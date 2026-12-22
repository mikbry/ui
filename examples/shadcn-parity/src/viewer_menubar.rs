//! Shared compositions for the pinned Base UI Menubar examples.

use mikui_core::components::{
    dropdown_menu::{MenuEntry, MenuWidth},
    menubar::MenubarPanel,
    Menubar, View,
};

use super::{
    viewer_icons::document,
    viewer_menubar_icons::{FILE, FOLDER, HELP, SAVE, SETTINGS, TRASH},
    viewer_rows::Rows,
    viewer_rtl::localized,
};

struct DocumentCopy {
    name: &'static str,
    file: FileCopy,
    edit: EditCopy,
    view: ViewCopy,
    profiles: ProfileCopy,
}

struct FileCopy {
    name: &'static str,
    new_tab: &'static str,
    new_window: &'static str,
    incognito: &'static str,
    share: &'static str,
    share_options: [&'static str; 3],
    print: &'static str,
}

struct EditCopy {
    name: &'static str,
    undo: &'static str,
    redo: &'static str,
    find: &'static str,
    search_web: &'static str,
    find_options: [&'static str; 3],
    clipboard: [&'static str; 3],
}

struct ViewCopy {
    name: &'static str,
    bookmarks: &'static str,
    full_urls: &'static str,
    reload: &'static str,
    force_reload: &'static str,
    toggle_fullscreen: &'static str,
    hide_sidebar: &'static str,
}

struct ProfileCopy {
    name: &'static str,
    users: [&'static str; 3],
    edit: &'static str,
    add: &'static str,
}

const USERS: [&str; 3] = ["Andy", "Benoit", "Luis"];
const ENGLISH: DocumentCopy = DocumentCopy {
    name: "Application menu",
    file: FileCopy {
        name: "File",
        new_tab: "New Tab",
        new_window: "New Window",
        incognito: "New Incognito Window",
        share: "Share",
        share_options: ["Email link", "Messages", "Notes"],
        print: "Print...",
    },
    edit: EditCopy {
        name: "Edit",
        undo: "Undo",
        redo: "Redo",
        find: "Find",
        search_web: "Search the web",
        find_options: ["Find...", "Find Next", "Find Previous"],
        clipboard: ["Cut", "Copy", "Paste"],
    },
    view: ViewCopy {
        name: "View",
        bookmarks: "Bookmarks Bar",
        full_urls: "Full URLs",
        reload: "Reload",
        force_reload: "Force Reload",
        toggle_fullscreen: "Toggle Fullscreen",
        hide_sidebar: "Hide Sidebar",
    },
    profiles: ProfileCopy {
        name: "Profiles",
        users: USERS,
        edit: "Edit...",
        add: "Add Profile...",
    },
};

const ARABIC: DocumentCopy = DocumentCopy {
    name: "قائمة التطبيق",
    file: FileCopy {
        name: "ملف",
        new_tab: "علامة تبويب جديدة",
        new_window: "نافذة جديدة",
        incognito: "نافذة التصفح المتخفي الجديدة",
        share: "مشاركة",
        share_options: ["رابط البريد الإلكتروني", "الرسائل", "الملاحظات"],
        print: "طباعة...",
    },
    edit: EditCopy {
        name: "تعديل",
        undo: "تراجع",
        redo: "إعادة",
        find: "بحث",
        search_web: "البحث على الويب",
        find_options: ["بحث...", "البحث التالي", "البحث السابق"],
        clipboard: ["قص", "نسخ", "لصق"],
    },
    view: ViewCopy {
        name: "عرض",
        bookmarks: "شريط الإشارات المرجعية",
        full_urls: "عناوين URL الكاملة",
        reload: "إعادة تحميل",
        force_reload: "إعادة تحميل قسري",
        toggle_fullscreen: "تبديل وضع ملء الشاشة",
        hide_sidebar: "إخفاء الشريط الجانبي",
    },
    profiles: ProfileCopy {
        name: "الملفات الشخصية",
        users: USERS,
        edit: "تعديل...",
        add: "إضافة ملف شخصي...",
    },
};

const HEBREW: DocumentCopy = DocumentCopy {
    name: "תפריט היישום",
    file: FileCopy {
        name: "קובץ",
        new_tab: "כרטיסייה חדשה",
        new_window: "חלון חדש",
        incognito: "חלון גלישה בסתר חדש",
        share: "שתף",
        share_options: ["קישור אימייל", "הודעות", "הערות"],
        print: "הדפס...",
    },
    edit: EditCopy {
        name: "ערוך",
        undo: "בטל",
        redo: "בצע שוב",
        find: "מצא",
        search_web: "חפש באינטרנט",
        find_options: ["מצא...", "מצא הבא", "מצא הקודם"],
        clipboard: ["גזור", "העתק", "הדבק"],
    },
    view: ViewCopy {
        name: "תצוגה",
        bookmarks: "סרגל סימניות",
        full_urls: "כתובות URL מלאות",
        reload: "רענן",
        force_reload: "רענן בכוח",
        toggle_fullscreen: "החלף מסך מלא",
        hide_sidebar: "הסתר סרגל צד",
    },
    profiles: ProfileCopy {
        name: "פרופילים",
        users: USERS,
        edit: "ערוך...",
        add: "הוסף פרופיל...",
    },
};

fn menu(label: &str, entries: impl IntoIterator<Item = MenuEntry>) -> MenubarPanel {
    MenubarPanel::new(label).entries(entries)
}

fn shortcut(label: &str, chord: &str) -> MenuEntry {
    MenuEntry::new(label).shortcut(chord)
}

fn share(copy: &FileCopy) -> MenuEntry {
    MenuEntry::new(copy.share).submenu(copy.share_options.map(MenuEntry::new))
}

fn find(copy: &EditCopy, include_web: bool) -> MenuEntry {
    let mut entries = Vec::new();
    if include_web {
        entries.push(MenuEntry::new(copy.search_web));
        entries.push(MenuEntry::separator());
    }
    entries.extend(copy.find_options.map(MenuEntry::new));
    MenuEntry::new(copy.find).submenu(entries)
}

fn edit(copy: &EditCopy, include_web: bool) -> MenubarPanel {
    let [cut, copy_label, paste] = copy.clipboard;
    menu(
        copy.name,
        [
            shortcut(copy.undo, "⌘Z"),
            shortcut(copy.redo, "⇧⌘Z"),
            MenuEntry::separator(),
            find(copy, include_web),
            MenuEntry::separator(),
            MenuEntry::new(cut),
            MenuEntry::new(copy_label),
            MenuEntry::new(paste),
        ],
    )
}

fn users(copy: &ProfileCopy, fixed: bool) -> Vec<MenuEntry> {
    copy.users
        .into_iter()
        .enumerate()
        .map(|(index, user)| {
            let entry = MenuEntry::new(user).radio("user", index == 1);
            if fixed {
                entry.fixed_check()
            } else {
                entry
            }
        })
        .collect()
}

fn profiles(copy: &ProfileCopy, fixed: bool, separate_actions: bool) -> MenubarPanel {
    let mut entries = users(copy, fixed);
    entries.push(MenuEntry::separator());
    entries.push(MenuEntry::new(copy.edit).inset());
    if separate_actions {
        entries.push(MenuEntry::separator());
    }
    entries.push(MenuEntry::new(copy.add).inset());
    menu(copy.name, entries)
}

fn view_menu(copy: &ViewCopy) -> MenubarPanel {
    menu(
        copy.name,
        [
            MenuEntry::new(copy.bookmarks).checkbox(false),
            MenuEntry::new(copy.full_urls).checkbox(true).fixed_check(),
            MenuEntry::separator(),
            shortcut(copy.reload, "⌘R").inset(),
            shortcut(copy.force_reload, "⇧⌘R").disabled(true).inset(),
            MenuEntry::separator(),
            MenuEntry::new(copy.toggle_fullscreen).inset(),
            MenuEntry::separator(),
            MenuEntry::new(copy.hide_sidebar).inset(),
        ],
    )
    .width(MenuWidth::Wide)
}

fn document_menu(copy: &DocumentCopy, fixed_profiles: bool) -> Menubar {
    let file = &copy.file;
    Menubar::new(copy.name)
        .dropdown(menu(
            file.name,
            [
                shortcut(file.new_tab, "⌘T"),
                shortcut(file.new_window, "⌘N"),
                MenuEntry::new(file.incognito).disabled(true),
                MenuEntry::separator(),
                share(file),
                MenuEntry::separator(),
                shortcut(file.print, "⌘P"),
            ],
        ))
        .dropdown(edit(&copy.edit, true))
        .dropdown(view_menu(&copy.view))
        .dropdown(profiles(&copy.profiles, fixed_profiles, true))
}

fn demo() -> Menubar {
    document_menu(&ENGLISH, true)
}

fn checkbox() -> Menubar {
    Menubar::new("View and formatting menu")
        .dropdown(
            menu(
                "View",
                [
                    MenuEntry::new("Always Show Bookmarks Bar").checkbox(false),
                    MenuEntry::new("Always Show Full URLs")
                        .checkbox(true)
                        .fixed_check(),
                    MenuEntry::separator(),
                    shortcut("Reload", "⌘R").inset(),
                    shortcut("Force Reload", "⇧⌘R").disabled(true).inset(),
                ],
            )
            .width(MenuWidth::ExtraLarge),
        )
        .dropdown(menu(
            "Format",
            [
                MenuEntry::new("Strikethrough").checkbox(true).fixed_check(),
                MenuEntry::new("Code").checkbox(false),
                MenuEntry::new("Superscript").checkbox(false),
            ],
        ))
}

fn radio() -> Menubar {
    Menubar::new("Profiles and theme menu")
        .dropdown(profiles(&ENGLISH.profiles, false, false))
        .dropdown(menu(
            "Theme",
            ["Light", "Dark", "System"]
                .map(|label| MenuEntry::new(label).radio("theme", label == "System")),
        ))
}

fn submenu() -> Menubar {
    Menubar::new("File and edit menu")
        .dropdown(menu(
            "File",
            [
                share(&ENGLISH.file),
                MenuEntry::separator(),
                shortcut("Print...", "⌘P"),
            ],
        ))
        .dropdown(edit(&ENGLISH.edit, false))
}

fn glyph(label: &str, path: &str) -> MenuEntry {
    MenuEntry::new(label).icon(document(path))
}

fn icons() -> Menubar {
    Menubar::new("File and more menu")
        .dropdown(menu(
            "File",
            [
                glyph("New File", FILE).shortcut("⌘N"),
                glyph("Open Folder", FOLDER),
                MenuEntry::separator(),
                glyph("Save", SAVE).shortcut("⌘S"),
            ],
        ))
        .dropdown(menu(
            "More",
            [
                glyph("Settings", SETTINGS),
                glyph("Help", HELP),
                MenuEntry::separator(),
                glyph("Delete", TRASH).destructive(),
            ],
        ))
}

fn rtl() -> View {
    localized(|language| {
        let copy = match language {
            "en" => &ENGLISH,
            "he" => &HEBREW,
            _ => &ARABIC,
        };
        document_menu(copy, false)
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-menubar-rows.json"))
        .sample("demo", demo())
        .sample("checkbox", checkbox())
        .sample("radio", radio())
        .sample("submenu", submenu())
        .sample("icons", icons())
        .sample("rtl", rtl())
        .finish()
}

#[test]
fn shared_menubar_examples_mount_six_independent_bars() {
    use mikui_core::components::Mikui;
    use mikui_runtime::view_geometry::ElementAttributes;

    let app = Mikui::new().child(examples());
    let tree = app.tree();
    let bars: Vec<_> = tree
        .nodes()
        .filter(|node| {
            tree.presentation::<ElementAttributes>(node.id)
                .is_some_and(|attrs| {
                    attrs
                        .0
                        .iter()
                        .any(|(name, value)| *name == "role" && value == "menubar")
                })
        })
        .collect();
    assert_eq!(bars.len(), 6);
    let localized_parent = bars[5].parent.expect("localized direction wrapper");
    // The full-width direction wrapper must size the bar directly.
    assert!(tree.local_direction(localized_parent).is_some());
}
