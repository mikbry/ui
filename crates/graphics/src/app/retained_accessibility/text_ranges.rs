//! The text ranges of a platform's text interface, over the shown text of an
//! editor. Offsets are bytes on grapheme cluster boundaries; a range is empty
//! at a caret.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Unit {
    Character,
    /// With the blanks after it.
    Word,
    /// Wrapped lines are not known here, so this is a paragraph.
    Line,
    /// Its `\n` belongs to it, and an empty last line is one.
    Paragraph,
    /// Pages are not known either: the document.
    Page,
    Document,
}

/// One end of a range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum End {
    Start,
    End,
}

#[derive(Clone, Copy)]
pub(in crate::app) struct Document<'a>(pub(in crate::app) &'a str);

impl<'a> Document<'a> {
    /// Where the units start. An empty text has one empty unit.
    pub(in crate::app) fn starts(self, unit: Unit) -> Vec<usize> {
        let text = self.0;
        let mut starts: Vec<_> = match unit {
            Unit::Character => text.grapheme_indices(true).map(|(at, _)| at).collect(),
            Unit::Word => {
                let mut starts = Vec::new();
                let mut line_start = true;
                for (at, part) in text.split_word_bound_indices() {
                    let blank = part.chars().all(|c| c.is_whitespace() && !is_break(c));
                    // Blanks that start a line have no word to go with.
                    if !blank || line_start {
                        starts.push(at);
                    }
                    line_start = part.ends_with(is_break);
                }
                starts
            }
            Unit::Line | Unit::Paragraph => std::iter::once(0)
                .chain(text.match_indices('\n').map(|(at, _)| at + 1))
                .collect(),
            Unit::Page | Unit::Document => vec![0],
        };
        if starts.is_empty() {
            starts.push(0);
        }
        starts
    }

    /// Where an end of a range can be moved to.
    fn boundaries(self, unit: Unit) -> Vec<usize> {
        let mut boundaries = self.starts(unit);
        if boundaries.last() != Some(&self.0.len()) {
            boundaries.push(self.0.len());
        }
        boundaries
    }

    /// A range kept over a change of the text: its ends on character
    /// boundaries of this one, and not crossed.
    pub(in crate::app) fn clamp(self, range: Range<usize>) -> Range<usize> {
        let start = self.floor(range.start);
        start..self.floor(range.end).max(start)
    }

    /// `range` with one end at `at`. The other goes with it rather than be
    /// crossed.
    pub(in crate::app) fn with_end(range: Range<usize>, end: End, at: usize) -> Range<usize> {
        match end {
            End::Start => at..range.end.max(at),
            End::End => range.start.min(at)..at,
        }
    }

