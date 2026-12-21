//! Context-menu trigger chrome for a focusable scene surface.
use mikui_runtime::Node;
#[cfg(feature = "slug")]
use mikui_vector::{
    Affine2, Bounds, DashPattern, Document, FillRule, Paint, PathCommand, Shape, Stroke, Vec2,
    VectorPath, ViewBox,
};

use super::WgpuRenderCtx;
use crate::{
    types::{CornerRadii, Point, Rect, Size, TextAlign},
    HitTestEntry, NodeLayout, TextStyle,
};

pub(super) fn paint(
    node: &Node,
    props: &serde_json::Value,
    ctx: &mut WgpuRenderCtx<'_>,
    rect: Rect,
    layouts: &mut Vec<NodeLayout>,
) {
    let theme = ctx.theme;
    let disabled = props["disabled"] == true;
    let radius = theme.tokens.spacing.radius_card;
    #[cfg(feature = "slug")]
    {
        let document = border(rect.size, radius);
        super::icon::render_document(&document.into(), ctx.scene, rect, theme.tokens.border);
    }
    // Without vector paths use a solid outline and preserve the hit geometry.
    #[cfg(not(feature = "slug"))]
    ctx.scene
        .primitives
        .push(crate::Primitive::Quad(crate::Quad {
            rect,
            fill: crate::Color::TRANSPARENT,
            corner_radii: CornerRadii::all(radius),
            stroke: Some(crate::Stroke {
                color: theme.tokens.border,
                width: theme.tokens.spacing.stroke_width_hairline,
            }),
        }));
    let focused = ctx.focused_node == Some(node.id) && !disabled;
    if focused {
        crate::components::emit_focus_ring_with_radii(
            ctx.scene,
            rect,
            CornerRadii::all(radius),
            theme.tokens.primary_ring.multiply_alpha(0.5),
        );
    }
    let label = props["label"].as_str().unwrap_or_default();
    crate::components::label(
        ctx.scene,
        Rect::new(
            Point::new(rect.origin.x, rect.center().y - 10.0),
            Size::new(rect.size.width, 20.0),
        ),
        label,
        TextStyle {
            font_size_px: 14.0,
            line_height_px: 20.0,
            align: TextAlign::Center,
            ..theme.body_style()
        },
    );
    layouts.push(NodeLayout {
        node: node.id,
        rect,
    });
    ctx.hits.push(HitTestEntry {
        rect,
        node: node.id,
        action: None,
        disabled,
        corner_radii: CornerRadii::all(radius),
        clip_rect: None,
        rounded_clip: None,
        value_rect: None,
        transform: None,
    });
}

#[cfg(feature = "slug")]
fn border(size: Size, radius: f32) -> Document {
    let left = 0.5;
    let top = -0.5;
    let right = size.width - 0.5;
    let bottom = 0.5 - size.height;
    let radius = radius.min(size.height * 0.5).min(size.width * 0.5);
    let path = VectorPath {
        commands: vec![
            PathCommand::MoveTo(Vec2::new(left + radius, top)),
            PathCommand::LineTo(Vec2::new(right - radius, top)),
            PathCommand::QuadTo {
                control: Vec2::new(right, top),
                to: Vec2::new(right, top - radius),
            },
            PathCommand::LineTo(Vec2::new(right, bottom + radius)),
            PathCommand::QuadTo {
                control: Vec2::new(right, bottom),
                to: Vec2::new(right - radius, bottom),
            },
            PathCommand::LineTo(Vec2::new(left + radius, bottom)),
            PathCommand::QuadTo {
                control: Vec2::new(left, bottom),
                to: Vec2::new(left, bottom + radius),
            },
            PathCommand::LineTo(Vec2::new(left, top - radius)),
            PathCommand::QuadTo {
                control: Vec2::new(left, top),
                to: Vec2::new(left + radius, top),
            },
            PathCommand::Close,
        ],
        fill: FillRule::NonZero,
        transform: Affine2::IDENTITY,
        bounds: Bounds::new(Vec2::new(left, bottom), Vec2::new(right, top)),
    };
    let stroke = Stroke {
        dash: Some(DashPattern::new(vec![3.0, 3.0], 0.0)),
        ..Stroke::new(1.0)
    };
    Document {
        width: Some(size.width),
        height: Some(size.height),
        view_box: Some(ViewBox {
            min_x: 0.0,
            min_y: 0.0,
            width: size.width,
            height: size.height,
        }),
        shapes: vec![Shape {
            path,
            fill: None,
            fill_path: None,
            stroke: Some((stroke, Paint::CurrentColor { opacity: 1.0 })),
        }],
    }
}
