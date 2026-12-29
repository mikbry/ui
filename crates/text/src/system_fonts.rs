//! The fonts of the operating system, for characters that the application's
//! fonts lack.
//!
//! A host implements [`SystemFonts`] and attaches it with
//! [`TextSystem::attach_system_fonts`](crate::TextSystem::attach_system_fonts).
//! The system hands over shaped glyphs, outlines and pictures, never font
//! files: many system fonts are in formats this crate does not read.
//!
//! All values are independent of the font size, so nothing laid out from them
//! is keyed by size. Lengths are in em (1.0 is the font size) and y is up.

use std::sync::Arc;

use crate::bidi::{bidi_class, BidiClass};
use crate::outline::GlyphOutline;
use crate::system_layout::language_of;

/// A face of the system, named by the implementation. Stable for the process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SystemFaceKey(pub u64);

/// One shaped glyph.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SystemGlyph {
    pub glyph_id: u32,
    /// Byte offset, in the request's text, of the first character this glyph
    /// stands for. A ligature names the first of its characters only.
    pub byte: u32,
    pub advance: f32,
    pub x_offset: f32,
    pub y_offset: f32,
}

/// Glyphs of one face.
#[derive(Debug, Clone, PartialEq)]
pub struct SystemRun {
    pub face: SystemFaceKey,
    /// The glyphs are pictures, such as color emoji, not outlines.
    pub color: bool,
    /// In visual order, left to right.
    pub glyphs: Vec<SystemGlyph>,
}

/// A shaped span.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SystemShaped {
    /// In visual order.
    pub runs: Vec<SystemRun>,
    /// Byte offsets of the characters that no font has. A character that only
    /// shares a glyph with its neighbors, as in a ligature, is not listed.
    pub uncovered: Vec<u32>,
}

/// One span of text to shape: a single direction, on one line.
#[derive(Debug, Clone, Copy)]
pub struct SystemRequest<'a> {
    pub text: &'a str,
    pub weight: u16,
    pub italic: bool,
    /// BCP 47. Decides, for one, the shapes of Chinese characters.
    pub language: Option<&'a str>,
    pub rtl: bool,
}

/// The picture of a glyph.
#[derive(Debug, Clone, PartialEq)]
pub struct SystemPicture {
    pub width: u32,
    pub height: u32,
    /// Left edge from the pen, in em.
    pub left: f32,
    /// Top edge from the baseline, in em, y up.
    pub top: f32,
    pub em_width: f32,
    pub em_height: f32,
    /// Straight (not premultiplied) alpha, sRGB, row by row from the top.
    pub rgba: Arc<[u8]>,
}

/// Font lookup, shaping and glyph drawing by the operating system.
///
/// Calls may come from several threads. No lock of the caller is held.
pub trait SystemFonts: Send + Sync {
    /// Shape `request`. A part that no font has is in no run, and listed.
    fn shape(&self, request: &SystemRequest<'_>) -> SystemShaped;

    /// Shape `request` with `face` alone, for a cluster that
    /// [`shape`](Self::shape) split between faces. A part that `face` lacks is
    /// listed, or comes in another face. `None`: not possible.
    fn shape_in(&self, request: &SystemRequest<'_>, face: SystemFaceKey) -> Option<SystemShaped> {
        let _ = (request, face);
        None
    }

    /// Get ready for use. May take milliseconds; a host calls it once, on a
    /// thread of its own, when it attaches the provider.
    fn warm(&self) {}

    /// The outline of a glyph. An outline with no commands is a blank glyph,
    /// such as a space; `None` is a failure.
    fn outline(&self, face: SystemFaceKey, glyph: u32) -> Option<GlyphOutline>;

    /// The picture of a glyph, made for `size_px` pixels per em.
    fn picture(&self, face: SystemFaceKey, glyph: u32, size_px: u32) -> Option<SystemPicture>;

    /// The system's preferred language.
    fn language(&self) -> Option<String>;

    /// Byte offsets at which `text` may break, for scripts written without
    /// spaces.
    fn line_breaks(&self, text: &str, language: Option<&str>) -> Option<Vec<usize>> {
        let _ = (text, language);
        None
    }
}

/// A character that no font can draw. Reported in development builds only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MissingGlyph {
    pub ch: char,
    /// English name of the character's script, to say what font to register.
    pub script: &'static str,
}

/// Told of a [`MissingGlyph`], once per process for each character, and in the
/// browser once for each script.
pub type MissingGlyphHook = Arc<dyn Fn(&MissingGlyph) + Send + Sync>;

/// Whether a styled part of `text`, laid out as text of its own, can differ
/// from the same part within the whole: `text` has a right-to-left character,
/// or characters that name a language. Such text is given whole to
/// [`TextSystem::layout_parts`](crate::TextSystem::layout_parts) before any
/// part is laid out. Asks no font.
pub fn parts_depend_on_whole(text: &str) -> bool {
    use BidiClass::{AL, AN, R, RLE, RLI, RLO};
    text.chars()
        .any(|c| matches!(bidi_class(c), R | AL | AN | RLE | RLO | RLI))
        || language_of(text).is_some()
}

#[cfg(test)]
mod tests {
    use super::parts_depend_on_whole;

    #[test]
    fn right_to_left_characters_and_named_languages_depend_on_the_whole() {
        // Hebrew, Arabic, an Arabic-Indic digit, the marks and controls, then
        // kana, hangul and bopomofo.
        for text in [
            "a \u{5d0}",
            "\u{645}",
            "\u{661}",
            "a\u{200f}",
            "a\u{61c}",
            "\u{202b}a",
            "\u{202e}a",
            "\u{2067}a",
            "直か",
            "한",
            "ㄅ",
        ] {
            assert!(parts_depend_on_whole(text), "{text:?}");
        }
        for text in [
            "",
            "AV (12)",
            "直",
            "ไทย",
            "👍",
            "\u{202a}a\u{2066}b\u{2068}c",
        ] {
            assert!(!parts_depend_on_whole(text), "{text:?}");
        }
    }
}
