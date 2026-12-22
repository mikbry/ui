//! The shared Mik/ui recipe for the Base UI Context Menu page.
use mikui_core::components::{context_menu::ContextEntry, ContextMenu, View};
use mikui_core::overlay::Side;

use super::viewer_icons::{document, TRASH};
use super::viewer_rows::Rows;
use super::viewer_rtl::localized;

const COPY: &str = r#"<path d="M10 8h10a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H10a2 2 0 0 1-2-2V10a2 2 0 0 1 2-2Z"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>"#;
const CUT: &str = r#"<circle cx="6" cy="6" r="3"/><path d="M8.12 8.12 12 12m8-8L8.12 15.88M14 14l6 6"/><circle cx="6" cy="18" r="3"/>"#;
const PASTE: &str = r#"<path d="M9 2h6a1 1 0 0 1 1 1v2a1 1 0 0 1-1 1H9a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1Z"/><path d="M8 4H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2m0-7V6a2 2 0 0 0-2-2h-2M9 14h12m-3-3 3 3-3 3"/>"#;
const PENCIL: &str = r#"<path d="M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.175a2 2 0 0 0-.526.938l-1.294 4.439a.5.5 0 0 0 .626.626l4.44-1.293a2 2 0 0 0 .938-.526ZM15 5l4 4"/>"#;
const SHARE: &str =
    r#"<path d="M12 16V3m-4 4 4-4 4 4"/><path d="M20 13v6a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2v-6"/>"#;
const LEFT: &str = r#"<path d="m12 19-7-7 7-7M19 12H5"/>"#;
const RIGHT: &str = r#"<path d="m12 5 7 7-7 7m-7-7h14"/>"#;
const RELOAD: &str = r#"<path d="M20 7v5h-5m5 0a8 8 0 1 0-2 5.29"/>"#;

fn command(label: &str) -> ContextEntry {
    ContextEntry::new(label)
}

fn shortcut(label: &str, key: &str) -> ContextEntry {
    command(label).shortcut(key)
}

fn menu(entries: impl IntoIterator<Item = ContextEntry>) -> ContextMenu {
    ContextMenu::new("Right click here")
        .surface(304, 171, "Long press here")
        .entries(entries)
}

fn navigation(shortcuts: bool) -> Vec<ContextEntry> {
    [("Back", "⌘["), ("Forward", "⌘]"), ("Reload", "⌘R")]
        .into_iter()
        .enumerate()
        .map(|(i, (name, key))| {
            if shortcuts {
                shortcut(name, key)
            } else {
                command(name)
            }
            .disabled(i == 1)
        })
        .collect()
}

fn tool_entries(labels: [&str; 5]) -> [ContextEntry; 5] {
    let [save, create, name, tools, delete] = labels;
    [
        command(save),
        command(create),
        command(name),
        command(tools).separated(),
        command(delete).destructive(true).separated(),
    ]
}

fn more_tools() -> ContextEntry {
    command("More Tools").submenu(tool_entries([
        "Save Page...",
        "Create Shortcut...",
        "Name Window...",
        "Developer Tools",
        "Delete",
    ]))
}

fn demo() -> ContextMenu {
    let mut entries = navigation(true);
    entries.extend([
        more_tools().submenu_width(176),
        command("Show Bookmarks").checkbox(true, true).separated(),
        command("Show Full URLs").checkbox(false, false),
        ContextEntry::heading("People").separated(),
        command("Pedro Duarte").radio("people", true, true),
        command("Colm Tuite").radio("people", false, true),
    ]);
    menu(entries).popup_width(192)
}

fn basic() -> ContextMenu {
    menu(navigation(false))
}

fn submenu() -> ContextMenu {
    menu([shortcut("Copy", "⌘C"), shortcut("Cut", "⌘X"), more_tools()])
}

fn shortcuts() -> ContextMenu {
    let mut entries = navigation(true);
    entries.extend([
        shortcut("Save", "⌘S").separated(),
        shortcut("Save As...", "⇧⌘S"),
    ]);
    menu(entries)
}

fn groups() -> ContextMenu {
    menu([
        ContextEntry::heading("File"),
        shortcut("New File", "⌘N"),
        shortcut("Open File", "⌘O"),
        shortcut("Save", "⌘S"),
        ContextEntry::heading("Edit").separated(),
        shortcut("Undo", "⌘Z"),
        shortcut("Redo", "⇧⌘Z"),
        shortcut("Cut", "⌘X").separated(),
        shortcut("Copy", "⌘C"),
        shortcut("Paste", "⌘V"),
        shortcut("Delete", "⌫").destructive(true).separated(),
    ])
}

fn icons() -> ContextMenu {
    menu([
        command("Copy").icon(document(COPY)),
        command("Cut").icon(document(CUT)),
        command("Paste").icon(document(PASTE)),
        command("Delete")
            .icon(document(TRASH))
            .destructive(true)
            .separated(),
    ])
}

