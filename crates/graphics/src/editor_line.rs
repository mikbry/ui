//! Where the caret, a click and a highlight are on one unwrapped line of an
//! editor. A caret never stands inside a grapheme cluster.

use mikui_text::bidi::BaseDirection;
use mikui_text::{FontId, LayoutRun, LayoutSpec, TextSystem};
use unicode_segmentation::UnicodeSegmentation;

use crate::components::{byte_index_for_char, line_spec, nearest_caret_column};
use crate::text_selection::{source_clusters, TextLines};
use crate::types::{Point, TextStyle};

/// One line of an editor, measured once. Positions are from the line's own
/// start and offsets are byte offsets into its text.
///
/// Public for the browser canvas, which draws its own editor.
pub struct EditorLine<'a> {
    text: &'a str,
    /// Bytes of leading whitespace, which paint drops.
    lead: usize,
    /// x before each character, and after the last.
    offsets: Vec<f32>,
    /// Of text laid out in clusters: several characters can share glyphs, and
    /// glyphs can stand in another order than the text.
    clusters: Option<TextLines>,
    /// The line starts at its right end: its given base direction.
    right_to_left: bool,
}

impl<'a> EditorLine<'a> {
    /// Measured **unwrapped**, so it matches what is painted only while the
    /// text fits its box.
    ///
    /// Leading whitespace is left out of the layout and put at `0.0`: paint
    /// lays the text out with a width, which drops it, while this unbounded
    /// layout may keep it.
    pub fn measure(
        text_system: &dyn TextSystem,
        text: &'a str,
        font_id: FontId,
        text_style: &TextStyle,
    ) -> Self {
        let mut line = Self {
            text,
            lead: 0,
            offsets: vec![0.0; text.chars().count() + 1],
            clusters: None,
            right_to_left: text_style.base_direction == BaseDirection::Rtl,
        };
        if text.is_empty() {
            return line;
        }
        let spec = line_spec(font_id, text_style);
        let rest = text.trim_start();
        if rest.is_empty() {
            // Measured left to right, which the sentinel needs, then mirrored.
            let written = LayoutSpec {
                base_direction: BaseDirection::Auto,
                ..spec
            };
            whitespace_offsets(text_system, text, &written, &mut line.offsets);
            if line.right_to_left {
                let width = line.offsets[text.chars().count()];
                line.offsets.iter_mut().for_each(|x| *x = width - *x);
            }
            return line;
        }
        line.lead = text.len() - rest.len();
        let lead_chars = text[..line.lead].chars().count();
        let (runs, clusters) = text_system.layout_with_clusters(rest, &spec, None);
        match clusters {
            Some(clusters) => {
                let given = match spec.base_direction {
                    BaseDirection::Auto => None,
                    BaseDirection::Ltr => Some(0),
                    BaseDirection::Rtl => Some(1),
                };
                let lines = TextLines::for_editing(
                    rest,
                    &runs,
                    spec.line_height_px,
                    &source_clusters(&clusters),
                    given,
                );
                line.offsets[lead_chars..].copy_from_slice(&lines.offsets(rest));
                // Leading whitespace takes no room at the start of the line.
                if line.right_to_left {
                    line.offsets[..lead_chars].fill(lines.width());
                }
                line.clusters = Some(lines);
            }
            None => {
                glyph_extents(&runs, &mut line.offsets[lead_chars..]);
                snap_to_graphemes(rest, &mut line.offsets[lead_chars..]);
            }
        }
        line
    }

    /// Whether the text was laid out in clusters.
    pub fn in_clusters(&self) -> bool {
        self.clusters.is_some()
    }

    /// Where the caret is for the byte offset `at`. On a line that is right to
    /// left, offset 0 is at [`Self::width`].
    pub fn x(&self, at: usize) -> f32 {
        self.offsets[self.text[..at].chars().count()]
    }

    /// The right edge of the line.
    pub fn width(&self) -> f32 {
        match &self.clusters {
            Some(lines) => lines.width(),
            None if self.right_to_left => self.offsets[0],
            None => self.offsets.last().copied().unwrap_or(0.0),
        }
    }

