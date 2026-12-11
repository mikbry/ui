//! `textarea` — multi-line text-area chrome (#581).
//!
//! Unlike `text_field_editable`'s real-glyph-measured caret/selection
//! (#182/#351/#446/#504), this paints each explicit line with the plain
//! [`label`] helper and places the caret via a flat per-char
//! advance-width approximation — the same simplification
//! `text_field_editable`'s own module doc says this crate used for
//! caret/selection *before* #182's exact glyph measurement landed.
//! Reproducing that system's full per-line `glyph_offsets` equivalent
//! (plus selection-highlight quads, an IME composing underline, and
//! clip-bracketed selected-text color) is a large undertaking in its own
//! right and is intentionally not duplicated here for v1: typing,
//! Backspace/Delete, Home/End/ArrowUp/ArrowDown navigation (including
//! [`mikui_core::headless::TextareaEditState::move_up`]/`move_down`'s own
//! sticky-column behavior), and Shift+Arrow selection all work correctly
//! through the data model regardless of how it paints — only the
//! *visual* selection highlight and a pixel-exact caret position are the
//! known gap on this backend specifically, documented here rather than
//! silently approximated away. `mikui-web` has neither gap (a real
//! `<textarea>` renders both natively); `mikui-console` has no visual
//! caret/highlight concept to begin with.

use crate::theme::InputStyle;
use crate::types::{CornerRadii, Point, Quad, Rect, Scene, Size, Stroke, TextAlign, TextStyle};

use super::label;

/// Default box width — chosen to match `components::text_field`'s own
/// unstated single-line default sizing order of magnitude, wide enough
/// for a typical multi-word line.
pub const DEFAULT_WIDTH_PX: f32 = 240.0;

fn input_box(scene: &mut Scene, rect: Rect, style: &InputStyle) {
    scene.quad(Quad {
        rect,
        fill: style.fill,
        corner_radii: CornerRadii::all(style.corner_radius),
        stroke: Some(Stroke {
            color: style.stroke,
            width: style.stroke_width,
        }),
    });
}

/// The 0-based `(line_index, column_in_chars)` of byte offset `caret`
/// within `value` — the inverse of [`textarea_caret_byte_offset`].
fn line_and_column(value: &str, caret: usize) -> (usize, usize) {
    let caret = caret.min(value.len());
    let mut line_index = 0;
    let mut line_start = 0;
    for (byte_idx, b) in value.bytes().enumerate() {
        if byte_idx >= caret {
            break;
        }
        if b == b'\n' {
            line_index += 1;
            line_start = byte_idx + 1;
        }
    }
    let column = value[line_start..caret].chars().count();
    (line_index, column)
}

/// The inverse of `line_and_column` (private to this module): the byte offset of `column` chars
/// into `line_index` of `value` (clamped to that line's own length) —
/// shared by [`crate::pointer::textarea_caret_hit`] so a click resolves
/// through the exact same line/column model this module paints with.
pub fn byte_offset_for_line_and_column(value: &str, line_index: usize, column: usize) -> usize {
    let lines: Vec<&str> = value.split('\n').collect();
    let line_index = line_index.min(lines.len().saturating_sub(1));
    let line_start: usize = lines[..line_index].iter().map(|l| l.len() + 1).sum();
    let line = lines[line_index];
    let line_end = line_start + line.len();
    let col_offset: usize = line
        .char_indices()
        .nth(column)
        .map(|(i, _)| i)
        .unwrap_or(line.len());
    (line_start + col_offset).min(line_end)
}

