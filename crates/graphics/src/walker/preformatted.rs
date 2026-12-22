//! Painting and theme resolution for styled, preformatted Text elements.
use super::{
    Color, CornerRadii, Point, Quad, Rect, Size, Text, TextStyle, WgpuRenderCtx, WgpuTheme,
};
use mikui_style::element::{Paint, PreformattedText, TextRow};

pub(crate) fn color(paint: Paint, theme: &WgpuTheme) -> Color {
    let tokens = &theme.tokens;
    let dark = tokens.surface.r < tokens.surface_foreground.r;
    match paint {
        // The same transition factor as a sized Button. A transparent
        // surface is not evidence that the application uses the dark theme.
        Paint::Themed { light, dark } => crate::theme::recipe_color(light, tokens).lerp(
            crate::theme::recipe_color(dark, tokens),
            tokens.input_idle_fill_opacity,
        ),
        Paint::Primary => tokens.primary,
        Paint::PrimaryTone {
            light,
            dark: night,
            chroma_scale,
        } => {
            let base = mikui_color::Oklch::from_srgb(tokens.primary.into());
            mikui_color::Oklch::with_alpha(
                if dark { night } else { light },
                base.c * chroma_scale,
                base.h,
                base.alpha,
            )
            .to_srgb()
            .into()
        }
        Paint::PrimaryForeground => tokens.primary_foreground,
        Paint::Secondary => tokens.secondary,
        Paint::SecondaryForeground => tokens.secondary_foreground,
        Paint::Background => tokens.surface,
        Paint::BackgroundTint { light, dark: night } => {
            tokens
                .surface
                .multiply_alpha(if dark { night } else { light })
        }
        Paint::Foreground => tokens.surface_foreground,
        Paint::MutedForeground => tokens.muted_foreground,
        Paint::Muted => tokens.muted,
        Paint::InputTint(alpha) => tokens.input.multiply_alpha(alpha),
        Paint::MutedTint(alpha) => tokens.muted.multiply_alpha(alpha),
        Paint::Border => tokens.border,
        Paint::Destructive => tokens.destructive,
        Paint::ForegroundTint(alpha) => tokens.surface_foreground.multiply_alpha(alpha),
        Paint::DestructiveTint { light, dark: night } => tokens
            .destructive
            .multiply_alpha(if dark { night } else { light }),
        Paint::Srgb { light, dark: night } => {
            let [r, g, b] = if dark { night } else { light };
            Color::from_srgb(
                f32::from(r) / 255.0,
                f32::from(g) / 255.0,
                f32::from(b) / 255.0,
            )
        }
    }
}

pub(super) fn paint(
    ctx: &mut WgpuRenderCtx<'_>,
    rect: Rect,
    text: &PreformattedText,
    offset: [f32; 2],
) {
    let size = viewport(text, Some(rect.size.width));
    let offset = [
        offset[0].min(size.overflow[0]),
        offset[1].min(size.overflow[1]),
    ];
    let left = rect.origin.x + text.padding + text.gutter - offset[0];
    let mut y = rect.origin.y + text.padding_top - offset[1];
    let bottom = rect.origin.y + rect.size.height;
    ctx.scene.push_clip(rect);
    let at = |x, y, w, h| Rect::new(Point::new(x, y), Size::new(w, h));
    let style = TextStyle {
        font_size_px: text.font_size,
        line_height_px: text.line_height,
        ..ctx.theme.body_style()
    };
    for row in &text.rows {
        if y >= bottom {
            break;
        }
        let count = cells(row).max(1).div_ceil(size.columns);
        let height = count as f32 * text.line_height;
        if y + height > rect.origin.y {
            if let Some(fill) = row.fill {
                ctx.scene.quad(Quad {
                    rect: at(rect.origin.x, y, rect.size.width, height),
                    fill: color(fill, ctx.theme),
                    corner_radii: CornerRadii::all(0.0),
                    stroke: None,
                });
            }
            let mut end = left;
            for run in row.gutter.iter().rev() {
                let width = run.text.chars().count() as f32 * text.cell;
                end -= width;
                ctx.scene.text(Text {
                    rect: at(end, y, width, text.line_height),
                    content: run.text.clone(),
                    style: TextStyle {
                        color: color(run.color, ctx.theme),
                        ..style
                    },
                });
            }
            let mut col = 0;
            for run in &row.runs {
                let color = color(run.color, ctx.theme);
                for ch in run.text.chars() {
                    let x = left + (col % size.columns) as f32 * text.cell;
                    let top = y + (col / size.columns) as f32 * text.line_height;
                    col += 1;
                    if ch.is_whitespace()
                        || x + text.cell <= rect.origin.x
                        || x >= rect.origin.x + rect.size.width
                        || top + text.line_height <= rect.origin.y
                        || top >= bottom
                    {
                        continue;
                    }
                    ctx.scene.text(Text {
                        rect: at(x, top, 2.0 * text.cell, text.line_height),
                        content: ch.to_string(),
                        style: TextStyle { color, ..style },
                    });
                }
            }
        }
        y += height;
    }
    ctx.scene.pop_clip();
}

