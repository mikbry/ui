//! Project recipe colors to CSS, retaining live theme variables.

use mikui_style::{
    recipe::{Color, Token},
    ColorTokens,
};
use wasm_bindgen::JsValue;
use web_sys::CssStyleDeclaration;

pub(super) fn set_color(
    style: &CssStyleDeclaration,
    property: &str,
    color: Color,
    dark: bool,
) -> Result<(), JsValue> {
    style.set_property(property, &css_color(color, dark))
}

pub(super) fn css_color(color: Color, dark: bool) -> String {
    let tokens = if dark {
        ColorTokens::dark()
    } else {
        ColorTokens::light()
    };
    let token = |name: Token| {
        let c = name.get(&tokens);
        format!(
            "var({}, oklch({} {} {} / {}))",
            name.property(),
            c.l,
            c.c,
            c.h,
            c.alpha
        )
    };
    match color {
        Color::Transparent => "transparent".to_owned(),
        Color::Token(name) => token(name),
        Color::Tint(name, fraction) => {
            format!(
                "color-mix(in srgb, {} {}%, transparent)",
                token(name),
                fraction * 100.0
            )
        }
        Color::Mix(base, other, fraction) => {
            format!(
                "color-mix(in oklch, {}, {} {}%)",
                token(base),
                token(other),
                fraction * 100.0
            )
        }
        Color::Srgb([red, green, blue]) => format!("rgb({red} {green} {blue})"),
        Color::Srgba([red, green, blue], alpha) => format!("rgb({red} {green} {blue} / {alpha})"),
    }
}
