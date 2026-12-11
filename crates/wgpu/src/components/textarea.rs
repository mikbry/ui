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
//!
//! [`scroll_offset_x`]/[`scroll_offset_y`] derive the scroll position
//! from the caret's own location alone, every frame — there is no
//! persisted scroll state. A click that lands inside an already-
//! scrolled box (e.g. on a visible-but-not-last column/row) moves the
//! caret there, which can then re-anchor the scroll around that new,
//! nearer-to-center position rather than leaving the view exactly as
//! it was — a real `<textarea>`'s own scroll position is independent,
//! caller-adjustable state, which this v1 does not model. Known,
//! documented gap, not a target for this round's fix.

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

/// Pixels [`textarea`]'s paint pass — and [`crate::pointer::
/// textarea_caret_hit`]'s inverse y → line/column resolution, which must
/// agree with whatever line this function says is actually on screen —
/// shift every line up by, so a caret whose own line has scrolled past
/// `visible_rows` stays in view (see [`textarea`]'s own doc for the
/// "typing stays visible" behavior this computes). `caret` mirrors
/// [`textarea`]'s own `caret: Option<usize>` parameter: `None`
/// (unfocused) never scrolls, same as that function's own contract.
pub fn scroll_offset_y(
    value: &str,
    caret: Option<usize>,
    visible_rows: f32,
    line_height: f32,
) -> f32 {
    let caret_line = caret.map(|caret| line_and_column(value, caret).0);
    let scroll_lines = match caret_line {
        Some(line_index) if line_index as f32 >= visible_rows => {
            line_index as f32 - visible_rows + 1.0
        }
        _ => 0.0,
    };
    scroll_lines * line_height
}

