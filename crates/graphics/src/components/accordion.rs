//! Chrome for the shared Accordion disclosure trigger and panel.

use mikui_runtime::{Direction, Node};
use serde_json::Value;

use crate::bridge::WgpuRenderCtx;
use crate::scene::{NodeTransform, Quad, Stroke, Text};
use crate::types::{Color, CornerRadii, FontWeight, Point, Rect, Size, TextAlign, TextStyle};
use crate::walker::HitTestEntry;

use super::button::{
    disabled_dim, disabled_text, emit_focus_ring, halo_color, FOCUS_RING_HALO_ALPHA,
};

use mikui_style::accordion::accordion;

pub(crate) const FONT_SIZE: f32 = accordion(false).font_size;
pub(crate) const LINE_HEIGHT: f32 = accordion(false).line_height;
const VERTICAL_INSET: f32 = accordion(false).padding + accordion(false).border;
const ICON_SIZE: f32 = accordion(false).icon;

fn inline_inset(props: &Value) -> f32 {
    let recipe = accordion(props["accordion_inset"] == true);
    recipe.inset + recipe.border
}

pub(crate) fn inline_space(props: &Value) -> f32 {
    inline_inset(props) * 2.0 + ICON_SIZE
}

pub(crate) fn trigger_divider(props: &Value) -> bool {
    props["accordion_divider"] == true && props["open"] != true
}

pub(crate) fn trigger_height(props: &Value, label_height: f32, hairline: f32) -> f32 {
    VERTICAL_INSET * 2.0
        + label_height.max(LINE_HEIGHT)
        + if trigger_divider(props) {
            hairline
        } else {
            0.0
        }
}

fn divider(ctx: &mut WgpuRenderCtx<'_>, rect: Rect) {
    let theme = ctx.theme;
    let thickness = theme.tokens.spacing.stroke_width_hairline;
    ctx.scene.quad(Quad {
        rect: Rect::new(
            Point::new(rect.origin.x, rect.origin.y + rect.size.height - thickness),
            Size::new(rect.size.width, thickness),
        ),
        fill: theme.tokens.border,
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    });
}

pub(crate) fn container(ctx: &mut WgpuRenderCtx<'_>, node: &Node, rect: Rect) {
    let class = node.class.raw();
    if class
        .split_whitespace()
        .any(|token| token == "accordion-bordered")
    {
        ctx.scene.quad(Quad {
            rect,
            fill: Color::TRANSPARENT,
            corner_radii: CornerRadii::all(ctx.theme.card().corner_radius),
            stroke: Some(Stroke {
                color: ctx.theme.tokens.border,
                width: ctx.theme.tokens.spacing.stroke_width_hairline,
            }),
        });
    } else if class
        .split_whitespace()
        .any(|token| token == "accordion-content")
        && class
            .split_whitespace()
            .any(|token| token == "accordion-divider")
    {
        divider(ctx, rect);
    }
}

pub(crate) fn trigger(ctx: &mut WgpuRenderCtx<'_>, node: &Node, props: &Value, label: &str) {
    let disabled = props["disabled"] == true;
    let open = props["open"] == true;
    let size = ctx.resolved_size.unwrap_or(Size::new(
        64.0,
        trigger_height(
            props,
            LINE_HEIGHT,
            ctx.theme.tokens.spacing.stroke_width_hairline,
        ),
    ));
    let rect = Rect::new(Point::new(ctx.content_x, ctx.cursor_y), size);
    let rtl = ctx.tree.direction(node.id) == Direction::Rtl;
    let inset = inline_inset(props);
    let radius = ctx.theme.card().corner_radius;
    let hairline = ctx.theme.tokens.spacing.stroke_width_hairline;
    let disabled_color = |color| {
        if disabled {
            disabled_dim(
                color,
                ctx.current_background,
                ctx.current_background,
                ctx.blend_space,
            )
        } else {
            color
        }
    };
    let icon_x = if rtl {
        rect.origin.x + inset
    } else {
        rect.origin.x + size.width - inset - ICON_SIZE
    };
    let label_x = rect.origin.x + inset + if rtl { ICON_SIZE } else { 0.0 };
    let label_width = (size.width - inline_space(props)).max(0.0);
    let label_height = (size.height
        - VERTICAL_INSET * 2.0
        - if trigger_divider(props) {
            hairline
        } else {
            0.0
        })
    .max(LINE_HEIGHT);
    let label_rect = Rect::new(
        Point::new(label_x, rect.origin.y + VERTICAL_INSET),
        Size::new(label_width, label_height),
    );
    let style = TextStyle {
        font_size_px: FONT_SIZE,
        line_height_px: LINE_HEIGHT,
        weight: FontWeight::Medium,
        align: if rtl {
            TextAlign::End
        } else {
            TextAlign::Start
        },
        color: if disabled {
            disabled_text(
                ctx.current_foreground,
                ctx.current_background,
                ctx.current_background,
                ctx.blend_space,
                ctx.slug_font_id.is_some(),
            )
        } else {
            ctx.current_foreground
        },
        ..ctx.theme.body_style()
    };
    let chevron_color = disabled_color(ctx.theme.tokens.muted_foreground);
    let underline =
        super::underline::hovered(ctx.tree, ctx.hovered_node, node.id).filter(|_| !disabled);
    super::underline::label(
        ctx,
        Text {
            rect: label_rect,
            content: label.to_owned(),
            style,
        },
        underline,
    );
    if size.width >= inline_space(props) {
        let center = Point::new(
            icon_x + ICON_SIZE * 0.5,
            label_rect.origin.y + ICON_SIZE * 0.5,
        );
        paint_chevron(ctx.scene, center, open, chevron_color);
    }
    if trigger_divider(props) {
        divider(ctx, rect);
    }
    if ctx.focused_node == Some(node.id) {
        // A border in the ring colour inside the halo.
        let ring = ctx.theme.tokens.primary_ring;
        let focus_radius = ctx.theme.tokens.spacing.radius_relaxed;
        ctx.scene.quad(Quad {
            rect,
            fill: Color::TRANSPARENT,
            corner_radii: CornerRadii::all(focus_radius),
            stroke: Some(Stroke {
                color: ring,
                width: accordion(false).border,
            }),
        });
        emit_focus_ring(
            ctx.scene,
            rect,
            focus_radius,
            halo_color(
                ring.multiply_alpha(FOCUS_RING_HALO_ALPHA),
                ctx.current_background,
                ctx.blend_space,
            ),
        );
    }
    ctx.hits.push(HitTestEntry {
        node: node.id,
        rect,
        action: None,
        disabled,
        corner_radii: CornerRadii::all(radius),
        clip_rect: None,
        value_rect: None,
        transform: None,
        rounded_clip: None,
    });
}

/// Draw the shared, direction-neutral disclosure chevron.
pub fn paint_chevron(scene: &mut crate::scene::Scene, center: Point, open: bool, color: Color) {
    for sign in [-1.0, 1.0] {
        let center = Point::new(center.x + sign * 2.0, center.y);
        let rotation = if open { sign } else { -sign } * std::f32::consts::FRAC_PI_4;
        scene.push_transform(NodeTransform {
            pivot: center,
            rotation,
            scale: 1.0,
            opacity: 1.0,
        });
        scene.quad(Quad {
            rect: Rect::new(
                Point::new(center.x - 3.0, center.y - 0.75),
                Size::new(6.0, 1.5),
            ),
            fill: color,
            corner_radii: CornerRadii::all(0.75),
            stroke: None,
        });
        scene.pop_transform();
    }
}
