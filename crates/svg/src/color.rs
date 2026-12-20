//! Hand-written color value parser for the sanitized subset (#201, #326).
//!
//! Three syntaxes are accepted: hex (`#rgb`, `#rrggbb`), functional
//! `rgb()`/`rgba()`, and a named-color keyword. #201
//! deferred the named-color table ("far more surface than the subset
//! needs"), but it turned out cheap to add later exactly as that issue's
//! own scoping note anticipated — one more match arm, no new dependency —
//! so #326 adds the complete standard CSS/SVG keyword table (the 147
//! classic X11-derived names, `transparent`, and `rebeccapurple`) rather
//! than an arbitrary smaller subset of it.

/// A straight-alpha color in `[0.0, 1.0]` per channel, matching the
/// convention `mikui_graphics::types::Color` already uses for its RGBA fields
/// (this crate does not depend on `mikui-graphics`, so it defines its own).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const BLACK: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };

    /// Return this color with its alpha multiplied by `opacity`, clamped to
    /// `[0, 1]`. Used to fold an element's/group's accumulated `opacity`
    /// into a resolved paint color.
    pub fn with_opacity_multiplied(self, opacity: f32) -> Self {
        Self {
            a: (self.a * opacity.clamp(0.0, 1.0)).clamp(0.0, 1.0),
            ..self
        }
    }
}

/// Parse a CSS/SVG color value: `#rgb`, `#rrggbb`, `rgb(r, g, b)`,
/// `rgba(r, g, b, a)`, or a named-color keyword (see the private
/// `named_color` helper below).
/// Channel components may be `0-255` integers or `0-100%` percentages
/// (per-call, components may mix either convention — SVG allows it); alpha
/// may be `0-1` or `0-100%`. Returns `None` on any syntax outside this
/// grammar (callers turn that into a typed [`crate::SvgError`]).
pub fn parse_color(s: &str) -> Option<Color> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        return parse_hex(hex);
    }
    if let Some(inner) = strip_fn(s, "rgba") {
        return parse_rgb_components(inner, true);
    }
    if let Some(inner) = strip_fn(s, "rgb") {
        return parse_rgb_components(inner, false);
    }
    named_color(s)
}

/// Look up a CSS/SVG named-color keyword, case-insensitively (CSS keyword
/// matching is always case-insensitive, e.g. `Red`/`RED`/`red` are
/// identical). `None` for anything not in the table — this is a fixed,
/// explicit allowlist, not a best-effort guess, so an author's typo or a
/// non-standard name (e.g. a CSS4 `color()` function, which is well outside
/// this subset) is rejected rather than silently matched to something close.
fn named_color(s: &str) -> Option<Color> {
    if s.eq_ignore_ascii_case("transparent") {
        return Some(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        });
    }
    let hex = named_color_hex(&s.to_ascii_lowercase())?;
    Some(Color {
        r: ((hex >> 16) & 0xFF) as f32 / 255.0,
        g: ((hex >> 8) & 0xFF) as f32 / 255.0,
        b: (hex & 0xFF) as f32 / 255.0,
        a: 1.0,
    })
}

