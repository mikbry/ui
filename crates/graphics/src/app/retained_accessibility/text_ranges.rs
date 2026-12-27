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

impl Document<'_> {
    /// Where the units start. An empty text has one empty unit.
    fn starts(self, unit: Unit) -> Vec<usize> {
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
        let range = match end {
            End::Start => at..range.end.max(at),
            End::End => range.start.min(at)..at,
        };
        (range, moved)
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
        // so the match is counted in characters of the text.
        let parts: Vec<_> = text.grapheme_indices(true).collect();
        let at = |first: usize| {
            let mut read = String::new();
            for &(at, part) in &parts[first..] {
                read.push_str(&fold(part));
                if !needle.starts_with(&read) {
                    break;
                }
                if read.len() == needle.len() {
                    let start = within.start + parts[first].0;
                    return Some(start..within.start + at + part.len());
                }
            }
            None
        };
        let mut firsts = 0..parts.len();
        if backward {
            firsts.rev().find_map(at)
        } else {
            firsts.find_map(at)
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

fn is_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

#[cfg(test)]
mod tests;
