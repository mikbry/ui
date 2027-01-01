use mikui::{parse_svg, TabItem, Tabs};

pub fn icons() -> Tabs {
    // Icon "app-window": Lucide, ISC. The parser takes no `rx`: the rounded `rect` is a path.
    const APP_WINDOW: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z"/><path d="M10 4v4"/><path d="M2 8h20"/><path d="M6 4v4"/></svg>"#;
    // Icon "code": Lucide, ISC.
    const CODE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="16 18 22 12 16 6"/><polyline points="8 6 2 12 8 18"/></svg>"#;
    Tabs::new()
        .item(TabItem::new("Preview").icon(parse_svg(APP_WINDOW).expect("a valid icon")))
        .item(TabItem::new("Code").icon(parse_svg(CODE).expect("a valid icon")))
}