    /// The text of `range`, of at most `max` UTF-16 units, with no character
    /// cut.
    pub(in crate::app) fn slice(self, range: Range<usize>, max: Option<usize>) -> &'a str {
        let text = &self.0[self.clamp(range)];
        match max {
            Some(max) => &text[..Document(text).byte_of_utf16(max)],
            None => text,
        }
    }

    /// The last character boundary at or before `at`.
    pub(in crate::app) fn floor(self, at: usize) -> usize {
        let graphemes = self.0.grapheme_indices(true).map(|(start, _)| start);
        graphemes
            .chain([self.0.len()])
            .take_while(|&boundary| boundary <= at)
            .last()
            .unwrap_or(0)
    }

    /// The unit that holds `at`. At the end of the document there is no
    /// character, and otherwise the last unit.
    fn unit_at(self, at: usize, unit: Unit) -> Range<usize> {
        let len = self.0.len();
        if unit == Unit::Character && at >= len {
            return len..len;
        }
        let starts = self.starts(unit);
        let index = starts.partition_point(|&start| start <= at);
        let start = starts[index.saturating_sub(1)];
        start..starts.get(index).copied().unwrap_or(len)
    }

    /// The unit that the start of `range` is in.
    pub(in crate::app) fn expand(self, range: Range<usize>, unit: Unit) -> Range<usize> {
        self.unit_at(self.floor(range.start), unit)
    }

    /// `at`, moved by `count` boundaries, and how many it went. A client may
    /// ask for any count, so none is walked one by one.
    fn step(self, at: usize, unit: Unit, count: i32) -> (usize, i32) {
        let boundaries = self.boundaries(unit);
        let forward = count > 0;
        // Those on the way, from the nearest on.
        let split = boundaries.partition_point(|&b| b < at || forward && b == at);
        let room = if forward {
            boundaries.len() - split
        } else {
            split
        };
        let moved = room.min(count.unsigned_abs() as usize);
        if moved == 0 {
            return (at, 0);
        }
        let to = if forward {
            split + moved - 1
        } else {
            split - moved
        };
        // No more than `count`, so it fits.
        let moved = i64::from(count.signum()) * moved as i64;
        (boundaries[to], moved as i32)
    }

    /// Move a range by units. An empty one stays empty; another becomes the one
    /// unit that is `count` units from that of its start.
    pub(in crate::app) fn move_range(
        self,
        range: Range<usize>,
        unit: Unit,
        count: i32,
    ) -> (Range<usize>, i32) {
        if count == 0 {
            return (range, 0);
        }
        if range.is_empty() {
            let (at, moved) = self.step(self.floor(range.start), unit, count);
            return (at..at, moved);
        }
        let starts = self.starts(unit);
        let start = self.expand(range, unit).start;
        let index = starts.partition_point(|&at| at <= start).saturating_sub(1);
        let to = index
            .saturating_add_signed(count as isize)
            .min(starts.len() - 1);
        // Both are places in one text.
        let moved = (to as isize - index as isize) as i32;
        (self.unit_at(starts[to], unit), moved)
    }

    /// Move one end by units. The other goes with it rather than be crossed.
    pub(in crate::app) fn move_end(
        self,
        range: Range<usize>,
        end: End,
        unit: Unit,
        count: i32,
    ) -> (Range<usize>, i32) {
        let from = match end {
            End::Start => range.start,
            End::End => range.end,
        };
        let (at, moved) = self.step(self.floor(from), unit, count);
        (Self::with_end(range, end, at), moved)
    }

    /// The first place in `within` that reads `needle`, or the last one.
    pub(in crate::app) fn find(
        self,
        within: Range<usize>,
        needle: &str,
        backward: bool,
        ignore_case: bool,
    ) -> Option<Range<usize>> {
        let fold = |text: &str| -> String {
            if ignore_case {
                text.chars().flat_map(char::to_lowercase).collect()
            } else {
                text.to_owned()
            }
        };
        let needle = fold(needle);
        if needle.is_empty() {
            return None;
        }
        let within = self.floor(within.start)..self.floor(within.end);
        let text = self.0.get(within.clone())?;
        // Characters are compared whole, and folding can change their length,
        // so the text is folded once and each boundary of it is kept as
        // (folded, original).
        let mut folded = String::new();
        let mut boundaries = Vec::new();
        for (at, part) in text.grapheme_indices(true) {
            boundaries.push((folded.len(), at));
            folded.push_str(&fold(part));
        }
        boundaries.push((folded.len(), text.len()));
        let original = |at| {
            let found = boundaries.binary_search_by_key(&at, |&(folded, _)| folded);
            found.ok().map(|index| within.start + boundaries[index].1)
        };
        let mut matches = occurrences(folded.as_bytes(), needle.as_bytes())
            .filter_map(|at| Some(original(at)?..original(at + needle.len())?));
        if backward {
            matches.last()
        } else {
            matches.next()
        }
    }

    /// The UTF-16 code units before `at`.
    pub(in crate::app) fn utf16_of(self, at: usize) -> usize {
        self.0[..self.floor(at)].encode_utf16().count()
    }

    /// The character boundary at or before `units` of UTF-16.
    pub(in crate::app) fn byte_of_utf16(self, units: usize) -> usize {
        let mut counted = 0;
        let mut chars = self.0.char_indices();
        let byte = chars.find_map(|(at, c)| {
            counted += c.len_utf16();
            (counted > units).then_some(at)
        });
        self.floor(byte.unwrap_or(self.0.len()))
    }
}

/// Where `needle`, which is not empty, starts in `text`, overlapping places
/// too, in one pass over both (Knuth, Morris and Pratt). `str::find` would
/// start again after each place that splits a cluster.
fn occurrences<'a>(text: &'a [u8], needle: &'a [u8]) -> impl Iterator<Item = usize> + 'a {
    // For each prefix of the needle, the longest that also ends it.
    let mut borders = vec![0; needle.len()];
    let next = |borders: &[usize], mut matched: usize, byte| {
        while matched > 0 && (matched == needle.len() || needle[matched] != byte) {
            matched = borders[matched - 1];
        }
        matched + usize::from(needle[matched] == byte)
    };
    let mut matched = 0;
    for at in 1..needle.len() {
        matched = next(&borders, matched, needle[at]);
        borders[at] = matched;
    }
    let mut matched = 0;
    text.iter().enumerate().filter_map(move |(at, &byte)| {
        matched = next(&borders, matched, byte);
        (matched == needle.len()).then(|| at + 1 - needle.len())
    })
}

/// Whether a point is before the frame of an editor, in reading order. The
/// place of a character is not known here.
pub(in crate::app) fn before_frame(x: f64, y: f64, [x0, y0, _, y1]: [f64; 4]) -> bool {
    y < y0 || y < y1 && x < x0
}

fn is_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

#[cfg(test)]
mod tests;
