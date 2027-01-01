use mikui::{
    parse_svg, Button, ButtonSize, ButtonVariant, Card, CardContent, CardFooter, CardHeader,
    CardSize, Icon, IconLabel, Text, View,
};

pub fn small() -> Card {
    // Icon "chevron-right": Lucide, ISC.
    const CHEVRON_RIGHT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#;
    let bullets = [
        "Choose a schedule (daily, or weekly).",
        "Send to channels or specific teammates.",
        "Include charts, tables, and key metrics.",
    ]
    .into_iter()
    .fold(CardContent::new().class("gap-2 py-2"), |content, label| {
        content.child(
            View::new()
                .class("flex gap-2")
                .child(
                    Icon::from_document(
                        parse_svg(CHEVRON_RIGHT).expect("a valid icon"),
                        IconLabel::Decorative,
                    )
                    .class("shrink-0 text-muted-foreground"),
                )
                .child(Text::new(label).class("text-sm")),
        )
    });
    Card::new()
        .class("w-full max-w-80")
        .size(CardSize::Sm)
        .heading(CardHeader::new(
            "Scheduled reports",
            "Weekly snapshots. No more manual exports.",
        ))
        .content(bullets)
        .footer(
            CardFooter::new()
                .class("flex-col gap-2")
                .child(
                    Button::new("Set up scheduled reports")
                        .variant(ButtonVariant::Primary)
                        .size(ButtonSize::Sm)
                        .on_press(|| {})
                        .class("w-full"),
                )
                .child(
                    Button::new("See what's new")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .on_press(|| {})
                        .class("w-full"),
                ),
        )
}
