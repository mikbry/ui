//! What paints a shape's fill or stroke (#201): nothing, a solid color, the
//! current colour, or a gradient reference.

use crate::color::Color;
use crate::gradient::Gradient;

/// A `fill`/`stroke` attribute value before gradient references are
/// resolved against the document's `<defs>`.
#[derive(Debug, Clone, PartialEq)]
pub enum PaintRef {
    /// `fill="none"` / `stroke="none"`.
    None,
    Solid(Color),
    /// `currentColor` (#1198): left unresolved for the renderer.
    CurrentColor,
    /// `url(#id)` — resolved against the document's gradients in
    /// [`crate::document`]; an unknown `id` is a typed
    /// [`crate::SvgError::UnknownPaintReference`].
    GradientRef(String),
}

/// A fully-resolved paint, ready to hand to a renderer.
#[derive(Debug, Clone, PartialEq)]
pub enum Paint {
    Solid(Color),
    /// `currentColor` (#1198). The parser does not guess a colour (the `color`
    /// attribute is outside the subset); the renderer supplies it. `opacity`
    /// is the element's accumulated group/element `opacity` in `[0, 1]`, which
    /// the renderer multiplies into the colour's alpha — the same folding
    /// [`Paint::Solid`] gets at parse time.
    CurrentColor {
        opacity: f32,
    },
    Gradient(Gradient),
}

/// Parse a `fill`/`stroke` presentation-attribute value: `none`, a color
/// (see [`crate::color::parse_color`]), `currentColor`, or `url(#id)`.
/// `currentColor` is matched ASCII case-insensitively, like the named colors
/// beside it (CSS keywords are case-insensitive). No fallback color after
/// `url(...)` (`"url(#a) red"`) — outside the subset, so any trailing content
/// after `url(#id)` is rejected rather than ignored.
pub fn parse_paint_ref(s: &str) -> Option<PaintRef> {
    let s = s.trim();
    if s == "none" {
        return Some(PaintRef::None);
    }
    if s.eq_ignore_ascii_case("currentColor") {
        return Some(PaintRef::CurrentColor);
    }
    if let Some(rest) = s.strip_prefix("url(") {
        let inner = rest.strip_suffix(')')?;
        let id = inner.strip_prefix('#')?;
        if id.is_empty() {
            return None;
        }
        return Some(PaintRef::GradientRef(id.to_string()));
    }
    crate::color::parse_color(s).map(PaintRef::Solid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn none_keyword() {
        assert_eq!(parse_paint_ref("none"), Some(PaintRef::None));
    }

    #[test]
    fn solid_color() {
        assert_eq!(
            parse_paint_ref("#ff0000"),
            Some(PaintRef::Solid(Color {
                r: 1.0,
                g: 0.0,
                b: 0.0,
                a: 1.0
            }))
        );
    }

    #[test]
    fn gradient_url_reference() {
        assert_eq!(
            parse_paint_ref("url(#grad1)"),
            Some(PaintRef::GradientRef("grad1".to_string()))
        );
    }

    #[test]
    fn fallback_color_after_url_is_rejected() {
        assert_eq!(parse_paint_ref("url(#a) red"), None);
    }

    #[test]
    fn current_color_is_accepted() {
        assert_eq!(
            parse_paint_ref("currentColor"),
            Some(PaintRef::CurrentColor)
        );
        assert_eq!(
            parse_paint_ref(" currentcolor "),
            Some(PaintRef::CurrentColor)
        );
        assert_eq!(parse_paint_ref("currentColor red"), None);
    }
}
