//! Generic, inset rounded dashed outline on an ordinary surface.
use super::WgpuRenderCtx;
#[cfg(feature = "slug")]
use crate::types::Size;
use crate::types::{Color, Rect};
#[cfg(feature = "slug")]
use mikui_vector::{
    Affine2, Bounds, DashPattern, Document, FillRule, Paint, PathCommand, Shape, Stroke, Vec2,
    VectorPath, ViewBox,
};

pub(super) fn paint(
    ctx: &mut WgpuRenderCtx<'_>,
    rect: Rect,
    radius: f32,
    width: f32,
    color: Color,
) {
    if !(width > 0. && rect.size.width > width && rect.size.height > width) {
        return;
    }
    let radius = radius
        .max(0.)
        .min((rect.size.height.min(rect.size.width) - width) * 0.5);
    #[cfg(feature = "slug")]
    {
        let document = border(rect.size, radius, width);
        // The icon atlas fits the view box inside a square. Give it a
        // centered square so a wide or tall stroke keeps its native scale.
        let side = rect.size.width.max(rect.size.height);
        let square = Rect::new(
            crate::types::Point::new(rect.center().x - side / 2., rect.center().y - side / 2.),
            Size::new(side, side),
        );
        super::icon::render_document(&document.into(), ctx.scene, square, color);
    }
    // Without vector paths use a solid outline and preserve the hit geometry.
    #[cfg(not(feature = "slug"))]
    ctx.scene
        .primitives
        .push(crate::Primitive::Quad(crate::Quad {
            rect,
            fill: crate::Color::TRANSPARENT,
            corner_radii: crate::types::CornerRadii::all(radius),
            stroke: Some(crate::Stroke { color, width }),
        }));
}

#[cfg(feature = "slug")]
fn border(size: Size, radius: f32, width: f32) -> Document {
    let left = width * 0.5;
    let top = -left;
    let right = size.width - left;
    let bottom = left - size.height;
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
        dash: Some(DashPattern::new(vec![width * 3.0; 2], 0.0)),
        ..Stroke::new(width)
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
