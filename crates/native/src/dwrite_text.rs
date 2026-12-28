//! What the Windows backend of [`crate::system_text`] does without calling the
//! system. Built for tests on every system.

use std::ops::Range;

use crate::system_text::{Picture, ShapedGlyph};

/// The most UTF-16 units shaped at once: glyph indices are 16 bits.
const LONGEST_PIECE: usize = 8192;
/// The widest or highest picture, in pixels.
const MAX_PICTURE_SIDE: i64 = 4096;

/// A text in UTF-16, which is what Windows counts in.
pub(crate) struct Utf16 {
    pub(crate) units: Vec<u16>,
    /// The byte where each unit's character starts, then the text's length.
    bytes: Vec<u32>,
}

impl Utf16 {
    pub(crate) fn new(text: &str) -> Self {
        let mut units = Vec::with_capacity(text.len());
        let mut bytes = Vec::with_capacity(text.len() + 1);
        for (byte, character) in text.char_indices() {
            for &unit in character.encode_utf16(&mut [0; 2]).iter() {
                units.push(unit);
                bytes.push(byte as u32);
            }
        }
        bytes.push(text.len() as u32);
        Self { units, bytes }
    }

    pub(crate) fn byte(&self, unit: usize) -> u32 {
        self.bytes[unit.min(self.units.len())]
    }

    /// The first unit at or after `byte`.
    pub(crate) fn unit(&self, byte: usize) -> usize {
        self.bytes[..self.units.len()].partition_point(|&at| (at as usize) < byte)
    }
}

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

/// The units cut at the ends of the emoji sequences; `true` for a sequence.
pub(crate) fn segments(text: &str, utf16: &Utf16) -> Vec<(Range<usize>, bool)> {
    let mut segments = Vec::new();
    let mut at = 0;
    for sequence in emoji_sequences(text) {
        let range = utf16.unit(sequence.start)..utf16.unit(sequence.end);
        if at < range.start {
            segments.push((at..range.start, false));
        }
        at = range.end;
        segments.push((range, true));
    }
    if at < utf16.units.len() {
        segments.push((at..utf16.units.len(), false));
    }
    segments
}

/// `range` in pieces short enough to shape, none ending inside a character.
pub(crate) fn pieces(units: &[u16], range: Range<usize>) -> Vec<Range<usize>> {
    let mut pieces = Vec::new();
    let mut start = range.start;
    while start < range.end {
        let mut end = range.end.min(start + LONGEST_PIECE);
        if end < range.end && (0xdc00..0xe000).contains(&units[end]) {
            end -= 1;
        }
        pieces.push(start..end);
        start = end;
    }
    pieces
}

/// The first text unit of each glyph's cluster. `clusters` gives for each unit
/// the first glyph of its cluster, both in reading order.
fn glyph_units(clusters: &[u16], glyphs: usize) -> Vec<usize> {
    let mut starts = vec![None; glyphs];
    for (unit, &glyph) in clusters.iter().enumerate() {
        if let Some(start) = starts.get_mut(usize::from(glyph)) {
            start.get_or_insert(unit);
        }
    }
    let mut current = 0;
    starts
        .into_iter()
        .map(|start| {
            current = start.unwrap_or(current);
            current
        })
        .collect()
}

/// What the system says of one glyph, in thousandths of an em.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Placed {
    pub(crate) glyph: u16,
    pub(crate) advance: f32,
    /// Along the reading direction.
    pub(crate) along: f32,
    /// Up.
    pub(crate) up: f32,
}

