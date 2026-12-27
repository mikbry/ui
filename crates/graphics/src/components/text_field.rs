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
//! [`text_field`] itself is unchanged and stays display-only.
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
use crate::text_selection::{SourceCluster, TextLines};
use crate::theme::InputStyle;
use crate::types::{CornerRadii, Point, Quad, Rect, Scene, Size, Stroke, TextAlign, TextStyle};
use mikui_core::headless::word_range;
use mikui_text::{FontId, HintingMode, LayoutSpec, TextSystem, VariationSettings};

use super::label;

fn input_box(scene: &mut Scene, rect: Rect, style: &InputStyle, corner_radii: CornerRadii) {
    if style.stroke_width == 0.0 && style.fill.a == 0.0 {
        return;
    }
    super::rounded_chrome::emit_input_toast_chrome(
        scene,
        Quad {
            rect,
            fill: style.fill,
            corner_radii,
            stroke: Some(Stroke {
                color: style.stroke,
                width: style.stroke_width,
            }),
        },
    );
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
/// `text_system`, recording every position up to and including it as `0.0`.
/// The paint path lays the text out with a width, and both shipped providers
/// then drop a line's leading whitespace; this unbounded layout may keep it
/// (the composite provider does), which would put the caret away from the
/// text it belongs to.
///
/// Exception: when the **entire** string is whitespace, `rest` below is
/// empty and this falls back to a sentinel-prefixed measurement rather
/// than collapsing every position to `0.0` (#446 follow-up, codex review)
/// — see that branch's own doc for why.
pub(crate) fn glyph_offsets(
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

    let spec = line_spec(font_id, text_style);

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

/// The layout of one unwrapped line of an editor.
fn line_spec(font_id: FontId, text_style: &TextStyle) -> LayoutSpec {
    LayoutSpec {
        font_id,
        font_generation: 0,
        font_size_px: text_style.font_size_px,
        line_height_px: text_style.line_height_px.max(text_style.font_size_px),
        align: map_align(TextAlign::Start),
        max_lines: None,
        hinting: HintingMode::None,
        variations: VariationSettings::empty(),
        synthesis_flags: 0,
    }
}

/// The left and right of each underline of `start..end` in one line, from the
/// line's own start. Right-to-left text is found where it shows, as a selection
/// is, and can take several; else it is one, between the two carets.
pub(crate) fn composing_spans(
    text_system: &dyn TextSystem,
    text: &str,
    font_id: FontId,
    text_style: &TextStyle,
    (start, end): (usize, usize),
) -> Vec<(f32, f32)> {
    if start < end {
        let spec = line_spec(font_id, text_style);
        let (runs, clusters) = text_system.layout_with_clusters(text, &spec, None);
        if let Some(clusters) = clusters {
            let clusters: Vec<_> = clusters
                .iter()
                .map(|cluster| SourceCluster {
                    bytes: cluster.bytes.clone(),
                    level: cluster.level,
                })
                .collect();
            let lines = TextLines::with_clusters(text, &runs, spec.line_height_px, &clusters);
            let spans: Vec<_> = lines
                .highlight(start..end)
                .iter()
                .map(|area| (area.origin.x, area.width_end()))
                .collect();
            if !spans.is_empty() {
                return spans;
            }
        }
    }
    let offsets = glyph_offsets(text_system, text, font_id, text_style);
    let x = |byte: usize| offsets[char_index(text, byte)];
    vec![(x(start), x(end))]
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
pub(crate) fn byte_index_for_char(text: &str, char_idx: usize) -> usize {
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

    byte_index_for_char(text, nearest_caret_column(&offsets, relative_x))
}

/// Resolve a point on one line to its closest source-character boundary.
pub(crate) fn nearest_caret_column(offsets: &[f32], relative_x: f32) -> usize {
    let mut best_char_idx = 0;
    let mut best_distance = f32::INFINITY;
    for (char_idx, &offset) in offsets.iter().enumerate() {
        let distance = (offset - relative_x).abs();
        if distance < best_distance {
            best_distance = distance;
            best_char_idx = char_idx;
        }
    }
    // Trailing zero-width characters can share the final caret position.
    // Only collapse a contiguous suffix. A shaper can omit a mark and
    // leave a zero offset at the end unrelated to the leading boundary.
    if relative_x > 0.0
        && offsets[best_char_idx..]
            .iter()
            .all(|&x| x == offsets[best_char_idx])
    {
        return offsets.len().saturating_sub(1);
    }
    best_char_idx
}

/// Pixel-x → the clicked glyph's own byte offset (#571) — as opposed to
/// [`caret_for_x`]'s nearest *boundary*, which is the right answer for
/// placing a blinking caret but the wrong one for double-click-to-
/// select-word's actual question: "which character did the user click",
/// not "which gap between characters is nearest". The two only agree
/// when a click lands exactly on a boundary; a click on, say, the right
/// half of a character resolves `caret_for_x` to the boundary *after*
/// it (correct for caret placement) but must still resolve here to
/// *that* character (correct for deciding which word it's part of).
/// Resolves to the char whose span `[offsets[i], offsets[i + 1])`
/// contains `relative_x`, clamped to the last character for a click
/// past the end of the text and to the first for a click before its
/// start — same clamping `caret_for_x` promises, just by containment
/// instead of nearest-distance. Returns `0` when `text` is empty
/// (nothing to click on).
pub fn word_click_byte_at_x(
    text_system: &dyn TextSystem,
    text: &str,
    font_id: FontId,
    style: InputStyle,
    rect: Rect,
    x: f32,
) -> usize {
    if text.is_empty() {
        return 0;
    }
    let text_rect = rect.inset(style.padding);
    let text_style = TextStyle {
        align: TextAlign::Start,
        color: style.text_color,
        ..style.text_style
    };
    let offsets = glyph_offsets(text_system, text, font_id, &text_style);
    let relative_x = x - text_rect.origin.x;
    let char_count = offsets.len() - 1;
    let char_idx = (0..char_count)
        .find(|&i| relative_x < offsets[i + 1])
        .unwrap_or(char_count - 1);
    byte_index_for_char(text, char_idx)
}

/// #571: the byte range of the "word" — or, symmetrically, the
/// non-word run (e.g. whitespace, or a run of punctuation) — containing
/// byte offset `at` in `value`: standard word-character/whitespace-
/// boundary scan, the double-click-to-select-word issue's own fix
/// bullet. `at` must be an actual character's own byte offset in
/// `value` (what [`word_click_byte_at_x`] always resolves to), not an
/// ambiguous between-chars boundary — classifying the char *at* `at`
/// directly means this never has to guess whether the "clicked" word is
/// the one before or after some boundary. Expands left and right from
/// `at` while the neighboring char shares `at`'s own word/non-word
/// classification. Returns `(at, at)` only when `value` is empty
/// (`at == 0`, no char to classify).
pub fn word_range_at(value: &str, at: usize) -> (usize, usize) {
    let range = word_range(value, at);
    (range.start, range.end)
}

/// Text input chrome. Draws the input box and right-aligned value text;
/// focus / editing state is supplied by the caller each frame.
pub fn text_field(scene: &mut Scene, rect: Rect, value: impl Into<String>, style: InputStyle) {
    input_box(scene, rect, &style, CornerRadii::all(style.corner_radius));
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
    text_field_with_edges(
        scene,
        rect,
        state,
        style,
        text_system,
        font_id,
        caret_visible,
        (rect, CornerRadii::all(style.corner_radius)),
        state.composing(),
        state.composing_selection(),
    )
    .0
}

/// The paint of [`text_field_editable`], with the composing range and its
/// selected clause given apart from `state`. Returns the text rect and where
/// the caret is, painted or in its blink-off phase.
#[allow(clippy::too_many_arguments)]
pub(crate) fn text_field_with_edges(
    scene: &mut Scene,
    rect: Rect,
    state: &TextEditState,
    style: InputStyle,
    text_system: &dyn TextSystem,
    font_id: FontId,
    caret_visible: bool,
    (chrome, radii): (Rect, CornerRadii),
    composing: Option<(usize, usize)>,
    clause: Option<(usize, usize)>,
) -> (Rect, Rect) {
    if chrome != rect {
        scene.push_clip(rect);
    }
    input_box(scene, chrome, &style, radii);
    if chrome != rect {
        scene.pop_clip();
    }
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

    // #504 sixth follow-up review, fourth round: `highlight_rect`'s edges
    // flow through *unrounded* — true fractional logical coordinates, not
    // pre-snapped to whole logical pixels the way an earlier round did.
    // Snapping happens exactly once, downstream, in
    // `render::apply_clip_primitive`'s pixel-center rule (Rule 2 of that
    // function's doc) — every one of the five `SelectionPass` clips below
    // carries this *same* rect, so they all derive the same four snapped
    // physical boundaries from the same four inputs. Pre-snapping here (an
    // earlier round's approach, needed only to keep that round's own
    // `CLIP_MARGIN` arithmetic numerically exact) would both double-snap
    // and throw away the sub-pixel selection boundary entirely.
    let selection = clause.or_else(|| state.selection());
    let highlight_rect = selection.map(|(start, end)| {
        let x0 = x_for(start);
        let x1 = x_for(end);
        Rect::new(
            Point::new(x0, text_rect.origin.y),
            Size::new((x1 - x0).max(0.0), text_rect.size.height),
        )
    });

    // #504 sixth follow-up review: the structural fix replacing three
    // rounds of per-glyph-type special-casing (ellipsis all-or-nothing,
    // then per-pixel bitmap-fallback clipping) — every one of those
    // rounds stemmed from the same root cause, recoloring decisions
    // computed from *logical* advance-cell/cluster-index math rather
    // than from a glyph's *actual rendered ink position*. This paints the
    // label up to five times, each pass clipped to one of
    // [`crate::types::SelectionPass`]'s five disjoint, ancestor-covering
    // slices (`Scene::push_selection_pass`/`pop_clip`, #336; now honored
    // by the CPU tessellator's own clip stack too, see
    // `tessellation::tessellate_primitives`'s doc) — plain left of the
    // real highlight (any y), plain right of it (any y), plain above it
    // (only within its own x-range), plain below it (same), and
    // `selected_text_color` inside it — rather than overlaying a second
    // full-width selected pass on top of an unclipped plain one, which
    // would double-paint (and, for antialiased Slug coverage, visibly
    // blend) every pixel under the highlight. Partitioning instead of
    // overlaying keeps the recolor decision purely geometric — ink inside
    // the real highlight rectangle paints selected, ink anywhere outside
    // it (left, right, above, or below) paints exactly as it would
    // unselected, regardless of glyph type (ordinary SFNT, Slug ellipsis,
    // bitmap fallback, or any future case) — while still painting each
    // pixel exactly once. #504 sixth follow-up review, fourth round: the
    // five passes' actual physical boundaries are no longer computed
    // here at all — every one carries the *same*, unrounded
    // `highlight_rect`, and `render::apply_clip_primitive` derives each
    // pass's own box from it and the active ancestor's own resolved box
    // (see that function's doc for the three-rule model: containment,
    // selection snapping, and these passes). This is what makes the
    // "fringe" pixel between an ancestor's own rounding and the
    // selection's snapped boundary paint plain rather than either
    // double-painting or going undrawn: the plain-left/-right passes'
    // own far/near edge is the *same* snapped value the selected pass
    // uses, so whichever one the ancestor's box doesn't already exclude
    // picks it up.
    match highlight_rect.filter(|r| r.size.width > 0.0 && r.size.height > 0.0) {
        Some(highlight_rect) => {
            use crate::types::SelectionPass;

            scene.push_selection_pass(highlight_rect, SelectionPass::PlainLeft);
            label(scene, text_rect, text, text_style);
            scene.pop_clip();

            scene.push_selection_pass(highlight_rect, SelectionPass::PlainRight);
            label(scene, text_rect, text, text_style);
            scene.pop_clip();

            scene.push_selection_pass(highlight_rect, SelectionPass::Top);
            label(scene, text_rect, text, text_style);
            scene.pop_clip();

            scene.push_selection_pass(highlight_rect, SelectionPass::Bottom);
            label(scene, text_rect, text, text_style);
            scene.pop_clip();

            scene.push_selection_pass(highlight_rect, SelectionPass::Selected);
            // Oversized relative to `highlight_rect` (#504 sixth
            // follow-up review, fourth round) so the GPU scissor — not
            // this quad's own logical bounds — is the only thing that
            // determines its visible pixel footprint: the Selected
            // pass's own scissor is `highlight_rect`'s *snapped*
            // physical box (Rule 2), which this quad's un-snapped
            // logical edges would otherwise disagree with by a
            // fractional pixel.
            const OVERSIZE_MARGIN: f32 = 10_000.0;
            scene.quad(Quad {
                rect: Rect::new(
                    Point::new(
                        highlight_rect.origin.x - OVERSIZE_MARGIN,
                        highlight_rect.origin.y - OVERSIZE_MARGIN,
                    ),
                    Size::new(
                        highlight_rect.size.width + 2.0 * OVERSIZE_MARGIN,
                        highlight_rect.size.height + 2.0 * OVERSIZE_MARGIN,
                    ),
                ),
                fill: style.selection_fill,
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            });
            let selected_text_style = TextStyle {
                color: style.selected_text_color,
                ..text_style
            };
            label(scene, text_rect, text, selected_text_style);
            scene.pop_clip();
        }
        None => label(scene, text_rect, text, text_style),
    }

    if let Some(range) = composing {
        for (left, right) in composing_spans(text_system, text, font_id, &text_style, range) {
            let x0 = (text_rect.origin.x + left).min(max_x);
            let x1 = (text_rect.origin.x + right).min(max_x);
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
    }

    let caret = Rect::new(
        Point::new(x_for(state.caret()), text_rect.origin.y),
        Size::new(1.0, text_rect.size.height),
    );
    if caret_visible {
        scene.quad(Quad {
            rect: caret,
            fill: style.caret_color,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
    }

    (text_rect, caret)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::WgpuTheme;
    use crate::types::{Point, Primitive, Size, Text};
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

        assert!(scene.primitives.iter().any(|primitive| {
            super::super::input_toast_chrome_tests::input_fill(primitive).is_some()
        }));
        assert!(scene.primitives.iter().any(|primitive| matches!(
            primitive,
            Primitive::Text(text) if text.content == "1.20 m"
        )));
    }

    fn shape_count(scene: &Scene) -> usize {
        scene
            .primitives
            .iter()
            .filter(|p| super::super::input_toast_chrome_tests::input_fill(p).is_some())
            .count()
    }

    /// #504 sixth follow-up review: the outer rect's own height must match
    /// the theme's real `spacing.input_height` (36px — see
    /// `text_field_height_matches_the_theme_input_height_token` in
    /// `walker.rs`, which pins every real caller to exactly that height),
    /// not an arbitrary shorter box. `theme::input_resolve`'s own vertical
    /// padding is solved so the *inset* `text_rect` ends up exactly
    /// `line_height_px` tall only when the outer rect is this height; a
    /// shorter outer rect (this fixture's own pre-review value, 20px)
    /// under-pads, leaving `text_rect` far shorter than a real line height
    /// — harmless before this round (recoloring never clipped vertically),
    /// but it would make the structural fix's own highlight rect (and so
    /// its selected-color clip) unrepresentatively thin, recoloring only a
    /// sliver of what a real field's selection actually covers.
    fn editable_rect() -> Rect {
        Rect::new(Point::new(10.0, 10.0), Size::new(200.0, 36.0))
    }

    #[cfg(feature = "opentype-shaping")]
    #[test]
    fn omitted_bidi_mark_does_not_move_a_leading_click_to_the_end() {
        let mut system = mikui_text::CompositeTextSystem::new();
        let amiri = include_bytes!("../../../text/tests/fixtures/amiri/Amiri-Regular.ttf");
        let font = system
            .register_sfnt_face(std::sync::Arc::from(&amiri[..]), 0)
            .unwrap();
        system.enable_bidi_labels();
        let style = WgpuTheme::default().input(true);
        let rect = editable_rect();
        let text = "AB\u{061c}";
        let offsets = glyph_offsets(&system, text, font, &style.text_style);
        assert!(offsets[1] > 0.);
        let x = rect.inset(style.padding).origin.x + offsets[1] / 4.;
        assert_eq!(caret_for_x(&system, text, font, style, rect, x), 0);
    }

    #[test]
    fn bitmap_direction_marks_keep_the_caret_at_the_source_boundary() {
        let style = WgpuTheme::default().input(true);
        let system = BitmapTextSystem::new();
        let rect = editable_rect();
        let offsets = |text| glyph_offsets(&system, text, FontId::BITMAP, &style.text_style);
        let plain = offsets("AB");
        let text = "A\u{061c}B";
        assert_eq!(offsets(text), [0., plain[1], plain[1], plain[2]]);
        assert_eq!(
            caret_for_x(
                &system,
                text,
                FontId::BITMAP,
                style,
                rect,
                rect.inset(style.padding).origin.x + plain[2]
            ),
            text.len()
        );
        let trailing = "AB\u{200f}";
        assert_eq!(offsets(trailing), [0., plain[1], plain[2], plain[2]]);
        let hit = |text, x| caret_for_x(&system, text, FontId::BITMAP, style, rect, x);
        let start = rect.inset(style.padding).origin.x;
        for value in [trailing, "AB\u{200f}\u{061c}", "\u{200e}"] {
            assert_eq!(hit(value, start - 1.), 0);
            assert_eq!(hit(value, start + plain[2] + 1.), value.len());
        }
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
        assert_eq!(shape_count(&scene), 2);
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
        assert_eq!(shape_count(&scene), 1);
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
        assert_eq!(shape_count(&scene), 3);
        assert!(
            scene.primitives.iter().any(
                |p| matches!(p, Primitive::Quad(q) if q.fill == theme.input(true).selection_fill)
            ),
            "selection highlight quad present"
        );
        // The highlight's real (un-snapped, un-oversized) rect lives on
        // the `Selected` pass's own `PushSelectionPass` primitive (#504
        // sixth follow-up review, fourth round) — the `Quad` above is
        // deliberately oversized, so its own geometry no longer bounds
        // the real highlight.
        let highlight_rect = scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::PushSelectionPass(r, crate::types::SelectionPass::Selected) => Some(*r),
                _ => None,
            })
            .expect("a PushSelectionPass(Selected) carrying the real highlight rect must exist");
        assert!(highlight_rect.origin.x >= rect.origin.x);
        assert!(highlight_rect.size.width > 0.0);
    }

    /// #504 sixth follow-up review: the structural fix paints the label up
    /// to five passes rather than attaching a `TextSelection` to one real
    /// label primitive — plain passes left/right/above/below of the real
    /// highlight, and a `selected_text_color` pass bracketed by a
    /// `PushSelectionPass`/`PopClip` pair (#336) carrying the real
    /// highlight rect exactly (#504 sixth follow-up review, fourth round
    /// — the actual physical boundary is derived from this rect
    /// downstream in `render::apply_clip_primitive`, not recomputed
    /// here). This checks that scene structure directly — glyph-type-
    /// agnostic by construction, since nothing here depends on how the
    /// value is actually rasterized.
    #[test]
    fn text_field_editable_selected_pass_is_bracketed_by_a_clip_matching_the_highlight() {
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

        let push_at = scene
            .primitives
            .iter()
            .position(|p| {
                matches!(
                    p,
                    Primitive::PushSelectionPass(_, crate::types::SelectionPass::Selected)
                )
            })
            .expect("a PushSelectionPass(Selected) carrying the real highlight rect must exist");
        let pop_at = scene.primitives[push_at..]
            .iter()
            .position(|p| matches!(p, Primitive::PopClip))
            .map(|i| push_at + i)
            .expect("the PushClip above must have a matching PopClip");
        assert_eq!(
            pop_at,
            push_at + 3,
            "the clip scope must bracket exactly two primitives: the \
             oversized selection-fill quad (#504 sixth follow-up review, \
             fourth round) and the selected-color label pass"
        );

        match &scene.primitives[push_at + 1] {
            Primitive::Quad(q) => assert_eq!(q.fill, style.selection_fill),
            other => panic!(
                "expected the oversized selection-fill quad right after \
                 PushSelectionPass, got {other:?}"
            ),
        }
        let selected_text = match &scene.primitives[push_at + 2] {
            Primitive::Text(t) => t,
            other => panic!(
                "expected the selected-color label pass right after the \
                 selection-fill quad, got {other:?}"
            ),
        };
        assert_eq!(selected_text.content, "hello");
        assert_eq!(selected_text.style.color, style.selected_text_color);

        let plain_passes: Vec<&Text> = scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Text(t) if t.content == "hello" && t.style.color == style.text_color => {
                    Some(t)
                }
                _ => None,
            })
            .collect();
        assert!(
            !plain_passes.is_empty(),
            "at least one plain-color pass must paint the unselected part \
             of the value"
        );
    }

    /// #504 review regression (an early round's own bug): a selection that
    /// starts beyond a narrow field's own visible/already-truncated text
    /// used to hand a second, independently-laid-out run a zero-or-
    /// negative-width rect (`(max_x - x0).max(0.0)`), which this crate's
    /// `TextSystem` providers treat as *unbounded* rather than zero
    /// (`Some(0.0)` fails their own `width > 0.0` guard the same way
    /// `None` does) — so the recolored run painted clean through the
    /// field's own right edge instead of clipping there. The sixth
    /// follow-up review's structural fix has no second, independently-
    /// measured rect to mismeasure at all: every pass lays out the exact
    /// same `(text_rect, value)`, so there is nothing left here to regress
    /// — this test still guards the field's own right edge as a plain
    /// sanity check.
    /// A field value long enough, in a box narrow enough, that
    /// `BitmapTextSystem` must truncate+ellipsize it — a 72px-wide outer
    /// box (matching the review's own "72px-wide field" repro) at the
    /// fixture theme's default input text style, which renders the value
    /// below as exactly `"abcdefg..."` (confirmed empirically against the
    /// real layout) — the same string the review's own report named.
    /// #504 sixth follow-up review: height 36, matching the theme's real
    /// `spacing.input_height` — see [`editable_rect`]'s own doc for why a
    /// shorter outer rect under-pads `text_rect` to less than a real line
    /// height, which would make the structural fix's own highlight rect
    /// unrepresentatively thin.
    fn truncating_rect() -> Rect {
        Rect::new(Point::new(10.0, 10.0), Size::new(72.0, 36.0))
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

    /// #504 review regression (an early round's own bug): a selection that
    /// starts beyond a narrow field's own visible/already-truncated text
    /// used to hand a second, independently-laid-out run a zero-or-
    /// negative-width rect (`(max_x - x0).max(0.0)`), which this crate's
    /// `TextSystem` providers treat as *unbounded* rather than zero
    /// (`Some(0.0)` fails their own `width > 0.0` guard the same way
    /// `None` does) — so the recolored run painted clean through the
    /// field's own right edge instead of clipping there. The sixth
    /// follow-up review's structural fix has no second, independently-
    /// measured rect to mismeasure at all: every pass lays out the exact
    /// same `(text_rect, value)`, so there is nothing left here to regress
    /// — this test still guards the field's own right edge as a plain
    /// sanity check.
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
    /// ellipsis belonged).
    ///
    /// Sixth follow-up review: the structural fix paints the label up to
    /// five times (plain-left/plain-right/plain-above/plain-below/
    /// selected, each clipped to a disjoint slice of the plane — see
    /// `text_field_editable`'s own doc), so comparing tessellated triangle
    /// *geometry* across a
    /// selected and unselected render no longer works — clipping a glyph
    /// that straddles a partition boundary introduces new vertices right
    /// at that boundary, which an unselected render never produces. What
    /// still must hold, and is the sharper, pre-tessellation check: every
    /// pass lays out the exact same `(rect, content)` — the full
    /// `text_rect` against the full, untruncated value — so by
    /// construction every pass's own wrap/ellipsis decision is identical,
    /// with no second, narrower run to diverge from it at all.
    #[test]
    fn text_field_editable_selection_does_not_change_the_layout_input() {
        for selection in [
            None,
            Some((0, 9)),
            Some((5, 26)),
            Some((23, 26)),
            Some((0, 26)),
        ] {
            let text_primitives = render_truncating_label_text_primitives(selection);
            assert!(
                !text_primitives.is_empty(),
                "selection={selection:?} must paint at least one label pass"
            );
            for text in &text_primitives {
                assert_eq!(
                    text.content, TRUNCATING_VALUE,
                    "selection={selection:?}: every pass must lay out the \
                     full value, never a narrower selected-only substring"
                );
            }
            let first_rect = text_primitives[0].rect;
            for text in &text_primitives {
                assert_eq!(
                    text.rect, first_rect,
                    "selection={selection:?}: every pass must lay out \
                     against the exact same rect"
                );
            }
        }
    }

    /// Renders [`TRUNCATING_VALUE`] in [`truncating_rect`] and returns
    /// every `Primitive::Text` pass `text_field_editable` pushes (one when
    /// unselected, up to five when selected — see that function's own
    /// doc), before any lane expansion/tessellation.
    fn render_truncating_label_text_primitives(selection: Option<(usize, usize)>) -> Vec<Text> {
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let style = theme.input(true);
        let mut state = TextEditState::new(TRUNCATING_VALUE);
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
            truncating_rect(),
            &state,
            style,
            &text_system,
            FontId::BITMAP,
            false,
        );
        scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Text(t) => Some(t.clone()),
                _ => None,
            })
            .collect()
    }

    /// Like [`render_truncating_label`], but with an arbitrary value
    /// (still rendered in [`truncating_rect`]) instead of
    /// [`TRUNCATING_VALUE`].
    fn render_truncating_label_with_value(
        value: &str,
        selection: Option<(usize, usize)>,
    ) -> Vec<crate::types::GuiTriangle> {
        render_label(value, truncating_rect(), selection).0
    }

    /// Renders `value` in `rect` and returns the label's own tessellated
    /// glyph triangles, with an optional selection (char range, into
    /// `value`).
    fn render_label(
        value: &str,
        rect: Rect,
        selection: Option<(usize, usize)>,
    ) -> (Vec<crate::types::GuiTriangle>, Option<Rect>) {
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
        // The `Quad`'s own rect is deliberately oversized relative to the
        // real highlight (#504 sixth follow-up review, fourth round —
        // see `text_field_editable`'s own doc) — the real, un-snapped
        // logical highlight rect lives on the `Selected` pass's own
        // `PushSelectionPass` primitive instead.
        let highlight_rect = scene.primitives.iter().find_map(|p| match p {
            Primitive::PushSelectionPass(r, crate::types::SelectionPass::Selected) => Some(*r),
            _ => None,
        });
        // Keeps the `PushClip`/`PopClip` markers bracketing the selected
        // pass alongside the `Text` primitives themselves (#504 sixth
        // follow-up review) — dropping them would tessellate that pass
        // fully unclipped, painting the whole label in selected color.
        let label_only: Vec<_> = scene
            .primitives
            .iter()
            .filter(|p| {
                matches!(
                    p,
                    Primitive::Text(_)
                        | Primitive::PushClip(_)
                        | Primitive::PushSelectionPass(_, _)
                        | Primitive::PopClip
                )
            })
            .cloned()
            .collect();
        let triangles = crate::tessellation::tessellate_primitives(&label_only, &text_system, 1.0);
        (triangles, highlight_rect)
    }

    /// Asserts the purely-geometric recolor invariant (#504 sixth
    /// follow-up review): every `selected_color` triangle pixel sits
    /// inside `highlight_rect`'s x-range, every `plain_color` triangle
    /// pixel sits outside it — regardless of which glyph it belongs to,
    /// so a glyph whose own ink straddles the boundary (sidebearing/AA
    /// halo) can legitimately contribute pixels on both sides. Replaces an
    /// earlier, stronger-looking but wrong assumption ("selected is
    /// strictly left of plain"), which only held before recoloring did
    /// real per-pixel geometric clipping.
    fn assert_selection_recolors_by_position(
        triangles: &[crate::types::GuiTriangle],
        highlight_rect: Rect,
        selected_color: crate::types::Color,
        plain_color: crate::types::Color,
    ) {
        const EPSILON: f32 = 0.01;
        let rgb = |c: crate::types::Color| (c.r, c.g, c.b);
        let x0 = highlight_rect.origin.x;
        let x1 = highlight_rect.width_end();
        let y0 = highlight_rect.origin.y;
        let y1 = highlight_rect.height_end();
        let mut saw_selected = false;
        let mut saw_plain = false;
        for t in triangles {
            for p in &t.points {
                if rgb(t.color) == rgb(selected_color) {
                    saw_selected = true;
                    assert!(
                        p.x >= x0 - EPSILON
                            && p.x <= x1 + EPSILON
                            && p.y >= y0 - EPSILON
                            && p.y <= y1 + EPSILON,
                        "a selected-color triangle at ({}, {}) must sit \
                         inside the real highlight [{x0}, {x1}] x \
                         [{y0}, {y1}]",
                        p.x,
                        p.y
                    );
                } else if rgb(t.color) == rgb(plain_color) {
                    saw_plain = true;
                    assert!(
                        p.x <= x0 + EPSILON
                            || p.x >= x1 - EPSILON
                            || p.y <= y0 + EPSILON
                            || p.y >= y1 - EPSILON,
                        "a plain-color triangle at ({}, {}) must sit \
                         outside the real highlight [{x0}, {x1}] x \
                         [{y0}, {y1}]",
                        p.x,
                        p.y
                    );
                }
            }
        }
        assert!(saw_selected, "some triangle must be in selected_color");
        assert!(saw_plain, "some triangle must be in plain_color");
    }

    /// #504 regression: selected glyphs actually repaint in
    /// `selected_text_color` — not merely sit under a highlight quad the
    /// paint path never reads — and specifically the *leading* ("he")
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
        // The real (un-snapped, un-oversized) highlight rect lives on the
        // `Selected` pass's own `PushSelectionPass` primitive (#504 sixth
        // follow-up review, fourth round) — the selection-fill `Quad` is
        // deliberately oversized, so its own geometry no longer bounds
        // the real highlight.
        let selection_quad = scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::PushSelectionPass(r, crate::types::SelectionPass::Selected) => Some(*r),
                _ => None,
            })
            .expect("a PushSelectionPass(Selected) carrying the real highlight rect must exist");
        // Keeps the `PushClip`/`PopClip` markers bracketing the selected
        // pass alongside the `Text` primitives (#504 sixth follow-up
        // review) — dropping them would tessellate that pass fully
        // unclipped, painting the whole label in selected color.
        let label_only: Vec<_> = scene
            .primitives
            .iter()
            .filter(|p| {
                matches!(
                    p,
                    Primitive::Text(_)
                        | Primitive::PushClip(_)
                        | Primitive::PushSelectionPass(_, _)
                        | Primitive::PopClip
                )
            })
            .cloned()
            .collect();
        let triangles = crate::tessellation::tessellate_primitives(&label_only, &text_system, 1.0);

        // The invariant the user actually sees: a selected-color glyph sits
        // under the selection highlight; a plain-color one doesn't —
        // checked against the real quad `text_field_editable` itself
        // paints. Sixth follow-up review: the structural fix clips each
        // pass's triangles to the real highlight/non-highlight rect
        // exactly (`tessellation::clip_triangle_to_rect`), so this no
        // longer needs the old 2px rasterization-bleed tolerance — only
        // float-comparison slack, checked on both axes (a selected-color
        // leak above/below the highlight is exactly the bug class this
        // round's own earlier mistake reintroduced).
        assert_selection_recolors_by_position(
            &triangles,
            selection_quad,
            style.selected_text_color,
            style.text_color,
        );
    }

    /// #504 sixth follow-up review: the structural fix's own `expand_slug_
    /// text` carries no per-glyph selection logic at all any more (see
    /// `slug_text::place_slug_run`'s own doc) — every `SlugGlyph`,
    /// including the lane's own layout-synthesized ellipsis, now inherits
    /// a flat color purely from which `Text` pass (plain or
    /// `selected_text_color`) produced it, with the real highlight scoped
    /// by a `PushClip`/`PopClip` bracket the Slug glyph's own GPU scissor
    /// (#336, `render::mod.rs`) resolves at the pixel level. This replays
    /// that clip stack over `expand_slug_text`'s own output (mirroring
    /// what the ordered render path does) to confirm every `SlugGlyph`,
    /// ellipsis included, carries the color its *own* active clip scope
    /// implies — swept across selections that land the real highlight
    /// rect before, after, straddling, and exactly on the ellipsis glyph,
    /// so this doesn't depend on first probing this fixture's own
    /// truncation boundary.
    ///
    /// `#[cfg(feature = "slug")]`: unlike this file's other
    /// `CompositeTextSystem` tests (which only exercise its *shaping*,
    /// gated by `mikui-text`'s own `slug` feature, always on here), this
    /// one reaches into `crate::slug_text`/`Primitive::SlugGlyph`/
    /// `mikui_vector` — this crate's own `slug` feature, which
    /// `--no-default-features` disables.
    #[cfg(feature = "slug")]
    #[test]
    fn text_field_editable_slug_glyphs_inherit_color_purely_from_their_own_clip_scope() {
        use mikui_text::CompositeTextSystem;
        use mikui_vector::{SlugBlobCache, SlugConfig};

        // Abel (Google Fonts, SIL Open Font License 1.1) — test-only
        // fixture, never bundled into this crate's shipped (non-test) code.
        const ABEL: &[u8] = include_bytes!("../../../text/tests/fixtures/abel/Abel-Regular.ttf");

        let theme = WgpuTheme::default();
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .expect("Abel registers");
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(72.0, 36.0));
        let style = theme.input(true);
        let value = "abcdefghijklmnopqrstuvwxyz";
        assert_ne!(
            style.selected_text_color, style.text_color,
            "fixture theme must actually distinguish the two colors for \
             this test to mean anything"
        );
        let rgba = |c: crate::types::Color| [c.r, c.g, c.b, c.a];

        // 0..9 lands the highlight on the leading, truncation-surviving
        // chars only; 0..26 (select-all) and 20..26 straddle/cover the
        // ellipsis's own truncation point; 5..15 leaves both edges plain.
        let mut saw_selected = false;
        let mut saw_plain = false;
        for (start, end) in [(0, 9), (0, 26), (20, 26), (5, 15)] {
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
            let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
            let expanded = crate::slug_text::expand_slug_text(
                &scene.primitives,
                Some(font_id),
                None,
                None,
                HintingMode::None,
                1.0,
                &text_system,
                &mut cache,
            );

            // #504 sixth follow-up review, fourth round: every one of the
            // five selection passes carries the *same* highlight rect
            // now (`Primitive::PushSelectionPass`) — only the
            // `SelectionPass` tag tells them apart, so the stack tracks
            // that instead of comparing rects. `None` marks an ordinary
            // `PushClip` scope (not a selection pass at all).
            let mut clip_stack: Vec<Option<crate::types::SelectionPass>> = Vec::new();
            for primitive in &expanded {
                match primitive {
                    Primitive::PushClip(_) => clip_stack.push(None),
                    Primitive::PushSelectionPass(_, pass) => clip_stack.push(Some(*pass)),
                    Primitive::PopClip => {
                        clip_stack.pop();
                    }
                    Primitive::SlugGlyph(g) => {
                        if clip_stack.last() == Some(&Some(crate::types::SelectionPass::Selected)) {
                            saw_selected = true;
                            assert_eq!(
                                g.color,
                                rgba(style.selected_text_color),
                                "selection {start}..{end}: a SlugGlyph drawn \
                                 inside the highlight's own clip scope must \
                                 be selected_text_color"
                            );
                        } else {
                            saw_plain = true;
                            assert_eq!(
                                g.color,
                                rgba(style.text_color),
                                "selection {start}..{end}: a SlugGlyph drawn \
                                 outside the highlight's own clip scope must \
                                 stay plain text_color"
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
        assert!(
            saw_selected && saw_plain,
            "fixture must actually exercise both outcomes across this \
             sweep for the test to mean anything (selected={saw_selected}, \
             plain={saw_plain})"
        );
    }

    /// #504 review regression: a field value that itself starts with
    /// whitespace (not just a selection that does) must still recolor the
    /// right glyph. Both shipped `TextSystem` providers' line-breakers
    /// strip a line's own leading whitespace unconditionally (see
    /// `glyph_offsets`'s own doc comment) — the structural fix's own
    /// `x_for` (shared by the highlight quad and the clip rects) already
    /// measures against that same stripped layout, so this stays a
    /// regression guard on `x_for`'s own byte-index math rather than on
    /// any now-removed cluster/char-index translation.
    #[test]
    fn text_field_editable_selection_survives_the_values_own_leading_whitespace() {
        let theme = WgpuTheme::default();
        let style = theme.input(true);
        // Select "a" — byte/char range (1, 2) — out of " ab".
        let (triangles, highlight_rect) = render_label(" ab", editable_rect(), Some((1, 2)));
        assert_selection_recolors_by_position(
            &triangles,
            highlight_rect.expect("a selection must produce a highlight quad"),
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
        assert_eq!(shape_count(&scene), 3);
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

    /// #571 regression: a click past a glyph's own midpoint must still
    /// resolve to *that* glyph for word-click purposes, even though
    /// `caret_for_x`'s nearest-*boundary* search correctly snaps the
    /// same click to the boundary just after it (the right answer for
    /// caret placement). `advance` is `BitmapTextSystem`'s real, uniform
    /// per-glyph advance width (#157), so `2.75 * advance` lands
    /// unambiguously inside the third character's own glyph span.
    #[test]
    fn word_click_byte_at_x_resolves_the_glyph_under_the_click_not_the_nearest_boundary() {
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let rect = editable_rect();
        let style = theme.input(true);
        let text_rect = rect.inset(style.padding);
        let text = "not-an-email";
        let advance =
            mikui_text::GLYPH_ADVANCE_PX * mikui_text::bitmap_scale(style.text_style.font_size_px);
        // Three quarters of the way across the "t" (char index 2).
        let x = text_rect.origin.x + 2.75 * advance;

        let clicked_char = word_click_byte_at_x(&text_system, text, FontId::BITMAP, style, rect, x);
        assert_eq!(clicked_char, 2, "still resolves to \"t\" itself");

        let nearest_boundary = caret_for_x(&text_system, text, FontId::BITMAP, style, rect, x);
        assert_eq!(
            nearest_boundary, 3,
            "caret_for_x's own nearest-boundary answer is the char AFTER \"t\" \
             — the case word_click_byte_at_x must disagree with"
        );
    }

    /// #571: the issue's own example — double-clicking anywhere on
    /// "email" inside "not-an-email" selects just that word, not the
    /// hyphenated run around it.
    #[test]
    fn word_range_at_selects_the_word_touching_the_byte_offset() {
        let value = "not-an-email";
        let email_start = value.find("email").unwrap();
        assert_eq!(
            word_range_at(value, email_start + 2),
            (email_start, email_start + "email".len())
        );
    }

    #[test]
    fn word_range_at_selects_the_first_word_from_its_own_start() {
        assert_eq!(word_range_at("hello world", 0), (0, 5));
    }

    #[test]
    fn word_range_at_selects_the_last_word_from_its_own_last_char() {
        assert_eq!(word_range_at("hello", 4), (0, 5));
    }

    #[test]
    fn word_range_at_selects_a_whitespace_run_between_words() {
        // A click that lands only on whitespace selects the whitespace
        // run itself, not either neighboring word — the same binary
        // word/non-word boundary scan applied symmetrically.
        assert_eq!(word_range_at("hello   world", 6), (5, 8));
    }

    #[test]
    fn word_range_at_on_an_empty_value_is_a_zero_width_range() {
        assert_eq!(word_range_at("", 0), (0, 0));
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

    /// #504 sixth follow-up review: collapses three former per-case tests
    /// (a per-glyph SFNT-extraction failure; a whole run the composite
    /// router itself classifies `Bitmap` — "中" in "M中", Abel has no CJK
    /// coverage; and a synthesized ellipsis glyph that *also* fails
    /// extraction) into one sweep. Every one of these used to need its own
    /// per-glyph-type recoloring logic; the structural fix routes all
    /// three through the exact same clip mechanism as an ordinary Slug
    /// glyph, so they now share a single invariant: no selected-color
    /// pixel outside the real highlight quad, no plain-color pixel inside
    /// it — asserted with the clip's own exact tolerance (float-comparison
    /// slack only), not the old per-case 0.5px snap-tolerance.
    ///
    /// #660 update: the "í" and "…" fixtures used to get their forced
    /// extraction failure for free — Lato's real `í`/`…` glyphs were
    /// composite outlines the SFNT decoder declined outright. Composite-
    /// glyph decoding (see `SfntFace::glyph_outline`'s own doc) now
    /// resolves both cleanly, so this test injects the same failure
    /// `ForceExtractionFailure` below synthesizes deliberately, rather
    /// than relying on a coincidence of which real glyphs this decoder
    /// happens not to support yet.
    #[cfg(feature = "slug")]
    #[test]
    fn text_field_editable_bitmap_lane_selection_clips_to_the_real_highlight_quad_per_pixel() {
        use mikui_text::{
            CompositeTextSystem, FontQuery, GlyphCacheKey, GlyphImage, LayoutGlyph, SfntFace,
            TextError,
        };
        use mikui_vector::{SlugBlobCache, SlugConfig};

        const LATO: &[u8] = include_bytes!("../../../text/tests/fixtures/lato/Lato-Regular.ttf");
        const ABEL: &[u8] = include_bytes!("../../../text/tests/fixtures/abel/Abel-Regular.ttf");
        const EPSILON: f32 = 0.01;

        /// Wraps a real [`CompositeTextSystem`], delegating every call
        /// straight through except `layout`, where it corrupts the
        /// `glyph_id` of every glyph `should_fail` selects to an id
        /// outside `u16`'s range — forcing `extract_slug_glyph` to fail
        /// deterministically for exactly those glyphs. Mirrors
        /// `slug_text.rs`'s own `ForceEllipsisExtractionFailure`, widened
        /// to an arbitrary predicate so this test can target a literal
        /// typed glyph, not only a synthesized ellipsis.
        struct ForceExtractionFailure<F> {
            inner: CompositeTextSystem,
            should_fail: F,
        }

        impl<F: Fn(&LayoutGlyph) -> bool + Send + Sync + 'static> TextSystem for ForceExtractionFailure<F> {
            fn resolve_font(&self, query: &FontQuery) -> Option<FontId> {
                self.inner.resolve_font(query)
            }
            fn register_font_bytes(
                &self,
                bytes: std::sync::Arc<[u8]>,
                index: u32,
            ) -> Result<FontId, TextError> {
                self.inner.register_font_bytes(bytes, index)
            }
            fn layout(
                &self,
                text: &str,
                spec: &LayoutSpec,
                max_width_px: Option<f32>,
            ) -> Vec<mikui_text::LayoutRun> {
                let mut runs = self.inner.layout(text, spec, max_width_px);
                for run in &mut runs {
                    for glyph in &mut run.glyphs {
                        if (self.should_fail)(glyph) {
                            glyph.glyph_id = u16::MAX as u32 + 1;
                        }
                    }
                }
                runs
            }
            fn rasterize(&self, key: GlyphCacheKey) -> Result<GlyphImage, TextError> {
                self.inner.rasterize(key)
            }
            fn sfnt_face(&self, font_id: FontId) -> Option<&SfntFace> {
                self.inner.sfnt_face(font_id)
            }
            fn families(&self) -> Vec<String> {
                self.inner.families()
            }
        }

        /// Which glyph (if any) a fixture's own `text_system` must force
        /// to fail extraction, since neither real glyph this test needs —
        /// Lato's `í`/`…` — naturally fails to decode anymore.
        enum ForceFailure {
            None,
            /// Corrupt the glyph whose `cluster` (byte offset into
            /// `value`) equals this — the literal typed "í" fixture.
            Cluster(u32),
            /// Corrupt every synthesized-ellipsis glyph
            /// (`fallback_char.is_some()`) — the "…" fixture.
            SynthesizedEllipsis,
        }

        struct Fixture {
            name: &'static str,
            font: &'static [u8],
            rect: Rect,
            value: &'static str,
            fallback_content: &'static str,
            force_failure: ForceFailure,
        }
        let fixtures = [
            Fixture {
                name: "í (per-glyph extraction failure)",
                font: LATO,
                rect: Rect::new(Point::new(10.0, 10.0), Size::new(150.0, 36.0)),
                value: "íx",
                fallback_content: "í",
                force_failure: ForceFailure::Cluster(0u32),
            },
            Fixture {
                name: "中 (whole-run bitmap classification)",
                font: ABEL,
                rect: Rect::new(Point::new(10.0, 10.0), Size::new(150.0, 36.0)),
                value: "M中",
                fallback_content: "中",
                force_failure: ForceFailure::None,
            },
            Fixture {
                name: "… (synthesized ellipsis, also extraction failure)",
                font: LATO,
                rect: Rect::new(Point::new(10.0, 10.0), Size::new(40.0, 36.0)),
                value: "abcdefghijklmnopqrstuvwxyz",
                fallback_content: "…",
                force_failure: ForceFailure::SynthesizedEllipsis,
            },
        ];

        let theme = WgpuTheme::default();
        for fx in fixtures {
            let mut inner = CompositeTextSystem::new();
            let font_id = inner
                .register_sfnt_face(std::sync::Arc::from(fx.font.to_vec().into_boxed_slice()), 0)
                .unwrap_or_else(|_| panic!("{}: fixture font must register", fx.name));
            let text_system: Box<dyn TextSystem> = match fx.force_failure {
                ForceFailure::None => Box::new(inner),
                ForceFailure::Cluster(cluster) => Box::new(ForceExtractionFailure {
                    inner,
                    should_fail: move |g: &LayoutGlyph| g.cluster == cluster,
                }),
                ForceFailure::SynthesizedEllipsis => Box::new(ForceExtractionFailure {
                    inner,
                    should_fail: |g: &LayoutGlyph| g.fallback_char.is_some(),
                }),
            };
            let text_system = text_system.as_ref();
            let style = theme.input_for_viewport(true, 600.0);
            assert_ne!(
                style.selected_text_color, style.text_color,
                "{}: fixture theme must actually distinguish the two colors \
                 for this test to mean anything",
                fx.name
            );

            let len = fx.value.chars().count();
            let mut saw_fallback = false;
            let mut saw_selected = false;
            for start in 0..len {
                for end in (start + 1)..=len {
                    let mut state = TextEditState::new(fx.value);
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
                        fx.rect,
                        &state,
                        style,
                        text_system,
                        font_id,
                        false,
                    );
                    // The real (un-snapped, un-oversized) highlight rect
                    // lives on the `Selected` pass's own
                    // `PushSelectionPass` primitive (#504 sixth follow-up
                    // review, fourth round) — the selection-fill `Quad`
                    // is deliberately oversized. A selection that lands
                    // entirely beyond the visible/truncated text clamps
                    // both its edges to the same `max_x`, legitimately
                    // producing no highlight at all (nothing to select is
                    // visible) — skip that pair rather than treat it as a
                    // failure.
                    let Some(highlight) = scene.primitives.iter().find_map(|p| match p {
                        Primitive::PushSelectionPass(r, crate::types::SelectionPass::Selected) => {
                            Some(*r)
                        }
                        _ => None,
                    }) else {
                        continue;
                    };

                    // Keeps the `PushClip`/`PopClip` markers alongside the
                    // `Text` passes (#504 sixth follow-up review) — see
                    // `render_label`'s own doc for why dropping them would
                    // tessellate the selected pass fully unclipped. Quads
                    // (box/highlight/caret) are dropped so their own fill
                    // colors can't be mistaken for text colors below.
                    let label_only: Vec<Primitive> = scene
                        .primitives
                        .iter()
                        .filter(|p| {
                            matches!(
                                p,
                                Primitive::Text(_)
                                    | Primitive::PushClip(_)
                                    | Primitive::PushSelectionPass(_, _)
                                    | Primitive::PopClip
                            )
                        })
                        .cloned()
                        .collect();
                    let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
                    let expanded = crate::slug_text::expand_slug_text(
                        &label_only,
                        Some(font_id),
                        None,
                        None,
                        HintingMode::None,
                        1.0,
                        text_system,
                        &mut cache,
                    );
                    if expanded.iter().any(
                        |p| matches!(p, Primitive::Text(t) if t.content == fx.fallback_content),
                    ) {
                        saw_fallback = true;
                    }

                    let triangles =
                        crate::tessellation::tessellate_primitives(&expanded, text_system, 1.0);
                    let x0 = highlight.origin.x;
                    let x1 = highlight.width_end();
                    let y0 = highlight.origin.y;
                    let y1 = highlight.height_end();
                    for t in &triangles {
                        for p in &t.points {
                            if t.color == style.selected_text_color {
                                saw_selected = true;
                                assert!(
                                    p.x >= x0 - EPSILON
                                        && p.x <= x1 + EPSILON
                                        && p.y >= y0 - EPSILON
                                        && p.y <= y1 + EPSILON,
                                    "{}: selecting {start}..{end}: a \
                                     selected-color pixel at ({}, {}) must \
                                     sit inside the real highlight \
                                     [{x0}, {x1}] x [{y0}, {y1}]",
                                    fx.name,
                                    p.x,
                                    p.y
                                );
                            } else if t.color == style.text_color {
                                assert!(
                                    p.x <= x0 + EPSILON
                                        || p.x >= x1 - EPSILON
                                        || p.y <= y0 + EPSILON
                                        || p.y >= y1 - EPSILON,
                                    "{}: selecting {start}..{end}: a \
                                     plain-color pixel at ({}, {}) must \
                                     sit outside the real highlight \
                                     [{x0}, {x1}] x [{y0}, {y1}]",
                                    fx.name,
                                    p.x,
                                    p.y
                                );
                            }
                        }
                    }
                }
            }
            assert!(
                saw_fallback,
                "{}: fixture must actually exercise the bitmap-fallback path",
                fx.name
            );
            assert!(
                saw_selected,
                "{}: fixture must actually exercise at least one selected \
                 pixel across the sweep",
                fx.name
            );
        }
    }

    /// #504 fifth follow-up review's sweep: the per-pixel clip mechanism
    /// must stay correct for a field with no Slug font registered at all,
    /// where every glyph routes through `TextRenderClass::Bitmap`
    /// directly — swept at two device-pixel ratios, since
    /// `snap_to_physical_pixel` moves the exact pixel grid glyphs snap to.
    /// Sixth follow-up review: asserts the same exact-clip invariant as
    /// the Slug-lane sweep above, through the now clip-aware CPU
    /// tessellator rather than via the (now-removed) `Text::selection`
    /// field.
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
        const EPSILON: f32 = 0.01;

        for device_pixel_ratio in [1.0, 2.0] {
            let len = value.chars().count();
            let mut saw_selected_whole_value = false;
            for start in 0..len {
                for end in (start + 1)..=len {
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
                    // The real (un-snapped, un-oversized) highlight rect
                    // lives on the `Selected` pass's own
                    // `PushSelectionPass` primitive (#504 sixth follow-up
                    // review, fourth round).
                    let highlight = scene
                        .primitives
                        .iter()
                        .find_map(|p| match p {
                            Primitive::PushSelectionPass(
                                r,
                                crate::types::SelectionPass::Selected,
                            ) => Some(*r),
                            _ => None,
                        })
                        .expect("a selection must produce a highlight quad");
                    let label_only: Vec<Primitive> = scene
                        .primitives
                        .iter()
                        .filter(|p| {
                            matches!(
                                p,
                                Primitive::Text(_)
                                    | Primitive::PushClip(_)
                                    | Primitive::PushSelectionPass(_, _)
                                    | Primitive::PopClip
                            )
                        })
                        .cloned()
                        .collect();
                    let triangles = crate::tessellation::tessellate_primitives(
                        &label_only,
                        &text_system,
                        device_pixel_ratio,
                    );
                    let x0 = highlight.origin.x;
                    let x1 = highlight.width_end();
                    let y0 = highlight.origin.y;
                    let y1 = highlight.height_end();
                    let mut saw_selected = false;
                    for t in &triangles {
                        for p in &t.points {
                            if t.color == style.selected_text_color {
                                saw_selected = true;
                                assert!(
                                    p.x >= x0 - EPSILON
                                        && p.x <= x1 + EPSILON
                                        && p.y >= y0 - EPSILON
                                        && p.y <= y1 + EPSILON,
                                    "dpr {device_pixel_ratio}, selecting \
                                     {start}..{end}: a selected-color pixel \
                                     at ({}, {}) must sit inside the real \
                                     highlight [{x0}, {x1}] x [{y0}, {y1}]",
                                    p.x,
                                    p.y
                                );
                            } else if t.color == style.text_color {
                                assert!(
                                    p.x <= x0 + EPSILON
                                        || p.x >= x1 - EPSILON
                                        || p.y <= y0 + EPSILON
                                        || p.y >= y1 - EPSILON,
                                    "dpr {device_pixel_ratio}, selecting \
                                     {start}..{end}: a plain-color pixel at \
                                     ({}, {}) must sit outside the real \
                                     highlight [{x0}, {x1}] x [{y0}, {y1}]",
                                    p.x,
                                    p.y
                                );
                            }
                        }
                    }
                    if start == 0 && end == len {
                        // Selecting the whole value does *not* imply zero
                        // plain pixels (#504 sixth follow-up review,
                        // advisor-caught): the first glyph's own leading
                        // sidebearing/AA halo can still draw a sliver of
                        // ink left of `highlight.x0` (== `text_rect
                        // .origin.x` when char 0 is selected) even though
                        // the *character* is fully selected — that sliver
                        // correctly paints plain under the purely-
                        // geometric recolor rule the per-pixel checks above
                        // already enforce (inside the highlight →
                        // selected, outside → plain). This only confirms
                        // selecting everything still recolors something.
                        saw_selected_whole_value = saw_selected;
                    }
                }
            }
            assert!(
                saw_selected_whole_value,
                "dpr {device_pixel_ratio}: selecting the whole value must \
                 recolor at least one pixel"
            );
        }
    }

    /// #504 sixth follow-up review, advisor-caught: an earlier version of
    /// this fix bounded the "plain" passes to `text_rect`'s own edges, so
    /// a selection starting at the very first character (`highlight.x0 ==
    /// text_rect.origin.x`) left that glyph's own leading-edge halo
    /// (`push_text_cell` expands every cell by `size * 0.2` on every
    /// side, so the first glyph's own ink starts slightly left of its
    /// advance-cell origin) completely unpainted — neither the (skipped,
    /// zero-width) left-plain pass nor the highlight-clipped selected
    /// pass claimed it. Selecting text must never make previously-visible
    /// ink disappear: the leftmost ink x the unselected render shows must
    /// still be there, at the same x, once the whole value is selected.
    #[test]
    fn text_field_editable_selecting_from_the_first_character_does_not_drop_its_leading_halo() {
        let rect = editable_rect();
        let value = "mikui";

        let min_x = |triangles: &[crate::types::GuiTriangle]| -> f32 {
            triangles
                .iter()
                .flat_map(|t| t.points.iter().map(|p| p.x))
                .fold(f32::INFINITY, f32::min)
        };

        let (unselected, _) = render_label(value, rect, None);
        let (select_all, highlight_rect) =
            render_label(value, rect, Some((0, value.chars().count())));
        let highlight_rect = highlight_rect.expect("a selection must produce a highlight quad");
        assert_eq!(
            highlight_rect.origin.x,
            rect.inset(WgpuTheme::default().input(true).padding)
                .origin
                .x,
            "this repro depends on the selection starting exactly at \
             text_rect's own left edge, where the old design had no \
             'before the highlight' region left to paint the halo into"
        );

        assert!(!unselected.is_empty(), "the field must paint some ink");
        assert!(!select_all.is_empty(), "the field must paint some ink");

        let unselected_min_x = min_x(&unselected);
        let select_all_min_x = min_x(&select_all);
        assert!(
            (unselected_min_x - select_all_min_x).abs() <= 0.01,
            "selecting the whole value moved the leftmost painted ink from \
             x={unselected_min_x} to x={select_all_min_x} — some of the \
             first glyph's own leading halo/sidebearing ink must have been \
             dropped by the partition's clip"
        );
    }

    /// #504 sixth follow-up review, advisor-caught (twice): a version of
    /// this fix part-way through the review gave the selected pass the
    /// same wide-open vertical extent as the left/right passes instead of
    /// clipping it to `highlight_rect`'s own height — that recolored the
    /// selection's entire *column*, not the highlight rectangle itself,
    /// so ink above/below the visible highlight band repainted
    /// `selected_text_color` outside the highlight quad users actually
    /// see. A field whose outer rect is far taller than the real glyph
    /// cell (this fixture's pre-review `editable_rect`, 200×20 against a
    /// `text_rect` the theme's own padding math shrinks to ~4px tall)
    /// makes the mismatch large and unambiguous: the glyph's own ink
    /// spans far more of the box's height than the highlight band does.
    /// Selecting the whole value must still (a) recolor some ink, (b)
    /// never recolor a pixel outside the highlight's own y-range, and (c)
    /// leave the ink's own bounding box unchanged from the unselected
    /// render — nothing lost, nothing wrongly recolored.
    #[test]
    fn text_field_editable_selected_color_never_escapes_the_highlights_own_y_range_even_in_a_short_box(
    ) {
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(200.0, 20.0));
        let value = "mikui";

        let (unselected, _) = render_label(value, rect, None);
        let (selected, highlight_rect) =
            render_label(value, rect, Some((0, value.chars().count())));
        let highlight_rect = highlight_rect.expect("a selection must produce a highlight quad");

        assert!(!unselected.is_empty(), "the field must paint some ink");
        assert!(!selected.is_empty(), "the field must paint some ink");

        let selected_text_color = WgpuTheme::default().input(true).selected_text_color;
        let y0 = highlight_rect.origin.y;
        let y1 = highlight_rect.height_end();
        const EPSILON: f32 = 0.01;
        // Not asserted: this fixture's `text_rect` is so short (the
        // theme's own vertical-padding math, solved for the real
        // `input_height` token, under-pads a box shorter than that) that
        // the real glyph ink may not geometrically overlap the highlight
        // band at all, legitimately leaving zero selected pixels — this
        // test's own value is the escape check below (which the earlier,
        // buggy "generous y for the selected pass too" design would have
        // failed regardless, by recoloring ink far outside this band) and
        // the bounding-box check after it (confirming nothing painted by
        // the old design's generous selected pass got lost once fixed).
        for t in &selected {
            if t.color != selected_text_color {
                continue;
            }
            for p in &t.points {
                assert!(
                    p.y >= y0 - EPSILON && p.y <= y1 + EPSILON,
                    "a selected-color pixel at y={} escaped the real \
                     highlight's own y-range [{y0}, {y1}] — the selected \
                     pass must be clipped to the highlight rectangle \
                     exactly, not just its x-range",
                    p.y
                );
            }
        }

        let bounds = |triangles: &[crate::types::GuiTriangle]| -> (f32, f32, f32, f32) {
            triangles.iter().flat_map(|t| t.points.iter()).fold(
                (
                    f32::INFINITY,
                    f32::NEG_INFINITY,
                    f32::INFINITY,
                    f32::NEG_INFINITY,
                ),
                |(min_x, max_x, min_y, max_y), p| {
                    (
                        min_x.min(p.x),
                        max_x.max(p.x),
                        min_y.min(p.y),
                        max_y.max(p.y),
                    )
                },
            )
        };
        let unselected_bounds = bounds(&unselected);
        let selected_bounds = bounds(&selected);
        assert!(
            (unselected_bounds.0 - selected_bounds.0).abs() <= EPSILON
                && (unselected_bounds.1 - selected_bounds.1).abs() <= EPSILON
                && (unselected_bounds.2 - selected_bounds.2).abs() <= EPSILON
                && (unselected_bounds.3 - selected_bounds.3).abs() <= EPSILON,
            "the painted ink's own bounding box moved after selecting the \
             whole value — unselected={unselected_bounds:?}, \
             selected={selected_bounds:?} — selection must only recolor \
             ink, never move or crop it"
        );
    }
}
