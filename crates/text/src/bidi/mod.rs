//! Owned UAX #9 (Unicode Bidirectional Algorithm) resolver.
//!
//! Dependency-free and independent of shaping, fonts and the feature manifest.
//! Data tables are generated from a pinned Unicode release
//! ([`UNICODE_VERSION`]); `tests/bidi_conformance.rs` runs the official
//! `BidiTest.txt` and `BidiCharacterTest.txt` for that release. Those two large
//! files are not in the repository: unmodified samples under `tests/fixtures`
//! always run, and the full pinned files (SHA-256 checked) run from the cache
//! directory `$MIKUI_UNICODE_DATA_DIR`, else `$XDG_CACHE_HOME/mikui/unicode-16.0.0`,
//! else `$HOME/.cache/mikui/unicode-16.0.0`, when fetched with
//! `tools/fetch_unicode_test_data.sh`; otherwise the full run prints a skip
//! line and passes.
//!
//! Scope: P1-P3, X1-X10, W1-W7, N0-N2, I1-I2, L1 and L2, plus the L4 mirroring
//! decision ([`l4_mirror`]). L3 (combining-mark reordering) belongs to the
//! shaper and is not performed here. Source text is never reordered or
//! modified; results are levels and byte ranges into the original UTF-8.
//!
//! The OpenType bidi planner (`shaping::opentype::bidi`) resolves levels and
//! visual order with this module; HarfRust still performs shaping.

mod caret;
mod reorder;
mod resolve;
mod tables;

use std::ops::Range;

pub use caret::{cluster_boundaries, Affinity, CaretLine, ClusterError, Move, SelectionSegment};
pub use reorder::{reorder_visual, LevelRun};
pub use tables::UNICODE_VERSION;

/// Maximum explicit embedding depth (BD2).
pub const MAX_DEPTH: u8 = 125;
/// Capacity of the BD16 bracket stack.
pub const MAX_BRACKET_STACK: usize = 63;

/// Unicode `Bidi_Class` property values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BidiClass {
    L,
    R,
    AL,
    EN,
    ES,
    ET,
    AN,
    CS,
    NSM,
    BN,
    B,
    S,
    WS,
    ON,
    LRE,
    LRO,
    RLE,
    RLO,
    PDF,
    LRI,
    RLI,
    FSI,
    PDI,
}

impl BidiClass {
    /// Classes removed from the resolved sequence by rule X9.
    pub fn removed_by_x9(self) -> bool {
        use BidiClass::*;
        matches!(self, LRE | RLE | LRO | RLO | PDF | BN)
    }
}

/// `Bidi_Class` of `c`.
pub fn bidi_class(c: char) -> BidiClass {
    let cp = c as u32;
    let i = tables::CLASS_RANGES.partition_point(|&(_, last, _)| last < cp);
    tables::CLASS_RANGES[i].2
}

/// `Bidi_Mirrored=Yes`.
pub fn is_mirrored(c: char) -> bool {
    let cp = c as u32;
    let i = tables::MIRRORED.partition_point(|&(_, last)| last < cp);
    tables::MIRRORED
        .get(i)
        .is_some_and(|&(first, _)| first <= cp)
}

/// `Bidi_Mirroring_Glyph`, if any.
pub fn mirroring_glyph(c: char) -> Option<char> {
    let cp = c as u32;
    let i = tables::MIRRORING
        .binary_search_by_key(&cp, |&(a, _)| a)
        .ok()?;
    char::from_u32(tables::MIRRORING[i].1)
}

/// Rule L4 decision: the glyph substitution for `c` at resolved `level`, or
/// `None` when `c` keeps its glyph (even level, or no mirroring glyph).
/// Mirrored characters without a glyph pair (see [`is_mirrored`]) must be
/// mirrored by the shaper or renderer.
pub fn l4_mirror(c: char, level: u8) -> Option<char> {
    if level % 2 == 1 {
        mirroring_glyph(c)
    } else {
        None
    }
}

/// `(Bidi_Paired_Bracket, is_opening)` for a paired-bracket character.
pub fn paired_bracket(c: char) -> Option<(char, bool)> {
    let cp = c as u32;
    let i = tables::BRACKETS
        .binary_search_by_key(&cp, |&(a, _, _)| a)
        .ok()?;
    let (_, pair, open) = tables::BRACKETS[i];
    Some((char::from_u32(pair)?, open))
}

/// Requested paragraph direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BaseDirection {
    /// P2/P3 per paragraph; LTR when no strong character exists.
    #[default]
    Auto,
    Ltr,
    Rtl,
}

/// One paragraph (P1). `range` includes its trailing paragraph separator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BidiParagraph {
    pub range: Range<usize>,
    /// Paragraph embedding level (0 or 1).
    pub level: u8,
}