    /// The caret offset nearest to `x`.
    pub fn caret_at(&self, x: f32) -> usize {
        match &self.clusters {
            Some(lines) => match lines.offset_at(Point::new(x, 0.0)) {
                // Leading whitespace takes no room: its start is there too.
                0 if self.lead > 0 => 0,
                at => self.lead + at,
            },
            None => byte_index_for_char(self.text, nearest_caret_column(&self.offsets, x)),
        }
    }

    /// The start of the character under `x`, the first or the last one beside
    /// the line: what a double click picks.
    pub(crate) fn character_at(&self, x: f32) -> usize {
        let at = match &self.clusters {
            Some(lines) => self.lead + lines.offset_under(Point::new(x, 0.0)),
            None => {
                let count = self.offsets.len() - 1;
                let index = (0..count).find(|&i| match self.right_to_left {
                    true => x > self.offsets[i + 1],
                    false => x < self.offsets[i + 1],
                });
                byte_index_for_char(self.text, index.unwrap_or(count.saturating_sub(1)))
            }
        };
        self.text
            .grapheme_indices(true)
            .map(|(start, _)| start)
            .take_while(|&start| start <= at && start < self.text.len())
            .last()
            .unwrap_or(0)
    }

    /// The left and right of each place where `start..end` shows. Text in
    /// clusters can show in several; else it is one, between the two carets.
    pub fn spans(&self, start: usize, end: usize) -> Vec<(f32, f32)> {
        if let Some(lines) = self.clusters.as_ref().filter(|_| start < end) {
            let spans: Vec<_> = lines
                .highlight(start.saturating_sub(self.lead)..end.saturating_sub(self.lead))
                .iter()
                .map(|area| (area.origin.x, area.width_end()))
                .collect();
            if !spans.is_empty() {
                return spans;
            }
        }
        let (from, to) = (self.x(start), self.x(end));
        if self.right_to_left {
            return vec![(from.min(to), from.max(to))];
        }
        vec![(from, to)]
    }
}

/// x before each character of `text`, and after the last. See
/// [`EditorLine::measure`].
#[cfg(test)]
pub(crate) fn glyph_offsets(
    text_system: &dyn TextSystem,
    text: &str,
    font_id: FontId,
    text_style: &TextStyle,
) -> Vec<f32> {
    EditorLine::measure(text_system, text, font_id, text_style).offsets
}

/// Offsets of a layout with one glyph for one character, left to right: a
/// [`mikui_text::LayoutGlyph::cluster`] counts the characters of the source.
fn glyph_extents(runs: &[LayoutRun], offsets: &mut [f32]) {
    let char_count = offsets.len() - 1;
    for run in runs {
        for glyph in &run.glyphs {
            let cluster = glyph.cluster as usize;
            // A synthesized glyph stands for no character.
            if cluster >= char_count {
                continue;
            }
            let start = run.origin_x_px + glyph.x_px;
            let end = start + glyph.x_advance_px;
            offsets[cluster] = start;
            offsets[cluster + 1] = offsets[cluster + 1].max(end);
        }
    }
}

/// Put every offset inside a grapheme at its start, so that no click resolves
/// there.
fn snap_to_graphemes(text: &str, offsets: &mut [f32]) {
    let mut index = 0;
    for grapheme in text.graphemes(true) {
        let count = grapheme.chars().count();
        for inside in index + 1..index + count {
            offsets[inside] = offsets[index];
        }
        index += count;
    }
}

/// Text that is entirely whitespace paints nothing, but its offsets still have
/// to differ, or every click would resolve to the start and Home, End and the
/// arrow keys would act from there (#446 follow-up).
///
/// Laying `text` out alone would trim it to nothing, and `prepare` shapes no
/// glyph in every provider. So a sentinel is put before it, which keeps the
/// wrapper from trimming, and its advance is taken off again.
fn whitespace_offsets(
    text_system: &dyn TextSystem,
    text: &str,
    spec: &LayoutSpec,
    offsets: &mut [f32],
) {
    let padded = format!("x{text}");
    let mut padded_offsets = vec![0.0_f32; offsets.len() + 1];
    glyph_extents(
        &text_system.layout(&padded, spec, None),
        &mut padded_offsets,
    );
    // Where the sentinel ends and `text` begins.
    let shift = padded_offsets[1];
    for (index, offset) in offsets.iter_mut().enumerate() {
        *offset = padded_offsets[index + 1] - shift;
    }
}