fn checkboxes() -> ContextMenu {
    menu([
        command("Show Bookmarks Bar").checkbox(true, false),
        command("Show Full URLs").checkbox(false, false),
        command("Show Developer Tools").checkbox(true, false),
    ])
}

fn radio() -> ContextMenu {
    menu([
        ContextEntry::heading("People"),
        command("Pedro Duarte").radio("people", true, false),
        command("Colm Tuite").radio("people", false, false),
        ContextEntry::heading("Theme").separated(),
        command("Light").radio("theme", true, false),
        command("Dark").radio("theme", false, false),
        command("System").radio("theme", false, false),
    ])
}

fn destructive() -> ContextMenu {
    menu([
        command("Edit").icon(document(PENCIL)),
        command("Share").icon(document(SHARE)),
        command("Delete")
            .icon(document(TRASH))
            .destructive(true)
            .separated(),
    ])
}

fn sides() -> View {
    let trigger = |side, label| {
        ContextMenu::new(format!("Right click ({label})"))
            .surface(144, 81, format!("Long press ({label})"))
            .side(side)
            .entries([command("Back"), command("Forward"), command("Reload")])
    };
    View::new()
        .class("flex flex-col gap-4")
        .child(
            View::new()
                .class("flex gap-4")
                .child(trigger(Side::Top, "top"))
                .child(trigger(Side::Right, "right")),
        )
        .child(
            View::new()
                .class("flex gap-4")
                .child(trigger(Side::Bottom, "bottom"))
                .child(trigger(Side::Left, "left")),
        )
}

const EN: [&str; 15] = [
    "Right click here",
    "Long press here",
    "Navigation",
    "Back",
    "Forward",
    "Reload",
    "More Tools",
    "Save Page...",
    "Create Shortcut...",
    "Name Window...",
    "Developer Tools",
    "Delete",
    "Show Bookmarks",
    "Show Full URLs",
    "People",
];
const AR: [&str; 15] = [
    "انقر بزر الماوس الأيمن هنا",
    "اضغط مطولاً هنا",
    "التنقل",
    "رجوع",
    "تقدم",
    "إعادة تحميل",
    "المزيد من الأدوات",
    "حفظ الصفحة...",
    "إنشاء اختصار...",
    "تسمية النافذة...",
    "أدوات المطور",
    "حذف",
    "إظهار الإشارات المرجعية",
    "إظهار عناوين URL الكاملة",
    "الأشخاص",
];
const HE: [&str; 15] = [
    "לחץ לחיצה ימנית כאן",
    "לחץ לחיצה ארוכה כאן",
    "ניווט",
    "חזור",
    "קדימה",
    "רענן",
    "כלים נוספים",
    "שמור עמוד...",
    "צור קיצור דרך...",
    "שם חלון...",
    "כלי מפתח",
    "מחק",
    "הצג סימניות",
    "הצג כתובות URL מלאות",
    "אנשים",
];

fn rtl() -> View {
    localized(|language| {
        let words = match language {
            "ar" => AR,
            "he" => HE,
            _ => EN,
        };
        let [mouse, touch, nav, back, forward, reload, more, save, create, name, tools, delete, bookmarks, urls, people] =
            words;
        let menu = ContextMenu::new(mouse)
            .surface(304, 171, touch)
            .popup_width(192)
            .entries([
                command(nav).submenu_width(176).submenu([
                    shortcut(back, "⌘[").icon(document(LEFT)),
                    shortcut(forward, "⌘]").icon(document(RIGHT)).disabled(true),
                    shortcut(reload, "⌘R").icon(document(RELOAD)),
                ]),
                command(more)
                    .submenu_width(176)
                    .submenu(tool_entries([save, create, name, tools, delete])),
                command(bookmarks).checkbox(true, true).separated(),
                command(urls).checkbox(false, false),
                ContextEntry::heading(people).separated(),
                command("Pedro Duarte").radio("people", true, false),
                command("Colm Tuite").radio("people", false, false),
            ]);
        View::new()
            .class("flex flex-col items-center w-full")
            .child(menu)
    })
}

pub(crate) fn examples() -> View {
    Rows::new(include_str!("../viewer-context-menu-rows.json"))
        .sample("demo", demo())
        .sample("basic", basic())
        .sample("submenu", submenu())
        .sample("shortcuts", shortcuts())
        .sample("groups", groups())
        .sample("icons", icons())
        .sample("checkboxes", checkboxes())
        .sample("radio", radio())
        .sample("destructive", destructive())
        .sample("sides", sides())
        .sample("rtl", rtl())
        .finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_icons_are_valid_vector_documents() {
        for path in [COPY, CUT, PASTE, PENCIL, SHARE, LEFT, RIGHT, RELOAD, TRASH] {
            document(path);
        }
    }
}
