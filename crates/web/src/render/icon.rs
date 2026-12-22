//! The Web renderer's `Icon` element (#1199): a wrapper `<span>` holding an
//! inline `<svg>` of `<path>` elements.
//!
//! **No source text exists in the tree, so none reaches an HTML or XML parser
//! in the browser.** An `Icon` carries a `mikui_vector::Document` (an
//! application parsed its SVG with `mikui-svg` before building the icon) or the
//! typed status icon, whose document is `mikui_runtime::status_document`. The
//! `<svg>` is built with `createElementNS` from the document's shapes: only
//! `<path>` elements, and only the attributes written below (`d`, `fill`, `fill-opacity`, `fill-rule`,
//! `stroke`, `stroke-opacity`, `stroke-width`, `stroke-linecap`,
//! `stroke-linejoin`). There is no `innerHTML`, `insertAdjacentHTML` or
//! `DOMParser` here.
//!
//! A document without shapes renders the empty wrapper, at the same size.
//!
//! Colour: a paint that is `currentColor` in the document stays `currentColor`, so
//! it follows the CSS `color` the wrapper inherits, which is the colour text at
//! that place has. [`IconColor::Role`] sets `data-color` on the wrapper and
//! `styles.css` maps it to the theme token. A literal colour in the file is
//! kept. Gradient paints are not drawn, as on Graphics.
//!
//! Accessibility: a decorative icon gets `aria-hidden="true"`; a named icon
//! gets `role="img"` and `aria-label`. The `<svg>` itself is always hidden
//! from assistive technology, so the wrapper is the only node exposed.

use mikui_runtime::{AppTree, ColorRole, IconColor, IconLabel, IconProps, Node};
use mikui_style::element::MirrorInRtl;
use mikui_vector::{
    Document as VectorDocument, FillRule, LineCap, LineJoin, Paint, PathCommand, VectorPath,
};
use wasm_bindgen::JsValue;
use web_sys::{Document, Element};

const SVG_NS: &str = "http://www.w3.org/2000/svg";

/// The `data-color` value `styles.css` keys a token rule on. Matches the
/// Graphics renderer's `color_role_foreground`: `Card` resolves the card
/// token, the five `text-*` roles and the two status roles their own token, and every other role the
/// foreground token, so each accepted role follows the theme on both.
fn color_attribute(role: ColorRole) -> &'static str {
    match role {
        ColorRole::Card => "card",
        ColorRole::CardForeground => "card-foreground",
        ColorRole::MutedForeground => "muted-foreground",
        ColorRole::AccentForeground => "accent-foreground",
        ColorRole::Destructive => "destructive",
        ColorRole::Success => "success",
        ColorRole::Warning => "warning",
        _ => "foreground",
    }
}

pub(super) fn render_icon(
    tree: &AppTree,
    node: &Node,
    icon: &IconProps,
    document: &Document,
) -> Result<Element, JsValue> {
    let wrapper = document.create_element("span")?;
    let class = if node.class.raw().is_empty() {
        "mikui-icon".to_string()
    } else {
        format!("mikui-icon {}", node.class.raw())
    };
    wrapper.set_class_name(&class);
    wrapper.set_attribute(
        "style",
        &format!(
            "display:inline-flex;flex:none;width:{0}px;height:{0}px",
            icon.size
        ),
    )?;
    if let IconColor::Role(role) = icon.color {
        wrapper.set_attribute("data-color", color_attribute(role))?;
    }
    match &icon.label {
        IconLabel::Decorative => wrapper.set_attribute("aria-hidden", "true")?,
        IconLabel::Named(name) => {
            wrapper.set_attribute("role", "img")?;
            wrapper.set_attribute("aria-label", name)?;
        }
    }
    if tree.presentation::<MirrorInRtl>(node.id).is_some() {
        install_directional_icon_style(document)?;
        wrapper.set_attribute("data-mikui-mirror-rtl", "")?;
    }
    let svg = build_svg(document, icon.size, &icon.image.to_document())?;
    wrapper.append_child(&svg)?;
    Ok(wrapper)
}

// Use the browser's inherited direction, including changes to ancestors
// after mounting. The rule applies even without the optional theme CSS.
fn install_directional_icon_style(document: &Document) -> Result<(), JsValue> {
    const ID: &str = "mikui-directional-icon-style";
    if document.get_element_by_id(ID).is_none() {
        let style = document.create_element("style")?;
        style.set_id(ID);
        style.set_text_content(Some(
            "@layer mikui-defaults { \
             :where([data-mikui-mirror-rtl]:dir(rtl) > svg) { scale: -1 1; transform-origin: center; } \
             }",
        ));
        let head = document
            .head()
            .ok_or_else(|| JsValue::from_str("document has no <head>"))?;
        head.append_child(&style)?;
    }
    Ok(())
}