pub struct TextViewport {
    pub width: f32,
    pub height: f32,
    pub columns: usize,
    pub overflow: [f32; 2],
}

/// A width-constrained viewport over the visible text rows.
pub fn viewport(text: &PreformattedText, width: Option<f32>) -> TextViewport {
    let longest = text.rows.iter().map(cells).max().unwrap_or(0);
    let insets = 2.0 * text.padding + text.gutter;
    let natural_width = insets + text.cell * longest as f32;
    let width = width.unwrap_or(natural_width);
    let columns = if text.wrap {
        (((width - insets) / text.cell).floor() as usize).max(1)
    } else {
        usize::MAX
    };
    let line_count = text
        .rows
        .iter()
        .map(|row| cells(row).max(1).div_ceil(columns))
        .sum::<usize>()
        .max(1);
    let natural_height =
        text.line_height * line_count as f32 + text.padding_top + text.padding_bottom;
    let height = natural_height.min(text.max_height.unwrap_or(f32::INFINITY));
    TextViewport {
        width,
        height,
        columns,
        overflow: [
            if text.wrap {
                0.0
            } else {
                (natural_width - width).max(0.0)
            },
            if text.vertical_scroll {
                natural_height - height
            } else {
                0.0
            },
        ],
    }
}

fn cells(row: &TextRow) -> usize {
    row.runs.iter().map(|run| run.text.chars().count()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_color::Oklch;

    #[test]
    fn primary_tone_tracks_palette_hue_opacity_and_surface_brightness() {
        let paint = Paint::PrimaryTone {
            light: 0.72,
            dark: 0.35,
            chroma_scale: 0.5,
        };
        for (mut theme, lightness) in [(WgpuTheme::light(), 0.72), (WgpuTheme::dark(), 0.35)] {
            for hue in [80., 240.] {
                theme.tokens.primary = Oklch::with_alpha(0.6, 0.08, hue, 0.8).to_srgb().into();
                let tone = Oklch::from_srgb(color(paint, &theme).into());
                assert!((tone.l - lightness).abs() < 0.001);
                assert!((tone.c - 0.04).abs() < 0.001);
                assert!((tone.h - hue).abs() < 0.1);
                assert!((tone.alpha - 0.8).abs() < 0.001);
            }
        }
    }
}

#[cfg(test)]
mod themed_paint_tests {
    use super::*;
    #[test]
    fn transparent_light_surfaces_keep_light_recipe_tokens() {
        let mut theme = WgpuTheme::light();
        theme.tokens.surface = Color::TRANSPARENT;
        let active = mikui_style::pagination::link("icon", true, false).surface;
        assert_eq!(color(active.fill, &theme), theme.tokens.surface);
        assert_eq!(color(active.stroke.unwrap().0, &theme), theme.tokens.border);
    }
}
