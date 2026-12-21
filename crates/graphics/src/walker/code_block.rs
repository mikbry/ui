//! Code display is clipped independently from its ordinary child buttons.
use super::{Color, CornerRadii, Point, Quad, Rect, Size, Text, TextStyle, WgpuRenderCtx};
use mikui_runtime::code_block::{CodeContent, LineVariant, Tone};

fn quad(ctx: &mut WgpuRenderCtx<'_>, rect: Rect, fill: Color, radius: f32) {
    ctx.scene.quad(Quad {
        rect,
        fill,
        corner_radii: CornerRadii::all(radius),
        stroke: None,
    });
}

fn text(ctx: &mut WgpuRenderCtx<'_>, rect: Rect, content: String, color: Color, font_size_px: f32) {
    ctx.scene.text(Text {
        rect,
        content,
        style: TextStyle {
            font_size_px,
            line_height_px: rect.size.height,
            color,
            ..ctx.theme.body_style()
        },
    });
}

pub(super) fn paint(ctx: &mut WgpuRenderCtx<'_>, rect: Rect, block: &CodeContent) {
    let m = block.metrics(rect.size.width);
    let at = |x, y, w, h| {
        Rect::new(
            Point::new(rect.origin.x + x, rect.origin.y + y),
            Size::new(w, h),
        )
    };
    let tokens = &ctx.theme.tokens;
    let muted = tokens.muted_foreground;
    let error = tokens.destructive;
    let fg = if block.destructive {
        error
    } else {
        tokens.surface_foreground
    };
    let dark = tokens.surface.r < tokens.surface_foreground.r;
    let fill = if block.destructive {
        error.multiply_alpha(if dark { 0.10 } else { 0.05 })
    } else {
        tokens.muted
    };
    quad(ctx, rect, fill, 16.0);
    if !block.title.is_empty() {
        let end = block
            .actions
            .iter()
            .filter(|a| **a != mikui_runtime::code_block::CodeAction::Expand)
            .count() as f32
            * 28.0;
        let title = at(
            m.padding,
            m.padding,
            (rect.size.width - 2.0 * m.padding - end).max(0.0),
            20.0,
        );
        ctx.scene.push_clip(title);
        text(ctx, title, block.title.clone(), fg, m.font_size);
        ctx.scene.pop_clip();
    }
    let top = m.padding + m.header;
    let mut y = top - block.scroll[1].min(m.overflow[1]) as f32;
    let left = m.padding + m.gutter - block.scroll[0].min(m.overflow[0]) as f32;
    let mut remaining = block.revealed.unwrap_or(usize::MAX);
    ctx.scene.push_clip(at(0.0, top, rect.size.width, m.body));
    for (i, line) in block.lines.iter().enumerate() {
        if remaining == 0 || y >= top + m.body {
            break;
        }
        let count = line
            .spans
            .iter()
            .map(|(_, s)| s.chars().count())
            .sum::<usize>()
            .min(remaining);
        let height = count.max(1).div_ceil(m.columns) as f32 * m.line_height;
        if y + height > top {
            if line.variant != LineVariant::Default {
                let bg = if line.variant == LineVariant::Removed {
                    error.multiply_alpha(0.1)
                } else {
                    fg.multiply_alpha(0.05)
                };
                quad(ctx, at(0.0, y, rect.size.width, height), bg, 0.0);
            }
            if let Some(first) = block.first {
                let digits = first.saturating_add(i).to_string();
                let x = left - (digits.len() + 2) as f32 * m.cell;
                text(
                    ctx,
                    at(x, y, m.gutter, m.line_height),
                    digits,
                    muted,
                    m.font_size,
                );
            }
            let sign = match line.variant {
                LineVariant::Added => "+",
                LineVariant::Removed => "−",
                _ => "",
            };
            if !sign.is_empty() {
                text(
                    ctx,
                    at(left - m.cell * 1.5, y, 2.0 * m.cell, m.line_height),
                    sign.into(),
                    if sign == "+" { fg } else { error },
                    m.font_size,
                );
            }
            // Fixed cell origins keep indentation, columns and wrapped rows aligned
            // even when a host only supplies a proportional fallback face.
            let mut col = 0;
            for (tone, span) in &line.spans {
                let color = match tone {
                    Tone::Muted => muted,
                    Tone::Error => error,
                    Tone::Plain => fg,
                    other => {
                        let (r, g, b) = match (other, dark) {
                            (Tone::Keyword, true) => (255, 123, 114),
                            (Tone::Keyword, false) => (207, 34, 46),
                            (Tone::String, true) => (165, 214, 255),
                            (Tone::String, false) => (10, 48, 105),
                            (Tone::Function, true) => (210, 168, 255),
                            (Tone::Function, false) => (130, 80, 223),
                            (_, true) => (121, 192, 255),
                            (_, false) => (5, 80, 174),
                        };
                        Color::from_srgb(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
                    }
                };
                for c in span.chars() {
                    if col >= count {
                        break;
                    }
                    let x = left + (col % m.columns) as f32 * m.cell;
                    let row = y + (col / m.columns) as f32 * m.line_height;
                    col += 1;
                    if c.is_whitespace()
                        || x + m.cell <= 0.0
                        || x >= rect.size.width
                        || row + m.line_height <= top
                        || row >= top + m.body
                    {
                        continue;
                    }
                    text(
                        ctx,
                        at(x, row, 2.0 * m.cell, m.line_height),
                        c.to_string(),
                        color,
                        m.font_size,
                    );
                }
            }
        }
        remaining = remaining.saturating_sub(count + 1);
        y += height;
    }
    ctx.scene.pop_clip();
}