pub(crate) fn build_svg(
    document: &Document,
    size: u32,
    parsed: &VectorDocument,
) -> Result<Element, JsValue> {
    let svg = document.create_element_ns(Some(SVG_NS), "svg")?;
    svg.set_attribute("width", &size.to_string())?;
    svg.set_attribute("height", &size.to_string())?;
    svg.set_attribute("focusable", "false")?;
    svg.set_attribute("aria-hidden", "true")?;
    let view_box = match (parsed.view_box, parsed.width, parsed.height) {
        (Some(v), _, _) => Some((v.min_x, v.min_y, v.width, v.height)),
        (None, Some(w), Some(h)) => Some((0.0, 0.0, w, h)),
        _ => None,
    };
    if let Some((x, y, w, h)) = view_box {
        svg.set_attribute("viewBox", &format!("{x} {y} {w} {h}"))?;
    }
    for shape in &parsed.shapes {
        let Some(d) = path_data(&shape.path) else {
            continue;
        };
        let path = document.create_element_ns(Some(SVG_NS), "path")?;
        path.set_attribute("d", &d)?;
        match shape.fill.as_ref().and_then(paint_value) {
            Some((value, opacity)) => {
                path.set_attribute("fill", &value)?;
                if opacity < 1.0 {
                    path.set_attribute("fill-opacity", &opacity.to_string())?;
                }
                if shape.path.fill == FillRule::EvenOdd {
                    path.set_attribute("fill-rule", "evenodd")?;
                }
            }
            None => path.set_attribute("fill", "none")?,
        }
        if let Some((stroke, paint)) = &shape.stroke {
            if let Some((value, opacity)) = paint_value(paint) {
                path.set_attribute("stroke", &value)?;
                if opacity < 1.0 {
                    path.set_attribute("stroke-opacity", &opacity.to_string())?;
                }
                path.set_attribute("stroke-width", &stroke.width_px.to_string())?;
                path.set_attribute(
                    "stroke-linecap",
                    match stroke.cap {
                        LineCap::Round => "round",
                        LineCap::Square => "square",
                        _ => "butt",
                    },
                )?;
                path.set_attribute(
                    "stroke-linejoin",
                    match stroke.join {
                        LineJoin::Round => "round",
                        LineJoin::Bevel => "bevel",
                        _ => "miter",
                    },
                )?;
            }
        }
        svg.append_child(&path)?;
    }
    Ok(svg)
}

/// The CSS paint value and opacity of `paint`, or `None` for a gradient.
fn paint_value(paint: &Paint) -> Option<(String, f32)> {
    match paint {
        Paint::Solid(c) => {
            let channel = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            Some((
                format!("rgb({} {} {})", channel(c.r), channel(c.g), channel(c.b)),
                c.a,
            ))
        }
        Paint::CurrentColor { opacity } => Some(("currentColor".to_string(), *opacity)),
        _ => None,
    }
}

/// The `d` attribute for `path`, back in the source's own y-down user space:
/// the parser flips y into `mikui-vector`'s y-up space and carries the
/// accumulated transform in `path.transform`, so both are undone here.
/// `None` for an empty or non-finite path.
fn path_data(path: &VectorPath) -> Option<String> {
    use std::fmt::Write;

    let at = |p: mikui_vector::Vec2| {
        let q = path.transform.transform_point(p);
        (q.x, -q.y)
    };
    let mut d = String::new();
    for command in &path.commands {
        match *command {
            PathCommand::MoveTo(p) => {
                let (x, y) = at(p);
                write!(d, "M{x} {y}").ok()?;
            }
            PathCommand::LineTo(p) => {
                let (x, y) = at(p);
                write!(d, "L{x} {y}").ok()?;
            }
            PathCommand::QuadTo { control, to } => {
                let ((cx, cy), (x, y)) = (at(control), at(to));
                write!(d, "Q{cx} {cy} {x} {y}").ok()?;
            }
            PathCommand::CubicTo {
                control1,
                control2,
                to,
            } => {
                let ((ax, ay), (bx, by), (x, y)) = (at(control1), at(control2), at(to));
                write!(d, "C{ax} {ay} {bx} {by} {x} {y}").ok()?;
            }
            PathCommand::Close => d.push('Z'),
            // `PathCommand` is `#[non_exhaustive]`: draw nothing for a
            // command this renderer does not know.
            _ => return None,
        }
    }
    (!d.is_empty() && !d.contains("NaN") && !d.contains("inf")).then_some(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_data_returns_to_the_sources_own_y_down_space() {
        let parsed = mikui_svg::parse_svg(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor"><path d="M20 6 9 17l-5-5"/></svg>"#,
        )
        .unwrap();
        assert_eq!(
            path_data(&parsed.shapes[0].path).as_deref(),
            Some("M20 6L9 17L4 12")
        );
    }

    #[test]
    fn every_role_maps_to_a_token_rule_like_graphics() {
        assert_eq!(color_attribute(ColorRole::Destructive), "destructive");
        assert_eq!(color_attribute(ColorRole::Card), "card");
        assert_eq!(color_attribute(ColorRole::Muted), "foreground");
        assert_eq!(color_attribute(ColorRole::Transparent), "foreground");
    }
}
