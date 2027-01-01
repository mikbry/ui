//! `textarea` — multi-line text-area chrome (#581).
//!
//! Review follow-up (round 3): this used to place the caret via a flat
//! per-char advance-width approximation (`font_size_px * 0.5`) instead of
//! `text_field_editable`'s own real `EditorLine` measurement —
//! reasonable-looking for a monospace guess, but a real proportional
//! font's wide glyphs (confirmed repro: 100 `W`s in the bundled Lato
//! font) advance well past that guess, so the *approximated* scroll math
//! undershot how far to scroll, and the real tessellation pass's own
//! `max_width_px`-gated ellipsis synthesis (#182) then truncated the
//! caret's own line — exactly the "editing is invisible" bug the
//! approximation was meant to avoid in the first place. This now reuses
//! the same per-line `EditorLine` measurement `text_field_editable` does, so
//! caret placement, horizontal auto-scroll, and hit-testing
//! ([`crate::pointer::textarea_caret_hit`]) all measure against the same
//! real glyph positions the tessellation pass will actually paint.
//!
//! What's still a documented v1 gap, same as before: no visual
//! selection-highlight quads (typing,
//! Backspace/Delete, Home/End/ArrowUp/ArrowDown navigation — including
//! [`mikui_core::headless::TextareaEditState::move_up`]/`move_down`'s own
//! sticky-column behavior — and Shift+Arrow selection all work correctly
//! through the data model regardless of how it paints). A canvas host's
//! composing text is underlined. `mikui-web`'s DOM backend has no such gap (a
//! real `<textarea>` paints it natively); `mikui-console`
//! has no visual caret/highlight concept to begin with.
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

use crate::components::text_field::{field_label, line_left};
use crate::editor_line::EditorLine;
use crate::scene::{Quad, Scene, Stroke};
use crate::theme::InputStyle;
use crate::types::{CornerRadii, Point, Rect, Size, TextAlign, TextStyle};
use mikui_text::{bidi::BaseDirection, FontId, TextSystem};

/// Default box width — chosen to match `components::text_field`'s own
/// unstated single-line default sizing order of magnitude, wide enough
/// for a typical multi-word line.
pub const DEFAULT_WIDTH_PX: f32 = 240.0;