/// The complete standard CSS Color Module / SVG 1.1 named-color keyword
/// table (the 147 classic X11-derived names plus `rebeccapurple`;
/// `transparent` is handled separately in `named_color` since it carries
/// alpha, not just RGB). `name` must already be lowercase.
fn named_color_hex(name: &str) -> Option<u32> {
    Some(match name {
        "aliceblue" => 0xF0F8FF,
        "antiquewhite" => 0xFAEBD7,
        "aqua" => 0x00FFFF,
        "aquamarine" => 0x7FFFD4,
        "azure" => 0xF0FFFF,
        "beige" => 0xF5F5DC,
        "bisque" => 0xFFE4C4,
        "black" => 0x000000,
        "blanchedalmond" => 0xFFEBCD,
        "blue" => 0x0000FF,
        "blueviolet" => 0x8A2BE2,
        "brown" => 0xA52A2A,
        "burlywood" => 0xDEB887,
        "cadetblue" => 0x5F9EA0,
        "chartreuse" => 0x7FFF00,
        "chocolate" => 0xD2691E,
        "coral" => 0xFF7F50,
        "cornflowerblue" => 0x6495ED,
        "cornsilk" => 0xFFF8DC,
        "crimson" => 0xDC143C,
        "cyan" => 0x00FFFF,
        "darkblue" => 0x00008B,
        "darkcyan" => 0x008B8B,
        "darkgoldenrod" => 0xB8860B,
        "darkgray" => 0xA9A9A9,
        "darkgreen" => 0x006400,
        "darkgrey" => 0xA9A9A9,
        "darkkhaki" => 0xBDB76B,
        "darkmagenta" => 0x8B008B,
        "darkolivegreen" => 0x556B2F,
        "darkorange" => 0xFF8C00,
        "darkorchid" => 0x9932CC,
        "darkred" => 0x8B0000,
        "darksalmon" => 0xE9967A,
        "darkseagreen" => 0x8FBC8F,
        "darkslateblue" => 0x483D8B,
        "darkslategray" => 0x2F4F4F,
        "darkslategrey" => 0x2F4F4F,
        "darkturquoise" => 0x00CED1,
        "darkviolet" => 0x9400D3,
        "deeppink" => 0xFF1493,
        "deepskyblue" => 0x00BFFF,
        "dimgray" => 0x696969,
        "dimgrey" => 0x696969,
        "dodgerblue" => 0x1E90FF,
        "firebrick" => 0xB22222,
        "floralwhite" => 0xFFFAF0,
        "forestgreen" => 0x228B22,
        "fuchsia" => 0xFF00FF,
        "gainsboro" => 0xDCDCDC,
        "ghostwhite" => 0xF8F8FF,
        "gold" => 0xFFD700,
        "goldenrod" => 0xDAA520,
        "gray" => 0x808080,
        "grey" => 0x808080,
        "green" => 0x008000,
        "greenyellow" => 0xADFF2F,
        "honeydew" => 0xF0FFF0,
        "hotpink" => 0xFF69B4,
        "indianred" => 0xCD5C5C,
        "indigo" => 0x4B0082,
        "ivory" => 0xFFFFF0,
        "khaki" => 0xF0E68C,
        "lavender" => 0xE6E6FA,
        "lavenderblush" => 0xFFF0F5,
        "lawngreen" => 0x7CFC00,
        "lemonchiffon" => 0xFFFACD,
        "lightblue" => 0xADD8E6,
        "lightcoral" => 0xF08080,
        "lightcyan" => 0xE0FFFF,
        "lightgoldenrodyellow" => 0xFAFAD2,
        "lightgray" => 0xD3D3D3,
        "lightgreen" => 0x90EE90,
        "lightgrey" => 0xD3D3D3,
        "lightpink" => 0xFFB6C1,
        "lightsalmon" => 0xFFA07A,
        "lightseagreen" => 0x20B2AA,
        "lightskyblue" => 0x87CEFA,
        "lightslategray" => 0x778899,
        "lightslategrey" => 0x778899,
        "lightsteelblue" => 0xB0C4DE,
        "lightyellow" => 0xFFFFE0,
        "lime" => 0x00FF00,
        "limegreen" => 0x32CD32,
        "linen" => 0xFAF0E6,
        "magenta" => 0xFF00FF,
        "maroon" => 0x800000,
        "mediumaquamarine" => 0x66CDAA,
        "mediumblue" => 0x0000CD,
        "mediumorchid" => 0xBA55D3,
        "mediumpurple" => 0x9370DB,
        "mediumseagreen" => 0x3CB371,
        "mediumslateblue" => 0x7B68EE,
        "mediumspringgreen" => 0x00FA9A,
        "mediumturquoise" => 0x48D1CC,
        "mediumvioletred" => 0xC71585,
        "midnightblue" => 0x191970,
        "mintcream" => 0xF5FFFA,
        "mistyrose" => 0xFFE4E1,
        "moccasin" => 0xFFE4B5,
        "navajowhite" => 0xFFDEAD,
        "navy" => 0x000080,
        "oldlace" => 0xFDF5E6,
        "olive" => 0x808000,
        "olivedrab" => 0x6B8E23,
        "orange" => 0xFFA500,
        "orangered" => 0xFF4500,
        "orchid" => 0xDA70D6,
        "palegoldenrod" => 0xEEE8AA,
        "palegreen" => 0x98FB98,
        "paleturquoise" => 0xAFEEEE,
        "palevioletred" => 0xDB7093,
        "papayawhip" => 0xFFEFD5,
        "peachpuff" => 0xFFDAB9,
        "peru" => 0xCD853F,
        "pink" => 0xFFC0CB,
        "plum" => 0xDDA0DD,
        "powderblue" => 0xB0E0E6,
        "purple" => 0x800080,
        "rebeccapurple" => 0x663399,
        "red" => 0xFF0000,
        "rosybrown" => 0xBC8F8F,
        "royalblue" => 0x4169E1,
        "saddlebrown" => 0x8B4513,
        "salmon" => 0xFA8072,
        "sandybrown" => 0xF4A460,
        "seagreen" => 0x2E8B57,
        "seashell" => 0xFFF5EE,
        "sienna" => 0xA0522D,
        "silver" => 0xC0C0C0,
        "skyblue" => 0x87CEEB,
        "slateblue" => 0x6A5ACD,
        "slategray" => 0x708090,
        "slategrey" => 0x708090,
        "snow" => 0xFFFAFA,
        "springgreen" => 0x00FF7F,
        "steelblue" => 0x4682B4,
        "tan" => 0xD2B48C,
        "teal" => 0x008080,
        "thistle" => 0xD8BFD8,
        "tomato" => 0xFF6347,
        "turquoise" => 0x40E0D0,
        "violet" => 0xEE82EE,
        "wheat" => 0xF5DEB3,
        "white" => 0xFFFFFF,
        "whitesmoke" => 0xF5F5F5,
        "yellow" => 0xFFFF00,
        "yellowgreen" => 0x9ACD32,
        _ => return None,
    })
}

