use mikui::{parse_svg, Badge, BadgeVariant, ButtonIconPosition};

pub fn link() -> Badge {
    // Icon "arrow-up-right": Lucide, ISC.
    const ARROW_UP_RIGHT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M7 7h10v10M7 17 17 7"/></svg>"#;
    Badge::new("Open Link")
        .variant(BadgeVariant::Default)
        .nova()
        .link("#link")
        .icon(
            ButtonIconPosition::End,
            parse_svg(ARROW_UP_RIGHT).expect("a valid icon"),
        )
}