/// The glyphs of a piece that starts at unit `start` of `text`, in visual
/// order; `placed` and `clusters` are in reading order. The bytes of the
/// characters without a glyph are added to `uncovered`.
pub(crate) fn assemble(
    text: &str,
    utf16: &Utf16,
    start: usize,
    clusters: &[u16],
    placed: &[Placed],
    rtl: bool,
    uncovered: &mut Vec<u32>,
) -> Vec<ShapedGlyph> {
    let units = glyph_units(clusters, placed.len());
    let mut glyphs = Vec::with_capacity(placed.len());
    for (placed_glyph, &unit) in placed.iter().zip(&units) {
        let byte = utf16.byte(start + unit);
        if placed_glyph.glyph == 0 {
            // Every glyph names the cluster's first character, so a joiner or
            // selector without a glyph is known by its cluster having one.
            let end = units.iter().copied().find(|&next| next > unit);
            let end = utf16.byte(start + end.unwrap_or(clusters.len()));
            let cluster = text.get(byte as usize..end as usize).unwrap_or_default();
            let drawn = units
                .iter()
                .zip(placed)
                .any(|(&other, glyph)| other == unit && glyph.glyph != 0);
            let nothing_lost = drawn && cluster.chars().any(is_ignorable);
            if !nothing_lost && cluster.chars().next().is_some_and(|c| !is_ignorable(c)) {
                uncovered.push(byte);
            }
            continue;
        }
        glyphs.push(ShapedGlyph {
            glyph_id: u32::from(placed_glyph.glyph),
            byte,
            advance: placed_glyph.advance / 1000.0,
            x_offset: if rtl {
                -placed_glyph.along
            } else {
                placed_glyph.along
            } / 1000.0,
            y_offset: placed_glyph.up / 1000.0,
        });
    }
    if rtl {
        glyphs.reverse();
    }
    glyphs
}

/// Every character of the units `range`, which no font has.
pub(crate) fn lacking(text: &str, utf16: &Utf16, range: Range<usize>, uncovered: &mut Vec<u32>) {
    let bytes = utf16.byte(range.start) as usize..utf16.byte(range.end) as usize;
    if let Some(part) = text.get(bytes.clone()) {
        uncovered.extend(
            part.char_indices()
                .filter(|&(_, c)| !is_ignorable(c))
                .map(|(at, _)| (bytes.start + at) as u32),
        );
    }
}

/// Glyphs cut where `color` changes, keeping their order.
pub(crate) fn split_by_color(
    glyphs: Vec<ShapedGlyph>,
    color: impl Fn(u32) -> bool,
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

/// One colour of a glyph: how much of each pixel it covers.
pub(crate) struct Layer {
    /// In pixels from the pen on the baseline, y down.
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) width: u32,
    /// Rows from the top, `width` bytes each.
    pub(crate) coverage: Vec<u8>,
    /// sRGB with straight alpha, 0 to 1.
    pub(crate) color: [f32; 4],
}