fn strip_fn<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    let rest = s.strip_prefix(name)?;
    let rest = rest.trim_start();
    let inner = rest.strip_prefix('(')?.strip_suffix(')')?;
    Some(inner)
}

fn parse_hex(hex: &str) -> Option<Color> {
    let digit = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    let bytes = hex.as_bytes();
    match bytes.len() {
        3 => {
            let r = digit(bytes[0])?;
            let g = digit(bytes[1])?;
            let b = digit(bytes[2])?;
            Some(Color {
                r: (r * 17) as f32 / 255.0,
                g: (g * 17) as f32 / 255.0,
                b: (b * 17) as f32 / 255.0,
                a: 1.0,
            })
        }
        6 => {
            let byte =
                |i: usize| -> Option<u8> { Some(digit(bytes[i])? * 16 + digit(bytes[i + 1])?) };
            Some(Color {
                r: byte(0)? as f32 / 255.0,
                g: byte(2)? as f32 / 255.0,
                b: byte(4)? as f32 / 255.0,
                a: 1.0,
            })
        }
        _ => None,
    }
}

/// Parse the comma-separated component list inside `rgb(...)`/`rgba(...)`.
/// `with_alpha` selects whether a 4th (alpha) component is required.
fn parse_rgb_components(inner: &str, with_alpha: bool) -> Option<Color> {
    let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
    let expected = if with_alpha { 4 } else { 3 };
    if parts.len() != expected {
        return None;
    }
    let channel = |p: &str| -> Option<f32> {
        if let Some(pct) = p.strip_suffix('%') {
            Some((crate::number::parse_single_number(pct)? / 100.0).clamp(0.0, 1.0))
        } else {
            Some((crate::number::parse_single_number(p)? / 255.0).clamp(0.0, 1.0))
        }
    };
    let alpha = |p: &str| -> Option<f32> {
        if let Some(pct) = p.strip_suffix('%') {
            Some((crate::number::parse_single_number(pct)? / 100.0).clamp(0.0, 1.0))
        } else {
            Some(crate::number::parse_single_number(p)?.clamp(0.0, 1.0))
        }
    };
    let r = channel(parts[0])?;
    let g = channel(parts[1])?;
    let b = channel(parts[2])?;
    let a = if with_alpha { alpha(parts[3])? } else { 1.0 };
    Some(Color { r, g, b, a })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_hex() {
        assert_eq!(
            parse_color("#f00"),
            Some(Color {
                r: 1.0,
                g: 0.0,
                b: 0.0,
                a: 1.0
            })
        );
    }

    #[test]
    fn long_hex() {
        let c = parse_color("#336699").unwrap();
        assert!((c.r - 0x33 as f32 / 255.0).abs() < 1e-6);
        assert!((c.g - 0x66 as f32 / 255.0).abs() < 1e-6);
        assert!((c.b - 0x99 as f32 / 255.0).abs() < 1e-6);
        assert_eq!(c.a, 1.0);
    }

    #[test]
    fn rgb_function() {
        let c = parse_color("rgb(255, 0, 128)").unwrap();
        assert_eq!(c.r, 1.0);
        assert_eq!(c.g, 0.0);
        assert!((c.b - 128.0 / 255.0).abs() < 1e-6);
        assert_eq!(c.a, 1.0);
    }

    #[test]
    fn rgba_function_with_percent_alpha() {
        let c = parse_color("rgba(0, 0, 0, 50%)").unwrap();
        assert_eq!(c.a, 0.5);
    }

    #[test]
    fn rgb_function_with_percent_channels() {
        let c = parse_color("rgb(100%, 0%, 0%)").unwrap();
        assert_eq!(c.r, 1.0);
        assert_eq!(c.g, 0.0);
    }

    #[test]
    fn basic_named_colors_match_their_well_known_hex_values() {
        assert_eq!(parse_color("red"), parse_color("#ff0000"));
        assert_eq!(parse_color("black"), Some(Color::BLACK));
        assert_eq!(
            parse_color("white"),
            Some(Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0
            })
        );
        assert_eq!(parse_color("cornflowerblue"), parse_color("#6495ED"));
        assert_eq!(parse_color("rebeccapurple"), parse_color("#663399"));
    }

    #[test]
    fn named_color_matching_is_case_insensitive() {
        assert_eq!(parse_color("Red"), parse_color("red"));
        assert_eq!(parse_color("CORNFLOWERBLUE"), parse_color("cornflowerblue"));
    }

    #[test]
    fn transparent_keyword_is_zero_alpha_black() {
        assert_eq!(
            parse_color("transparent"),
            Some(Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0
            })
        );
    }

    #[test]
    fn a_name_outside_the_table_is_rejected_not_guessed() {
        assert_eq!(parse_color("neonpink"), None);
        assert_eq!(parse_color("currentColor"), None);
    }

    #[test]
    fn malformed_hex_is_rejected() {
        assert_eq!(parse_color("#zzz"), None);
        assert_eq!(parse_color("#12345"), None);
    }

    #[test]
    fn wrong_arity_rgb_is_rejected() {
        assert_eq!(parse_color("rgb(1, 2)"), None);
        assert_eq!(parse_color("rgba(1, 2, 3)"), None);
    }

    #[test]
    fn non_finite_channel_or_alpha_is_rejected() {
        assert_eq!(parse_color("rgb(nan, 0, 0)"), None);
        assert_eq!(parse_color("rgba(0, 0, 0, inf)"), None);
        assert_eq!(parse_color("rgb(inf%, 0, 0)"), None);
    }

    #[test]
    fn opacity_multiplies_alpha_and_clamps() {
        let c = Color::BLACK.with_opacity_multiplied(0.5);
        assert_eq!(c.a, 0.5);
        let c2 = Color::BLACK.with_opacity_multiplied(2.0);
        assert_eq!(c2.a, 1.0);
    }
}
