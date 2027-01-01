use mikui::{
    page_query, replace_page_query, Card, CardContent, CardHeader, Direction, Select, SelectOption,
    Tabs, Text, View,
};

/// The reference's `CardContent` classes, on the text: `Text` has a colour of its own.
const CARD_TEXT: &str = "text-sm text-muted-foreground";

const LANGUAGES: [(&str, &str); 3] = [
    ("en", "English"),
    ("ar", "Arabic (العربية)"),
    ("he", "Hebrew (עברית)"),
];
/// Arabic, when the address names no language.
const DEFAULT_LANGUAGE: usize = 1;

/// The label, the card's description and the card's text of each tab.
const ENGLISH: [[&str; 3]; 4] = [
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

const ARABIC: [[&str; 3]; 4] = [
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

const HEBREW: [[&str; 3]; 4] = [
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

pub fn rtl() -> View {
    let index = language_index(&page_query());
    let (panels, direction) = match LANGUAGES[index].0 {
        "he" => (HEBREW, Direction::Rtl),
        "ar" => (ARABIC, Direction::Rtl),
        _ => (ENGLISH, Direction::Ltr),
    };
    let picker = Select::new()
        .aria_label("Language")
        .id("language-selector")
        // One group without a heading, as the reference has it.
        .group(
            "",
            LANGUAGES
                .iter()
                .map(|&(code, name)| SelectOption::new(code, name)),
        )
        .class("w-36")
        .small(true)
        .selected(index)
        .on_change(select_language);
    View::new()
        .class("w-full flex flex-col items-center gap-2")
        .child(picker)
        .child(
            View::new()
                .class("w-full flex flex-col items-center")
                .direction(direction)
                .child(
                    View::new()
                        .class("w-full flex flex-col items-center")
                        .child(carded(panels).class("w-full max-w-sm")),
                ),
        )
}

/// One tab for each panel. A card's title is the label of its tab.
fn carded(panels: [[&str; 3]; 4]) -> Tabs {
    panels
        .into_iter()
        .fold(Tabs::new(), |tabs, [label, description, text]| {
            let card = Card::new()
                .heading(CardHeader::new(label, description))
                .content(CardContent::new().child(Text::new(text).class(CARD_TEXT)));
            tabs.tab(label, card)
        })
}

fn language_index(query: &str) -> usize {
    query
        .trim_start_matches('?')
        .split('&')
        .find_map(|pair| pair.strip_prefix("lang="))
        .and_then(|code| LANGUAGES.iter().position(|language| language.0 == code))
        .unwrap_or(DEFAULT_LANGUAGE)
}

/// Puts the language into the address, which loads the page again in it.
fn select_language(index: usize) {
    let query = page_query();
    if index == language_index(&query) {
        return;
    }
    let mut params: Vec<_> = query
        .trim_start_matches('?')
        .split('&')
        .filter(|pair| !pair.is_empty() && *pair != "lang" && !pair.starts_with("lang="))
        .collect();
    let selection = format!("lang={}", LANGUAGES[index].0);
    params.push(&selection);
    replace_page_query(&format!("?{}", params.join("&")));
}
