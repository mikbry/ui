use mikui::{parse_svg, Spinner, View};

// Icon "loader": Lucide, ISC.
const LOADER: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2v4"/><path d="m16.2 7.8 2.9-2.9"/><path d="M18 12h4"/><path d="m16.2 16.2 2.9 2.9"/><path d="M12 18v4"/><path d="m4.9 19.1 2.9-2.9"/><path d="M2 12h4"/><path d="m4.9 4.9 2.9 2.9"/></svg>"#;

pub fn custom() -> View {
    View::new()
        .class("flex items-center gap-4")
        .child(Spinner::new().icon(parse_svg(LOADER).expect("a valid icon")))
}
