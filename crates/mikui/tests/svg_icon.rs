//! A program that uses only `mikui` makes an icon from SVG text (#1435).

use mikui::prelude::*;

// The shape of a Lucide icon, without the `class` of its files.
const CHECK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"#;

#[test]
fn parsed_svg_text_is_an_icon_of_a_button_and_of_icon() {
    let document = parse_svg(CHECK).expect("the icon is in the subset");
    assert_eq!(document.shapes.len(), 1);
    let _button = Button::new("Save").icon(ButtonIconPosition::Start, document.clone());
    let _icon = Icon::from_document(document, IconLabel::Decorative);
}

#[test]
fn a_wrong_svg_is_an_svg_error() {
    let error: SvgError = parse_svg("<svg").expect_err("not well-formed");
    assert!(matches!(error, SvgError::Xml(_)), "{error}");
}
