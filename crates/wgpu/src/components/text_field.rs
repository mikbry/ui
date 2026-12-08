//! `text_field` — single-line text input chrome.
//!
//! Draws the input box plus right-aligned value text; focus / editing state is
//! supplied by the caller each frame (the renderer is immediate-mode and keeps
//! no component tree between frames). Named `text_field` rather than shadcn's
//! `Input` to disambiguate from the crate's pointer-input plumbing
//! ([`crate::pointer`]) and to match the renderer's actual semantic — a
//! single-line text input field, not a generic input router.
//!
//! [`text_field_editable`] (#185) extends this with caret, selection, and
//! IME-composition rendering, driven by a caller-owned [`TextEditState`].
//! [`text_field`] itself is unchanged and stays display-only — the one
//! existing call site ([`crate::builder::UiBuilder::number_row`]) shows a
//! read-only numeric value, not an editable field.
//!
//! Caret/selection/composing-underline x-positions come from real glyph
//! measurement (#351, via [`glyph_offsets`]) against the same `&dyn
//! TextSystem` + `FontId` the caller's render pass paints the value text
//! with — not the flat `font_size_px * 0.5` per-char guess this module used
//! before #182 (exact measurement) landed. Measured **unwrapped**
//! (`max_width_px: None`): a field's value never wraps, and `TextAlign::Start`
//! means the unwrapped prefix up to any byte offset lands at the same x the
//! actual single-line paint produces — except once the value overflows the
//! field's own rect, where the real paint pass's `max_width_px: Some(width)`
//! may ellipsize/clip it and this module's offsets drift from the painted
//! glyphs; a known, narrow gap (not addressed here) rather than the
//! systemic flat-approximation one.
use crate::tessellation::map_align;
use crate::text_edit::TextEditState;
use crate::theme::InputStyle;
use crate::types::{
    CornerRadii, Point, Quad, Rect, Scene, Size, Stroke, Text, TextAlign, TextSelection, TextStyle,
};
use mikui_text::{FontId, HintingMode, LayoutSpec, TextSystem, VariationSettings};

use super::label;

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

/// Byte offset → x-offset (from the text box's own origin) for every char
/// boundary in `text`, laid out once under `text_system`/`font_id` so the
/// three [`text_field_editable`] call sites (selection start/end,
/// composing-underline start/end, caret) can each index it instead of
/// re-running layout.
///
/// Indexed by char count, not byte count: a [`mikui_text::LayoutGlyph::cluster`]
/// counts chars into the source text (see `mikui-text`'s bitmap/composite
/// providers), not bytes, so every byte offset this module receives is first
/// converted via [`char_index`]. `offsets[n]` for `n` in `0..=text.chars().count()`
/// is the x-offset immediately before the `n`-th char — `offsets[chars().count()]`
/// is the position past the last char (where the caret sits at
/// [`TextEditState::caret`]'s end-of-text value). Assumes the one-glyph-per-
/// source-char contract every provider in this codebase holds for ordinary
/// (non-ellipsized) text — true here because layout is unwrapped, so the
/// `max_width_px`-gated ellipsis synthesis (#182) that would otherwise emit a
/// glyph with no real `cluster` never triggers.
///
/// Strips a **leading** whitespace run before handing anything to
/// `text_system` (#351 review follow-up), recording every position up to
/// and including it as `0.0`. Both shipped providers' word-wrap helpers
/// (`mikui-text`'s `bitmap::wrap_paragraph` / `composite`'s
/// `wrap_paragraph_by_width`) silently drop a line's own leading whitespace
/// — correct for a continuation line after a wrapped break, but (a latent
/// bug of its own in those shared, paragraph-reflow-oriented helpers, out
/// of this function's scope to fix generally) it also fires on a
/// paragraph's very first line. Left alone, that renumbers `cluster`
/// relative to the *trimmed* line instead of the original `text` — for
/// `BitmapTextSystem` specifically, reusing this function's raw `cluster`
/// as a char index then silently aliased every post-trim position onto the
/// wrong offset (confirmed repro: `" hi"` put the end-of-text caret at the
/// box's left edge instead of after the `'i'`). `CompositeTextSystem`'s own
/// *unbounded* layout (what this function calls) happens not to trim at
/// all, so its `cluster` was never wrong in isolation — but the real
/// (bounded) paint path it measures against does trim, so leaving it alone
/// would have measured the leading run as taking real width while nothing
/// visible renders for it. Pre-stripping here sidesteps both: this
/// function decides, once, uniformly for every provider, that a leading
/// whitespace run renders with zero width (matching what the real paint
/// path already does for both shipped providers), instead of depending on
/// whichever provider's own internal trim behavior this call happens to
/// hit.
///
/// Exception: when the **entire** string is whitespace, `rest` below is
/// empty and this falls back to a sentinel-prefixed measurement rather
/// than collapsing every position to `0.0` (#446 follow-up, codex review)
/// — see that branch's own doc for why.
fn glyph_offsets(
    text_system: &dyn TextSystem,
    text: &str,
    font_id: FontId,
    text_style: &TextStyle,
) -> Vec<f32> {
    let char_count = text.chars().count();
    let mut offsets = vec![0.0_f32; char_count + 1];
    if text.is_empty() {
        return offsets;
    }

    let spec = LayoutSpec {
        font_id,
        font_generation: 0,
        font_size_px: text_style.font_size_px,
        line_height_px: text_style.line_height_px.max(text_style.font_size_px),
        align: map_align(TextAlign::Start),
        max_lines: None,
        hinting: HintingMode::None,
        variations: VariationSettings::empty(),
        synthesis_flags: 0,
    };

    let leading_ws_chars = text.chars().take_while(|c| c.is_whitespace()).count();
    let leading_ws_bytes: usize = text
        .chars()
        .take(leading_ws_chars)
        .map(char::len_utf8)
        .sum();
    let rest = &text[leading_ws_bytes..];
    if rest.is_empty() {
        // Entirely whitespace (#446 follow-up, codex review): nothing
        // paints — mirrors the empty line the paint path's own trim
        // would collapse this down to — but a click must still resolve
        // to a distinct, monotonically increasing offset per character
        // so Home/End/Backspace/arrow-key behavior afterward is sane.
        // Collapsing every position to the box origin, as this used to,
        // made `caret_for_x`'s nearest-distance search always pick
        // index 0 regardless of the click's actual x.
        //
        // Can't just measure `text` directly via `layout`/`wrap`
        // (`wrap`'s own line-breaking trims a line's leading whitespace
        // — see this function's own doc above — and would reduce an
        // all-whitespace line to nothing, reproducing the exact bug
        // this fixes) nor via `prepare` alone (a second codex review
        // follow-up: `CompositeTextSystem` — the real-font provider
        // that matters in production — doesn't override `prepare`, so
        // the base `TextSystem` trait's default no-op falls through
        // with zero shaped glyphs; `BitmapTextSystem` only happened to
        // work because it does override it).
        //
        // Instead: prepend one non-whitespace sentinel char and measure
        // *that* via the ordinary `layout` both branches already use —
        // a leading sentinel means the line no longer starts with
        // whitespace, so `wrap`'s leading-trim (which both providers'
        // line-breakers apply unconditionally, regardless of width —
        // see `wrap_paragraph`/`wrap_paragraph_by_width`) has nothing
        // to trim. Every real character's own measured position then
        // just needs shifting back by the sentinel's advance width to
        // re-zero against `text`'s own origin rather than the padded
        // string's.
        let sentinel = 'x';
        let padded = format!("{sentinel}{text}");
        let padded_char_count = char_count + 1;
        let mut padded_offsets = vec![0.0_f32; padded_char_count + 1];
        let runs = text_system.layout(&padded, &spec, None);
        for run in &runs {
            for glyph in &run.glyphs {
                let cluster = glyph.cluster as usize;
                if cluster >= padded_char_count {
                    continue;
                }
                let start = run.origin_x_px + glyph.x_px;
                let end = start + glyph.x_advance_px;
                padded_offsets[cluster] = start;
                padded_offsets[cluster + 1] = padded_offsets[cluster + 1].max(end);
            }
        }
        // `padded_offsets[1]` is where the sentinel ends and `text`'s
        // own first character begins — the shift that re-zeroes every
        // real position, discarding the sentinel's own entry
        // (`padded_offsets[0]`) entirely.
        let shift = padded_offsets[1];
        for (char_idx, offset) in offsets.iter_mut().enumerate() {
            *offset = padded_offsets[char_idx + 1] - shift;
        }
        return offsets;
    }
    let rest_char_count = char_count - leading_ws_chars;

    let runs = text_system.layout(rest, &spec, None);
    for run in &runs {
        for glyph in &run.glyphs {
            let cluster = glyph.cluster as usize;
            if cluster >= rest_char_count {
                // Out-of-range sentinel (#182's synthesized-glyph contract) —
                // never produced here since `max_width_px: None` above never
                // triggers ellipsis synthesis, but guard against it rather
                // than panic on a future layout-provider change.
                continue;
            }
            let char_idx = leading_ws_chars + cluster;
            let start = run.origin_x_px + glyph.x_px;
            let end = start + glyph.x_advance_px;
            offsets[char_idx] = start;
            offsets[char_idx + 1] = offsets[char_idx + 1].max(end);
        }
    }
    offsets
}

/// `offsets[char_index(text, byte_idx)]` — the real x-offset for a byte
/// offset into `text`, converting via char count the same way the pre-#351
/// `approx_x_offset` did (byte offsets from [`TextEditState`] are always on
/// char boundaries, so counting chars up to `byte_idx` is exact, never an
/// approximation in its own right).
fn char_index(text: &str, byte_idx: usize) -> usize {
    text[..byte_idx].chars().count()
}

/// Inverse of [`char_index`]: the byte offset of the `char_idx`-th char
/// boundary in `text` — `text.chars().count()` itself maps to `text.len()`,
/// the end-of-text position every call site here already treats as valid.
fn byte_index_for_char(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map(|(byte_idx, _)| byte_idx)
        .unwrap_or(text.len())
}

/// Pixel-x → caret byte-offset hit-test (#446): the mathematical inverse of
/// the caret x-position [`text_field_editable`] paints. Given a click/drag
/// x-coordinate `x` in the same (absolute, logical) coordinate space as
/// `rect`'s own origin, returns the nearest caret byte offset into `text`,
/// clamping to the start/end of the text for a click before/after it —
/// nearest-distance search over `glyph_offsets` naturally clamps there,
/// since the first/last entries are the extreme positions a click can ever
/// be closer to than any other.
///
/// Takes exactly the same `rect`/`style` shape [`text_field_editable`]
/// does (the field's *outer* rect, not yet inset) rather than a pre-inset
/// text rect, so a caller resolving a raw hit-test rect never has to
/// re-derive that function's own padding/text-style transform itself —
/// same contract, same `glyph_offsets` cache, so a hit-test and the
/// caret it then paints always agree on the same glyph positions.
pub fn caret_for_x(
    text_system: &dyn TextSystem,
    text: &str,
    font_id: FontId,
    style: InputStyle,
    rect: Rect,
    x: f32,
) -> usize {
    let text_rect = rect.inset(style.padding);
    let text_style = TextStyle {
        align: TextAlign::Start,
        color: style.text_color,
        ..style.text_style
    };
    let offsets = glyph_offsets(text_system, text, font_id, &text_style);
    let relative_x = x - text_rect.origin.x;

    let mut best_char_idx = 0;
    let mut best_distance = f32::INFINITY;
    for (char_idx, &offset) in offsets.iter().enumerate() {
        let distance = (offset - relative_x).abs();
        if distance < best_distance {
            best_distance = distance;
            best_char_idx = char_idx;
        }
    }
    byte_index_for_char(text, best_char_idx)
}

