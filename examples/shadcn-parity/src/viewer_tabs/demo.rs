use mikui::{Card, CardContent, CardHeader, Tabs, Text};

/// The reference's `CardContent` classes, on the text: `Text` has a colour of its own.
const CARD_TEXT: &str = "text-sm text-muted-foreground";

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

pub fn demo() -> Tabs {
    ENGLISH
        .into_iter()
        .fold(Tabs::new(), |tabs, [label, description, text]| {
            let card = Card::new()
                .heading(CardHeader::new(label, description))
                .content(CardContent::new().child(Text::new(text).class(CARD_TEXT)));
            tabs.tab(label, card)
        })
        .class("w-100")
}