/// The layers painted in order, with one clear pixel around them, for a
/// picture of `size_px` pixels per em. `None` when nothing is covered.
pub(crate) fn compose(layers: &[Layer], size_px: f32) -> Option<Picture> {
    let boxes = layers.iter().filter_map(|layer| {
        let rows = layer.coverage.len().checked_div(layer.width as usize)?;
        (rows > 0).then(|| {
            let (left, top) = (i64::from(layer.left), i64::from(layer.top));
            (left, top, left + i64::from(layer.width), top + rows as i64)
        })
    });
    let (left, top, right, bottom) =
        boxes.reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))?;
    let (left, top) = (left - 1, top - 1);
    let (width, height) = (right + 1 - left, bottom + 1 - top);
    if width > MAX_PICTURE_SIDE || height > MAX_PICTURE_SIDE {
        return None;
    }
    let (width, height) = (width as usize, height as usize);
    // Premultiplied while painting.
    let mut pixels = vec![[0.0f32; 4]; width * height];
    for layer in layers.iter().filter(|layer| layer.width > 0) {
        let x = (i64::from(layer.left) - left) as usize;
        let y = (i64::from(layer.top) - top) as usize;
        for (row, line) in layer
            .coverage
            .chunks_exact(layer.width as usize)
            .enumerate()
        {
            for (column, &coverage) in line.iter().enumerate() {
                let alpha = f32::from(coverage) / 255.0 * layer.color[3].clamp(0.0, 1.0);
                let pixel = &mut pixels[(y + row) * width + x + column];
                for (channel, value) in pixel.iter_mut().enumerate() {
                    let source = if channel < 3 {
                        layer.color[channel].clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    *value = source * alpha + *value * (1.0 - alpha);
                }
            }
        }
    }
    let byte = |value: f32| (value * 255.0 + 0.5) as u8;
    let rgba = pixels
        .into_iter()
        .flat_map(|[r, g, b, a]| {
            if byte(a) == 0 {
                [0; 4]
            } else {
                [byte(r / a), byte(g / a), byte(b / a), byte(a)]
            }
        })
        .collect();
    Some(Picture {
        width: width as u32,
        height: height as u32,
        left: left as f32 / size_px,
        top: -top as f32 / size_px,
        em_width: width as f32 / size_px,
        em_height: height as f32 / size_px,
        rgba,
    })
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

/// The first of a list of strings, each ended by a zero.
pub(crate) fn first_string(list: &[u16]) -> Option<String> {
    let first = list.split(|&unit| unit == 0).next()?;
    (!first.is_empty()).then(|| String::from_utf16_lossy(first))
}

/// The name DirectWrite's fallback knows a Chinese script by.
pub(crate) fn locale(language: Option<&str>) -> &str {
    match language {
        Some("zh-Hans") => "zh-CN",
        Some("zh-Hant") => "zh-TW",
        Some(other) => other,
        None => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(glyph: u16, advance: f32, along: f32) -> Placed {
        Placed {
            glyph,
            advance,
            along,
            up: 0.0,
        }
    }

    #[test]
    fn units_and_bytes_of_a_text() {
        let utf16 = Utf16::new("a😀é");
        assert_eq!(utf16.units.len(), 4);
        let bytes: Vec<_> = (0..=4).map(|unit| utf16.byte(unit)).collect();
        assert_eq!(bytes, [0, 1, 1, 5, 7]);
        assert_eq!([0, 1, 5, 7].map(|byte| utf16.unit(byte)), [0, 1, 3, 4]);
    }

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
        let text = "a1️⃣b";
        assert_eq!(
            segments(text, &Utf16::new(text)),
            [(0..1, false), (1..4, true), (4..5, false)]
        );
    }

    #[test]
    fn long_texts_are_cut_between_characters() {
        let units = Utf16::new(&"😀".repeat(5000)).units;
        let all = pieces(&units, 1..units.len());
        assert_eq!(all[0].start, 1);
        assert_eq!(all.last().unwrap().end, units.len());
        assert!(all.windows(2).all(|pair| pair[0].end == pair[1].start));
        assert!(all.iter().all(|piece| piece.len() <= LONGEST_PIECE));
        assert!(all[1..].iter().all(|piece| piece.start % 2 == 0));
    }

    #[test]
    fn glyphs_name_the_first_unit_of_their_cluster() {
        // A ligature, then a character with two glyphs.
        assert_eq!(glyph_units(&[0, 0, 1, 3], 4), [0, 2, 2, 3]);
        assert_eq!(glyph_units(&[], 0), [0usize; 0]);
    }

    #[test]
    fn right_to_left_is_put_in_visual_order() {
        let text = "אבג";
        let utf16 = Utf16::new(text);
        let glyphs = [
            placed(5, 500.0, 0.0),
            // A mark, moved along the reading direction.
            placed(6, 0.0, 100.0),
            placed(7, 600.0, 0.0),
        ];
        let mut uncovered = Vec::new();
        for rtl in [false, true] {
            let out = assemble(text, &utf16, 0, &[0, 1, 2], &glyphs, rtl, &mut uncovered);
            let order: Vec<_> = out.iter().map(|g| (g.glyph_id, g.byte)).collect();
            let mark = out.iter().find(|g| g.glyph_id == 6).unwrap();
            if rtl {
                assert_eq!(order, [(7, 4), (6, 2), (5, 0)]);
                assert_eq!(mark.x_offset, -0.1);
            } else {
                assert_eq!(order, [(5, 0), (6, 2), (7, 4)]);
                assert_eq!(mark.x_offset, 0.1);
            }
        }
        assert!(uncovered.is_empty());
    }

    #[test]
    fn what_has_no_glyph_is_listed_unless_it_draws_nothing() {
        let text = "a\u{200d}\u{10fffd}";
        let utf16 = Utf16::new(text);
        let glyphs = [
            placed(3, 500.0, 0.0),
            placed(0, 0.0, 0.0),
            placed(0, 500.0, 0.0),
        ];
        let mut uncovered = Vec::new();
        let out = assemble(
            text,
            &utf16,
            0,
            &[0, 1, 2, 2],
            &glyphs,
            false,
            &mut uncovered,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(uncovered, [4]);
        uncovered.clear();
        lacking(text, &utf16, 0..utf16.units.len(), &mut uncovered);
        assert_eq!(uncovered, [0, 4]);
    }

    #[test]
    fn a_joiner_without_a_glyph_inside_a_cluster_loses_nothing() {
        let text = "a\u{200d}";
        let utf16 = Utf16::new(text);
        let mut uncovered = Vec::new();
        let glyphs = [placed(5, 500.0, 0.0), placed(0, 0.0, 0.0)];
        let out = assemble(text, &utf16, 0, &[0, 0], &glyphs, false, &mut uncovered);
        assert_eq!(out.len(), 1);
        assert!(uncovered.is_empty());
        // Without any glyph, the cluster is missing.
        let glyphs = [placed(0, 500.0, 0.0), placed(0, 0.0, 0.0)];
        assemble(text, &utf16, 0, &[0, 0], &glyphs, false, &mut uncovered);
        assert_eq!(uncovered, [0, 0]);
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
    fn layers_are_blended_in_order_with_straight_alpha_and_a_clear_edge() {
        let layer = |left, coverage: Vec<u8>, color| Layer {
            left,
            top: -2,
            width: 2,
            coverage,
            color,
        };
        let red = layer(0, vec![255, 128], [1.0, 0.0, 0.0, 1.0]);
        let blue = layer(1, vec![128, 255], [0.0, 0.0, 1.0, 1.0]);
        let picture = compose(&[red, blue], 4.0).unwrap();
        // Three columns and one row of ink.
        assert_eq!((picture.width, picture.height), (5, 3));
        assert_eq!((picture.left, picture.top), (-0.25, 0.75));
        assert_eq!((picture.em_width, picture.em_height), (1.25, 0.75));
        let pixel = |x: usize| picture.rgba[(5 + x) * 4..][..4].to_vec();
        assert_eq!(pixel(0), [0; 4]);
        assert_eq!(pixel(1), [255, 0, 0, 255]);
        // Half of red, under half of blue.
        assert_eq!(pixel(2), [85, 0, 170, 192]);
        assert_eq!(pixel(3), [0, 0, 255, 255]);
        assert_eq!(pixel(4), [0; 4]);
        assert!(compose(&[], 4.0).is_none());
        assert!(compose(&[layer(0, Vec::new(), [0.0; 4])], 4.0).is_none());
        assert!(compose(
            &[
                layer(9000, vec![1, 1], [0.0; 4]),
                layer(0, vec![1, 1], [0.0; 4])
            ],
            4.0
        )
        .is_none());
    }

    #[test]
    fn lines_break_after_spaces_and_where_the_system_says_in_thai() {
        let text = "กข ab cd";
        // The system also flags the second Thai letter and the Latin "b".
        let soft = [false, true, false, false, true];
        assert_eq!(breaks(text, &soft), [3, 7, 10]);
        assert_eq!(breaks("", &[]), [0usize; 0]);
    }

    #[test]
    fn languages() {
        let list: Vec<u16> = "ja-JP\0en-US\0\0".encode_utf16().collect();
        assert_eq!(first_string(&list).as_deref(), Some("ja-JP"));
        assert_eq!(first_string(&[0, 0]), None);
        assert_eq!(locale(Some("zh-Hans")), "zh-CN");
        assert_eq!(locale(Some("ja")), "ja");
        assert_eq!(locale(None), "");
    }
}