/// Text input chrome. Draws the input box and right-aligned value text;
/// focus / editing state is supplied by the caller each frame.
pub fn text_field(scene: &mut Scene, rect: Rect, value: impl Into<String>, style: InputStyle) {
    input_box(scene, rect, &style);
    let text_rect = rect.inset(style.padding);
    let text_style = TextStyle {
        align: TextAlign::End,
        color: style.text_color,
        ..style.text_style
    };
    label(scene, text_rect, value, text_style);
}

/// Editable single-line text field: input chrome, left-aligned text,
/// a selection highlight, an IME-composing underline, and a caret (#185).
///
/// `state` is caller-owned and persists across frames, like
/// [`crate::pointer::PointerState`] — this function only reads it to draw.
/// `text_system`/`font_id` (#351) are the exact font the caller's render
/// pass paints `state.text()` with — mismatching them here would place the
/// caret/selection against a different glyph set than what's on screen.
/// `caret_visible` lets the caller blink the caret (toggle a timer) without
/// this function needing to know about time; pass `true` every frame for a
/// steady caret.
///
/// Returns the inset text rect, in case the caller wants it for further
/// layout (e.g. hit-testing clicks to a byte offset — left to the caller
/// pending the input-routing contract, #176).
pub fn text_field_editable(
    scene: &mut Scene,
    rect: Rect,
    state: &TextEditState,
    style: InputStyle,
    text_system: &dyn TextSystem,
    font_id: FontId,
    caret_visible: bool,
) -> Rect {
    input_box(scene, rect, &style);
    let text_rect = rect.inset(style.padding);
    let text_style = TextStyle {
        align: TextAlign::Start,
        color: style.text_color,
        ..style.text_style
    };
    let text = state.text();
    let offsets = glyph_offsets(text_system, text, font_id, &text_style);
    // Clamped to the text box's own right edge (#351 review follow-up):
    // once the value overflows `text_rect` (the one edge case the module
    // doc flags — unwrapped measurement here vs. the real paint pass's
    // width-clamped/ellipsized layout), an unclamped x would paint the
    // caret/selection/underline past the input's own border.
    let max_x = text_rect.origin.x + text_rect.size.width;
    let x_for =
        |byte_idx: usize| (text_rect.origin.x + offsets[char_index(text, byte_idx)]).min(max_x);

    if let Some((start, end)) = state.selection() {
        let x0 = x_for(start);
        let x1 = x_for(end);
        scene.quad(Quad {
            rect: Rect::new(
                Point::new(x0, text_rect.origin.y),
                Size::new((x1 - x0).max(0.0), text_rect.size.height),
            ),
            fill: style.selection_fill,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
    }

    // #504 review: recolors selected glyphs in place on this *one* real
    // label run, instead of painting a second, independently-laid-out
    // `Text` for just the selected substring — that approach (this
    // function's own pre-review shape) could never be guaranteed to agree
    // with this run's own layout: a selection scrolled past the visible
    // text handed that second run a zero-width rect, which this crate's
    // `TextSystem` providers treat as *unbounded* width rather than zero
    // (`Some(0.0)` fails their `width > 0.0` guard the same way `None`
    // does — see `Text::selection`'s own doc), painting selected glyphs
    // straight through the field's own edge; and a shorter substring on
    // its own could fit within a width the full value already had to
    // ellipsize against, diverging from what the full run actually
    // painted there. `Text::selection`'s `range` is char-indexed into
    // `text.content` itself — not raw `LayoutGlyph::cluster` space, which
    // differs by rendering lane (the Slug/composite lane's own `cluster`
    // already indexes the untouched source text; the bitmap lane's own
    // `cluster` is renumbered per *line* after that line-breaker's
    // unconditional leading-whitespace strip — see `glyph_offsets`'s own
    // doc comment above). Each lane's own expansion is responsible for
    // translating its glyphs' `cluster` back into this shared space (see
    // `tessellate_text`'s own doc for the bitmap lane's translation), so
    // this call site stays lane-agnostic: a plain char index into `text`.
    scene.text(Text {
        rect: text_rect,
        content: text.to_string(),
        style: text_style,
        selection: state.selection().map(|(start, end)| TextSelection {
            range: char_index(text, start) as u32..char_index(text, end) as u32,
            color: style.selected_text_color,
            // Fourth follow-up review: the *real* highlight quad's own
            // pixel span, already clamped to `max_x` above — reused as-is
            // rather than re-derived from `range`, since `Text::
            // glyph_is_selected` needs the actual quad (not a char-index
            // approximation of it) to decide whether a synthesized
            // ellipsis glyph's own full advance sits behind it.
            highlight_x: x_for(start)..x_for(end),
        }),
    });

    if let Some((start, end)) = state.composing() {
        let x0 = x_for(start);
        let x1 = x_for(end);
        // Minimum underline width for a zero-width composing run (e.g. a
        // single combining IME candidate not yet shaped to its final
        // width) — a fraction of the font's own size rather than the old
        // flat per-char advance guess, matching its prior magnitude
        // (`font_size_px * 0.5 * 0.25`).
        let underline_width = (x1 - x0).max(text_style.font_size_px * 0.125);
        scene.quad(Quad {
            rect: Rect::new(
                Point::new(x0, text_rect.height_end() - 1.0),
                Size::new(underline_width, 1.0),
            ),
            fill: style.caret_color,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
    }

    if caret_visible {
        let x = x_for(state.caret());
        scene.quad(Quad {
            rect: Rect::new(
                Point::new(x, text_rect.origin.y),
                Size::new(1.0, text_rect.size.height),
            ),
            fill: style.caret_color,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
    }

    text_rect
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::WgpuTheme;
    use crate::types::{Point, Primitive, Size};
    use mikui_text::BitmapTextSystem;

    #[test]
    fn text_field_draws_box_and_text() {
        let mut scene = Scene::new(Size::new(240.0, 80.0));
        let theme = WgpuTheme::default();
        text_field(
            &mut scene,
            Rect::new(Point::new(10.0, 10.0), Size::new(90.0, 20.0)),
            "1.20 m",
            theme.input(false),
        );

        assert!(scene
            .primitives
            .iter()
            .any(|primitive| matches!(primitive, Primitive::Quad(_))));
        assert!(scene.primitives.iter().any(|primitive| matches!(
            primitive,
            Primitive::Text(text) if text.content == "1.20 m"
        )));
    }

    fn quad_count(scene: &Scene) -> usize {
        scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Quad(_)))
            .count()
    }

    fn editable_rect() -> Rect {
        Rect::new(Point::new(10.0, 10.0), Size::new(200.0, 20.0))
    }

    #[test]
    fn text_field_editable_draws_box_text_and_caret() {
        let mut scene = Scene::new(Size::new(240.0, 80.0));
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let state = TextEditState::new("hello");
        text_field_editable(
            &mut scene,
            editable_rect(),
            &state,
            theme.input(true),
            &text_system,
            FontId::BITMAP,
            true,
        );

        // Input box + caret bar; no selection, no composing.
        assert_eq!(quad_count(&scene), 2);
        assert!(scene.primitives.iter().any(|p| matches!(
            p,
            Primitive::Text(text) if text.content == "hello"
        )));
    }

    #[test]
    fn text_field_editable_omits_caret_when_not_visible() {
        let mut scene = Scene::new(Size::new(240.0, 80.0));
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let state = TextEditState::new("hello");
        text_field_editable(
            &mut scene,
            editable_rect(),
            &state,
            theme.input(true),
            &text_system,
            FontId::BITMAP,
            false,
        );

        // Input box only.
        assert_eq!(quad_count(&scene), 1);
    }

    #[test]
    fn text_field_editable_draws_selection_highlight() {
        let mut scene = Scene::new(Size::new(240.0, 80.0));
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let mut state = TextEditState::new("hello");
        state.move_home(false);
        state.move_right(true);
        state.move_right(true);
        let rect = editable_rect();
        text_field_editable(
            &mut scene,
            rect,
            &state,
            theme.input(true),
            &text_system,
            FontId::BITMAP,
            true,
        );

        // Input box + selection highlight + caret bar.
        assert_eq!(quad_count(&scene), 3);
        let selection_quad = scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q) if q.fill == theme.input(true).selection_fill => Some(q),
                _ => None,
            })
            .next()
            .expect("selection highlight quad present");
        assert!(selection_quad.rect.origin.x >= rect.origin.x);
        assert!(selection_quad.rect.size.width > 0.0);
    }

    /// #504 regression: a selection attaches a [`crate::types::TextSelection`]
    /// to the field's *one* real label `Text` primitive — recoloring glyphs
    /// in place rather than painting a second, independently-laid-out run
    /// (see that field's own doc, and the two regression tests below for
    /// the concrete bugs that second-run approach had).
    #[test]
    fn text_field_editable_attaches_selection_to_the_one_label_primitive() {
        let mut scene = Scene::new(Size::new(240.0, 80.0));
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let mut state = TextEditState::new("hello");
        state.move_home(false);
        state.move_right(true);
        state.move_right(true);
        let style = theme.input(true);
        assert_ne!(
            style.selected_text_color, style.text_color,
            "fixture theme must actually distinguish the two colors for \
             this test to mean anything"
        );
        text_field_editable(
            &mut scene,
            editable_rect(),
            &state,
            style,
            &text_system,
            FontId::BITMAP,
            true,
        );

        let label_primitives: Vec<&Text> = scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Text(t) if t.content == "hello" => Some(t),
                _ => None,
            })
            .collect();
        assert_eq!(
            label_primitives.len(),
            1,
            "exactly one Text primitive for the field's value — no second, \
             independently-laid-out overlay run"
        );
        let selection = label_primitives[0]
            .selection
            .as_ref()
            .expect("label primitive carries a TextSelection");
        assert_eq!(selection.range, 0..2, "\"he\" is chars 0..2");
        assert_eq!(selection.color, style.selected_text_color);
        // The base run's own `style.color` stays the plain, unselected
        // `text_color` — `TextSelection` recolors specific glyphs at paint
        // time, it doesn't change what color the primitive itself declares.
        assert_eq!(label_primitives[0].style.color, style.text_color);
    }

    /// #504 review regression (bug 1 of 2 the pre-fix "second overlay `Text`
    /// primitive" design had): a selection that starts beyond a narrow
    /// field's own visible/already-truncated text used to hand that second
    /// run a zero-or-negative-width rect (`(max_x - x0).max(0.0)`), which
    /// this crate's `TextSystem` providers treat as *unbounded* rather than
    /// zero (`Some(0.0)` fails their own `width > 0.0` guard the same way
    /// `None` does) — so the recolored run painted clean through the
    /// field's own right edge instead of clipping there. The field-driven
    /// `TextSelection` design has no second rect to mismeasure at all: every
    /// glyph this test's scene paints, selected or not, comes from the same
    /// one bounded layout pass.
    /// A field value long enough, in a box narrow enough, that
    /// `BitmapTextSystem` must truncate+ellipsize it — a 72px-wide outer
    /// box (matching the review's own "72px-wide field" repro) at the
    /// fixture theme's default input text style, which renders the value
    /// below as exactly `"abcdefg..."` (confirmed empirically against the
    /// real layout) — the same string the review's own report named.
    fn truncating_rect() -> Rect {
        Rect::new(Point::new(10.0, 10.0), Size::new(72.0, 20.0))
    }
    const TRUNCATING_VALUE: &str = "abcdefghijklmnopqrstuvwxyz";

    /// Renders [`TRUNCATING_VALUE`] in [`truncating_rect`] and returns the
    /// label's own tessellated glyph triangles, with an optional selection
    /// (char range, into [`TRUNCATING_VALUE`]).
    fn render_truncating_label(
        selection: Option<(usize, usize)>,
    ) -> Vec<crate::types::GuiTriangle> {
        render_truncating_label_with_value(TRUNCATING_VALUE, selection)
    }

    /// #504 review regression (bug 1 of 2 the pre-fix "second overlay `Text`
    /// primitive" design had): a selection that starts beyond a narrow
    /// field's own visible/already-truncated text used to hand that second
    /// run a zero-or-negative-width rect (`(max_x - x0).max(0.0)`), which
    /// this crate's `TextSystem` providers treat as *unbounded* rather than
    /// zero (`Some(0.0)` fails their own `width > 0.0` guard the same way
    /// `None` does) — so the recolored run painted clean through the
    /// field's own right edge instead of clipping there. The field-driven
    /// `TextSelection` design has no second rect to mismeasure at all: every
    /// glyph this test's scene paints, selected or not, comes from the same
    /// one bounded layout pass.
    #[test]
    fn text_field_editable_selection_past_the_visible_text_never_paints_outside_the_box() {
        // Every one of these starts (`20`, `23`) sits well past where this
        // box's own ellipsis already cuts the value off (confirmed by
        // `text_field_editable_selection_does_not_change_the_rendered_truncation`
        // below, which shows only ~9 real chars + "..." survive at all).
        for selection in [Some((20, 26)), Some((23, 26)), None] {
            let triangles = render_truncating_label(selection);
            assert!(
                !triangles.is_empty(),
                "the narrow field must still paint *some* glyphs (selection={selection:?})"
            );
            // Check against the *inset* text rect `text_field_editable`
            // itself paints glyphs into (its own return value), not the
            // outer, unpadded `rect` — a glyph could sit inside the outer
            // rect's padding and still have escaped the actual text box.
            let text_rect = truncating_rect().inset(WgpuTheme::default().input(true).padding);
            let max_x = text_rect.origin.x + text_rect.size.width;
            for triangle in &triangles {
                for point in &triangle.points {
                    assert!(
                        point.x <= max_x + 0.01,
                        "a glyph triangle at x={} painted past the field's \
                         own right edge ({max_x}) with selection={selection:?}",
                        point.x
                    );
                }
            }
        }
    }

    /// #504 review regression (bug 2 of 2 the pre-fix design had): laying
    /// out just the selected substring independently of the full value
    /// could reach a different wrap/ellipsis decision than the full value's
    /// own layout — e.g. a shorter selected tail fitting without
    /// ellipsizing where the full run had to (the review's own repro: the
    /// label truncates to `"abcdefg..."`; the old overlay, laying out a
    /// shorter selected substring on its own, could paint past where that
    /// ellipsis belonged). The field-driven `TextSelection` design can't
    /// diverge: it recolors glyphs the full run's own single layout pass
    /// already placed, so the exact same glyphs render whether or not any
    /// of them happen to be selected.
    #[test]
    fn text_field_editable_selection_does_not_change_the_rendered_truncation() {
        let unselected = render_truncating_label(None);
        assert!(!unselected.is_empty());
        // Sanity: this fixture really does truncate/ellipsize in
        // `truncating_rect`'s narrow box — the same value rendered in a
        // box wide enough to show all 26 chars with room to spare must
        // produce *more* triangles, proving some of it got cut off (rather
        // than just comparing against a shorter string, which would have
        // fewer triangles whether or not truncation ever happened).
        let wide_rect = Rect::new(Point::new(10.0, 10.0), Size::new(400.0, 20.0));
        let fits_easily = render_label(TRUNCATING_VALUE, wide_rect, None);
        assert!(
            fits_easily.len() > unselected.len(),
            "fixture must actually be long enough to truncate/ellipsize in \
             the narrow box for this test to mean anything"
        );

        let positions = |triangles: &[crate::types::GuiTriangle]| -> Vec<(f32, f32)> {
            triangles
                .iter()
                .flat_map(|t| t.points.iter().map(|p| (p.x, p.y)))
                .collect()
        };
        // The review's own repro (`0..9` reaches 2 chars into the
        // ellipsized tail past the "abcdefg" that actually survives),
        // plus a selection that starts mid-visible and runs into the
        // ellipsized tail, the trailing-only case from the bounds test
        // above, and the whole value.
        for selection in [(0, 9), (5, 26), (23, 26), (0, 26)] {
            let selected = render_truncating_label(Some(selection));
            assert_eq!(
                unselected.len(),
                selected.len(),
                "selection={selection:?} must not change how many glyph \
                 triangles render — same truncation/ellipsis decision \
                 either way"
            );
            assert_eq!(
                positions(&unselected),
                positions(&selected),
                "selection={selection:?}: every glyph must render at the \
                 exact same position regardless of selection"
            );
        }
    }

    /// Like [`render_truncating_label`], but with an arbitrary value
    /// (still rendered in [`truncating_rect`]) instead of
    /// [`TRUNCATING_VALUE`].
    fn render_truncating_label_with_value(
        value: &str,
        selection: Option<(usize, usize)>,
    ) -> Vec<crate::types::GuiTriangle> {
        render_label(value, truncating_rect(), selection)
    }

    /// Renders `value` in `rect` and returns the label's own tessellated
    /// glyph triangles, with an optional selection (char range, into
    /// `value`).
    fn render_label(
        value: &str,
        rect: Rect,
        selection: Option<(usize, usize)>,
    ) -> Vec<crate::types::GuiTriangle> {
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let style = theme.input(true);
        let mut state = TextEditState::new(value);
        if let Some((start, end)) = selection {
            state.move_home(false);
            for _ in 0..start {
                state.move_right(false);
            }
            for _ in start..end {
                state.move_right(true);
            }
        }
        let mut scene = Scene::new(Size::new(240.0, 80.0));
        text_field_editable(
            &mut scene,
            rect,
            &state,
            style,
            &text_system,
            FontId::BITMAP,
            false,
        );
        let label_only: Vec<_> = scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Text(_)))
            .cloned()
            .collect();
        crate::tessellation::tessellate_primitives(&label_only, &text_system, 1.0)
    }

    /// Asserts that every `selected_color` triangle in `triangles` sits
    /// strictly left of every `plain_color` triangle — a stronger check
    /// than "some triangle has the selected color somewhere": with a
    /// left-to-right, `TextAlign::Start` run, that positional ordering can
    /// only hold if the *correct* (leading) glyphs recolored, not merely
    /// *some* glyph anywhere in the run (which an off-by-one cluster
    /// mapping could satisfy by accident).
    fn assert_selected_region_is_left_of_plain_region(
        triangles: &[crate::types::GuiTriangle],
        selected_color: crate::types::Color,
        plain_color: crate::types::Color,
    ) {
        let rgb = |c: crate::types::Color| (c.r, c.g, c.b);
        let max_x = |color: (f32, f32, f32)| -> Option<f32> {
            triangles
                .iter()
                .filter(|t| rgb(t.color) == color)
                .flat_map(|t| t.points.iter().map(|p| p.x))
                .fold(None, |acc, x| Some(acc.map_or(x, |a: f32| a.max(x))))
        };
        let min_x = |color: (f32, f32, f32)| -> Option<f32> {
            triangles
                .iter()
                .filter(|t| rgb(t.color) == color)
                .flat_map(|t| t.points.iter().map(|p| p.x))
                .fold(None, |acc, x| Some(acc.map_or(x, |a: f32| a.min(x))))
        };
        let selected_max = max_x(rgb(selected_color)).expect("some triangle in selected_color");
        let plain_min = min_x(rgb(plain_color)).expect("some triangle in plain_color");
        assert!(
            selected_max < plain_min,
            "every selected-color triangle (max x={selected_max}) must sit \
             left of every plain-color triangle (min x={plain_min}) — the \
             correct (leading) glyphs must be the ones that recolored"
        );
    }

    /// #504 regression: selected glyphs actually repaint in
    /// `selected_text_color` — not just carry a `TextSelection` the paint
    /// path happens to ignore — and specifically the *leading* ("he")
    /// glyphs, not some other glyph an off-by-one cluster mapping could
    /// have recolored instead.
    #[test]
    fn text_field_editable_selected_glyphs_tessellate_in_selected_text_color() {
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let style = theme.input(true);
        assert_ne!(
            style.selected_text_color, style.text_color,
            "fixture theme must actually distinguish the two colors for \
             this test to mean anything"
        );
        let mut state = TextEditState::new("hello");
        state.move_home(false);
        state.move_right(true);
        state.move_right(true);
        let mut scene = Scene::new(Size::new(240.0, 80.0));
        text_field_editable(
            &mut scene,
            editable_rect(),
            &state,
            style,
            &text_system,
            FontId::BITMAP,
            false,
        );
        let selection_quad = scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) if q.fill == style.selection_fill => Some(q.rect),
                _ => None,
            })
            .expect("selection highlight quad present");
        let label_only: Vec<_> = scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Text(_)))
            .cloned()
            .collect();
        let triangles = crate::tessellation::tessellate_primitives(&label_only, &text_system, 1.0);

        // The invariant the user actually sees: a selected-color glyph sits
        // under the selection highlight; a plain-color one doesn't —
        // checked against the real quad `text_field_editable` itself
        // paints, not just "selected is left of plain" (which an
        // off-by-one in the *other* direction, e.g. recoloring "el"
        // instead of "he", would still have satisfied).
        // A bitmap glyph cell can bleed a fraction of a pixel left of its
        // own measured pen origin (rasterization, not selection logic) —
        // give the *inside* check that slack; the *outside* check stays
        // exact against the quad's own edges, since a plain glyph's pen
        // origin never starts before `x1` to begin with.
        const TOLERANCE_PX: f32 = 2.0;
        let rgb = |c: crate::types::Color| (c.r, c.g, c.b);
        let x0 = selection_quad.origin.x;
        let x1 = selection_quad.origin.x + selection_quad.size.width;
        let mut saw_selected = false;
        let mut saw_plain = false;
        for triangle in &triangles {
            for point in &triangle.points {
                if rgb(triangle.color) == rgb(style.selected_text_color) {
                    saw_selected = true;
                    assert!(
                        point.x >= x0 - TOLERANCE_PX && point.x <= x1 + TOLERANCE_PX,
                        "a selected-color triangle at x={} must sit inside \
                         the selection highlight [{x0}, {x1}]",
                        point.x
                    );
                } else if rgb(triangle.color) == rgb(style.text_color) {
                    saw_plain = true;
                    assert!(
                        point.x < x0 || point.x > x1,
                        "a plain-color triangle at x={} must sit outside \
                         the selection highlight [{x0}, {x1}]",
                        point.x
                    );
                }
            }
        }
        assert!(
            saw_selected,
            "some triangle must tessellate in selected_text_color"
        );
        assert!(
            saw_plain,
            "some triangle must tessellate in plain text_color"
        );
    }

    /// #504 follow-up review (second round, caught in review: an off-by-one):
    /// `slug_text`'s own unit test derives `glyph_is_selected`'s straddle
    /// condition from the production `x_for` math by hand; this is the
    /// promised end-to-end check through the real component — real
    /// `TextEditState` selections driven through `text_field_editable`
    /// itself, with the real `theme.input` padded rect, checked against
    /// the real highlight quad geometry rather than a hand-derived
    /// truncation-boundary number, swept across every `start < end <= 26`
    /// pair rather than a hand-picked list (so this doesn't depend on
    /// first probing this exact fixture's own truncation boundary `K`).
    ///
    /// The geometric predicate below — "covered" = the real highlight
    /// quad's own `[x0, x1)` fully contains the ellipsis glyph's own
    /// `[ellipsis_x, ellipsis_x + ellipsis_advance)` — is exactly what
    /// `glyph_is_selected` checks for a synthesized glyph as of the
    /// fourth follow-up review: `range.contains(&truncation_boundary)`
    /// (so `x0 <= ellipsis_x`, since `x_for(truncation_boundary) ==
    /// ellipsis_x`) *and* `highlight_x` fully contains the glyph's own
    /// advance cell. A selection that starts inside the ellipsis's own
    /// painted width, or ends before its trailing edge, only partially
    /// overlaps it pixel-wise and must leave it plain — this is the
    /// reviewer's own fourth-round finding: the pre-fix leading-edge-only
    /// check painted the *whole* glyph as soon as the quad merely touched
    /// its left edge, even when the quad's own width fell far short of
    /// the glyph's real advance. This test fails if the geometric
    /// predicate and the production color ever disagree, independent of
    /// either side's own arithmetic being right in isolation.
    ///
    /// `#[cfg(feature = "slug")]`: unlike this file's other
    /// `CompositeTextSystem` tests (which only exercise its *shaping*,
    /// gated by `mikui-text`'s own `slug` feature, always on here), this
    /// one reaches into `crate::slug_text`/`Primitive::SlugGlyph`/
    /// `mikui_vector2d` — this crate's own `slug` feature, which
    /// `--no-default-features` disables.
    #[cfg(feature = "slug")]
    #[test]
    fn text_field_editable_ellipsis_recolors_exactly_when_the_real_highlight_quad_covers_it() {
        use mikui_text::CompositeTextSystem;
        use mikui_vector2d::{SlugBlobCache, SlugConfig};
        use mikui_vector2d_wgpu::PlacedSlugGlyph;

        // Abel (Google Fonts, SIL Open Font License 1.1) — test-only
        // fixture, never bundled into this crate's shipped (non-test) code.
        const ABEL: &[u8] = include_bytes!("../../../text/tests/fixtures/abel/Abel-Regular.ttf");

        let theme = WgpuTheme::default();
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .expect("Abel registers");
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(72.0, 20.0));
        let style = theme.input(true);
        let value = "abcdefghijklmnopqrstuvwxyz";
        assert_ne!(
            style.selected_text_color, style.text_color,
            "fixture theme must actually distinguish the two colors for \
             this test to mean anything"
        );

        // Returns the Slug lane's own placed ellipsis glyph's color,
        // origin x, and own real advance width (independently re-derived
        // via a fresh layout of this same scene's own `Text` primitive,
        // mirroring `expand_text_primitive`'s own spec — fourth follow-up
        // review), plus the real selection highlight quad
        // `text_field_editable` itself paints for this selection.
        let probe = |start: usize, end: usize| -> ([f32; 4], f32, f32, Rect) {
            let mut state = TextEditState::new(value);
            state.move_home(false);
            for _ in 0..start {
                state.move_right(false);
            }
            for _ in start..end {
                state.move_right(true);
            }
            let mut scene = Scene::new(Size::new(240.0, 80.0));
            text_field_editable(
                &mut scene,
                rect,
                &state,
                style,
                &text_system,
                font_id,
                false,
            );
            let quad = scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Quad(q) if q.fill == style.selection_fill => Some(q.rect),
                    _ => None,
                })
                .expect("selection highlight quad present");
            let text = scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Text(t) => Some(t.clone()),
                    _ => None,
                })
                .expect("label text primitive present");
            let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
            let expanded = crate::slug_text::expand_slug_text(
                &[Primitive::Text(text.clone())],
                Some(font_id),
                None,
                None,
                &text_system,
                &mut cache,
            );
            let mut glyphs: Vec<&PlacedSlugGlyph> = expanded
                .iter()
                .filter_map(|p| match p {
                    Primitive::SlugGlyph(g) => Some(g),
                    _ => None,
                })
                .collect();
            glyphs.sort_by(|a, b| a.origin_px[0].partial_cmp(&b.origin_px[0]).unwrap());
            let ellipsis = glyphs.last().expect("at least the ellipsis glyph placed");

            let spec = LayoutSpec {
                font_id,
                font_generation: 0,
                font_size_px: text.style.font_size_px,
                line_height_px: text.style.line_height_px.max(text.style.font_size_px),
                align: map_align(TextAlign::Start),
                max_lines: Some(1),
                hinting: HintingMode::None,
                variations: VariationSettings::empty(),
                synthesis_flags: 0,
            };
            let runs = text_system.layout(&text.content, &spec, Some(text.rect.size.width));
            let ellipsis_advance = runs
                .iter()
                .flat_map(|run| run.glyphs.iter())
                .find(|g| g.fallback_char.is_some())
                .expect("a run has a synthesized ellipsis glyph")
                .x_advance_px;

            (
                ellipsis.color,
                ellipsis.origin_px[0],
                ellipsis_advance,
                quad,
            )
        };

        let rgba = |c: crate::types::Color| [c.r, c.g, c.b, c.a];
        let selected_color = rgba(style.selected_text_color);
        let plain_color = rgba(style.text_color);
        const EPSILON: f32 = 0.01;

        let mut saw_covered = false;
        let mut saw_uncovered = false;
        let mut saw_leading_edge_covered_but_advance_not = false;
        for start in 0..value.len() {
            for end in (start + 1)..=value.len() {
                let (color, ellipsis_x, ellipsis_advance, quad) = probe(start, end);
                let quad_x0 = quad.origin.x;
                let quad_x1 = quad.origin.x + quad.size.width;
                let leading_edge_covered =
                    quad_x0 <= ellipsis_x + EPSILON && quad_x1 > ellipsis_x + EPSILON;
                let geometrically_covered = quad_x0 <= ellipsis_x + EPSILON
                    && quad_x1 >= ellipsis_x + ellipsis_advance - EPSILON;
                if leading_edge_covered && !geometrically_covered {
                    saw_leading_edge_covered_but_advance_not = true;
                }
                if geometrically_covered {
                    saw_covered = true;
                    assert_eq!(
                        color,
                        selected_color,
                        "selection {start}..{end}: the real highlight quad \
                         {quad:?} fully contains the ellipsis's own advance \
                         cell [{ellipsis_x}, {}), so it must be painted in \
                         selected_text_color",
                        ellipsis_x + ellipsis_advance
                    );
                } else {
                    saw_uncovered = true;
                    assert_eq!(
                        color,
                        plain_color,
                        "selection {start}..{end}: the real highlight quad \
                         {quad:?} does not fully contain the ellipsis's own \
                         advance cell [{ellipsis_x}, {}), so it must stay in \
                         the plain text_color",
                        ellipsis_x + ellipsis_advance
                    );
                }
            }
        }
        assert!(
            saw_covered && saw_uncovered,
            "fixture must actually exercise both outcomes across this \
             sweep for the test to mean anything (covered={saw_covered}, \
             uncovered={saw_uncovered})"
        );
        assert!(
            saw_leading_edge_covered_but_advance_not,
            "fixture must exercise the partial-coverage case this round's \
             fix targets: a selection whose quad covers the ellipsis's own \
             leading edge but not its full advance"
        );
    }

    /// #504 review regression: a field value that itself starts with
    /// whitespace (not just a selection that does) must still recolor the
    /// right glyph. Both shipped `TextSystem` providers' line-breakers
    /// strip a line's own leading whitespace unconditionally (see
    /// `glyph_offsets`'s own doc comment), so the bitmap lane's own real
    /// glyph `cluster` — translated back to a `text.content`-char index
    /// by `tessellate_text` before comparing against `TextSelection::range`
    /// (see that function's own doc) — would, without that translation,
    /// compare `"a"`'s char index (`1`) against its *actual* rendered
    /// cluster (`0`, since the leading space never becomes a glyph at
    /// all), recoloring nothing visible instead of `"a"`.
    #[test]
    fn text_field_editable_selection_survives_the_values_own_leading_whitespace() {
        let theme = WgpuTheme::default();
        let style = theme.input(true);
        // Select "a" — byte/char range (1, 2) — out of " ab".
        let triangles = render_label(" ab", editable_rect(), Some((1, 2)));
        assert_selected_region_is_left_of_plain_region(
            &triangles,
            style.selected_text_color,
            style.text_color,
        );
    }

    #[test]
    fn text_field_editable_caret_x_advances_with_caret_position() {
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let rect = editable_rect();

        let mut scene_start = Scene::new(Size::new(240.0, 80.0));
        let mut state = TextEditState::new("hello");
        state.move_home(false);
        text_field_editable(
            &mut scene_start,
            rect,
            &state,
            theme.input(true),
            &text_system,
            FontId::BITMAP,
            true,
        );

        let mut scene_end = Scene::new(Size::new(240.0, 80.0));
        state.move_end(false);
        text_field_editable(
            &mut scene_end,
            rect,
            &state,
            theme.input(true),
            &text_system,
            FontId::BITMAP,
            true,
        );

        let caret_x = |scene: &Scene| -> f32 {
            scene
                .primitives
                .iter()
                .filter_map(|p| match p {
                    Primitive::Quad(q) if q.rect.size.width <= 1.5 => Some(q.rect.origin.x),
                    _ => None,
                })
                .next_back()
                .expect("caret quad present")
        };

        assert!(caret_x(&scene_end) > caret_x(&scene_start));
    }

    #[test]
    fn text_field_editable_draws_composing_underline() {
        let mut scene = Scene::new(Size::new(240.0, 80.0));
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let mut state = TextEditState::new("ab");
        state.move_left(false);
        state.set_composing("n", None);
        text_field_editable(
            &mut scene,
            editable_rect(),
            &state,
            theme.input(true),
            &text_system,
            FontId::BITMAP,
            true,
        );

        // Input box + composing underline + caret bar.
        assert_eq!(quad_count(&scene), 3);
        assert!(scene.primitives.iter().any(|p| matches!(
            p,
            Primitive::Text(text) if text.content == "anb"
        )));
    }

    /// #351 regression: a caret placed after a multi-byte UTF-8 character
    /// must advance by exactly that one glyph's advance, not by its byte
    /// length — `char_index`'s whole job is converting the byte offset
    /// `TextEditState` hands every call site into the char count
    /// `LayoutGlyph::cluster` actually indexes.
    #[test]
    fn text_field_editable_caret_advances_one_glyph_per_multi_byte_char() {
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let rect = editable_rect();

        // "é" is a single char but 2 UTF-8 bytes; "e" (ASCII) is 1 byte.
        // Both strings have the same char count (3), so a correct,
        // char-count-based caret lands at the same x for both once moved
        // to the end — a byte-count-based one would overshoot on "héllo".
        let mut scene_ascii = Scene::new(Size::new(240.0, 80.0));
        let mut ascii_state = TextEditState::new("hel");
        ascii_state.move_end(false);
        text_field_editable(
            &mut scene_ascii,
            rect,
            &ascii_state,
            theme.input(true),
            &text_system,
            FontId::BITMAP,
            true,
        );

        let mut scene_utf8 = Scene::new(Size::new(240.0, 80.0));
        let mut utf8_state = TextEditState::new("hél");
        utf8_state.move_end(false);
        text_field_editable(
            &mut scene_utf8,
            rect,
            &utf8_state,
            theme.input(true),
            &text_system,
            FontId::BITMAP,
            true,
        );

        let caret_x = |scene: &Scene| -> f32 {
            scene
                .primitives
                .iter()
                .filter_map(|p| match p {
                    Primitive::Quad(q) if q.rect.size.width <= 1.5 => Some(q.rect.origin.x),
                    _ => None,
                })
                .next_back()
                .expect("caret quad present")
        };

        assert_eq!(
            caret_x(&scene_ascii),
            caret_x(&scene_utf8),
            "both 3-char strings must place the end-of-text caret at the \
             same x regardless of \"é\"'s extra UTF-8 byte"
        );
    }

    /// #351 review follow-up regression (`BitmapTextSystem`): a leading
    /// space must not corrupt the char-index mapping. Before
    /// `glyph_offsets` stripped it itself, `BitmapTextSystem`'s own
    /// `wrap_paragraph` silently dropped the leading space and renumbered
    /// `cluster` from 0 for the kept "hi" — leaving every position past it
    /// (including end-of-text) stuck at the array's zeroed default, so the
    /// caret snapped back to the box's left edge instead of landing after
    /// the "i".
    #[test]
    fn text_field_editable_caret_after_leading_space_lands_past_the_rendered_text() {
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let rect = editable_rect();

        let caret_x_for = |value: &str| -> f32 {
            let mut scene = Scene::new(Size::new(240.0, 80.0));
            let mut state = TextEditState::new(value);
            state.move_end(false);
            text_field_editable(
                &mut scene,
                rect,
                &state,
                theme.input(true),
                &text_system,
                FontId::BITMAP,
                true,
            );
            scene
                .primitives
                .iter()
                .filter_map(|p| match p {
                    Primitive::Quad(q) if q.rect.size.width <= 1.5 => Some(q.rect.origin.x),
                    _ => None,
                })
                .next_back()
                .expect("caret quad present")
        };

        let left_edge = rect.inset(theme.input(true).padding).origin.x;
        let leading_space_end = caret_x_for(" hi");
        let no_space_end = caret_x_for("hi");

        assert!(
            leading_space_end > left_edge,
            "end-of-text caret for a leading-space value must land past \
             the box's left edge, not snap back to it (confirmed repro: \
             \" hi\" previously landed at x={left_edge})"
        );
        assert_eq!(
            leading_space_end, no_space_end,
            "a leading whitespace run renders with zero width (mirroring \
             the real paint path's own leading-whitespace drop), so \
             \" hi\" and \"hi\" must place the end-of-text caret at the \
             same x"
        );
    }

    /// #446: a click at the field's left padding edge (the very start of
    /// the text) must resolve to caret 0, and a click past the right edge
    /// of the longest text must clamp to the end-of-text byte offset —
    /// the two clamping cases `caret_for_x`'s own doc promises.
    #[test]
    fn caret_for_x_clamps_clicks_before_and_after_the_text() {
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let rect = editable_rect();
        let style = theme.input(true);
        let text_rect = rect.inset(style.padding);

        let before = caret_for_x(
            &text_system,
            "hello",
            FontId::BITMAP,
            style,
            rect,
            text_rect.origin.x - 50.0,
        );
        assert_eq!(before, 0);

        let after = caret_for_x(
            &text_system,
            "hello",
            FontId::BITMAP,
            style,
            rect,
            text_rect.origin.x + text_rect.size.width + 50.0,
        );
        assert_eq!(after, "hello".len());
    }

    /// #446 follow-up regression (codex review): an entirely-whitespace
    /// `TextField`'s `glyph_offsets` used to collapse every position to
    /// `0.0` (nothing visually renders for it), which made
    /// `caret_for_x`'s nearest-distance search always pick byte offset 0
    /// regardless of where the click actually landed — e.g. a click past
    /// the end of `"   "` resolved to 0 instead of 3. Clicking at (roughly)
    /// each glyph's own x-position must now resolve to its own increasing
    /// byte offset, exactly like it already does for ordinary text —
    /// `advance` is `BitmapTextSystem`'s real, uniform per-glyph advance
    /// width (#157), so each query lands unambiguously on its own index.
    /// `BitmapTextSystem` only, here — see the `CompositeTextSystem`/Abel
    /// variant right below for the real-font provider that actually
    /// ships in production.
    #[test]
    fn caret_for_x_resolves_distinct_increasing_offsets_across_all_whitespace_text() {
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let rect = editable_rect();
        let style = theme.input(true);
        let text_rect = rect.inset(style.padding);
        let text = "   ";
        let advance =
            mikui_text::GLYPH_ADVANCE_PX * mikui_text::bitmap_scale(style.text_style.font_size_px);

        let offsets: Vec<usize> = (0..=text.len())
            .map(|i| {
                caret_for_x(
                    &text_system,
                    text,
                    FontId::BITMAP,
                    style,
                    rect,
                    text_rect.origin.x + i as f32 * advance,
                )
            })
            .collect();

        assert_eq!(
            offsets,
            vec![0, 1, 2, 3],
            "clicks at each whitespace glyph's own x-position must resolve to \
             increasing byte offsets, not collapse to 0 everywhere"
        );

        let past_the_end = caret_for_x(
            &text_system,
            text,
            FontId::BITMAP,
            style,
            rect,
            text_rect.origin.x + text_rect.size.width + 50.0,
        );
        assert_eq!(past_the_end, text.len());
    }

    /// #446 follow-up regression (codex review, round 2): the fix above
    /// only exercised `BitmapTextSystem` — against the real-font
    /// `CompositeTextSystem` (Abel, same fixture
    /// `text_field_editable_caret_after_leading_space_lands_past_the_rendered_text_slug`
    /// already uses), `glyph_offsets`' first attempt at this fix
    /// silently fell back to the original all-zero-offsets bug: it
    /// measured via `TextSystem::prepare`, which `CompositeTextSystem`
    /// doesn't override, so the base trait's default no-op produced
    /// zero shaped glyphs and every position collapsed right back to
    /// `0.0`. Rather than assume a known, uniform advance width per
    /// glyph (a real font's isn't necessarily either — unlike
    /// `BitmapTextSystem`'s), this reads `glyph_offsets`' own real
    /// measured positions directly and asserts a click at each one
    /// resolves back to that exact byte offset — the same round-trip
    /// contract `caret_for_x_round_trips_through_the_painted_caret_position`
    /// already pins for ordinary text.
    #[test]
    fn caret_for_x_resolves_distinct_increasing_offsets_across_all_whitespace_text_with_a_real_font(
    ) {
        use mikui_text::CompositeTextSystem;

        // Abel (Google Fonts, SIL Open Font License 1.1) — test-only
        // fixture, never bundled into this crate's shipped (non-test) code.
        const ABEL: &[u8] = include_bytes!("../../../text/tests/fixtures/abel/Abel-Regular.ttf");

        let theme = WgpuTheme::default();
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .expect("Abel registers");
        let rect = editable_rect();
        let style = theme.input(true);
        let text_rect = rect.inset(style.padding);
        let text = "   ";

        let text_style = TextStyle {
            align: TextAlign::Start,
            color: style.text_color,
            ..style.text_style
        };
        let real_offsets = glyph_offsets(&text_system, text, font_id, &text_style);
        assert_eq!(
            real_offsets.len(),
            text.len() + 1,
            "one offset per byte plus end-of-text"
        );
        assert!(
            real_offsets.windows(2).all(|pair| pair[0] < pair[1]),
            "glyph_offsets must return strictly increasing positions for all-whitespace text, \
             not collapse them all to the same value: {real_offsets:?}"
        );

        let resolved: Vec<usize> = real_offsets
            .iter()
            .map(|&offset| {
                caret_for_x(
                    &text_system,
                    text,
                    font_id,
                    style,
                    rect,
                    text_rect.origin.x + offset,
                )
            })
            .collect();
        assert_eq!(
            resolved,
            (0..=text.len()).collect::<Vec<_>>(),
            "a click at each whitespace glyph's own real measured position must resolve back \
             to that exact byte offset"
        );

        let past_the_end = caret_for_x(
            &text_system,
            text,
            font_id,
            style,
            rect,
            text_rect.origin.x + text_rect.size.width + 50.0,
        );
        assert_eq!(past_the_end, text.len());
    }

    /// #446: a click roughly at the x-position `text_field_editable` itself
    /// paints the caret at, for a given byte offset, must hit-test back to
    /// that same offset — the round-trip a mouse click through this
    /// function and the caret it then renders must agree on.
    #[test]
    fn caret_for_x_round_trips_through_the_painted_caret_position() {
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let rect = editable_rect();
        let style = theme.input(true);

        let mut state = TextEditState::new("hello world");
        state.move_home(false);
        for _ in 0..6 {
            state.move_right(false);
        }
        assert_eq!(state.caret(), 6, "caret sits right after \"hello \"");

        let mut scene = Scene::new(Size::new(240.0, 80.0));
        text_field_editable(
            &mut scene,
            rect,
            &state,
            style,
            &text_system,
            FontId::BITMAP,
            true,
        );
        let caret_x = scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q) if q.rect.size.width <= 1.5 => Some(q.rect.origin.x),
                _ => None,
            })
            .next_back()
            .expect("caret quad present");

        let resolved = caret_for_x(
            &text_system,
            "hello world",
            FontId::BITMAP,
            style,
            rect,
            caret_x,
        );
        assert_eq!(resolved, state.caret());
    }

    /// #351 review follow-up regression (`CompositeTextSystem`/Slug):
    /// unlike `BitmapTextSystem`, this provider's *unbounded* layout
    /// (what `glyph_offsets` calls) never trimmed the leading space on its
    /// own — so in isolation its `cluster` indices were never wrong — but
    /// the real (bounded) paint path this measures against does drop a
    /// leading whitespace run, the same as bitmap's. Left alone, that
    /// would have measured the leading space as contributing real advance
    /// width while nothing visible renders for it: a caret visibly
    /// offset from the text it's supposedly sitting next to. Asserts the
    /// same "renders at zero width" contract `glyph_offsets` now enforces
    /// uniformly for every provider.
    #[test]
    fn text_field_editable_caret_after_leading_space_lands_past_the_rendered_text_slug() {
        use mikui_text::CompositeTextSystem;

        // Abel (Google Fonts, SIL Open Font License 1.1) — test-only
        // fixture, never bundled into this crate's shipped (non-test) code.
        const ABEL: &[u8] = include_bytes!("../../../text/tests/fixtures/abel/Abel-Regular.ttf");

        let theme = WgpuTheme::default();
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .expect("Abel registers");
        let rect = editable_rect();

        let caret_x_for = |value: &str| -> f32 {
            let mut scene = Scene::new(Size::new(240.0, 80.0));
            let mut state = TextEditState::new(value);
            state.move_end(false);
            text_field_editable(
                &mut scene,
                rect,
                &state,
                theme.input(true),
                &text_system,
                font_id,
                true,
            );
            scene
                .primitives
                .iter()
                .filter_map(|p| match p {
                    Primitive::Quad(q) if q.rect.size.width <= 1.5 => Some(q.rect.origin.x),
                    _ => None,
                })
                .next_back()
                .expect("caret quad present")
        };

        let left_edge = rect.inset(theme.input(true).padding).origin.x;
        let leading_space_end = caret_x_for(" hi");
        let no_space_end = caret_x_for("hi");

        assert!(
            leading_space_end > left_edge,
            "end-of-text caret for a leading-space value must land past \
             the box's left edge (x={left_edge})"
        );
        assert_eq!(
            leading_space_end, no_space_end,
            "a leading whitespace run must render with zero width, \
             matching the real (bounded) paint path's own leading-\
             whitespace drop for this provider too"
        );
    }

    /// Third follow-up review: the reviewer's own reported repro —
    /// `run_truncation_boundary` defaulting to `0` ignored stripped
    /// leading whitespace when truncation strips every real glyph (not
    /// just the "lone ellipsis run" case the sibling test above covers).
    /// Reuses that test's exact exhaustive-sweep methodology (every
    /// `start < end <= value.len()` pair, checked against the real
    /// highlight quad's own geometry, not a hand-derived boundary
    /// number), but with a value that *starts* with whitespace and a
    /// field narrow enough (35px, through the real `theme.input(true)`
    /// padded rect — confirmed via a disposable probe to keep exactly
    /// one Slug glyph, the ellipsis itself, no real glyph at all) that
    /// `run_truncation_boundary` hits its `None` branch for every run.
    #[cfg(feature = "slug")]
    #[test]
    fn text_field_editable_ellipsis_recolors_exactly_when_truncation_strips_every_real_glyph_after_leading_whitespace(
    ) {
        use mikui_text::CompositeTextSystem;
        use mikui_vector2d::{SlugBlobCache, SlugConfig};
        use mikui_vector2d_wgpu::PlacedSlugGlyph;

        const ABEL: &[u8] = include_bytes!("../../../text/tests/fixtures/abel/Abel-Regular.ttf");

        let theme = WgpuTheme::default();
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .expect("Abel registers");
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(35.0, 20.0));
        let style = theme.input(true);
        let value = "  abcdefghijklmnopqrstuvwxyz";
        assert_ne!(
            style.selected_text_color, style.text_color,
            "fixture theme must actually distinguish the two colors for \
             this test to mean anything"
        );

        let probe = |start: usize, end: usize| -> ([f32; 4], f32, f32, Rect) {
            let mut state = TextEditState::new(value);
            state.move_home(false);
            for _ in 0..start {
                state.move_right(false);
            }
            for _ in start..end {
                state.move_right(true);
            }
            let mut scene = Scene::new(Size::new(240.0, 80.0));
            text_field_editable(
                &mut scene,
                rect,
                &state,
                style,
                &text_system,
                font_id,
                false,
            );
            let quad = scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Quad(q) if q.fill == style.selection_fill => Some(q.rect),
                    _ => None,
                })
                .expect("selection highlight quad present");
            let text = scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Text(t) => Some(t.clone()),
                    _ => None,
                })
                .expect("label text primitive present");
            let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
            let expanded = crate::slug_text::expand_slug_text(
                &[Primitive::Text(text.clone())],
                Some(font_id),
                None,
                None,
                &text_system,
                &mut cache,
            );
            let glyphs: Vec<&PlacedSlugGlyph> = expanded
                .iter()
                .filter_map(|p| match p {
                    Primitive::SlugGlyph(g) => Some(g),
                    _ => None,
                })
                .collect();
            assert_eq!(
                glyphs.len(),
                1,
                "this fixture must keep no real glyph at all (just the \
                 ellipsis), confirming the no-real-glyph code path this \
                 test targets"
            );
            let ellipsis = &glyphs[0];

            // Fourth follow-up review: the ellipsis's own real advance
            // width, independently re-derived the same way the sibling
            // 72px-fixture test does.
            let spec = LayoutSpec {
                font_id,
                font_generation: 0,
                font_size_px: text.style.font_size_px,
                line_height_px: text.style.line_height_px.max(text.style.font_size_px),
                align: map_align(TextAlign::Start),
                max_lines: Some(1),
                hinting: HintingMode::None,
                variations: VariationSettings::empty(),
                synthesis_flags: 0,
            };
            let runs = text_system.layout(&text.content, &spec, Some(text.rect.size.width));
            let ellipsis_advance = runs
                .iter()
                .flat_map(|run| run.glyphs.iter())
                .find(|g| g.fallback_char.is_some())
                .expect("a run has a synthesized ellipsis glyph")
                .x_advance_px;

            (
                ellipsis.color,
                ellipsis.origin_px[0],
                ellipsis_advance,
                quad,
            )
        };

        let rgba = |c: crate::types::Color| [c.r, c.g, c.b, c.a];
        let selected_color = rgba(style.selected_text_color);
        let plain_color = rgba(style.text_color);
        const EPSILON: f32 = 0.01;

        let mut saw_covered = false;
        let mut saw_uncovered = false;
        let mut saw_leading_edge_covered_but_advance_not = false;
        for start in 0..value.len() {
            for end in (start + 1)..=value.len() {
                let (color, ellipsis_x, ellipsis_advance, quad) = probe(start, end);
                let quad_x0 = quad.origin.x;
                let quad_x1 = quad.origin.x + quad.size.width;
                let leading_edge_covered =
                    quad_x0 <= ellipsis_x + EPSILON && quad_x1 > ellipsis_x + EPSILON;
                let geometrically_covered = quad_x0 <= ellipsis_x + EPSILON
                    && quad_x1 >= ellipsis_x + ellipsis_advance - EPSILON;
                if leading_edge_covered && !geometrically_covered {
                    saw_leading_edge_covered_but_advance_not = true;
                }
                if geometrically_covered {
                    saw_covered = true;
                    assert_eq!(
                        color,
                        selected_color,
                        "selection {start}..{end}: the real highlight quad \
                         {quad:?} fully contains the ellipsis's own advance \
                         cell [{ellipsis_x}, {}), so it must be painted in \
                         selected_text_color",
                        ellipsis_x + ellipsis_advance
                    );
                } else {
                    saw_uncovered = true;
                    assert_eq!(
                        color,
                        plain_color,
                        "selection {start}..{end}: the real highlight quad \
                         {quad:?} does not fully contain the ellipsis's own \
                         advance cell [{ellipsis_x}, {}), so it must stay in \
                         the plain text_color",
                        ellipsis_x + ellipsis_advance
                    );
                }
            }
        }
        assert!(
            saw_covered && saw_uncovered,
            "fixture must actually exercise both outcomes across this \
             sweep for the test to mean anything (covered={saw_covered}, \
             uncovered={saw_uncovered})"
        );
        assert!(
            saw_leading_edge_covered_but_advance_not,
            "fixture must exercise the partial-coverage case this round's \
             fix targets: a selection whose quad covers the ellipsis's own \
             leading edge but not its full advance"
        );
    }

    /// Fourth follow-up review: the reviewer's own exact reported repro —
    /// ellipsis recoloring extending beyond the real selection highlight
    /// background. With Abel, a 35×36 input containing two leading spaces
    /// then repeated `i` characters, selecting just the first `i`
    /// produces a highlight quad only a few pixels wide (far short of the
    /// ellipsis glyph's own ~10px advance in this fixture), but the
    /// pre-fix leading-edge-only check recolored the *entire* ellipsis
    /// glyph regardless. Distinct from the sibling leading-edge tests
    /// above/in `slug_text.rs`: this asserts the specific partial-
    /// coverage outcome by its own exact numbers, not via a full sweep.
    #[cfg(feature = "slug")]
    #[test]
    fn text_field_editable_ellipsis_recolors_only_when_the_real_quad_covers_its_full_advance() {
        use mikui_text::CompositeTextSystem;
        use mikui_vector2d::{SlugBlobCache, SlugConfig};
        use mikui_vector2d_wgpu::PlacedSlugGlyph;

        const ABEL: &[u8] = include_bytes!("../../../text/tests/fixtures/abel/Abel-Regular.ttf");

        let theme = WgpuTheme::default();
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .expect("Abel registers");
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(35.0, 36.0));
        let style = theme.input(true);
        let value = "  iiiiiiiiiiiiiiiiiiiiiiiiiii";
        assert_ne!(
            style.selected_text_color, style.text_color,
            "fixture theme must actually distinguish the two colors for \
             this test to mean anything"
        );

        let probe = |start: usize, end: usize| -> [f32; 4] {
            let mut state = TextEditState::new(value);
            state.move_home(false);
            for _ in 0..start {
                state.move_right(false);
            }
            for _ in start..end {
                state.move_right(true);
            }
            let mut scene = Scene::new(Size::new(240.0, 80.0));
            text_field_editable(
                &mut scene,
                rect,
                &state,
                style,
                &text_system,
                font_id,
                false,
            );
            let text = scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Text(t) => Some(t.clone()),
                    _ => None,
                })
                .expect("label text primitive present");
            let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
            let expanded = crate::slug_text::expand_slug_text(
                &[Primitive::Text(text)],
                Some(font_id),
                None,
                None,
                &text_system,
                &mut cache,
            );
            let glyphs: Vec<&PlacedSlugGlyph> = expanded
                .iter()
                .filter_map(|p| match p {
                    Primitive::SlugGlyph(g) => Some(g),
                    _ => None,
                })
                .collect();
            assert_eq!(
                glyphs.len(),
                1,
                "this fixture must keep no real glyph at all (just the \
                 ellipsis) — confirmed via a disposable probe earlier \
                 this round"
            );
            glyphs[0].color
        };

        let rgba = |c: crate::types::Color| [c.r, c.g, c.b, c.a];
        let selected_color = rgba(style.selected_text_color);
        let plain_color = rgba(style.text_color);

        assert_eq!(
            probe(2, 3),
            plain_color,
            "selecting just the first 'i' (reviewer's own repro: a ~3px \
             quad) must leave the ellipsis plain — its own advance is far \
             wider than this quad"
        );
        assert_eq!(
            probe(2, value.len()),
            selected_color,
            "selecting from the first 'i' through the end of the value — \
             a quad that fully covers the ellipsis's own advance — must \
             recolor it"
        );
    }

    /// Fifth follow-up review: same bug family as the ellipsis fix above,
    /// in the bitmap-fallback path instead of the synthesized-glyph path.
    /// Reproduced with bundled Lato (whose 'í' SFNT outline fails Slug
    /// extraction — a per-glyph fallback, not a whole-run `Bitmap` class:
    /// confirmed via a disposable probe earlier this round, since the
    /// fallback char rides through the Slug branch's own
    /// `Text(bitmap fallback)` content, not the whole-run span), a
    /// 150×36 field, and `theme.input_for_viewport(true, 600.0)`'s
    /// resolved style — 600px is below the `md:` breakpoint, so this
    /// resolves `text-base` (16px), `bitmap_scale(16.0) == 2`, and "í"'s
    /// own bitmap-lane advance cell is `GLYPH_ADVANCE_PX * 2 == 11.6px`,
    /// wider than the real highlight quad a selection covering only "í"
    /// alone produces (`x_for`'s own SFNT-advance measurement of one
    /// character, `22.0..25.84` — 3.84px).
    ///
    /// Unlike the Slug lane's ellipsis (round 4), this lane clips **per
    /// output pixel** rather than all-or-nothing (`tessellate_text`'s own
    /// per-pixel check against `highlight_x`) — an all-or-nothing rule
    /// here would make a trailing bitmap-fallback glyph permanently
    /// unselectable whenever its own cell is wider than any selection can
    /// ever make the highlight reach (the highlight never extends past
    /// the field's own real text end) — caught in review *before*
    /// shipping an all-or-nothing design: the first value tried, "íx",
    /// happened to still pass it, since "x" stretches the highlight past
    /// "í"'s own cell on a full selection; "í" *alone* (nothing after it)
    /// would not have. So this sweeps every `(start, end)` selection pair
    /// over four values — "í" alone, "íx", "xí", "íi" — asserting the
    /// actual invariant: every selected-color triangle's own x-extent
    /// lies inside the real highlight quad (±0.5px device-pixel-snap
    /// tolerance, matching `tessellate_text`'s own per-pixel epsilon),
    /// and that selecting the *entire* value always recolors a
    /// non-trivial width of "í" specifically — the case that justified
    /// per-pixel clipping over all-or-nothing in the first place.
    #[cfg(feature = "slug")]
    #[test]
    fn text_field_editable_bitmap_fallback_glyph_clips_to_the_real_highlight_quad_per_pixel() {
        use mikui_text::CompositeTextSystem;
        use mikui_vector2d::{SlugBlobCache, SlugConfig};

        const LATO: &[u8] = include_bytes!("../../../text/tests/fixtures/lato/Lato-Regular.ttf");
        const SNAP_TOLERANCE_PX: f32 = 0.5;

        let theme = WgpuTheme::default();
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(LATO.to_vec().into_boxed_slice()), 0)
            .expect("Lato registers");
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(150.0, 36.0));
        let style = theme.input_for_viewport(true, 600.0);
        assert_ne!(
            style.selected_text_color, style.text_color,
            "fixture theme must actually distinguish the two colors for \
             this test to mean anything"
        );

        // (selected triangles' own x-extent, highlight_x)
        let probe =
            |value: &str, start: usize, end: usize| -> (Option<(f32, f32)>, std::ops::Range<f32>) {
                let mut state = TextEditState::new(value);
                state.move_home(false);
                for _ in 0..start {
                    state.move_right(false);
                }
                for _ in start..end {
                    state.move_right(true);
                }
                let mut scene = Scene::new(Size::new(240.0, 80.0));
                text_field_editable(
                    &mut scene,
                    rect,
                    &state,
                    style,
                    &text_system,
                    font_id,
                    false,
                );
                let text = scene
                    .primitives
                    .iter()
                    .find_map(|p| match p {
                        Primitive::Text(t) => Some(t.clone()),
                        _ => None,
                    })
                    .expect("label text primitive present");
                let highlight_x = text
                    .selection
                    .as_ref()
                    .expect("a selection must be present")
                    .highlight_x
                    .clone();
                let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
                let expanded = crate::slug_text::expand_slug_text(
                    &[Primitive::Text(text)],
                    Some(font_id),
                    None,
                    None,
                    &text_system,
                    &mut cache,
                );
                assert!(
                    expanded
                        .iter()
                        .any(|p| matches!(p, Primitive::Text(t) if t.content == "í")),
                    "'í' must still degrade to a bitmap-fallback Text primitive \
                 in value {value:?}"
                );
                let triangles =
                    crate::tessellation::tessellate_primitives(&expanded, &text_system, 1.0);
                let mut extent: Option<(f32, f32)> = None;
                for t in &triangles {
                    if t.color != style.selected_text_color {
                        continue;
                    }
                    for p in &t.points {
                        extent = Some(match extent {
                            None => (p.x, p.x),
                            Some((min_x, max_x)) => (min_x.min(p.x), max_x.max(p.x)),
                        });
                    }
                }
                (extent, highlight_x)
            };

        for value in ["í", "íx", "xí", "íi"] {
            let len = value.chars().count();
            for start in 0..=len {
                for end in (start + 1)..=len {
                    let (extent, highlight) = probe(value, start, end);
                    if let Some((min_x, max_x)) = extent {
                        assert!(
                            min_x >= highlight.start - SNAP_TOLERANCE_PX
                                && max_x <= highlight.end + SNAP_TOLERANCE_PX,
                            "value {value:?}, selecting {start}..{end}: \
                             selected pixels [{min_x}, {max_x}] must stay \
                             inside the real highlight quad {highlight:?} — \
                             'í's own bitmap cell can be wider than the \
                             quad, so it must clip, not cover, the glyph"
                        );
                    }
                }
            }

            // The case that justified per-pixel clipping over
            // round 4's all-or-nothing rule: selecting the entire value
            // must still recolor a non-trivial width of "í", even when
            // "í" is the trailing character with nothing after it to
            // stretch the highlight past its own (wider) bitmap cell.
            let (full_extent, full_highlight) = probe(value, 0, len);
            assert!(
                full_extent.is_some(),
                "value {value:?}: selecting the whole value (highlight \
                 {full_highlight:?}) must still recolor at least one pixel \
                 of 'í' — an all-or-nothing rule would leave a trailing \
                 'í' permanently unselectable whenever its own bitmap cell \
                 is wider than the highlight can ever reach"
            );
        }
    }

    /// Fifth follow-up review's sweep, positive case: a whole-run
    /// `TextRenderClass::Bitmap` run (Abel has no CJK coverage, so "中"
    /// routes there — unlike "í"'s per-glyph *extraction failure* above,
    /// this is a layout-time classification, decided identically by the
    /// unbounded measuring pass (`glyph_offsets`, behind
    /// `TextSelection::highlight_x`) and this bounded rendering pass,
    /// since both go through the same `CompositeTextSystem::classify`
    /// using the same fixed `GLYPH_ADVANCE_PX * bitmap_scale` advance —
    /// so, unlike the bitmap-fallback case, there is no metric mismatch
    /// for the per-pixel clip in `tessellate_text` to find anything to
    /// clip against here; it's a safe no-op on self-consistent geometry.
    /// This test exists as the sweep's affirmative evidence for that
    /// through the real `text_field_editable` pipeline with a real,
    /// finite `highlight_x` — every other "M中" test in `slug_text` uses
    /// `-inf..inf`, which proves nothing about real quad geometry.
    #[cfg(feature = "slug")]
    #[test]
    fn text_field_editable_whole_run_bitmap_glyph_recolors_exactly_with_a_real_highlight_quad() {
        use mikui_text::CompositeTextSystem;
        use mikui_vector2d::{SlugBlobCache, SlugConfig};

        const ABEL: &[u8] = include_bytes!("../../../text/tests/fixtures/abel/Abel-Regular.ttf");

        let theme = WgpuTheme::default();
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .expect("Abel registers");
        assert!(
            text_system
                .sfnt_face(font_id)
                .unwrap()
                .glyph_index('中')
                .is_none(),
            "fixture assumes Abel has no CJK coverage, so \"中\" falls \
             back to the whole-run bitmap lane"
        );
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(150.0, 36.0));
        let style = theme.input(true);
        let value = "M中";
        assert_ne!(
            style.selected_text_color, style.text_color,
            "fixture theme must actually distinguish the two colors for \
             this test to mean anything"
        );

        let probe = |start: usize, end: usize| -> (crate::types::Color, crate::types::Color) {
            let mut state = TextEditState::new(value);
            state.move_home(false);
            for _ in 0..start {
                state.move_right(false);
            }
            for _ in start..end {
                state.move_right(true);
            }
            let mut scene = Scene::new(Size::new(240.0, 80.0));
            text_field_editable(
                &mut scene,
                rect,
                &state,
                style,
                &text_system,
                font_id,
                false,
            );
            let text = scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Text(t) => Some(t.clone()),
                    _ => None,
                })
                .expect("label text primitive present");
            let highlight_x = text
                .selection
                .as_ref()
                .expect("a selection must be present")
                .highlight_x
                .clone();
            let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
            let expanded = crate::slug_text::expand_slug_text(
                &[Primitive::Text(text)],
                Some(font_id),
                None,
                None,
                &text_system,
                &mut cache,
            );
            let m_color = expanded
                .iter()
                .find_map(|p| match p {
                    Primitive::SlugGlyph(g) => Some(crate::types::Color {
                        r: g.color[0],
                        g: g.color[1],
                        b: g.color[2],
                        a: g.color[3],
                    }),
                    _ => None,
                })
                .expect("\"M\" is a real Slug glyph");
            assert!(
                expanded
                    .iter()
                    .any(|p| matches!(p, Primitive::Text(t) if t.content == "中")),
                "\"中\" must still degrade to a whole-run bitmap Text primitive"
            );
            // The whole-run bitmap path resolves color per glyph only once
            // tessellated (via the narrowed primitive's own translated
            // `selection`, now clipped per output pixel against the real
            // `highlight_x` — fifth follow-up review), not as a flat
            // `style.color` on the intermediate `Text` primitive itself —
            // so, unlike reading `style.color` directly, this reads the
            // tessellated triangles' own colors and positions, same as
            // `slug_text`'s
            // `selection_recolors_a_bitmap_fallback_character_end_to_end_through_tessellation`.
            let triangles =
                crate::tessellation::tessellate_primitives(&expanded, &text_system, 1.0);
            let mut selected_extent: Option<(f32, f32)> = None;
            for t in &triangles {
                if t.color != style.selected_text_color {
                    continue;
                }
                for p in &t.points {
                    selected_extent = Some(match selected_extent {
                        None => (p.x, p.x),
                        Some((min_x, max_x)) => (min_x.min(p.x), max_x.max(p.x)),
                    });
                }
            }
            if let Some((min_x, max_x)) = selected_extent {
                const SNAP_TOLERANCE_PX: f32 = 0.5;
                assert!(
                    min_x >= highlight_x.start - SNAP_TOLERANCE_PX
                        && max_x <= highlight_x.end + SNAP_TOLERANCE_PX,
                    "\"中\"'s own selected pixels [{min_x}, {max_x}] must \
                     stay inside the real highlight quad {highlight_x:?} — \
                     this case is self-consistent (same fixed advance \
                     formula in both the measuring and rendering pass), so \
                     this should hold with room to spare, not just barely"
                );
            }
            let zhong_color = if selected_extent.is_some() {
                style.selected_text_color
            } else {
                style.text_color
            };
            (m_color, zhong_color)
        };

        assert_eq!(
            probe(1, 2),
            (style.text_color, style.selected_text_color),
            "selecting just \"中\" — a real quad exactly its own advance \
             wide — must recolor only it, leaving \"M\" plain"
        );
        assert_eq!(
            probe(0, 1),
            (style.selected_text_color, style.text_color),
            "selecting just \"M\" must leave \"中\" plain"
        );
    }

    /// Fifth follow-up review's sweep, third distinct case: a
    /// *synthesized* ellipsis glyph that also fails per-glyph Slug
    /// extraction (unlike round 4's Abel repro, where '…' places fine as
    /// a real Slug glyph). Confirmed via a disposable probe earlier this
    /// round: bundled Lato's SFNT face maps '…' (so the composite router
    /// classifies it `Slug`), but extracting its outline into a Slug blob
    /// fails for all three bundled Lato weights — landing in
    /// `SlugRunResult::bitmap_fallback` with `fallback_char: Some('…')`,
    /// the exact combination (`is_synthesized` *and* bitmap-fallback) the
    /// per-glyph fallback call site's own `selection_position_matches`
    /// branch (boundary, not cluster) has to get right — confirmed via
    /// break-and-confirm-fail against forcing `is_synthesized = false` at
    /// that call site, not against the per-pixel clip itself: in this
    /// particular 40px fixture, every selection pair that reaches the
    /// ellipsis at all already produces a highlight wide enough to cover
    /// its whole bitmap cell, so (unlike the "í" sweep above) this test
    /// can't by itself distinguish per-pixel clipping from an
    /// all-or-nothing rule here — it guards the boundary-routing branch,
    /// and the per-pixel mechanism is covered generally by the "í" sweep
    /// and the direct `pixel_falls_in_highlight` unit test instead.
    /// Asserts the same invariant as the "í" test above, through the real
    /// `text_field_editable` pipeline with Lato and a field narrow enough
    /// to force truncation.
    #[cfg(feature = "slug")]
    #[test]
    fn text_field_editable_bitmap_fallback_ellipsis_clips_to_the_real_highlight_quad_per_pixel() {
        use mikui_text::CompositeTextSystem;
        use mikui_vector2d::{SlugBlobCache, SlugConfig};

        const LATO: &[u8] = include_bytes!("../../../text/tests/fixtures/lato/Lato-Regular.ttf");

        let theme = WgpuTheme::default();
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(LATO.to_vec().into_boxed_slice()), 0)
            .expect("Lato registers");
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(40.0, 36.0));
        let style = theme.input(true);
        let value = "abcdefghijklmnopqrstuvwxyz";
        assert_ne!(
            style.selected_text_color, style.text_color,
            "fixture theme must actually distinguish the two colors for \
             this test to mean anything"
        );

        let probe = |start: usize, end: usize| -> (Option<(f32, f32)>, std::ops::Range<f32>) {
            let mut state = TextEditState::new(value);
            state.move_home(false);
            for _ in 0..start {
                state.move_right(false);
            }
            for _ in start..end {
                state.move_right(true);
            }
            let mut scene = Scene::new(Size::new(240.0, 80.0));
            text_field_editable(
                &mut scene,
                rect,
                &state,
                style,
                &text_system,
                font_id,
                false,
            );
            let text = scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Text(t) => Some(t.clone()),
                    _ => None,
                })
                .expect("label text primitive present");
            let highlight_x = text
                .selection
                .as_ref()
                .expect("a selection must be present")
                .highlight_x
                .clone();
            let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
            let expanded = crate::slug_text::expand_slug_text(
                &[Primitive::Text(text)],
                Some(font_id),
                None,
                None,
                &text_system,
                &mut cache,
            );
            assert!(
                expanded
                    .iter()
                    .any(|p| matches!(p, Primitive::Text(t) if t.content == "…")),
                "the fixture must actually truncate with a bitmap-fallback \
                 ellipsis (confirmed via a disposable probe: Lato's '…' \
                 fails Slug extraction for all three bundled weights) — \
                 if this ever fails, Lato started placing '…' as a real \
                 Slug glyph and this test needs a different fixture"
            );
            let triangles =
                crate::tessellation::tessellate_primitives(&expanded, &text_system, 1.0);
            let mut extent: Option<(f32, f32)> = None;
            for t in &triangles {
                if t.color != style.selected_text_color {
                    continue;
                }
                for p in &t.points {
                    extent = Some(match extent {
                        None => (p.x, p.x),
                        Some((min_x, max_x)) => (min_x.min(p.x), max_x.max(p.x)),
                    });
                }
            }
            (extent, highlight_x)
        };

        const SNAP_TOLERANCE_PX: f32 = 0.5;
        for start in 0..value.len() {
            for end in (start + 1)..=value.len() {
                let (extent, highlight) = probe(start, end);
                if let Some((min_x, max_x)) = extent {
                    assert!(
                        min_x >= highlight.start - SNAP_TOLERANCE_PX
                            && max_x <= highlight.end + SNAP_TOLERANCE_PX,
                        "selecting {start}..{end}: selected pixels \
                         [{min_x}, {max_x}] must stay inside the real \
                         highlight quad {highlight:?}"
                    );
                }
            }
        }

        let (full_extent, full_highlight) = probe(0, value.len());
        assert!(
            full_extent.is_some(),
            "selecting the whole value (highlight {full_highlight:?}) must \
             recolor at least one pixel of the ellipsis"
        );
    }

    /// Fifth follow-up review's sweep: the per-pixel mechanism
    /// (`pixel_falls_in_highlight`) now runs on *every* selected
    /// bitmap-lane glyph, not just extraction-failure fallbacks — so it
    /// has to stay correct for a field with no Slug font registered at
    /// all, where every glyph routes through `TextRenderClass::Bitmap`
    /// directly (this case was already self-consistent before this round,
    /// see the "M中" test above; this sweeps it more broadly and at two
    /// device-pixel ratios, since `snap_to_physical_pixel` moves the exact
    /// pixel grid `pixel_falls_in_highlight` checks against). Asserts the
    /// usual per-pixel-stays-inside-the-quad invariant across every
    /// `(start, end)` pair, plus that selecting the *entire* value leaves
    /// no plain-colored ink pixel behind — a fully-selected glyph's own
    /// bitmap cell is self-consistent with `highlight_x` here, so nothing
    /// should clip at all.
    #[test]
    fn text_field_editable_pure_bitmap_field_clips_to_the_real_highlight_quad_per_pixel() {
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let rect = editable_rect();
        let style = theme.input(true);
        let value = "mikui";
        assert_ne!(
            style.selected_text_color, style.text_color,
            "fixture theme must actually distinguish the two colors for \
             this test to mean anything"
        );

        // (selected-color extent, plain-color extent, highlight_x)
        type ProbeResult = (Option<(f32, f32)>, Option<(f32, f32)>, std::ops::Range<f32>);
        let probe = |start: usize, end: usize, device_pixel_ratio: f32| -> ProbeResult {
            let mut state = TextEditState::new(value);
            state.move_home(false);
            for _ in 0..start {
                state.move_right(false);
            }
            for _ in start..end {
                state.move_right(true);
            }
            let mut scene = Scene::new(Size::new(240.0, 80.0));
            text_field_editable(
                &mut scene,
                rect,
                &state,
                style,
                &text_system,
                FontId::BITMAP,
                false,
            );
            let text = scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Text(t) => Some(t.clone()),
                    _ => None,
                })
                .expect("label text primitive present");
            let highlight_x = text
                .selection
                .as_ref()
                .expect("a selection must be present")
                .highlight_x
                .clone();
            let triangles = crate::tessellation::tessellate_primitives(
                &[Primitive::Text(text)],
                &text_system,
                device_pixel_ratio,
            );
            let mut selected_extent: Option<(f32, f32)> = None;
            let mut plain_extent: Option<(f32, f32)> = None;
            for t in &triangles {
                let extent = if t.color == style.selected_text_color {
                    &mut selected_extent
                } else if t.color == style.text_color {
                    &mut plain_extent
                } else {
                    continue;
                };
                for p in &t.points {
                    *extent = Some(match *extent {
                        None => (p.x, p.x),
                        Some((min_x, max_x)) => (min_x.min(p.x), max_x.max(p.x)),
                    });
                }
            }
            (selected_extent, plain_extent, highlight_x)
        };

        const SNAP_TOLERANCE_PX: f32 = 0.5;
        for device_pixel_ratio in [1.0, 2.0] {
            for start in 0..value.len() {
                for end in (start + 1)..=value.len() {
                    let (selected_extent, _, highlight) = probe(start, end, device_pixel_ratio);
                    if let Some((min_x, max_x)) = selected_extent {
                        assert!(
                            min_x >= highlight.start - SNAP_TOLERANCE_PX
                                && max_x <= highlight.end + SNAP_TOLERANCE_PX,
                            "dpr {device_pixel_ratio}, selecting {start}..{end}: \
                             selected pixels [{min_x}, {max_x}] must stay \
                             inside the real highlight quad {highlight:?}"
                        );
                    }
                }
            }

            // Selecting the whole value: self-consistent geometry means
            // every ink pixel should recolor, with none left plain.
            let (selected_extent, plain_extent, highlight) =
                probe(0, value.len(), device_pixel_ratio);
            assert!(
                selected_extent.is_some(),
                "dpr {device_pixel_ratio}: selecting the whole value \
                 (highlight {highlight:?}) must recolor at least one pixel"
            );
            assert!(
                plain_extent.is_none(),
                "dpr {device_pixel_ratio}: selecting the whole value \
                 (highlight {highlight:?}) left plain-colored ink pixels \
                 {plain_extent:?} behind — a pure-bitmap field's glyph \
                 geometry is self-consistent between measuring and \
                 rendering, so nothing should clip here at all"
            );
        }
    }
}
