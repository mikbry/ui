//! Generic shadcn-aligned `Breadcrumb` atom (#582) — a trail of items with
//! the last one styled as the current page, separated by `/`.

use crate::theme::WgpuTheme;
use crate::types::{Point, Rect, Scene, Size, Text, TextStyle};

const SEPARATOR_GAP_PX: f32 = 8.0;

/// Emit a breadcrumb trail into `scene` starting at `origin`, vertically
/// centered within `height`. Returns the total width consumed, so a caller
/// measuring this atom (`measure_custom`) and the renderer painting it
/// agree on layout without duplicating the glyph-width math.
pub fn breadcrumb(
    scene: &mut Scene,
    origin: Point,
    height: f32,
    items: &[String],
    current_index: usize,
    theme: &WgpuTheme,
    glyph_width_px: impl Fn(&str) -> f32,
) -> f32 {
    let link_style = theme.body_style();
    let current_style = TextStyle {
        color: theme.tokens.surface_foreground,
        ..link_style
    };
    let separator_style = TextStyle {
        color: theme.tokens.muted_foreground,
        ..link_style
    };

    let mut x = origin.x;
    let line_height = link_style.line_height_px;
    let text_y = origin.y + (height - line_height) * 0.5;

    for (index, item) in items.iter().enumerate() {
        let style = if index == current_index {
            current_style
        } else {
            TextStyle {
                color: theme.tokens.muted_foreground,
                ..link_style
            }
        };
        let width = glyph_width_px(item);
        scene.text(Text {
            rect: Rect::new(Point::new(x, text_y), Size::new(width, line_height)),
            content: item.clone(),
            style,
        });
        x += width;

        if index + 1 < items.len() {
            x += SEPARATOR_GAP_PX;
            let sep_width = glyph_width_px("/");
            scene.text(Text {
                rect: Rect::new(Point::new(x, text_y), Size::new(sep_width, line_height)),
                content: "/".to_string(),
                style: separator_style,
            });
            x += sep_width + SEPARATOR_GAP_PX;
        }
    }

    x - origin.x
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Primitive;

    fn flat_width(s: &str) -> f32 {
        s.len() as f32 * 8.0
    }

    #[test]
    fn emits_one_text_per_item_plus_one_separator_per_gap() {
        let theme = WgpuTheme::default();
        let mut s = Scene::new(Size::new(400.0, 40.0));
        let items = vec![
            "Home".to_string(),
            "Products".to_string(),
            "Widget".to_string(),
        ];
        breadcrumb(
            &mut s,
            Point::new(0.0, 0.0),
            20.0,
            &items,
            2,
            &theme,
            flat_width,
        );

        let texts: Vec<&Text> = s
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Text(t) => Some(t),
                _ => None,
            })
            .collect();
        // 3 items + 2 separators
        assert_eq!(texts.len(), 5);
        assert_eq!(texts[0].content, "Home");
        assert_eq!(texts[1].content, "/");
        assert_eq!(texts[4].content, "Widget");
    }

    #[test]
    fn current_item_uses_the_surface_foreground_color_others_use_muted() {
        let theme = WgpuTheme::default();
        let mut s = Scene::new(Size::new(400.0, 40.0));
        let items = vec!["Home".to_string(), "Widget".to_string()];
        breadcrumb(
            &mut s,
            Point::new(0.0, 0.0),
            20.0,
            &items,
            1,
            &theme,
            flat_width,
        );

        let texts: Vec<&Text> = s
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Text(t) => Some(t),
                _ => None,
            })
            .collect();
        assert_eq!(texts[0].style.color, theme.tokens.muted_foreground);
        assert_eq!(texts[2].style.color, theme.tokens.surface_foreground);
    }
}