fn input_box(scene: &mut Scene, rect: Rect, style: &InputStyle) {
    if style.stroke_width == 0.0 && style.fill.a == 0.0 {
        return;
    }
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
pub(crate) fn line_and_column(value: &str, caret: usize) -> (usize, usize) {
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
/// agree with whatever position this function says is actually on
/// screen — shift every line *left* by, so a caret whose own real
/// pixel position (`caret_x`, from `EditorLine` against the
/// caret's own line — *not* a column count: see this module's own doc
/// for why a flat per-char approximation under/over-shoots a real
/// proportional font's glyph widths) has scrolled past the visible
/// window stays in view. The horizontal counterpart to
/// [`scroll_offset_y`]: this module paints lines with no wrapping (see
/// this module's own doc), so a line longer than `rect` is wide needs
/// the same "keep the caret in view" treatment on the x axis a real
/// `<textarea>` gets from the browser's own horizontal overflow scroll,
/// or a caret past the visible width silently clips away with no way
/// back into view.
///
/// `caret_x` is `None` for an unfocused box (never scrolls, same
/// contract as [`scroll_offset_y`]'s own `caret: None`) or an empty
/// line. `visible_width_px` is the box's own inset text-rect width;
/// `caret_width_px` is the painted caret quad's own width, so the
/// caret's *trailing* edge — not just its leading one — stays inside
/// the visible window once scrolled.
pub fn scroll_offset_x(caret_x: Option<f32>, visible_width_px: f32, caret_width_px: f32) -> f32 {
    match caret_x {
        Some(caret_x) if caret_x + caret_width_px > visible_width_px => {
            caret_x + caret_width_px - visible_width_px
        }
        _ => 0.0,
    }
}

/// The painted caret's width.
const CARET_WIDTH_PX: f32 = 1.5;

/// How far every line moves to keep the caret in view: left for a
/// left-to-right box, right for a right-to-left one. `value` is what is
/// painted; `None` is an unfocused box.
pub(crate) fn caret_scroll_x(
    text_system: &dyn TextSystem,
    font_id: FontId,
    text_style: &TextStyle,
    value: &str,
    caret: Option<usize>,
    text_rect: Rect,
) -> f32 {
    let Some(caret) = caret else {
        return 0.0;
    };
    let caret = caret.min(value.len());
    let start = value[..caret].rfind('\n').map_or(0, |at| at + 1);
    let line = value[start..].split('\n').next().unwrap_or("");
    let line = EditorLine::measure(text_system, line, font_id, text_style);
    scroll_x_to(
        &line,
        caret - start,
        text_style.base_direction,
        text_rect.size.width,
    )
}

/// [`caret_scroll_x`] for a caret at the byte `at` of a measured `line`, in a
/// box `width` wide.
fn scroll_x_to(line: &EditorLine<'_>, at: usize, base: BaseDirection, width: f32) -> f32 {
    let x = line.x(at);
    // How far the caret is from the side the line starts at. At the far left
    // of a right-to-left line its width is inside the box already.
    if base == BaseDirection::Rtl {
        scroll_offset_x(Some(line.width() - x), width, 0.0)
    } else {
        scroll_offset_x(Some(x), width, CARET_WIDTH_PX)
    }
}

/// Where a line of `width` starts, scrolled by [`caret_scroll_x`].
pub(crate) fn line_origin_x(text_rect: Rect, width: f32, base: BaseDirection, scroll: f32) -> f32 {
    let left = line_left(text_rect, width, base);
    if base == BaseDirection::Rtl {
        left + scroll
    } else {
        left - scroll
    }
}

/// `x` of a mark `width` wide. At the right edge of a right-to-left line the
/// clip would hide it.
fn mark_x(text_rect: Rect, x: f32, width: f32, base: BaseDirection) -> f32 {
    if base == BaseDirection::Rtl {
        x.min(text_rect.width_end() - width)
    } else {
        x
    }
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
/// Review follow-up (round 3): this paints each line with no wrapping
/// (see this module's own doc), so a line longer than `text_rect` is
/// wide used to just keep advancing the caret horizontally with nothing
/// to keep it in view — past `text_rect`'s own width, the caret (and
/// the tail of the line) painted outside the clip opened below and
/// simply vanished, with ongoing edits at the end of a long line
/// invisible. Every line now shifts *left* by [`scroll_offset_x`] too,
/// the exact horizontal counterpart of the vertical auto-scroll above,
/// keeping a focused caret's own real pixel position in view the same
/// way — measured via `EditorLine` against `text_system`/`font_id`
/// (the real font/shaping the tessellation pass will paint with, not a
/// flat per-char approximation: see this module's own doc for why that
/// approximation itself caused a real ellipsis-truncation bug).
#[allow(clippy::too_many_arguments)] // mirrors `text_field_editable`'s own real-glyph-measurement parameter list (text_system/font_id alongside the existing geometry/style).
pub fn textarea(
    scene: &mut Scene,
    rect: Rect,
    value: &str,
    caret: Option<usize>,
    line_height: f32,
    style: &InputStyle,
    text_system: &dyn TextSystem,
    font_id: FontId,
) {
    textarea_composing(
        scene,
        rect,
        value,
        caret,
        line_height,
        style,
        text_system,
        font_id,
        None,
        true,
    );
}

/// [`textarea`] with the composing range underlined. Returns where the painted
/// caret is, inside the box's own clip.
#[allow(clippy::too_many_arguments)]
pub(crate) fn textarea_composing(
    scene: &mut Scene,
    rect: Rect,
    value: &str,
    caret: Option<usize>,
    line_height: f32,
    style: &InputStyle,
    text_system: &dyn TextSystem,
    font_id: FontId,
    composing: Option<(usize, usize)>,
    show_caret: bool,
) -> Option<Rect> {
    input_box(scene, rect, style);
    let text_rect = rect.inset(style.padding);
    let text_style = TextStyle {
        align: TextAlign::Start,
        color: style.text_color,
        ..style.text_style
    };
    let lines: Vec<&str> = value.split('\n').collect();
    let caret_line_and_column = caret.map(|caret| line_and_column(value, caret));
    let visible_rows = (text_rect.size.height / line_height).floor().max(1.0);
    let scroll_offset_y = scroll_offset_y(value, caret, visible_rows, line_height);
    let base = text_style.base_direction;
    // Laying out a long line is most of a frame's work: each is measured once.
    let measured: Vec<EditorLine<'_>> = lines
        .iter()
        .map(|line| EditorLine::measure(text_system, line, font_id, &text_style))
        .collect();
    // The caret's line, and its byte offset in it.
    let caret_at = caret.zip(caret_line_and_column).map(|(caret, (row, _))| {
        let start = byte_offset_for_line_and_column(value, row, 0);
        (row, caret.min(value.len()) - start)
    });
    let scroll_x = caret_at.map_or(0.0, |(row, at)| {
        scroll_x_to(&measured[row], at, base, text_rect.size.width)
    });
    // The left of a line on screen, and its width.
    let place = |row: usize| {
        let width = measured[row].width();
        (line_origin_x(text_rect, width, base, scroll_x), width)
    };

    scene.push_clip(text_rect);

    for (line_index, line) in lines.iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        // Real width for *this* line (not just the caret's own line —
        // any painted line could in principle be long enough to
        // ellipsize) — the text-layout system wraps/bounds a run to its
        // own `Text.rect` width (`crate::tessellation`'s own
        // `system.layout(.., Some(text.rect.size.width))` call), so a
        // `line_rect` any narrower than the line's own real measured
        // width would have that system truncate it away, regardless of
        // `push_clip` above still being the thing that actually crops
        // it visually. `WIDTH_RECOVERY_EPSILON_PX` guards the exact-fit
        // case from `f32` rounding landing a hair under the real width
        // and triggering ellipsis anyway.
        let (left, width) = place(line_index);
        let rect_width =
            (width + mikui_layout::WIDTH_RECOVERY_EPSILON_PX).max(text_rect.size.width);
        // A right-to-left line is painted from its right end.
        let x = if base == BaseDirection::Rtl {
            left + width - rect_width
        } else {
            left
        };
        let line_rect = Rect::new(
            Point::new(
                x,
                text_rect.origin.y + line_index as f32 * line_height - scroll_offset_y,
            ),
            Size::new(rect_width, line_height),
        );
        field_label(scene, rect, line_rect, line, text_style, width);
    }

    if let Some((start, end)) = composing {
        let mut line_start = 0;
        for (line_index, line) in lines.iter().enumerate() {
            let line_end = line_start + line.len();
            let from = start.max(line_start);
            let to = end.min(line_end);
            // An empty composition still marks its place.
            if from < to || (start == end && from == to) {
                let range = (from - line_start, to - line_start);
                let (origin, _) = place(line_index);
                for (left, right) in measured[line_index].spans(range.0, range.1) {
                    let width = (right - left).max(text_style.font_size_px * 0.125);
                    scene.quad(Quad {
                        rect: Rect::new(
                            Point::new(
                                mark_x(text_rect, origin + left, width, base),
                                text_rect.origin.y + (line_index + 1) as f32 * line_height
                                    - scroll_offset_y
                                    - 1.0,
                            ),
                            Size::new(width, 1.0),
                        ),
                        fill: style.caret_color,
                        corner_radii: CornerRadii::all(0.0),
                        stroke: None,
                    });
                }
            }
            line_start = line_end + 1;
        }
    }

    let mut caret_rect = None;
    if let Some((line_index, at)) = caret_at {
        let x = measured[line_index].x(at);
        let caret_screen_x = mark_x(text_rect, place(line_index).0 + x, CARET_WIDTH_PX, base);
        let caret_y = text_rect.origin.y + line_index as f32 * line_height - scroll_offset_y;
        let painted = Rect::new(
            Point::new(caret_screen_x, caret_y),
            Size::new(CARET_WIDTH_PX, line_height),
        );
        caret_rect = Some(painted.intersect(text_rect));
        // A hidden caret keeps its place for the candidate window.
        if show_caret {
            scene.quad(Quad {
                rect: painted,
                fill: style.caret_color,
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            });
        }
    }

    scene.pop_clip();
    caret_rect
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::text_field::glyph_offsets;
    use crate::scene::Primitive;
    use crate::theme::WgpuTheme;
    use crate::types::Size;

    fn style() -> InputStyle {
        WgpuTheme::default().input(true)
    }

    fn text_system() -> mikui_text::BitmapTextSystem {
        mikui_text::BitmapTextSystem::new()
    }

    /// Counts the layouts that a paint asks for.
    struct Counting(mikui_text::BitmapTextSystem, std::sync::atomic::AtomicUsize);

    impl TextSystem for Counting {
        fn resolve_font(&self, query: &mikui_text::FontQuery) -> Option<FontId> {
            self.0.resolve_font(query)
        }
        fn register_font_bytes(
            &self,
            bytes: std::sync::Arc<[u8]>,
            index: u32,
        ) -> Result<FontId, mikui_text::TextError> {
            self.0.register_font_bytes(bytes, index)
        }
        fn layout(
            &self,
            text: &str,
            spec: &mikui_text::LayoutSpec,
            max_width_px: Option<f32>,
        ) -> Vec<mikui_text::LayoutRun> {
            self.1.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.0.layout(text, spec, max_width_px)
        }
        fn rasterize(
            &self,
            key: mikui_text::GlyphCacheKey,
        ) -> Result<mikui_text::GlyphImage, mikui_text::TextError> {
            self.0.rasterize(key)
        }
        fn families(&self) -> Vec<String> {
            self.0.families()
        }
    }

    /// A long line takes most of a frame, so typing in a full box is slow if
    /// the caret, the scroll and the underline each lay it out again.
    #[test]
    fn a_focused_textarea_lays_out_each_line_once() {
        for composing in [None, Some((7, 9))] {
            let system = Counting(text_system(), Default::default());
            let mut scene = Scene::new(Size::new(300.0, 200.0));
            textarea_composing(
                &mut scene,
                Rect::new(Point::new(0.0, 0.0), Size::new(200.0, 80.0)),
                "first\nsecond\nthird",
                Some(9),
                20.0,
                &style(),
                &system,
                FontId::BITMAP,
                composing,
                true,
            );
            assert_eq!(system.1.into_inner(), 3, "{composing:?}");
        }
    }

    #[test]
    fn textarea_paints_the_box_and_one_text_primitive_per_non_empty_line() {
        let mut scene = Scene::new(Size::new(300.0, 200.0));
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(200.0, 80.0));
        textarea(
            &mut scene,
            rect,
            "first\n\nthird",
            None,
            20.0,
            &style(),
            &text_system(),
            FontId::BITMAP,
        );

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
        textarea(
            &mut scene,
            rect,
            "ab\ncd",
            Some(1),
            20.0,
            &style(),
            &text_system(),
            FontId::BITMAP,
        );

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
            &text_system(),
            FontId::BITMAP,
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

        textarea(
            &mut scene,
            rect,
            value,
            Some(caret),
            line_height,
            &style(),
            &text_system(),
            FontId::BITMAP,
        );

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
        const CARET_WIDTH_PX: f32 = 1.5;

        // An 80-character single line (matches the review's own repro),
        // caret at the very end.
        let value = "x".repeat(80);
        let caret = value.len();
        let text_style = TextStyle {
            align: TextAlign::Start,
            color: style().text_color,
            ..style().text_style
        };
        let caret_x = *glyph_offsets(&text_system(), &value, FontId::BITMAP, &text_style)
            .last()
            .expect("glyph_offsets always has at least one entry");

        textarea(
            &mut scene,
            rect,
            &value,
            Some(caret),
            line_height,
            &style(),
            &text_system(),
            FontId::BITMAP,
        );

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
        // keep the caret's own real pixel position (not a flat
        // per-char approximation — see this module's own doc) at the
        // last visible one — same cross-check
        // `textarea_scrolls_so_a_focused_caret_past_the_last_visible_
        // row_stays_in_view` makes against the painted line's own y.
        let line_text = scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Text(t) => Some(t),
                _ => None,
            })
            .expect("the line must still be painted");
        let expected_scroll_offset_x = caret_x + CARET_WIDTH_PX - text_rect.size.width;
        assert_eq!(
            line_text.rect.origin.x,
            text_rect.origin.x - expected_scroll_offset_x,
            "the line must scroll left by exactly enough to keep the \
             caret's own real pixel position in view"
        );
        // The text-layout system bounds a run to its own rect width
        // (`crate::tessellation`'s `system.layout(.., Some(text.rect.
        // size.width))`), so a `line_rect` any narrower than the
        // line's own real measured width (`glyph_offsets`' own last
        // entry) would have that layout system truncate it away — the
        // line's own rect must be at least as wide as the line's real
        // measured width, not an exact-fit (or narrower) bound that
        // would clip off its own tail.
        assert!(
            line_text.rect.size.width >= caret_x,
            "the line's own rect (width {}) must be at least as wide \
             as the line's real measured width ({caret_x}), not \
             narrower — a narrower bound would have the text layout \
             truncate the line's own tail",
            line_text.rect.size.width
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
