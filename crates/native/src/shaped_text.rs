//! What the backends of [`crate::system_text`] that shape text themselves, on
//! Windows and Linux, do without calling the system. Built for tests on every
//! system.

use std::ops::Range;

use crate::system_text::ShapedGlyph;

/// Characters that draw nothing by themselves (Unicode
/// `Default_Ignorable_Code_Point`).
pub(crate) fn is_ignorable(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
        | '\u{ffa0}' | '\u{fff0}'..='\u{fff8}' | '\u{1bca0}'..='\u{1bca3}'
        | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// Characters that have an emoji form, or that emoji are made of.
fn is_emoji_base(c: char) -> bool {
    matches!(c,
        '#' | '*' | '0'..='9' | '\u{a9}' | '\u{ae}' | '\u{203c}' | '\u{2049}'
        | '\u{2122}'..='\u{2bff}' | '\u{3030}' | '\u{303d}' | '\u{3297}' | '\u{3299}'
        | '\u{1f000}'..='\u{1faff}')
}

/// The byte ranges of the emoji sequences of more than one character: flags,
/// keycaps, skin tones, the emoji form and what U+200D joins. Each is set in
/// one font. U+200D between letters joins nothing here.
pub(crate) fn emoji_sequences(text: &str) -> Vec<Range<usize>> {
    let flag = |c: char| ('\u{1f1e6}'..='\u{1f1ff}').contains(&c);
    let modifier = |c: char| {
        matches!(c,
            '\u{fe0f}' | '\u{20e3}' | '\u{1f3fb}'..='\u{1f3ff}' | '\u{e0020}'..='\u{e007f}')
    };
    let mut found = Vec::new();
    let mut characters = text.char_indices().peekable();
    while let Some((start, first)) = characters.next() {
        if !is_emoji_base(first) {
            continue;
        }
        let mut end = start + first.len_utf8();
        let mut count = 1;
        if flag(first) {
            if let Some((at, second)) = characters.next_if(|&(_, c)| flag(c)) {
                (end, count) = (at + second.len_utf8(), 2);
            }
        }
        loop {
            if let Some((at, c)) = characters.next_if(|&(_, c)| modifier(c)) {
                (end, count) = (at + c.len_utf8(), count + 1);
                continue;
            }
            // A joiner and the emoji after it.
            let mut ahead = characters.clone();
            match (ahead.next(), ahead.next()) {
                (Some((_, '\u{200d}')), Some((at, c))) if is_emoji_base(c) => {
                    (end, count) = (at + c.len_utf8(), count + 2);
                    characters = ahead;
                }
                _ => break,
            }
        }
        if count > 1 {
            found.push(start..end);
        }
    }
    found
}

/// Glyphs cut where `color` changes, keeping their order.
pub(crate) fn split_by_color(
    glyphs: Vec<ShapedGlyph>,
    mut color: impl FnMut(u32) -> bool,
) -> Vec<(bool, Vec<ShapedGlyph>)> {
    let mut runs: Vec<(bool, Vec<ShapedGlyph>)> = Vec::new();
    for glyph in glyphs {
        let colored = color(glyph.glyph_id);
        match runs.last_mut() {
            Some((last, run)) if *last == colored => run.push(glyph),
            _ => runs.push((colored, vec![glyph])),
        }
    }
    runs
}

/// Byte offsets where a line may start: after white space, and where the
/// system's flag (one for each unit) is set on a character of a script written
/// without spaces.
pub(crate) fn breaks(text: &str, soft: &[bool]) -> Vec<usize> {
    let mut breaks = Vec::new();
    let mut unit = 0;
    let mut space = false;
    for (byte, c) in text.char_indices() {
        let spaceless =
            matches!(c, '\u{e00}'..='\u{eff}' | '\u{1000}'..='\u{109f}' | '\u{1780}'..='\u{17ff}');
        let flagged = spaceless && soft.get(unit) == Some(&true);
        if byte > 0 && !c.is_whitespace() && (space || flagged) {
            breaks.push(byte);
        }
        space = c.is_whitespace();
        unit += c.len_utf16();
    }
    breaks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_sequences_are_found_and_letters_are_left() {
        for text in ["👨‍👩‍👧‍👦", "👍🏽", "🇯🇵", "1️⃣", "❤️", "🏴󠁧󠁢󠁥󠁮󠁧󠁿"]
        {
            assert_eq!(
                emoji_sequences(text),
                std::slice::from_ref(&(0..text.len())),
                "{text}"
            );
        }
        for text in ["abc 123", "😀😀", "क्\u{200d}ष", "a\u{200d}b", "🇯", ""] {
            assert!(emoji_sequences(text).is_empty(), "{text}");
        }
        // Flags pair up from the left.
        assert_eq!(emoji_sequences("a🇯🇵🇫🇷"), [1..9, 9..17]);
    }

    #[test]
    fn a_run_that_mixes_colors_is_divided() {
        let glyph = |glyph_id| ShapedGlyph {
            glyph_id,
            byte: 0,
            advance: 1.0,
            x_offset: 0.0,
            y_offset: 0.0,
        };
        let runs = split_by_color([1, 2, 9, 3].map(glyph).to_vec(), |id| id == 9);
        let shape: Vec<_> = runs
            .iter()
            .map(|(color, run)| (*color, run.len()))
            .collect();
        assert_eq!(shape, [(false, 2), (true, 1), (false, 1)]);
    }

    #[test]
    fn lines_break_after_spaces_and_where_the_system_says_in_thai() {
        let text = "กข ab cd";
        // The system also flags the second Thai letter and the Latin "b".
        let soft = [false, true, false, false, true];
        assert_eq!(breaks(text, &soft), [3, 7, 10]);
        assert_eq!(breaks("", &[]), [0usize; 0]);
    }
}
