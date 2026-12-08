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
use crate::types::{CornerRadii, Point, Quad, Rect, Scene, Size, Stroke, TextAlign, TextStyle};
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

    label(scene, text_rect, text, text_style);

    // #504: shadcn's real `::selection` recipe recolors the selected glyphs
    // themselves (`selection:text-primary-foreground`), not just the fill
    // behind them — paint the selected run a second time, in
    // `selected_text_color`, directly on top of the plain-colored label
    // above. `x0` (not `text_rect.origin.x`) anchors this second run so its
    // own `TextAlign::Start` layout starts exactly where the selection
    // highlight (and the first run's own glyphs) already does; the
    // available width is clamped to `max_x` the same way `x1` above is, so
    // this run's layout never wraps/ellipsizes against a narrower box than
    // the one `text` was just measured/painted against.
    if let Some((start, end)) = state.selection() {
        // Both shipped `TextSystem` providers' line-breakers strip a run's
        // own *leading* whitespace unconditionally (see `glyph_offsets`'
        // own doc above, and `wrap_paragraph`/`wrap_paragraph_by_width`) —
        // feeding this second `label` call a selection that starts with
        // whitespace (e.g. selecting `" world"` out of `"hello world"`)
        // would have it silently drop that leading space from *this* run
        // only, shifting its "w" one space-width left of the base run's
        // own "w" underneath. Skip past the selection's own leading
        // whitespace (mirroring `glyph_offsets`' own trim) so this run's
        // start lines up with where its first real glyph already sits.
        let leading_ws_bytes: usize = text[start..end]
            .chars()
            .take_while(|c| c.is_whitespace())
            .map(char::len_utf8)
            .sum();
        let selected_start = start + leading_ws_bytes;
        if selected_start < end {
            let x0 = x_for(selected_start);
            let selected_style = TextStyle {
                color: style.selected_text_color,
                ..text_style
            };
            label(
                scene,
                Rect::new(
                    Point::new(x0, text_rect.origin.y),
                    Size::new((max_x - x0).max(0.0), text_rect.size.height),
                ),
                &text[selected_start..end],
                selected_style,
            );
        }
    }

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

    /// #504 regression: selected text must repaint in `selected_text_color`
    /// (a second `Text` primitive over the selected run), not just sit under
    /// an unchanged-color label with a highlight quad behind it.
    #[test]
    fn text_field_editable_recolors_selected_text() {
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

        let recolored_run = scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Text(t)
                    if t.content == "he" && t.style.color == style.selected_text_color =>
                {
                    Some(t)
                }
                _ => None,
            })
            .next()
            .expect("selected substring repainted in selected_text_color");
        assert_eq!(recolored_run.style.color, style.selected_text_color);

        // The full, unselected label underneath must still be present and
        // still carry the plain `text_color` — the base run is not itself
        // recolored, only overlaid.
        assert!(scene.primitives.iter().any(|p| matches!(
            p,
            Primitive::Text(t) if t.content == "hello" && t.style.color == style.text_color
        )));
    }

    /// #504 review regression: a selection that starts on whitespace (e.g.
    /// `" cd"` out of `"ab cd"`) must position the recolored overlay run at
    /// the *trimmed* selection start, not the raw one — both shipped
    /// `TextSystem` providers' line-breakers strip a run's own leading
    /// whitespace unconditionally (see `glyph_offsets`' doc comment), so
    /// handing `" cd"` straight to `label` would have placed its "c" one
    /// space-width left of where the base run's own "c" actually sits.
    #[test]
    fn text_field_editable_recolored_run_skips_selections_leading_whitespace() {
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let rect = editable_rect();
        let style = theme.input(true);

        let mut scene_with_leading_space = Scene::new(Size::new(240.0, 80.0));
        let mut state_with_leading_space = TextEditState::new("ab cd");
        state_with_leading_space.move_home(false);
        state_with_leading_space.move_right(false);
        state_with_leading_space.move_right(false);
        state_with_leading_space.move_right(true);
        state_with_leading_space.move_right(true);
        state_with_leading_space.move_right(true);
        assert_eq!(
            state_with_leading_space.selection(),
            Some((2, 5)),
            "fixture must select \" cd\" (byte range 2..5) for this test to \
             mean anything"
        );
        text_field_editable(
            &mut scene_with_leading_space,
            rect,
            &state_with_leading_space,
            style,
            &text_system,
            FontId::BITMAP,
            true,
        );

        let mut scene_trimmed = Scene::new(Size::new(240.0, 80.0));
        let mut state_trimmed = TextEditState::new("ab cd");
        state_trimmed.move_home(false);
        state_trimmed.move_right(false);
        state_trimmed.move_right(false);
        state_trimmed.move_right(false);
        state_trimmed.move_right(true);
        state_trimmed.move_right(true);
        assert_eq!(
            state_trimmed.selection(),
            Some((3, 5)),
            "fixture must select \"cd\" (byte range 3..5) for this test to \
             mean anything"
        );
        text_field_editable(
            &mut scene_trimmed,
            rect,
            &state_trimmed,
            style,
            &text_system,
            FontId::BITMAP,
            true,
        );

        let recolored_x = |scene: &Scene| -> f32 {
            scene
                .primitives
                .iter()
                .filter_map(|p| match p {
                    Primitive::Text(t)
                        if t.content == "cd" && t.style.color == style.selected_text_color =>
                    {
                        Some(t.rect.origin.x)
                    }
                    _ => None,
                })
                .next()
                .expect("recolored \"cd\" run present")
        };

        assert_eq!(
            recolored_x(&scene_with_leading_space),
            recolored_x(&scene_trimmed),
            "the recolored run must start at the same x whether the raw \
             selection included a leading space or not"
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
}
