//! The six Tabs examples, composed as the pinned reference composes them.
use mikui_core::components::{
    Card, CardContent, CardHeader, TabItem, Tabs, TabsOrientation, TabsVariant, Text, View,
};

use super::{
    viewer_icons::{document, APP_WINDOW, CODE},
    viewer_rows::Rows,
    viewer_rtl::localized,
};

/// The reference's `CardContent` classes, on the text: `Text` has a colour of its own.
const CARD_TEXT: &str = "text-sm text-muted-foreground";

/// The label, the card's description and the card's text of one tab.
type Panel = [&'static str; 3];

const ENGLISH: [Panel; 4] = [
    [
        "Overview",
        "View your key metrics and recent project activity. Track progress across all your active projects.",
        "You have 12 active projects and 3 pending tasks.",
    ],
    [
        "Analytics",
        "Track performance and user engagement metrics. Monitor trends and identify growth opportunities.",
        "Page views are up 25% compared to last month.",
    ],
    [
        "Reports",
        "Generate and download your detailed reports. Export data in multiple formats for analysis.",
        "You have 5 reports ready and available to export.",
    ],
    [
        "Settings",
        "Manage your account preferences and options. Customize your experience to fit your needs.",
        "Configure notifications, security, and themes.",
    ],
];

const ARABIC: [Panel; 4] = [
    [
        "نظرة عامة",
        "عرض مقاييسك الرئيسية وأنشطة المشروع الأخيرة. تتبع التقدم عبر جميع مشاريعك النشطة.",
        "لديك ١٢ مشروعًا نشطًا و٣ مهام معلقة.",
    ],
    [
        "التحليلات",
        "تتبع مقاييس الأداء ومشاركة المستخدمين. راقب الاتجاهات وحدد فرص النمو.",
        "زادت مشاهدات الصفحة بنسبة ٢٥٪ مقارنة بالشهر الماضي.",
    ],
    [
        "التقارير",
        "إنشاء وتنزيل تقاريرك التفصيلية. تصدير البيانات بتنسيقات متعددة للتحليل.",
        "لديك ٥ تقارير جاهزة ومتاحة للتصدير.",
    ],
    [
        "الإعدادات",
        "إدارة تفضيلات حسابك وخياراته. تخصيص تجربتك لتناسب احتياجاتك.",
        "تكوين الإشعارات والأمان والسمات.",
    ],
];

const HEBREW: [Panel; 4] = [
    [
        "סקירה כללית",
        "הצג את המדדים העיקריים שלך ופעילות הפרויקט האחרונה. עקוב אחר התקדמות בכל הפרויקטים הפעילים שלך.",
        "יש לך 12 פרויקטים פעילים ו-3 משימות ממתינות.",
    ],
    [
        "אנליטיקה",
        "עקוב אחר ביצועים ומדדי מעורבות משתמשים. עקוב אחר מגמות וזהה הזדמנויות צמיחה.",
        "צפיות בדף עלו ב-25% בהשוואה לחודש שעבר.",
    ],
    [
        "דוחות",
        "צור והורד את הדוחות המפורטים שלך. ייצא נתונים בפורמטים מרובים לניתוח.",
        "יש לך 5 דוחות מוכנים וזמינים לייצוא.",
    ],
    [
        "הגדרות",
        "נהל את העדפות החשבון והאפשרויות שלך. התאם אישית את החוויה שלך כך שתתאים לצרכים שלך.",
        "הגדר התראות, אבטחה וערכות נושא.",
    ],
];

/// One tab for each panel. A card's title is the label of its tab.
fn carded(panels: &[Panel; 4]) -> Tabs {
    panels
        .iter()
        .fold(Tabs::new(), |tabs, &[label, description, text]| {
            let card = Card::new()
                .heading(CardHeader::new(label, description))
                .content(CardContent::new().child(Text::new(text).class(CARD_TEXT)));
            tabs.tab(label, card)
        })
}

fn demo() -> Tabs {
    carded(&ENGLISH).class("w-100")
}

fn line() -> Tabs {
    ["Overview", "Analytics", "Reports"]
        .into_iter()
        .fold(Tabs::new().variant(TabsVariant::Line), |tabs, label| {
            tabs.item(TabItem::new(label))
        })
}

fn vertical() -> Tabs {
    ["Account", "Password", "Notifications"].into_iter().fold(
        Tabs::new().orientation(TabsOrientation::Vertical),
        |tabs, label| tabs.item(TabItem::new(label)),
    )
}

fn disabled() -> Tabs {
    Tabs::new()
        .item(TabItem::new("Home"))
        .item(TabItem::new("Disabled").disabled(true))
}

fn icons() -> Tabs {
    Tabs::new()
        .item(TabItem::new("Preview").icon(document(APP_WINDOW)))
        .item(TabItem::new("Code").icon(document(CODE)))
}

fn rtl() -> View {
    localized(|language| {
        let panels = match language {
            "he" => &HEBREW,
            "ar" => &ARABIC,
            _ => &ENGLISH,
        };
        View::new()
            .class("w-full flex flex-col items-center")
            .child(carded(panels).class("w-full max-w-sm"))
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-tabs-rows.json"))
        .sample("demo", demo())
        .sample("line", line())
        .sample("vertical", vertical())
        .sample("disabled", disabled())
        .sample("icons", icons())
        .sample("rtl", rtl())
        .finish()
}
