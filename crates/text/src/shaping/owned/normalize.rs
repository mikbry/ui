//! Canonical decomposition/recomposition against the face's cmap, plus the
//! bounded joining-type and mirroring tables the shaper owns.

use super::normalize_data::{CCC, COMPOSE, DECOMPOSE};

/// Canonical combining class with the shaper's modification: Arabic fixed
/// classes 27-33 are permuted so shadda (33) orders before the vowel marks.
pub(super) fn ccc(c: char) -> u8 {
    let k = CCC
        .binary_search_by_key(&(c as u32), |&(cp, _)| cp)
        .map_or(0, |i| CCC[i].1);
    match k {
        27..=32 => k + 1,
        33 => 27,
        _ => k,
    }
}

/// Unicode marks in the repertoire (Latin combining marks, Arabic marks).
pub(super) fn is_mark(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036f}' | '\u{064b}'..='\u{065f}' | '\u{0670}')
}

/// Arabic modifier combining marks that must sit next to the base.
fn is_modifier_mark(c: char) -> bool {
    matches!(c, '\u{0654}' | '\u{0655}' | '\u{0658}')
}

/// A mark with its (possibly renumbered) modified combining class.
type Mark = (char, u8);

/// Move runs of class-220 then class-230 modifier marks to the front, and
/// renumber them below every Arabic class so later composition is not
/// blocked by them (22 and 26 sort before the fixed Arabic classes).
fn reorder_arabic(marks: &mut [Mark]) {
    let (mut start, mut i) = (0, 0);
    for cc in [220u8, 230] {
        while i < marks.len() && marks[i].1 < cc {
            i += 1;
        }
        if i == marks.len() {
            break;
        }
        if marks[i].1 > cc {
            continue;
        }
        let mut j = i;
        while j < marks.len() && marks[j].1 == cc && is_modifier_mark(marks[j].0) {
            j += 1;
        }
        if i == j {
            continue;
        }
        marks[start..j].rotate_right(j - i);
        let renumbered = if cc == 220 { 22 } else { 26 };
        for m in &mut marks[start..start + (j - i)] {
            m.1 = renumbered;
        }
        start += j - i;
        i = j;
    }
}

fn decompose(c: char) -> Option<(char, char)> {
    let i = DECOMPOSE
        .binary_search_by_key(&(c as u32), |&(cp, _, _)| cp)
        .ok()?;
    let (_, a, b) = DECOMPOSE[i];
    Some((char::from_u32(a)?, char::from_u32(b)?))
}

fn compose(a: char, b: char) -> Option<char> {
    let key = (a as u32, b as u32);
    let i = COMPOSE
        .binary_search_by_key(&key, |&(x, y, _)| (x, y))
        .ok()?;
    char::from_u32(COMPOSE[i].2)
}

/// One normalized scalar with the byte offset of its grapheme's start.
#[derive(Clone, Copy, Debug)]
pub(super) struct NChar {
    pub(super) cp: char,
    pub(super) cluster: u32,
    pub(super) gid: u16,
}

/// Normalize `source` for a font whose cmap is `glyph` (0 = unmapped).
///
/// A base the font maps is kept as is; otherwise it is decomposed while the
/// font can map the parts. Marks are put in canonical order, then composed
/// onto the base whenever the font maps the composite and no earlier mark of
/// equal or higher class blocks it. Every output scalar carries the byte
/// offset of its grapheme's first scalar (monotone grapheme clusters).
pub(super) fn normalize(source: &str, arabic: bool, glyph: &dyn Fn(char) -> u16) -> Vec<NChar> {
    let chars: Vec<(usize, char)> = source.char_indices().collect();
    let mut out = Vec::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        let (start, base) = chars[i];
        let mut j = i + 1;
        while j < chars.len() && is_mark(chars[j].1) {
            j += 1;
        }
        let cluster = start as u32;
        let mut starter = Vec::new();
        decompose_base(base, glyph, &mut starter, j > i + 1);
        // Decomposed non-base parts join the marks for canonical ordering.
        let head0 = starter.first().copied().unwrap_or(base);
        let mut marks: Vec<Mark> = starter
            .iter()
            .skip(1)
            .copied()
            .chain(chars[i + 1..j].iter().map(|&(_, c)| c))
            .map(|c| (c, ccc(c)))
            .collect();
        // Canonical ordering: stable by combining class.
        marks.sort_by_key(|&(_, k)| k);
        if arabic {
            reorder_arabic(&mut marks);
        }
        let mut head = head0;
        let mut kept: Vec<Mark> = Vec::new();
        for (m, k) in marks {
            let blocked = kept.last().is_some_and(|&(_, prev): &Mark| prev >= k);
            if !blocked {
                if let Some(c) = compose(head, m) {
                    if glyph(c) != 0 {
                        head = c;
                        continue;
                    }
                }
            }
            kept.push((m, k));
        }
        for c in [head].into_iter().chain(kept.into_iter().map(|(m, _)| m)) {
            out.push(NChar {
                cp: c,
                cluster,
                gid: glyph(c),
            });
        }
        i = j;
    }
    out
}

/// Decompose a starter. A starter the font maps stays whole unless marks
/// follow (`full`), in which case it decomposes as far as the font maps the
/// parts, so marks can recompose with the innermost base.
fn decompose_base(c: char, glyph: &dyn Fn(char) -> u16, out: &mut Vec<char>, full: bool) {
    if !full && glyph(c) != 0 {
        out.push(c);
        return;
    }
    match split(c, glyph, 0) {
        Some(parts) => out.extend(parts),
        None => out.push(c),
    }
}

/// Recursive 1:2 decomposition; `None` when `c` cannot be split with every
/// part mapped by the font.
fn split(c: char, glyph: &dyn Fn(char) -> u16, depth: u8) -> Option<Vec<char>> {
    if depth > 4 {
        return None;
    }
    let (a, b) = decompose(c)?;
    if glyph(b) == 0 {
        return None;
    }
    let mut parts = match split(a, glyph, depth + 1) {
        Some(p) => p,
        None if glyph(a) != 0 => vec![a],
        None => return None,
    };
    parts.push(b);
    Some(parts)
}

/// Bidi mirroring partner for the bounded repertoire.
pub(super) fn mirror(c: char) -> Option<char> {
    Some(match c {
        '(' => ')',
        ')' => '(',
        '<' => '>',
        '>' => '<',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '\u{ab}' => '\u{bb}',
        '\u{bb}' => '\u{ab}',
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Join {
    /// Non-joining.
    U,
    /// Right-joining.
    R,
    /// Dual-joining (including tatweel).
    D,
    /// Transparent.
    T,
}

/// Arabic joining type for the bounded repertoire (ArabicShaping.txt).
pub(super) fn joining(c: char) -> Join {
    match c {
        '\u{0622}'..='\u{0625}'
        | '\u{0627}'
        | '\u{0629}'
        | '\u{062f}'..='\u{0632}'
        | '\u{0648}' => Join::R,
        '\u{0626}'
        | '\u{0628}'
        | '\u{062a}'..='\u{062e}'
        | '\u{0633}'..='\u{063a}'
        | '\u{0640}'..='\u{0647}'
        | '\u{0649}'
        | '\u{064a}' => Join::D,
        c if is_mark(c) => Join::T,
        _ => Join::U,
    }
}
