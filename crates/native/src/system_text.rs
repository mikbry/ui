//! Text of the system's own fonts, for characters an application's fonts do
//! not have (#1431). The system hands over shaped glyphs, outlines and
//! pictures, never font files: many system fonts are in formats that only
//! the system reads.
//!
//! The types are plain, and name nothing of any system. Implemented on macOS,
//! Windows and Linux; elsewhere every function compiles and covers nothing.
//!
//! Every function may be called from any thread.

#[cfg(target_os = "linux")]
use crate::fontconfig_text as imp;
#[cfg(not(any(target_os = "windows", target_os = "linux")))]
use crate::platform::system_text as imp;
#[cfg(target_os = "windows")]
use crate::win32_text as imp;

/// Names one face of the system. The same face keeps its number for as long
/// as the process lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FaceId(pub u64);

/// What to shape.
#[derive(Debug, Clone, Copy)]
pub struct ShapeRequest<'a> {
    /// One piece of text of one direction.
    pub text: &'a str,
    /// 100 (thinnest) to 900 (heaviest); 400 is regular.
    pub weight: u16,
    pub italic: bool,
    /// BCP 47. It decides the shapes of Chinese characters.
    pub language: Option<&'a str>,
    /// Right to left.
    pub rtl: bool,
}

/// One shaped glyph. Lengths are in em (1.0 is the font size), y up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapedGlyph {
    pub glyph_id: u32,
    /// Byte offset in the text where the glyph's characters start.
    pub byte: u32,
    pub advance: f32,
    /// From the pen. A part that is not covered takes no room in the pen.
    pub x_offset: f32,
    pub y_offset: f32,
}

/// Glyphs of one face, in visual order, left to right.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapedRun {
    pub face: FaceId,
    /// The glyphs are pictures: draw them with [`picture`].
    pub color: bool,
    pub glyphs: Vec<ShapedGlyph>,
}

/// A shaped text.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shaped {
    /// In visual order.
    pub runs: Vec<ShapedRun>,
    /// Byte offsets, ascending, of the characters no font has. They are in no
    /// run. A character that merely shares a glyph with its neighbours, as in
    /// a ligature, is not listed.
    pub uncovered: Vec<u32>,
}

/// One step of an outline, in units of 1000 per em, y up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathCommand {
    MoveTo {
        x: f32,
        y: f32,
    },
    LineTo {
        x: f32,
        y: f32,
    },
    QuadTo {
        cx: f32,
        cy: f32,
        x: f32,
        y: f32,
    },
    CubicTo {
        c1x: f32,
        c1y: f32,
        c2x: f32,
        c2y: f32,
        x: f32,
        y: f32,
    },
    Close,
}

/// A glyph drawn to pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Left edge from the pen, in em.
    pub left: f32,
    /// Top edge from the baseline, in em, y up.
    pub top: f32,
    pub em_width: f32,
    pub em_height: f32,
    /// Rows from the top, sRGB with straight alpha.
    pub rgba: Vec<u8>,
}

/// Shape a text.
pub fn shape(request: &ShapeRequest<'_>) -> Shaped {
    imp::shape(request)
}

/// Shape a text from `face`, one that [`shape`] returned; its weight and
/// slant stand, not those of the request. What the face lacks the system may
/// still take from another face, as the runs say. `None` for a face that does
/// not exist, and where shaping fails.
pub fn shape_in(request: &ShapeRequest<'_>, face: FaceId) -> Option<Shaped> {
    imp::shape_in(request, face)
}

/// The outline of a glyph. An empty one is a space. `None` for a face or a
/// glyph that does not exist, and for a glyph that only has a picture.
pub fn outline(face: FaceId, glyph: u32) -> Option<Vec<PathCommand>> {
    imp::outline(face, glyph)
}

/// The glyph drawn at `size_px` pixels per em (at most 1024), with a clear
/// pixel around it. `None` when there is nothing to draw.
pub fn picture(face: FaceId, glyph: u32, size_px: u32) -> Option<Picture> {
    imp::picture(face, glyph, size_px)
}

/// The system's preferred language, as BCP 47.
pub fn language() -> Option<String> {
    imp::language()
}

/// Where a line may break, for scripts written without spaces: ascending
/// byte offsets at which a new line may start, without 0 and without the
/// length of the text. `None` when the system cannot tell.
pub fn line_breaks(text: &str, language: Option<&str>) -> Option<Vec<usize>> {
    imp::line_breaks(text, language)
}

/// Whether the system says it has a font for all of `text`. For tests, which
/// cannot expect a font that a machine lacks.
#[cfg(any(target_os = "windows", target_os = "linux"))]
#[doc(hidden)]
pub fn __debug_has_font(text: &str, language: Option<&str>) -> bool {
    imp::has_font(text, language)
}

/// What DirectWrite's own line breaking says, which [`line_breaks`] does not
/// use. For the log of a test.
#[cfg(target_os = "windows")]
#[doc(hidden)]
pub fn __debug_directwrite_breaks(text: &str) -> Option<Vec<usize>> {
    imp::directwrite_breaks(text)
}
