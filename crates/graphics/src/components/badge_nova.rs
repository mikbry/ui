//! The opt-in Nova Badge metrics and painting shared by ordinary badge layouts.

use mikui_runtime::{ButtonDetails, ButtonIconPosition, Direction, Node};
use serde_json::Value;

use crate::bridge::WgpuRenderCtx;
use crate::theme::recipe_color;
use crate::types::{
    CornerRadii, FontWeight, Point, Quad, Rect, Size, Stroke, Text, TextAlign, TextStyle,
};
use crate::walker::{icon, HitTestEntry};
use mikui_style::badge::{badge, BadgePalette};
use mikui_style::element::{Inheritable, Underline};
use mikui_style::recipe::{Color, Token};

use super::{composite_over, emit_focus_ring, halo_color, BlendSpace};

pub(crate) fn details(props: &Value) -> ButtonDetails {
    props
        .get("details")
        .and_then(|details| serde_json::from_value(details.clone()).ok())
        .unwrap_or_default()
}

pub(crate) fn chrome_width(details: &ButtonDetails) -> f32 {
    let recipe = badge();
    (recipe.inset(details.has_start()) + recipe.inset(details.has_end())) as f32
}

pub(crate) fn paint(
    ctx: &mut WgpuRenderCtx<'_>,
    node: &Node,
    props: &Value,
    rect: Rect,
    label: &str,
) {
    let details = details(props);
    let link = props["href"].is_string();
    let hover = ctx.hovered_node == Some(node.id);
    let focus = link && ctx.focused_node == Some(node.id);
    let tokens = &ctx.theme.tokens;
    let dark = tokens.input_idle_fill_opacity > 0.0;
    let recipe = badge();
    let variant = props["variant"].as_str().unwrap_or("default");
    let palette = props
        .get("palette")
        .and_then(|value| serde_json::from_value::<BadgePalette>(value.clone()).ok());
    let paint = recipe.paint(variant, dark, link, hover, palette);
    let fill = recipe_color(paint.fill, tokens);
    let fill = if matches!(paint.fill, Color::Tint(..)) {
        composite_over(fill, ctx.current_background, BlendSpace::SrgbDirect)
    } else {
        fill
    };
    // A ghost badge has no text colour of its own.
    let text = match paint.text {
        Inheritable::Own(color) => recipe_color(color, tokens),
        Inheritable::Inherited => recipe_color(Color::Token(Token::Foreground), tokens),
    };
    let border = if focus {
        tokens.primary_ring
    } else {
        crate::theme::stroke_for_blend_space(
            recipe_color(paint.border, tokens),
            fill,
            ctx.current_background,
            ctx.blend_space,
        )
    };
    let radius = rect.size.height * 0.5;
    let corner_radii = CornerRadii::all(radius);
    ctx.scene.quad(Quad {
        rect,
        fill,
        corner_radii,
        stroke: (border.a > 0.0).then_some(Stroke {
            color: border,
            width: recipe.border as f32,
        }),
    });
    let rtl = ctx.tree.direction(node.id) == Direction::Rtl;
    let leading = recipe.inset(details.has_start()) as f32;
    let trailing = recipe.inset(details.has_end()) as f32;
    let line_height = recipe.line_height as f32;
    let label_rect = Rect::new(
        Point::new(
            rect.origin.x + if rtl { trailing } else { leading },
            rect.center().y - line_height * 0.5,
        ),
        Size::new((rect.size.width - leading - trailing).max(0.0), line_height),
    );
    super::underline::label(
        ctx,
        Text {
            rect: label_rect,
            content: label.to_owned(),
            style: TextStyle {
                font_size_px: recipe.font_size as f32,
                line_height_px: line_height,
                color: text,
                align: TextAlign::Center,
                weight: FontWeight::Medium,
                ..ctx.theme.body_style()
            },
        },
        paint
            .underline
            .then(|| Underline::offset(recipe.underline_offset as f32)),
    );
    for (position, icon) in [
        (ButtonIconPosition::Start, details.leading_icon),
        (ButtonIconPosition::End, details.trailing_icon),
    ] {
        let left = (position == ButtonIconPosition::Start) != rtl;
        let inset = (recipe.border + recipe.icon_padding) as f32;
        let icon_size = recipe.icon as f32;
        let x = if left {
            rect.origin.x + inset
        } else {
            rect.width_end() - inset - icon_size
        };
        let bounds = Rect::new(
            Point::new(x, rect.center().y - icon_size * 0.5),
            Size::new(icon_size, icon_size),
        );
        if details.loading == Some(position) {
            super::spinner::paint(ctx, bounds, text);
        } else if let Some(icon) = &icon {
            icon::render_document(icon, ctx.scene, bounds, text);
        }
    }
    if focus {
        let ring = halo_color(
            recipe_color(paint.ring, tokens),
            ctx.current_background,
            ctx.blend_space,
        );
        emit_focus_ring(ctx.scene, rect, radius, ring);
    }
    if link {
        ctx.hits.push(HitTestEntry {
            node: node.id,
            rect,
            action: None,
            disabled: false,
            corner_radii,
            clip_rect: None,
            value_rect: None,
            transform: None,
            rounded_clip: None,
        });
    }
}
