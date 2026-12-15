//! Canonical decomposition/recomposition against the face's cmap, plus the
//! bounded joining-type and mirroring tables the shaper owns.

use super::normalize_data::{CCC, COMPOSE, DECOMPOSE};

pub(super) fn ccc(c: char) -> u8 {
    CCC.binary_search_by_key(&(c as u32), |&(cp, _)| cp)
        .map_or(0, |i| CCC[i].1)
}

/// Unicode marks in the repertoire (Latin combining marks, Arabic marks).
pub(super) fn is_mark(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036f}' | '\u{064b}'..='\u{065f}' | '\u{0670}')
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
pub(super) fn normalize(source: &str, glyph: &dyn Fn(char) -> u16) -> Vec<NChar> {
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
        decompose_base(base, glyph, &mut starter, 0);
        let mut marks: Vec<char> = chars[i + 1..j].iter().map(|&(_, c)| c).collect();
        // Canonical ordering: stable by combining class.
        marks.sort_by_key(|&m| ccc(m));
        // Recompose onto the last scalar of the starter sequence.
        let mut head = starter.pop().unwrap_or(base);
        let mut kept: Vec<char> = Vec::new();
        for m in marks {
            let blocked = kept.last().is_some_and(|&k| ccc(k) >= ccc(m));
            if !blocked {
                if let Some(c) = compose(head, m) {
                    if glyph(c) != 0 {
                        head = c;
                        continue;
                    }
                }
            }
            kept.push(m);
        }
        for c in starter.into_iter().chain([head]).chain(kept) {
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

fn decompose_base(c: char, glyph: &dyn Fn(char) -> u16, out: &mut Vec<char>, depth: u8) {
    if glyph(c) != 0 || depth > 4 {
        out.push(c);
        return;
    }
    match decompose(c) {
        Some((a, b)) => {
            decompose_base(a, glyph, out, depth + 1);
            decompose_base(b, glyph, out, depth + 1);
        }
        None => out.push(c),
    }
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
        '\u{0622}'..='\u{0625}' | '\u{0627}' | '\u{0629}' | '\u{062f}'..='\u{0632}' | '\u{0648}' => {
            Join::R
        }
        '\u{0626}' | '\u{0628}' | '\u{062a}'..='\u{062e}' | '\u{0633}'..='\u{063a}'
        | '\u{0640}'..='\u{0647}' | '\u{0649}' | '\u{064a}' => Join::D,
        c if is_mark(c) => Join::T,
        _ => Join::U,
    }
}
