//! Both examples share one production navigation tree and the pinned destinations.
use super::{
    viewer_icons::{document, CHECK, ERROR},
    viewer_rows::Rows,
    viewer_rtl::localized,
};
use mikui_core::components::{
    Icon, IconLabel, NavigationMenu, NavigationMenuGroup, NavigationMenuLink, NavigationPanel, View,
};

// Lucide CircleDashed (ISC, see viewer-reference/LICENSE-lucide.txt).
const DASHED: &str = r#"<path d="M10.1 2.182a10 10 0 0 1 3.8 0"/><path d="M13.9 21.818a10 10 0 0 1-3.8 0"/><path d="M17.609 3.721a10 10 0 0 1 2.69 2.7"/><path d="M2.182 13.9a10 10 0 0 1 0-3.8"/><path d="M20.279 17.609a10 10 0 0 1-2.7 2.69"/><path d="M21.818 10.1a10 10 0 0 1 0 3.8"/><path d="M3.721 6.391a10 10 0 0 1 2.7-2.69"/><path d="M6.391 20.279a10 10 0 0 1-2.69-2.7"/>"#;

struct Labels {
    name: &'static str,
    getting_started: &'static str,
    components: &'static str,
    icons: &'static str,
    docs: &'static str,
    intro: [(&'static str, &'static str); 3],
    catalogue: [(&'static str, &'static str); 6],
    statuses: [&'static str; 3],
}
const ENGLISH: Labels = Labels {
    name: "Documentation",
    getting_started: "Getting started",
    components: "Components",
    icons: "With Icon",
    docs: "Docs",
    intro: [
        (
            "Introduction",
            "Re-usable components built with Tailwind CSS.",
        ),
        (
            "Installation",
            "How to install dependencies and structure your app.",
        ),
        (
            "Typography",
            "Styles for headings, paragraphs, lists...etc",
        ),
    ],
    catalogue: [
        (
            "Alert Dialog",
            "A modal dialog that interrupts the user with important content and expects a response.",
        ),
        (
            "Hover Card",
            "For sighted users to preview content available behind a link.",
        ),
        (
            "Progress",
            "Displays an indicator showing the completion progress of a task, typically displayed as a progress bar.",
        ),
        (
            "Scroll-area",
            "Visually or semantically separates content.",
        ),
        (
            "Tabs",
            "A set of layered sections of content—known as tab panels—that are displayed one at a time.",
        ),
        (
            "Tooltip",
            "A popup that displays information related to an element when the element receives keyboard focus or the mouse hovers over it.",
        ),
    ],
    statuses: ["Backlog", "To Do", "Done"],
};

const ARABIC: Labels = Labels {
    name: "الوثائق",
    getting_started: "البدء",
    components: "المكونات",
    icons: "مع أيقونة",
    docs: "الوثائق",
    intro: [
        (
            "مقدمة",
            "مكونات قابلة لإعادة الاستخدام مبنية باستخدام Tailwind CSS.",
        ),
        (
            "التثبيت",
            "كيفية تثبيت التبعيات وتنظيم تطبيقك.",
        ),
        (
            "الطباعة",
            "أنماط للعناوين والفقرات والقوائم...إلخ",
        ),
    ],
    catalogue: [
        (
            "حوار التنبيه",
            "حوار نافذة يقطع المستخدم بمحتوى مهم ويتوقع استجابة.",
        ),
        (
            "بطاقة التحويم",
            "للمستخدمين المبصرين لمعاينة المحتوى المتاح خلف الرابط.",
        ),
        (
            "التقدم",
            "يعرض مؤشرًا يوضح تقدم إتمام المهمة، عادةً يتم عرضه كشريط تقدم.",
        ),
        (
            "منطقة التمرير",
            "يفصل المحتوى بصريًا أو دلاليًا.",
        ),
        (
            "التبويبات",
            "مجموعة من أقسام المحتوى المتعددة الطبقات—المعروفة بألواح التبويب—التي يتم عرضها واحدة في كل مرة.",
        ),
        (
            "تلميح",
            "نافذة منبثقة تعرض معلومات متعلقة بعنصر عندما يتلقى العنصر التركيز على لوحة المفاتيح أو عند تحويم الماوس فوقه.",
        ),
    ],
    statuses: ["قائمة الانتظار", "المهام", "منجز"],
};

const HEBREW: Labels = Labels {
    name: "תיעוד",
    getting_started: "התחלה",
    components: "רכיבים",
    icons: "עם אייקון",
    docs: "תיעוד",
    intro: [
        (
            "הקדמה",
            "רכיבים לשימוש חוזר שנבנו עם Tailwind CSS.",
        ),
        (
            "התקנה",
            "כיצד להתקין תלויות ולבנות את האפליקציה שלך.",
        ),
        (
            "טיפוגרפיה",
            "סגנונות לכותרות, פסקאות, רשימות...וכו'",
        ),
    ],
    catalogue: [
        (
            "דיאלוג התראה",
            "דיאלוג מודאלי שמפריע למשתמש עם תוכן חשוב ומצפה לתגובה.",
        ),
        (
            "כרטיס ריחוף",
            "למשתמשים רואים כדי להציג תצוגה מקדימה של תוכן זמין מאחורי קישור.",
        ),
        (
            "התקדמות",
            "מציג אינדיקטור המציג את התקדמות ההשלמה של משימה, בדרך כלל מוצג כסרגל התקדמות.",
        ),
        (
            "אזור גלילה",
            "מפריד תוכן חזותית או סמנטית.",
        ),
        (
            "כרטיסיות",
            "קבוצה של חלקי תוכן מרובדים—המכונים לוחות כרטיסיות—המוצגים אחד בכל פעם.",
        ),
        (
            "טולטיפ",
            "חלון קופץ המציג מידע הקשור לאלמנט כאשר האלמנט מקבל מיקוד מקלדת או כאשר העכבר מרחף מעליו.",
        ),
    ],
    statuses: ["רשימת המתנה", "לעשות", "הושלם"],
};

fn menu(labels: &Labels) -> NavigationMenu {
    let destination = |((title, description), href)| {
        NavigationMenuLink::new(title, href).description(description)
    };
    let introduction = labels
        .intro
        .into_iter()
        .zip(["/docs", "/docs/installation", "/docs/primitives/typography"])
        .map(destination);
    let components = labels
        .catalogue
        .into_iter()
        .zip([
            "/docs/primitives/alert-dialog",
            "/docs/primitives/hover-card",
            "/docs/primitives/progress",
            "/docs/primitives/scroll-area",
            "/docs/primitives/tabs",
            "/docs/primitives/tooltip",
        ])
        .map(destination);
    let statuses = labels
        .statuses
        .into_iter()
        .zip([ERROR, DASHED, CHECK])
        .map(|(name, paths)| {
            NavigationMenuLink::new(name, "#")
                .icon(Icon::from_document(document(paths), IconLabel::Decorative))
        });
    NavigationMenu::new(labels.name)
        .group(NavigationMenuGroup::new(labels.getting_started).links(introduction))
        .group(
            NavigationMenuGroup::new(labels.components)
                .layout(NavigationPanel::Grid)
                .links(components),
        )
        .group(
            NavigationMenuGroup::new(labels.icons)
                .layout(NavigationPanel::Compact)
                .links(statuses),
        )
        .link(NavigationMenuLink::new(labels.docs, "/docs"))
}

fn demo() -> NavigationMenu {
    menu(&ENGLISH)
}

fn rtl() -> View {
    localized(|lang| {
        menu(match lang {
            "en" => &ENGLISH,
            "he" => &HEBREW,
            _ => &ARABIC,
        })
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-navigation-menu-rows.json"))
        .sample("demo", demo())
        .sample("rtl", rtl())
        .finish()
}

#[cfg(test)]
mod tests {
    use mikui_core::{
        components::{overlay, Mikui},
        headless::link::Link,
    };

    #[test]
    fn both_menus_mount_timed_triggers_and_real_link_destinations() {
        let app = Mikui::new().child(super::examples());
        let tree = app.tree();
        let triggers = overlay::hover_triggers(tree);
        assert_eq!(triggers.len(), 6);
        for trigger in triggers {
            assert!(overlay::routed(tree, trigger));
            assert!(!overlay::preview_on_focus(tree, trigger));
        }
        let links = tree
            .nodes()
            .filter_map(|n| tree.binding::<Link>(n.id))
            .collect::<Vec<_>>();
        assert_eq!(links.len(), 26);
        assert_eq!(links.iter().filter(|link| link.href == "/docs").count(), 4);
        assert_eq!(links.iter().filter(|link| link.href == "#").count(), 6);
    }
}