/// Paint `value` (split on `\n`), one line per row at `line_height`
/// inside `rect`, plus a caret bar at `caret`'s resolved line/column when
/// `caret` is `Some` — `None` paints no caret, matching
/// `text_field_editable`'s own focused-only caret contract.
pub fn textarea(
    scene: &mut Scene,
    rect: Rect,
    value: &str,
    caret: Option<usize>,
    line_height: f32,
    style: &InputStyle,
) {
    input_box(scene, rect, style);
    let text_rect = rect.inset(style.padding);
    let text_style = TextStyle {
        align: TextAlign::Start,
        color: style.text_color,
        ..style.text_style
    };

    for (line_index, line) in value.split('\n').enumerate() {
        if line.is_empty() {
            continue;
        }
        let line_rect = Rect::new(
            Point::new(
                text_rect.origin.x,
                text_rect.origin.y + line_index as f32 * line_height,
            ),
            Size::new(text_rect.size.width, line_height),
        );
        label(scene, line_rect, line.to_string(), text_style);
    }

    if let Some(caret) = caret {
        let (line_index, column) = line_and_column(value, caret);
        // Flat per-char advance approximation (see this module's own
        // doc) — real glyph measurement would need a per-provider
        // `glyph_offsets` equivalent this v1 doesn't build.
        let avg_advance = style.text_style.font_size_px * 0.5;
        let caret_x = text_rect.origin.x + column as f32 * avg_advance;
        let caret_y = text_rect.origin.y + line_index as f32 * line_height;
        scene.quad(Quad {
            rect: Rect::new(Point::new(caret_x, caret_y), Size::new(1.5, line_height)),
            fill: style.caret_color,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::WgpuTheme;
    use crate::types::{Primitive, Size};

    fn style() -> InputStyle {
        WgpuTheme::default().input(true)
    }

    #[test]
    fn textarea_paints_the_box_and_one_text_primitive_per_non_empty_line() {
        let mut scene = Scene::new(Size::new(300.0, 200.0));
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(200.0, 80.0));
        textarea(&mut scene, rect, "first\n\nthird", None, 20.0, &style());

        let quads = scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Quad(_)))
            .count();
        assert_eq!(quads, 1, "just the box — no caret when unfocused");

        let texts: Vec<_> = scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Text(t) => Some(t.content.as_str()),
                _ => None,
            })
            .collect();
        // The empty middle line paints nothing — matches shadcn-level
        // emptiness being invisible, same as any other empty label.
        assert_eq!(texts, vec!["first", "third"]);
    }

    #[test]
    fn textarea_paints_a_caret_quad_only_when_focused() {
        let mut scene = Scene::new(Size::new(300.0, 200.0));
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(200.0, 80.0));
        textarea(&mut scene, rect, "ab\ncd", Some(1), 20.0, &style());

        let quads: Vec<_> = scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Quad(_)))
            .collect();
        assert_eq!(quads.len(), 2, "box + caret");
    }

    #[test]
    fn line_and_column_resolves_across_explicit_lines() {
        assert_eq!(line_and_column("abcd\nxy\nefgh", 0), (0, 0));
        assert_eq!(line_and_column("abcd\nxy\nefgh", 3), (0, 3));
        assert_eq!(line_and_column("abcd\nxy\nefgh", 5), (1, 0));
        assert_eq!(line_and_column("abcd\nxy\nefgh", 8), (2, 0));
        assert_eq!(line_and_column("abcd\nxy\nefgh", 12), (2, 4));
    }

    #[test]
    fn byte_offset_for_line_and_column_is_the_inverse_of_line_and_column() {
        let value = "abcd\nxy\nefgh";
        for caret in 0..=value.len() {
            let (line, col) = line_and_column(value, caret);
            assert_eq!(byte_offset_for_line_and_column(value, line, col), caret);
        }
    }

    #[test]
    fn byte_offset_for_line_and_column_clamps_a_too_large_column_to_the_line_end() {
        let value = "abcd\nxy\nefgh";
        // Line 1 ("xy") is only 2 chars long.
        assert_eq!(byte_offset_for_line_and_column(value, 1, 99), 7);
    }

    #[test]
    fn byte_offset_for_line_and_column_clamps_a_too_large_line_to_the_last_one() {
        let value = "abcd\nxy\nefgh";
        assert_eq!(byte_offset_for_line_and_column(value, 99, 0), 8);
    }
}