/// Resolved paragraph and character levels for a whole text.
///
/// `levels` and the stored classes are indexed by UTF-8 byte; every byte of a
/// character carries that character's value. Levels are the pre-L1 resolved
/// levels (I1/I2); characters removed by X9 take the level of the preceding
/// character (or the paragraph level). Apply [`BidiInfo::line_levels`] for the
/// per-line L1 result.
#[derive(Debug, Clone)]
pub struct BidiInfo {
    text: String,
    classes: Vec<BidiClass>,
    levels: Vec<u8>,
    paragraphs: Vec<BidiParagraph>,
}

impl BidiInfo {
    pub fn new(text: &str, base: BaseDirection) -> Self {
        let mut classes = vec![BidiClass::L; text.len()];
        let mut levels = vec![0; text.len()];
        let mut paragraphs = Vec::new();
        let mut start = 0;
        while start < text.len() {
            let mut end = text.len();
            for (i, c) in text[start..].char_indices() {
                if bidi_class(c) == BidiClass::B {
                    end = start + i + c.len_utf8();
                    break;
                }
            }
            let chars: Vec<char> = text[start..end].chars().collect();
            let orig: Vec<BidiClass> = chars.iter().map(|&c| bidi_class(c)).collect();
            let base = match base {
                BaseDirection::Auto => None,
                BaseDirection::Ltr => Some(0),
                BaseDirection::Rtl => Some(1),
            };
            let (level, char_levels) = resolve::resolve_paragraph(&chars, &orig, base);
            let mut byte = start;
            for ((c, class), lv) in chars.iter().zip(&orig).zip(&char_levels) {
                for b in byte..byte + c.len_utf8() {
                    classes[b] = *class;
                    levels[b] = *lv;
                }
                byte += c.len_utf8();
            }
            paragraphs.push(BidiParagraph {
                range: start..end,
                level,
            });
            start = end;
        }
        Self {
            text: text.to_owned(),
            classes,
            levels,
            paragraphs,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn paragraphs(&self) -> &[BidiParagraph] {
        &self.paragraphs
    }

    /// Pre-L1 resolved level per UTF-8 byte of the whole text.
    pub fn levels(&self) -> &[u8] {
        &self.levels
    }

    /// Original `Bidi_Class` per UTF-8 byte of the whole text.
    pub fn classes(&self) -> &[BidiClass] {
        &self.classes
    }

    /// The paragraph containing byte offset `byte`.
    pub fn paragraph_at(&self, byte: usize) -> Option<&BidiParagraph> {
        self.paragraphs.iter().find(|p| p.range.contains(&byte))
    }

    /// Per-byte levels for one line after rule L1. `line` must be character
    /// aligned and lie inside a single paragraph (a wrapped line, or the whole
    /// paragraph). Trailing whitespace, isolate controls and X9-removed
    /// characters, and any such run before a segment or paragraph separator,
    /// reset to the paragraph level.
    ///
    /// An empty `line` returns an empty vector (empty text and the empty line
    /// after a trailing separator have no paragraph of their own).
    ///
    /// # Panics
    /// If a non-empty `line` is not character aligned or spans more than one
    /// paragraph.
    pub fn line_levels(&self, line: Range<usize>) -> Vec<u8> {
        if line.is_empty() {
            // Empty text, an empty trailing line, or a blank slice: no
            // characters, nothing to resolve. Never panics.
            return Vec::new();
        }
        let para = self.line_paragraph(&line);
        let mut out = self.levels[line.clone()].to_vec();
        let mut reset = true;
        for (i, c) in self.text[line.clone()].char_indices().rev() {
            let at = line.start + i;
            use BidiClass::*;
            let class = self.classes[at];
            let set = match class {
                B | S => {
                    reset = true;
                    true
                }
                WS | FSI | LRI | RLI | PDI => reset,
                c if c.removed_by_x9() => reset,
                _ => {
                    reset = false;
                    false
                }
            };
            if set {
                out[i..i + c.len_utf8()].fill(para.level);
            }
        }
        out
    }

    /// Visual-order level runs of one line (L2) as byte ranges into the text.
    /// Each run has a single level; ranges partition `line`.
    ///
    /// # Panics
    /// Same as [`BidiInfo::line_levels`].
    pub fn visual_runs(&self, line: Range<usize>) -> Vec<LevelRun> {
        if line.is_empty() {
            return Vec::new();
        }
        let levels = self.line_levels(line.clone());
        reorder::visual_runs(&self.text, line, &levels)
    }

    fn line_paragraph(&self, line: &Range<usize>) -> &BidiParagraph {
        assert!(
            self.text.is_char_boundary(line.start) && self.text.is_char_boundary(line.end),
            "line must be character aligned"
        );
        let para = self.paragraph_at(line.start).expect("line inside text");
        assert!(line.end <= para.range.end, "line spans paragraphs");
        para
    }
}
