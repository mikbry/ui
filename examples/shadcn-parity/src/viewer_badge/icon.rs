use mikui::{parse_svg, Badge, BadgeVariant, ButtonIconPosition, View};

pub fn icon() -> View {
    // Icon "badge-check": Lucide, ISC.
    const BADGE_CHECK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3.85 8.62a4 4 0 0 1 4.78-4.77 4 4 0 0 1 6.74 0 4 4 0 0 1 4.78 4.78 4 4 0 0 1 0 6.74 4 4 0 0 1-4.77 4.78 4 4 0 0 1-6.75 0 4 4 0 0 1-4.78-4.77 4 4 0 0 1 0-6.76Z"/><path d="m9 12 2 2 4-4"/></svg>"#;
    // Icon "bookmark": Lucide, ISC.
    const BOOKMARK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m19 21-7-4-7 4V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v16z"/></svg>"#;
    View::new()
        .class("w-full flex flex-wrap items-center justify-center gap-2")
        .child(
            Badge::new("Verified")
                .variant(BadgeVariant::Secondary)
                .nova()
                .icon(
                    ButtonIconPosition::Start,
                    parse_svg(BADGE_CHECK).expect("a valid icon"),
                ),
        )
        .child(
            Badge::new("Bookmark")
                .variant(BadgeVariant::Outline)
                .nova()
                .icon(
                    ButtonIconPosition::End,
                    parse_svg(BOOKMARK).expect("a valid icon"),
                ),
        )
}
