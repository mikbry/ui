//! Animate a text highlight using the same positioned glyphs as static text.
use super::{Color, Point, Primitive, Rect, Size, WgpuRenderCtx};
use mikui_style::element::Shimmer;

pub(super) fn paint(
    ctx: &mut WgpuRenderCtx<'_>,
    start: usize,
    rect: Rect,
    font_size: f32,
    seconds: f32,
    rtl: bool,
) {
    // Estimate a zero's advance. Quantize the gradient into nonoverlapping
    // vertical strips so this effect needs no new shader or rasterized image.
    let spread = Shimmer::SPREAD_PX + Shimmer::SPREAD_CH * font_size * 0.55;
    let phase = (seconds / Shimmer::DURATION_SECONDS).rem_euclid(1.);
    let phase = if rtl { 1. - phase } else { phase };
    let center = rect.origin.x + phase * (rect.size.width + 2. * spread) - spread;
    let dark = super::preformatted::uses_dark_palette(ctx.theme);
    if ctx.scene.primitives[start..].iter().any(|primitive| {
        !matches!(
            primitive,
            Primitive::PositionedText { .. } | Primitive::Quad(_)
        )
    }) {
        return;
    }
    let glyphs = ctx.scene.primitives.split_off(start);
    let mut left = rect.origin.x - font_size;
    let end = rect.origin.x + rect.size.width + font_size;
    for i in 0..=17 {
        let right = if i == 17 {
            end
        } else {
            (center + spread * (i as f32 / 8. - 1.)).round().min(end)
        };
        if right <= left {
            continue;
        }
        let strength = (1. - ((left + right) * 0.5 - center).abs() / spread).max(0.);
        ctx.scene.push_clip(Rect::new(
            Point::new(left, rect.origin.y),
            Size::new(right - left, rect.size.height),
        ));
        for primitive in &glyphs {
            let mut glyph = primitive.clone();
            let color = match &mut glyph {
                Primitive::PositionedText { color, .. } => color,
                Primitive::Quad(quad) => &mut quad.fill,
                _ => continue,
            };
            let highlight = if dark {
                Color::rgb(1., 1., 1.)
            } else {
                color.multiply_alpha(Shimmer::MIN_ALPHA)
            };
            *color = color.lerp(highlight, strength);
            ctx.scene.primitives.push(glyph);
        }
        ctx.scene.pop_clip();
        left = right;
    }
}
