//! Default extended grapheme boundaries from UAX #29, revision 47.

use super::{lookup, tables};
use std::str::CharIndices;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum GraphemeBreak {
    Other,
    Cr,
    Lf,
    Control,
    Extend,
    Zwj,
    RegionalIndicator,
    Prepend,
    SpacingMark,
    L,
    V,
    T,
    Lv,
    Lvt,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum IndicBreak {
    Other,
    Consonant,
    Extend,
    Linker,
}

fn grapheme_break(ch: char) -> GraphemeBreak {
    use GraphemeBreak::*;
    match ch {
        '\r' => Cr,
        '\n' => Lf,
        '\0'..='\u{1F}' | '\u{7F}' => Control,
        ' '..='~' => Other,
        // The 19 × 21 modern LV syllables each start a block of 28.
        '\u{AC00}'..='\u{D7A3}' if (ch as u32 - 0xAC00).is_multiple_of(28) => Lv,
        '\u{AC00}'..='\u{D7A3}' => Lvt,
        _ => lookup(ch, tables::GRAPHEME_BREAK).unwrap_or(Other),
    }
}

struct Properties {
    grapheme: GraphemeBreak,
    indic: IndicBreak,
    pictographic: bool,
}

impl Properties {
    fn new(ch: char) -> Self {
        let grapheme = grapheme_break(ch);
        let (indic, pictographic) = if ch.is_ascii() {
            (IndicBreak::Other, false)
        } else {
            (
                lookup(ch, tables::INDIC_BREAK).unwrap_or(IndicBreak::Other),
                super::contains(ch, tables::EXTENDED_PICTOGRAPHIC),
            )
        };
        Self {
            grapheme,
            indic,
            pictographic,
        }
    }
}

#[derive(Clone, Copy, Default)]
enum IndicSequence {
    #[default]
    None,
    Consonant,
    Linked,
}

#[derive(Default)]
struct Context {
    indic: IndicSequence,
    pictograph_then_extends: bool,
    pictograph_then_zwj: bool,
    odd_regional_indicators: bool,
}

impl Context {
    fn accept(&mut self, current: &Properties) {
        self.indic = match current.indic {
            IndicBreak::Consonant => IndicSequence::Consonant,
            IndicBreak::Linker if !matches!(self.indic, IndicSequence::None) => {
                IndicSequence::Linked
            }
            IndicBreak::Extend | IndicBreak::Linker => self.indic,
            IndicBreak::Other => IndicSequence::None,
        };
        self.pictograph_then_zwj =
            self.pictograph_then_extends && current.grapheme == GraphemeBreak::Zwj;
        self.pictograph_then_extends = current.pictographic
            || (self.pictograph_then_extends && current.grapheme == GraphemeBreak::Extend);
        self.odd_regional_indicators =
            current.grapheme == GraphemeBreak::RegionalIndicator && !self.odd_regional_indicators;
    }

    fn breaks_before(&self, left: GraphemeBreak, right: &Properties) -> bool {
        use GraphemeBreak::*;
        match (left, right.grapheme) {
            (Cr, Lf) => false,                                               // GB3
            (Cr | Lf | Control, _) | (_, Cr | Lf | Control) => true,         // GB4, GB5
            (L, L | V | Lv | Lvt) | (Lv | V, V | T) | (Lvt | T, T) => false, // GB6–GB8
            (_, Extend | Zwj | SpacingMark) | (Prepend, _) => false,         // GB9–GB9b
            _ if right.indic == IndicBreak::Consonant
                && matches!(self.indic, IndicSequence::Linked) =>
            {
                false
            } // GB9c
            _ if self.pictograph_then_zwj && right.pictographic => false,    // GB11
            (RegionalIndicator, RegionalIndicator) => !self.odd_regional_indicators, // GB12, GB13
            _ => true,                                                       // GB999
        }
    }
}

pub(super) struct GraphemeIndices<'a> {
    text: &'a str,
    chars: CharIndices<'a>,
    start: Option<(usize, Properties)>,
}

impl<'a> GraphemeIndices<'a> {
    pub(super) fn new(text: &'a str) -> Self {
        let mut chars = text.char_indices();
        let start = chars
            .next()
            .map(|(offset, ch)| (offset, Properties::new(ch)));
        Self { text, chars, start }
    }
}

impl<'a> Iterator for GraphemeIndices<'a> {
    type Item = (usize, &'a str);

    fn next(&mut self) -> Option<Self::Item> {
        let (start, mut left) = self.start.take()?;
        let mut context = Context::default();
        context.accept(&left);
        for (offset, ch) in self.chars.by_ref() {
            let right = Properties::new(ch);
            if context.breaks_before(left.grapheme, &right) {
                self.start = Some((offset, right));
                return Some((start, &self.text[start..offset]));
            }
            context.accept(&right);
            left = right;
        }
        Some((start, &self.text[start..]))
    }
}
