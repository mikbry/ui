//! The opt-in Nova Badge metrics and painting shared by ordinary badge layouts.

use mikui_runtime::{ButtonDetails, ButtonIconPosition, Direction, Node};
use serde_json::Value;

use crate::bridge::WgpuRenderCtx;
use crate::theme::BadgeVariant;
use crate::types::{
    Color, CornerRadii, FontWeight, Point, Quad, Rect, Size, Stroke, TextAlign, TextStyle,
};
use crate::walker::{icon, HitTestEntry};

use super::{composite_over, emit_focus_ring, BlendSpace};

pub(crate) const FONT_SIZE: f32 = 12.0;
pub(crate) const LINE_HEIGHT: f32 = 16.0;
pub(crate) const HEIGHT: f32 = 20.0;
const ICON: f32 = 12.0;
const GAP: f32 = 4.0;

pub(crate) fn details(props: &Value) -> ButtonDetails {
    props
        .get("details")
        .and_then(|details| serde_json::from_value(details.clone()).ok())
        .unwrap_or_default()
}

fn side(adorned: bool) -> f32 {
    // One transparent border, padding, then icon and gap when present.
    if adorned {
        1.0 + 6.0 + ICON + GAP
    } else {
        1.0 + 8.0
    }
}

pub(crate) fn chrome_width(details: &ButtonDetails) -> f32 {
    side(details.has_start()) + side(details.has_end())
}

pub(crate) fn paint(
    ctx: &mut WgpuRenderCtx<'_>,
    node: &Node,
    props: &Value,
    rect: Rect,
    label: &str,
    variant: BadgeVariant,
) {
    let details = details(props);
    let link = props["href"].is_string();
    let hover = ctx.hovered_node == Some(node.id);
    let focus = link && ctx.focused_node == Some(node.id);
    let tokens = &ctx.theme.tokens;
    let dark = tokens.input_idle_fill_opacity > 0.0;
    let tint = |color: Color, alpha| {
        composite_over(
            color.with_alpha(alpha),
            ctx.current_background,
            BlendSpace::SrgbDirect,
        )
    };
    let (mut fill, mut text, mut border) = match variant {
        BadgeVariant::Default => (
            tokens.primary,
            tokens.primary_foreground,
            Color::TRANSPARENT,
        ),
        BadgeVariant::Secondary => (
            tokens.secondary,
            tokens.secondary_foreground,
            Color::TRANSPARENT,
        ),
        BadgeVariant::Destructive => (
            tint(
                tokens.destructive,
                if dark || link && hover { 0.2 } else { 0.1 },
            ),
            tokens.destructive,
            Color::TRANSPARENT,
        ),
        BadgeVariant::Outline => (Color::TRANSPARENT, tokens.surface_foreground, tokens.border),
        BadgeVariant::Ghost => (
            Color::TRANSPARENT,
            tokens.surface_foreground,
            Color::TRANSPARENT,
        ),
        BadgeVariant::Link => (Color::TRANSPARENT, tokens.primary, Color::TRANSPARENT),
    };
    if hover {
        if link && matches!(variant, BadgeVariant::Default | BadgeVariant::Secondary) {
            fill = tint(fill, 0.8);
        }
        if matches!(variant, BadgeVariant::Ghost)
            || link && matches!(variant, BadgeVariant::Outline)
        {
            fill = if dark && matches!(variant, BadgeVariant::Ghost) {
                tint(tokens.muted, 0.5)
            } else {
                tokens.muted
            };
            text = tokens.muted_foreground;
        }
    }
    if let Some(palette) = props
        .get("palette")
        .and_then(|value| serde_json::from_value::<mikui_runtime::BadgePalette>(value.clone()).ok())
    {
        let colors = if dark { palette.dark } else { palette.light };
        let [red, green, blue] = colors.background;
        fill = Color::from_srgb(
            f32::from(red) / 255.0,
            f32::from(green) / 255.0,
            f32::from(blue) / 255.0,
        );
        let [red, green, blue] = colors.foreground;
        text = Color::from_srgb(
            f32::from(red) / 255.0,
            f32::from(green) / 255.0,
            f32::from(blue) / 255.0,
        );
    }
    if focus {
        border = tokens.primary_ring;
    } else {
        border = crate::theme::stroke_for_blend_space(
            border,
            fill,
            ctx.current_background,
            ctx.blend_space,
        );
    }
    let radius = rect.size.height * 0.5;
    let corner_radii = CornerRadii::all(radius);
    ctx.scene.quad(Quad {
        rect,
        fill,
        corner_radii,
        stroke: (border.a > 0.0).then_some(Stroke {
            color: border,
            width: 1.0,
        }),
    });
    let rtl = ctx.tree.direction(node.id) == Direction::Rtl;
    let leading = side(details.has_start());
    let trailing = side(details.has_end());
    let label_rect = Rect::new(
        Point::new(
            rect.origin.x + if rtl { trailing } else { leading },
            rect.center().y - LINE_HEIGHT * 0.5,
        ),
        Size::new((rect.size.width - leading - trailing).max(0.0), LINE_HEIGHT),
    );
    super::label(
        ctx.scene,
        label_rect,
        label,
        TextStyle {
            font_size_px: FONT_SIZE,
            line_height_px: LINE_HEIGHT,
            color: text,
            align: TextAlign::Center,
            weight: FontWeight::Medium,
            ..ctx.theme.body_style()
        },
    );
    if hover && matches!(variant, BadgeVariant::Link) {
        ctx.scene.quad(Quad {
            rect: Rect::new(
                Point::new(label_rect.origin.x, label_rect.height_end() - 1.0),
                Size::new(label_rect.size.width, 1.0),
            ),
            fill: text,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
    }
    for (position, icon) in [
        (ButtonIconPosition::Start, details.leading_icon),
        (ButtonIconPosition::End, details.trailing_icon),
    ] {
        let left = (position == ButtonIconPosition::Start) != rtl;
        let x = if left {
            rect.origin.x + 7.0
        } else {
            rect.width_end() - 7.0 - ICON
        };
        let bounds = Rect::new(
            Point::new(x, rect.center().y - ICON * 0.5),
            Size::new(ICON, ICON),
        );
        if details.loading == Some(position) {
            super::spinner::paint(ctx, bounds, text);
        } else if let Some(icon) = &icon {
            icon::render_document(icon, ctx.scene, bounds, text);
        }
    }
    if focus {
        let opacity = if matches!(variant, BadgeVariant::Destructive) {
            if dark {
                0.4
            } else {
                0.2
            }
        } else {
            0.5
        };
        let ring = if matches!(variant, BadgeVariant::Destructive) {
            tokens.destructive
        } else {
            tokens.primary_ring
        };
        emit_focus_ring(ctx.scene, rect, radius, ring.multiply_alpha(opacity));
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