/// Pixels [`textarea`]'s paint pass — and [`crate::pointer::
/// textarea_caret_hit`]'s inverse x → column resolution, which must
/// agree with whatever column this function says is actually on
/// screen — shift every line *left* by, so a caret whose own column
/// has scrolled past `visible_cols` stays in view. The horizontal
/// counterpart to [`scroll_offset_y`]: this module paints lines with no
/// wrapping (see this module's own doc), so a line longer than `rect`
/// is wide needs the same "keep the caret in view" treatment on the x
/// axis a real `<textarea>` gets from the browser's own horizontal
/// overflow scroll, or a caret past the visible width silently clips
/// away with no way back into view. Same focused-only contract: `caret:
/// None` (unfocused) never scrolls.
pub fn scroll_offset_x(
    value: &str,
    caret: Option<usize>,
    visible_cols: f32,
    avg_advance: f32,
) -> f32 {
    let caret_column = caret.map(|caret| line_and_column(value, caret).1);
    let scroll_cols = match caret_column {
        Some(column) if column as f32 >= visible_cols => column as f32 - visible_cols + 1.0,
        _ => 0.0,
    };
    scroll_cols * avg_advance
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
///
/// Review follow-up: content taller than `rect` used to paint every line
/// unclipped, overlapping whatever a later sibling painted below. Lines
/// and the caret are now clipped to `text_rect` (`Scene::push_clip`/
/// `pop_clip`, the same plain rectangular clip `ScrollArea` content
/// opens), and — unlike a `ScrollArea`, which the caller scrolls
/// explicitly — a focused caret whose own line has scrolled past the
/// last visible row pulls every line up by just enough to keep that row
/// in view, mirroring a real `<textarea>`'s own "typing stays visible"
/// behavior. An unfocused (`caret: None`) box never auto-scrolls: it
/// always shows from the top, same as before this fix.
///
/// Review follow-up: this paints each line with no wrapping (see this
/// module's own doc), so a line longer than `text_rect` is wide used to
/// just keep advancing the caret horizontally with nothing to keep it
/// in view — past `text_rect`'s own width, the caret (and the tail of
/// the line) painted outside the clip opened below and simply
/// vanished, with ongoing edits at the end of a long line invisible.
/// Every line now shifts *left* by [`scroll_offset_x`] too, the exact
/// horizontal counterpart of the vertical auto-scroll above, keeping a
/// focused caret's own column in view the same way.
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
    // Flat per-char advance approximation (see this module's own doc) —
    // real glyph measurement would need a per-provider `glyph_offsets`
    // equivalent this v1 doesn't build.
    let avg_advance = style.text_style.font_size_px * 0.5;

    let caret_line_and_column = caret.map(|caret| line_and_column(value, caret));
    let visible_rows = (text_rect.size.height / line_height).floor().max(1.0);
    let scroll_offset_y = scroll_offset_y(value, caret, visible_rows, line_height);
    let visible_cols = (text_rect.size.width / avg_advance).floor().max(1.0);
    let scroll_offset_x = scroll_offset_x(value, caret, visible_cols, avg_advance);

    scene.push_clip(text_rect);

    // The text-layout system wraps/bounds a run to its own `Text.rect`
    // width (`crate::tessellation`'s own `system.layout(..,
    // Some(text.rect.size.width))` call) — widening by `scroll_offset_x`
    // keeps that budget the same *visible* span as before scrolling
    // (from the shifted-left origin out to the original right edge),
    // instead of narrowing it by the exact amount just scrolled into
    // view and clipping away content the open `push_clip` above would
    // otherwise still show.
    let line_width = text_rect.size.width + scroll_offset_x;
    for (line_index, line) in value.split('\n').enumerate() {
        if line.is_empty() {
            continue;
        }
        let line_rect = Rect::new(
            Point::new(
                text_rect.origin.x - scroll_offset_x,
                text_rect.origin.y + line_index as f32 * line_height - scroll_offset_y,
            ),
            Size::new(line_width, line_height),
        );
        label(scene, line_rect, line.to_string(), text_style);
    }

    if let Some((line_index, column)) = caret_line_and_column {
        let caret_x = text_rect.origin.x + column as f32 * avg_advance - scroll_offset_x;
        let caret_y = text_rect.origin.y + line_index as f32 * line_height - scroll_offset_y;
        scene.quad(Quad {
            rect: Rect::new(Point::new(caret_x, caret_y), Size::new(1.5, line_height)),
            fill: style.caret_color,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
    }

    scene.pop_clip();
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

    /// Review finding: content taller than `rect` used to paint every
    /// line without clipping, overlapping whatever a sibling painted
    /// below. Every line and the caret must now sit inside a
    /// `PushClip(text_rect)`/`PopClip` pair, so the renderer scissors
    /// away anything that would otherwise paint past the box.
    #[test]
    fn textarea_clips_its_content_to_the_inset_text_rect() {
        let mut scene = Scene::new(Size::new(300.0, 200.0));
        // A one-row-tall box (`.rows(1)`-equivalent) holding a five-line
        // value — every line past the first used to paint outside it.
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(200.0, 36.0));
        let text_rect = rect.inset(style().padding);
        textarea(
            &mut scene,
            rect,
            "one\ntwo\nthree\nfour\nfive",
            None,
            20.0,
            &style(),
        );

        let push_index = scene
            .primitives
            .iter()
            .position(|p| matches!(p, Primitive::PushClip(r) if *r == text_rect))
            .expect("must open a clip scope at the inset text rect");
        let pop_index = scene
            .primitives
            .iter()
            .position(|p| matches!(p, Primitive::PopClip))
            .expect("must close the clip scope");
        assert!(
            pop_index > push_index,
            "PopClip must come after PushClip, not before"
        );
        // The box background itself (`input_box`) paints *before* the
        // clip opens — it's the box, not content that could overflow it
        // — so only every `Text` line needs to sit inside the scope.
        for (index, primitive) in scene.primitives.iter().enumerate() {
            if matches!(primitive, Primitive::Text(_)) {
                assert!(
                    index > push_index && index < pop_index,
                    "every painted line must sit inside the clip scope, \
                     not outside it"
                );
            }
        }
    }

    /// Review finding: a caret below the last visible row had nothing
    /// keeping it in view — typing past the box's own height just
    /// scrolled the caret out from under the clip with no way back.
    /// Every line (and the caret) must shift up by just enough to keep
    /// the caret's own line inside the visible window.
    #[test]
    fn textarea_scrolls_so_a_focused_caret_past_the_last_visible_row_stays_in_view() {
        let mut scene = Scene::new(Size::new(300.0, 200.0));
        let line_height = 20.0;
        // A one-row-tall box: only one line fits without scrolling.
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(200.0, 36.0));
        let text_rect = rect.inset(style().padding);
        let value = "one\ntwo\nthree\nfour\nfive";
        // Caret at the start of "five" (line index 4, the last line).
        let caret = value.len() - "five".len();

        textarea(&mut scene, rect, value, Some(caret), line_height, &style());

        let caret_quad = scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q) if q.fill == style().caret_color => Some(q),
                _ => None,
            })
            .next_back()
            .expect("a focused textarea must paint a caret quad");
        assert_eq!(
            caret_quad.rect.origin.y, text_rect.origin.y,
            "with only one visible row, the caret's own line must scroll \
             to land exactly at the top of the visible text rect"
        );

        let five_text = scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Text(t) if t.content == "five" => Some(t),
                _ => None,
            })
            .expect("the caret's own line must still be painted");
        assert_eq!(
            five_text.rect.origin.y, text_rect.origin.y,
            "the caret's own line (\"five\") must scroll to the same y as \
             the caret quad above it"
        );
    }

    /// Review finding: a caret past the last visible column had nothing
    /// keeping it in view — this module paints lines with no wrapping
    /// (see its own doc), so a long line just kept advancing the caret
    /// horizontally with the clip cutting it away once it left
    /// `text_rect`. The review's own repro: an 80-character line in a
    /// default-width box painted its caret at x=573 while the clip
    /// ended at x=227. Every line (and the caret) must now shift left
    /// by just enough to keep the caret's own column inside the visible
    /// window.
    #[test]
    fn textarea_scrolls_so_a_focused_caret_past_the_last_visible_column_stays_in_view() {
        let mut scene = Scene::new(Size::new(300.0, 200.0));
        let line_height = 20.0;
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(DEFAULT_WIDTH_PX, 80.0));
        let text_rect = rect.inset(style().padding);
        let avg_advance = style().text_style.font_size_px * 0.5;
        let visible_cols = (text_rect.size.width / avg_advance).floor().max(1.0);

        // An 80-character single line (matches the review's own repro),
        // caret at the very end.
        let value = "x".repeat(80);
        let caret = value.len();

        textarea(&mut scene, rect, &value, Some(caret), line_height, &style());

        let caret_quad = scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q) if q.fill == style().caret_color => Some(q),
                _ => None,
            })
            .next_back()
            .expect("a focused textarea must paint a caret quad");
        assert!(
            caret_quad.rect.origin.x >= text_rect.origin.x
                && caret_quad.rect.origin.x <= text_rect.origin.x + text_rect.size.width,
            "the caret must stay inside the visible text rect (x in \
             [{}, {}]), not scroll out past it at x={}",
            text_rect.origin.x,
            text_rect.origin.x + text_rect.size.width,
            caret_quad.rect.origin.x
        );

        // The line itself must have scrolled left by exactly enough to
        // keep column 80 (the caret's own column) at the last visible
        // one — same cross-check `textarea_scrolls_so_a_focused_caret_
        // past_the_last_visible_row_stays_in_view` makes against the
        // painted line's own y.
        let line_text = scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Text(t) => Some(t),
                _ => None,
            })
            .expect("the line must still be painted");
        let expected_scroll_offset_x = (80.0 - visible_cols + 1.0) * avg_advance;
        assert_eq!(
            line_text.rect.origin.x,
            text_rect.origin.x - expected_scroll_offset_x,
            "the line must scroll left by exactly enough to keep the \
             caret's own column in view"
        );
        // The text-layout system bounds a run to its own rect width
        // (`crate::tessellation`'s `system.layout(.., Some(text.rect.
        // size.width))`), so a `line_rect` left at `text_rect`'s own
        // (narrower) width after shifting its origin left would have
        // the layout system truncate away exactly the newly-revealed
        // tail of the line this scroll was meant to show — the line's
        // own rect must widen by `scroll_offset_x` so its right edge
        // still reaches all the way out to the visible window's own
        // right edge, not fall short of it.
        assert_eq!(
            line_text.rect.origin.x + line_text.rect.size.width,
            text_rect.origin.x + text_rect.size.width,
            "the line's own rect must still reach the visible window's \
             right edge after scrolling, not a narrower span that would \
             have the text layout truncate the newly-revealed tail"
        );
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
