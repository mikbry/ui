//! [`crate::system_text`] on Linux: fontconfig chooses the fonts, HarfBuzz
//! shapes, FreeType reads outlines and pictures, and libthai breaks Thai. The
//! libraries are loaded at run time ([`crate::fontconfig_ffi`]); without them
//! nothing is covered.
//!
//! One lock holds all that the libraries own, taken once by each call, so
//! FreeType faces and HarfBuzz fonts are used by one thread at a time. Faces are
//! kept for as long as the process lives, because a number handed out for one
//! may be used at any later time.
//!
//! Every call that fails covers nothing: no result, never a panic.

use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_long, c_uint, c_void, CStr, CString};
use std::ops::Range;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use crate::fontconfig_ffi::*;
use crate::fontconfig_paint::{self, Affine, Frame, Outlines};
use crate::shaped_text::{self, emoji_sequences, is_ignorable};
use crate::system_text::{
    FaceId, PathCommand, Picture, ShapeRequest, Shaped, ShapedGlyph, ShapedRun,
};

const MAX_PICTURE_SIZE: u32 = 1024;
/// The widest or highest picture, in pixels.
const MAX_PICTURE_SIDE: i64 = 4096;
/// Sorted lists of fonts kept, one for each family, weight, slant and language.
const MAX_LISTS: usize = 16;
/// Answers kept to "can this face draw these characters".
const MAX_ANSWERS: usize = 8192;

const FT_LOAD_NO_SCALE: i32 = 1;
const FT_LOAD_NO_HINTING: i32 = 1 << 1;
const FT_LOAD_RENDER: i32 = 1 << 2;
const FT_LOAD_NO_BITMAP: i32 = 1 << 3;
const FT_LOAD_COLOR: i32 = 1 << 20;
const FT_FACE_FLAG_SCALABLE: c_long = 1;
const FT_FACE_FLAG_COLOR: c_long = 1 << 14;
const FT_GLYPH_FORMAT_OUTLINE: c_uint = u32::from_be_bytes(*b"outl");
const FT_PIXEL_MODE_GRAY: u8 = 2;
const FT_PIXEL_MODE_BGRA: u8 = 7;
const HB_DIRECTION_LTR: c_int = 4;
const HB_DIRECTION_RTL: c_int = 5;
const HB_REMOVE_DEFAULT_IGNORABLES: c_uint = 8;
const HB_SCRIPT_COMMON: u32 = u32::from_be_bytes(*b"Zyyy");
const HB_SCRIPT_INHERITED: u32 = u32::from_be_bytes(*b"Zinh");
const HB_SCRIPT_UNKNOWN: u32 = u32::from_be_bytes(*b"Zzzz");
/// Spacing, enclosing and non-spacing marks.
const HB_MARKS: Range<c_int> = 10..13;

/// Characters shown as emoji without U+FE0F (Unicode `Emoji_Presentation`).
#[rustfmt::skip]
const EMOJI_PRESENTATION: &[(u32, u32)] = &[
    (0x231a, 0x231b), (0x23e9, 0x23ec), (0x23f0, 0x23f0), (0x23f3, 0x23f3), (0x25fd, 0x25fe),
    (0x2614, 0x2615), (0x2648, 0x2653), (0x267f, 0x267f), (0x2693, 0x2693), (0x26a1, 0x26a1),
    (0x26aa, 0x26ab), (0x26bd, 0x26be), (0x26c4, 0x26c5), (0x26ce, 0x26ce), (0x26d4, 0x26d4),
    (0x26ea, 0x26ea), (0x26f2, 0x26f3), (0x26f5, 0x26f5), (0x26fa, 0x26fa), (0x26fd, 0x26fd),
    (0x2705, 0x2705), (0x270a, 0x270b), (0x2728, 0x2728), (0x274c, 0x274c), (0x274e, 0x274e),
    (0x2753, 0x2755), (0x2757, 0x2757), (0x2795, 0x2797), (0x27b0, 0x27b0), (0x27bf, 0x27bf),
    (0x2b1b, 0x2b1c), (0x2b50, 0x2b50), (0x2b55, 0x2b55), (0x1f004, 0x1f004), (0x1f0cf, 0x1f0cf),
    (0x1f18e, 0x1f18e), (0x1f191, 0x1f19a), (0x1f1e6, 0x1f1ff), (0x1f201, 0x1f201),
    (0x1f21a, 0x1f21a), (0x1f22f, 0x1f22f), (0x1f232, 0x1f236), (0x1f238, 0x1f23a),
    (0x1f250, 0x1f251), (0x1f300, 0x1f320), (0x1f32d, 0x1f335), (0x1f337, 0x1f37c),
    (0x1f37e, 0x1f393), (0x1f3a0, 0x1f3ca), (0x1f3cf, 0x1f3d3), (0x1f3e0, 0x1f3f0),
    (0x1f3f4, 0x1f3f4), (0x1f3f8, 0x1f43e), (0x1f440, 0x1f440), (0x1f442, 0x1f4fc),
    (0x1f4ff, 0x1f53d), (0x1f54b, 0x1f54e), (0x1f550, 0x1f567), (0x1f57a, 0x1f57a),
    (0x1f595, 0x1f596), (0x1f5a4, 0x1f5a4), (0x1f5fb, 0x1f64f), (0x1f680, 0x1f6c5),
    (0x1f6cc, 0x1f6cc), (0x1f6d0, 0x1f6d2), (0x1f6d5, 0x1f6d7), (0x1f6dc, 0x1f6df),
    (0x1f6eb, 0x1f6ec), (0x1f6f4, 0x1f6fc), (0x1f7e0, 0x1f7eb), (0x1f7f0, 0x1f7f0),
    (0x1f90c, 0x1f93a), (0x1f93c, 0x1f945), (0x1f947, 0x1f9ff), (0x1fa70, 0x1faff),
];

fn is_emoji(c: char) -> bool {
    let c = u32::from(c);
    let after = EMOJI_PRESENTATION.partition_point(|&(first, _)| first <= c);
    after > 0 && c <= EMOJI_PRESENTATION[after - 1].1
}

/// Characters a font may show with no ink.
fn is_blank(c: char) -> bool {
    c.is_whitespace() || c == '\u{2800}' || is_ignorable(c)
}

/// What one font must draw as a whole: a character with the marks and the
/// invisible characters after it, or an emoji sequence.
struct Unit {
    bytes: Range<usize>,
    /// To be drawn with an emoji font, if one has it.
    emoji: bool,
}

fn units(text: &str, is_mark: impl Fn(char) -> bool) -> Vec<Unit> {
    let sequences = emoji_sequences(text);
    let mut sequences = sequences.iter().peekable();
    let mut units: Vec<Unit> = Vec::new();
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        if let Some(last) = units.last_mut() {
            if at < last.bytes.end {
                continue;
            }
            if is_ignorable(c) || is_mark(c) {
                last.bytes.end = end;
                continue;
            }
        }
        match sequences.next_if(|sequence| sequence.start <= at) {
            // U+FE0E asks for the text form.
            Some(sequence) => units.push(Unit {
                bytes: sequence.clone(),
                emoji: true,
            }),
            None => units.push(Unit {
                bytes: at..end,
                emoji: is_emoji(c) && !text[end..].starts_with('\u{fe0e}'),
            }),
        }
    }
    units
}

/// The language of the first of these variables that is set and not empty, as
/// BCP 47: `ja_JP.UTF-8` is `ja-JP`; `C` and `POSIX` are none.
fn posix_language(values: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    let value = values
        .into_iter()
        .flatten()
        .find(|value| !value.is_empty())?;
    let tag = value.split(['.', '@']).next()?;
    (!matches!(tag, "" | "C" | "POSIX")).then(|| tag.replace('_', "-"))
}

/// The name fontconfig knows a language by.
fn fontconfig_language(tag: &str) -> Option<String> {
    let mut parts = tag.split(['-', '_']);
    let primary = parts.next()?.to_ascii_lowercase();
    if !(2..=3).contains(&primary.len()) || !primary.bytes().all(|b| b.is_ascii_lowercase()) {
        return None;
    }
    if primary != "zh" {
        return Some(primary);
    }
    let rest: Vec<String> = parts.map(str::to_ascii_lowercase).collect();
    let has = |part: &str| rest.iter().any(|p| p == part);
    Some(
        if has("hk") || has("mo") {
            "zh-hk"
        } else if has("tw") || has("hant") {
            "zh-tw"
        } else {
            "zh-cn"
        }
        .into(),
    )
}

/// fontconfig's weight for one of OpenType, for a version without
/// `FcWeightFromOpenType`.
fn fontconfig_weight(weight: u16) -> c_int {
    const WEIGHTS: [c_int; 9] = [0, 40, 50, 80, 100, 180, 200, 205, 210];
    WEIGHTS[usize::from((weight.clamp(100, 900) + 50) / 100) - 1]
}

/// Where libthai lets a line start, one flag for each UTF-16 unit. `find` takes
/// a run of Thai in TIS-620, ended by a zero, and gives character positions.
fn thai_flags(text: &str, find: impl Fn(&[u8]) -> Vec<usize>) -> Vec<bool> {
    let mut flags = vec![false; text.encode_utf16().count()];
    let mut run = Vec::new();
    let mut start = 0;
    let mut unit = 0;
    for c in text.chars().map(Some).chain([None]) {
        match c {
            Some(c @ ('\u{e01}'..='\u{e3a}' | '\u{e3f}'..='\u{e5b}')) => {
                if run.is_empty() {
                    start = unit;
                }
                run.push((u32::from(c) - 0xe00 + 0xa0) as u8);
            }
            _ if !run.is_empty() => {
                // Each of these characters is one unit.
                let length = run.len();
                run.push(0);
                for position in find(&run) {
                    if position < length {
                        flags[start + position] = true;
                    }
                }
                run.clear();
            }
            _ => {}
        }
        unit += c.map_or(0, char::len_utf16);
    }
    flags
}

/// A picture of `size_px` pixels per em, from a bitmap of `ppem` of them:
/// premultiplied RGBA, its left edge `left` pixels from the pen and its top row
/// `top` pixels above the baseline. A larger bitmap is scaled down, a smaller
/// one kept, and a clear pixel put around.
fn fit(
    pixels: &[[u8; 4]],
    width: usize,
    left: i32,
    top: i32,
    ppem: f32,
    size_px: f32,
) -> Option<Picture> {
    let height = pixels.len().checked_div(width)?;
    if height == 0 || ppem <= 0.0 {
        return None;
    }
    let scale = (size_px / ppem).min(1.0);
    // The pixels per em of the result.
    let size = ppem * scale;
    // The source's edges in result pixels from the pen, y down.
    let (x0, y0) = (left as f32 * scale, -top as f32 * scale);
    let (x1, y1) = (x0 + width as f32 * scale, y0 + height as f32 * scale);
    let (first_x, first_y) = (x0.floor() as i64 - 1, y0.floor() as i64 - 1);
    let (w, h) = (
        x1.ceil() as i64 + 1 - first_x,
        y1.ceil() as i64 + 1 - first_y,
    );
    if w > MAX_PICTURE_SIDE || h > MAX_PICTURE_SIDE {
        return None;
    }
    // How much of each source pixel falls in the result pixel starting at `at`.
    let covered = |at: f32, origin: f32, count: usize| {
        let from = ((at - origin) / scale).max(0.0);
        let to = ((at + 1.0 - origin) / scale).min(count as f32);
        (from as usize..(to.ceil() as usize).min(count)).map(move |i| {
            let part = (to.min(i as f32 + 1.0) - from.max(i as f32)).max(0.0);
            (i, part * scale)
        })
    };
    let mut rgba = Vec::with_capacity(w as usize * h as usize * 4);
    for row in 0..h {
        for column in 0..w {
            let mut sum = [0.0f32; 4];
            for (y, share_y) in covered((first_y + row) as f32, y0, height) {
                for (x, share_x) in covered((first_x + column) as f32, x0, width) {
                    let pixel = pixels[y * width + x];
                    for (sum, value) in sum.iter_mut().zip(pixel) {
                        *sum += f32::from(value) * share_x * share_y;
                    }
                }
            }
            let [r, g, b, a] = sum;
            let alpha = (a + 0.5) as u8;
            if alpha == 0 {
                rgba.extend([0; 4]);
            } else {
                let straight = |c: f32| (c * 255.0 / a + 0.5).min(255.0) as u8;
                rgba.extend([straight(r), straight(g), straight(b), alpha]);
            }
        }
    }
    Some(Picture {
        width: w as u32,
        height: h as u32,
        left: first_x as f32 / size,
        top: -first_y as f32 / size,
        em_width: w as f32 / size,
        em_height: h as f32 / size,
        rgba,
    })
}

/// A face of one file, in one instance, as fontconfig says to draw it.
#[derive(Clone, PartialEq, Eq, Hash)]
struct FaceKey {
    file: CString,
    /// Its upper 16 bits name an instance of a variable font.
    index: c_int,
    variations: CString,
    embolden: bool,
    /// xx, xy, yx, yy in 16.16.
    matrix: Option<[c_long; 4]>,
}

struct Face {
    hb: *mut HbFont,
    ft: FtFace,
    embolden: bool,
    matrix: Option<FtMatrix>,
    /// Whether each glyph asked about has colours.
    colored: HashMap<u32, bool>,
}

impl Face {
    /// The fields of FreeType's own structure that are read.
    fn record(&self) -> &FtFaceRec {
        // SAFETY: a face is never closed once kept, and FreeType changes its
        // record only in calls made under the lock that the caller holds.
        unsafe { &*self.ft }
    }

    fn has(&self, flag: c_long) -> bool {
        self.record().face_flags & flag != 0
    }
}

/// Which list of fonts a text is chosen from.
#[derive(Clone, PartialEq, Eq)]
struct ListKey {
    emoji: bool,
    weight: u16,
    italic: bool,
    language: Option<String>,
}

/// The fonts that fontconfig sorts for one key.
struct List {
    key: ListKey,
    pattern: *mut FcPattern,
    set: *mut FcFontSet,
    /// The face of each font tried; `None` for one that cannot be opened.
    faces: HashMap<usize, Option<u64>>,
}

struct State {
    libraries: &'static Libraries,
    config: *mut FcConfig,
    freetype: FtLibrary,
    faces: Vec<Face>,
    ids: HashMap<FaceKey, Option<u64>>,
    /// The oldest first.
    lists: Vec<List>,
    /// Whether a face can draw a unit.
    answers: HashMap<(u64, String), bool>,
    /// The callbacks of COLR version 1, or null before HarfBuzz 7.
    paint: *mut PaintFuncs,
}

// SAFETY: the pointers are only used by the thread that holds the lock around
// the state, and none of these libraries ties an object to a thread.
unsafe impl Send for State {}

fn state() -> Option<MutexGuard<'static, State>> {
    static STATE: OnceLock<Option<Mutex<State>>> = OnceLock::new();
    let state = STATE.get_or_init(|| State::new(libraries()?).map(Mutex::new));
    // What a panic leaves behind is whole: entries are added complete.
    Some(
        state
            .as_ref()?
            .lock()
            .unwrap_or_else(PoisonError::into_inner),
    )
}

/// What HarfBuzz says of one glyph, in thousandths of an em.
struct Placed {
    glyph: u32,
    byte: u32,
    advance: i32,
    x: i32,
    y: i32,
}

impl State {
    fn new(libraries: &'static Libraries) -> Option<Self> {
        let mut freetype = std::ptr::null_mut();
        // SAFETY: plain creation calls; the library has a place for its result.
        let config = unsafe {
            if (libraries.ft.FT_Init_FreeType)(&mut freetype) != 0 {
                return None;
            }
            (libraries.fc.FcInitLoadConfigAndFonts)()
        };
        let paint = libraries.paint.as_ref();
        (!config.is_null()).then(|| Self {
            paint: paint.map_or(std::ptr::null_mut(), fontconfig_paint::funcs),
            libraries,
            config,
            freetype,
            faces: Vec::new(),
            ids: HashMap::new(),
            lists: Vec::new(),
            answers: HashMap::new(),
        })
    }

    fn script(&self, c: char) -> u32 {
        let hb = &self.libraries.hb;
        // SAFETY: the default functions live for the process.
        unsafe { (hb.hb_unicode_script)((hb.hb_unicode_funcs_get_default)(), u32::from(c)) }
    }

    fn units(&self, text: &str) -> Vec<Unit> {
        let hb = &self.libraries.hb;
        units(text, |c| {
            // SAFETY: as above.
            let category = unsafe {
                (hb.hb_unicode_general_category)((hb.hb_unicode_funcs_get_default)(), u32::from(c))
            };
            HB_MARKS.contains(&category)
        })
    }

    /// Where the list of `key` is in `lists`, made if need be.
    fn list(&mut self, key: &ListKey) -> Option<usize> {
        if let Some(at) = self.lists.iter().position(|list| &list.key == key) {
            return Some(at);
        }
        let fc = &self.libraries.fc;
        let family: &CStr = if key.emoji { c"emoji" } else { c"sans-serif" };
        let weight = match fc.FcWeightFromOpenType {
            // SAFETY: a plain conversion.
            Some(convert) => unsafe { convert(c_int::from(key.weight.clamp(1, 1000))) },
            None => fontconfig_weight(key.weight),
        };
        let language = key.language.as_deref().and_then(|l| CString::new(l).ok());
        // SAFETY: a new pattern, filled with zero-terminated names that it
        // copies; both results of the sort are checked.
        let (pattern, set) = unsafe {
            let pattern = (fc.FcPatternCreate)();
            if pattern.is_null() {
                return None;
            }
            (fc.FcPatternAddString)(pattern, c"family".as_ptr(), family.as_ptr());
            (fc.FcPatternAddInteger)(pattern, c"weight".as_ptr(), weight);
            // Roman or italic.
            (fc.FcPatternAddInteger)(pattern, c"slant".as_ptr(), c_int::from(key.italic) * 100);
            if let Some(language) = &language {
                (fc.FcPatternAddString)(pattern, c"lang".as_ptr(), language.as_ptr());
            }
            (fc.FcConfigSubstitute)(self.config, pattern, 0);
            (fc.FcDefaultSubstitute)(pattern);
            let mut result = 0;
            // Not trimmed: a trimmed list may lack the only font that has a
            // whole cluster, or the one behind a font that cannot be drawn.
            let set = (fc.FcFontSort)(self.config, pattern, 0, std::ptr::null_mut(), &mut result);
            if set.is_null() {
                (fc.FcPatternDestroy)(pattern);
                return None;
            }
            (pattern, set)
        };
        if self.lists.len() >= MAX_LISTS {
            let old = self.lists.remove(0);
            // SAFETY: owned by the entry, which is gone. Faces keep nothing of
            // a list.
            unsafe {
                (fc.FcFontSetDestroy)(old.set);
                (fc.FcPatternDestroy)(old.pattern);
            }
        }
        self.lists.push(List {
            key: key.clone(),
            pattern,
            set,
            faces: HashMap::new(),
        });
        Some(self.lists.len() - 1)
    }

    fn fonts(&self, list: usize) -> &[*mut FcPattern] {
        // SAFETY: the set lives as long as its entry and holds `nfont` patterns.
        unsafe {
            let set = &*self.lists[list].set;
            if set.fonts.is_null() {
                return &[];
            }
            std::slice::from_raw_parts(set.fonts, usize::try_from(set.nfont).unwrap_or(0))
        }
    }

    /// Whether a font can be drawn at any size and has all of `text` that draws.
    fn covers(&self, font: *mut FcPattern, text: &str) -> bool {
        let fc = &self.libraries.fc;
        let mut set = std::ptr::null();
        let mut family: *const c_char = std::ptr::null();
        // SAFETY: a live pattern, and places for the results, which it owns.
        unsafe {
            // A font of last resort has a sign for every character, not the
            // character.
            if (fc.FcPatternGetString)(font, c"family".as_ptr(), 0, &mut family) == 0
                && !family.is_null()
                && CStr::from_ptr(family)
                    .to_bytes()
                    .windows(10)
                    .any(|name| name.eq_ignore_ascii_case(b"lastresort"))
            {
                return false;
            }
            // Some versions do not call a font of colour pictures scalable.
            let is = |name: &CStr| {
                let mut value = 0;
                (fc.FcPatternGetBool)(font, name.as_ptr(), 0, &mut value) == 0 && value != 0
            };
            (is(c"scalable") || is(c"color"))
                && (fc.FcPatternGetCharSet)(font, c"charset".as_ptr(), 0, &mut set) == 0
                && text
                    .chars()
                    .filter(|&c| !is_ignorable(c))
                    .all(|c| (fc.FcCharSetHasChar)(set, u32::from(c)) != 0)
        }
    }

    /// How fontconfig says to open and draw a font of a list.
    fn prepare(&self, list: usize, font: *mut FcPattern) -> Option<FaceKey> {
        let fc = &self.libraries.fc;
        // SAFETY: live patterns. Strings and the matrix belong to the prepared
        // pattern and are copied before it is destroyed.
        unsafe {
            let prepared = (fc.FcFontRenderPrepare)(self.config, self.lists[list].pattern, font);
            if prepared.is_null() {
                return None;
            }
            let string = |name: &CStr| {
                let mut value: *const c_char = std::ptr::null();
                let found = (fc.FcPatternGetString)(prepared, name.as_ptr(), 0, &mut value) == 0;
                (found && !value.is_null()).then(|| CStr::from_ptr(value).to_owned())
            };
            let file = string(c"file");
            let variations = string(c"fontvariations").unwrap_or_default();
            let (mut index, mut embolden) = (0, 0);
            (fc.FcPatternGetInteger)(prepared, c"index".as_ptr(), 0, &mut index);
            if (fc.FcPatternGetBool)(prepared, c"embolden".as_ptr(), 0, &mut embolden) != 0 {
                embolden = 0;
            }
            let mut matrix = std::ptr::null();
            let has_matrix =
                (fc.FcPatternGetMatrix)(prepared, c"matrix".as_ptr(), 0, &mut matrix) == 0;
            let matrix = if has_matrix { matrix.as_ref() } else { None }.and_then(|m| {
                let fixed = [m.xx, m.xy, m.yx, m.yy].map(|v| (v * 65536.0).round() as c_long);
                (fixed != [0x10000, 0, 0, 0x10000]).then_some(fixed)
            });
            (fc.FcPatternDestroy)(prepared);
            Some(FaceKey {
                file: file?,
                index,
                variations,
                embolden: embolden != 0,
                matrix,
            })
        }
    }

    /// Open a face in both libraries, in the same instance.
    fn open(&mut self, key: &FaceKey) -> Option<Face> {
        let Libraries { hb, ft, .. } = self.libraries;
        // SAFETY: zero-terminated names; every object is checked before use and
        // released when a later step fails. A face keeps its blob and a font
        // its face.
        unsafe {
            let blob = (hb.hb_blob_create_from_file)(key.file.as_ptr());
            if (hb.hb_blob_get_length)(blob) == 0 {
                (hb.hb_blob_destroy)(blob);
                return None;
            }
            let face = (hb.hb_face_create)(blob, (key.index & 0xffff) as c_uint);
            (hb.hb_blob_destroy)(blob);
            // A font that HarfBuzz does not read has no glyph for it.
            if (hb.hb_face_get_glyph_count)(face) == 0 {
                (hb.hb_face_destroy)(face);
                return None;
            }
            let font = (hb.hb_font_create)(face);
            (hb.hb_face_destroy)(face);
            (hb.hb_ot_font_set_funcs)(font);
            (hb.hb_font_set_scale)(font, 1000, 1000);
            let mut opened = std::ptr::null_mut();
            let failed = (ft.FT_New_Face)(
                self.freetype,
                key.file.as_ptr(),
                c_long::from(key.index),
                &mut opened,
            ) != 0;
            if failed || opened.is_null() {
                (hb.hb_font_destroy)(font);
                return None;
            }
            let variations: Vec<HbVariation> = key
                .variations
                .to_bytes()
                .split(|&byte| byte == b',')
                .filter_map(|part| {
                    let mut variation = HbVariation { tag: 0, value: 0.0 };
                    let length = c_int::try_from(part.len()).ok()?;
                    let text = part.as_ptr().cast();
                    ((hb.hb_variation_from_string)(text, length, &mut variation) != 0)
                        .then_some(variation)
                })
                .collect();
            if !variations.is_empty() {
                (hb.hb_font_set_variations)(font, variations.as_ptr(), variations.len() as c_uint);
            } else if key.index >> 16 > 0 {
                (hb.hb_font_set_var_named_instance)(font, (key.index >> 16) as c_uint - 1);
            }
            let mut count = 0;
            let coordinates = (hb.hb_font_get_var_coords_normalized)(font, &mut count);
            if count > 0 && !coordinates.is_null() {
                // From 2.14 to 16.16.
                let fixed: Vec<c_long> = std::slice::from_raw_parts(coordinates, count as usize)
                    .iter()
                    .map(|&c| c_long::from(c) * 4)
                    .collect();
                if (ft.FT_Set_Var_Blend_Coordinates)(opened, count, fixed.as_ptr()) != 0 {
                    // The two libraries would draw different instances.
                    (ft.FT_Done_Face)(opened);
                    (hb.hb_font_destroy)(font);
                    return None;
                }
            }
            Some(Face {
                hb: font,
                ft: opened,
                embolden: key.embolden,
                matrix: key
                    .matrix
                    .map(|[xx, xy, yx, yy]| FtMatrix { xx, xy, yx, yy }),
                colored: HashMap::new(),
            })
        }
    }

    /// The number of the face of the font at `at` of a list.
    fn face(&mut self, list: usize, at: usize, font: *mut FcPattern) -> Option<u64> {
        if let Some(&known) = self.lists[list].faces.get(&at) {
            return known;
        }
        let id = self.prepare(list, font).and_then(|key| {
            if let Some(&known) = self.ids.get(&key) {
                return known;
            }
            let id = self.open(&key).map(|face| {
                self.faces.push(face);
                self.faces.len() as u64 - 1
            });
            self.ids.insert(key, id);
            id
        });
        self.lists[list].faces.insert(at, id);
        id
    }

    /// The first face of the list that draws all of `unit`.
    fn choose(&mut self, key: &ListKey, unit: &str, language: Option<&str>) -> Option<u64> {
        let list = self.list(key)?;
        for at in 0..self.fonts(list).len() {
            let font = self.fonts(list)[at];
            if !self.covers(font, unit) {
                continue;
            }
            if let Some(id) = self.face(list, at, font) {
                if self.draws(id, unit, language) {
                    return Some(id);
                }
            }
        }
        None
    }

    /// Whether a font of the list has `c`.
    fn any_covers(&mut self, key: &ListKey, c: char) -> bool {
        let Some(list) = self.list(key) else {
            return false;
        };
        let text = c.encode_utf8(&mut [0; 4]).to_owned();
        self.fonts(list)
            .iter()
            .any(|&font| self.covers(font, &text))
    }

    /// Whether the face has glyphs for `unit` and shows them. A font may list
    /// characters that FreeType cannot read the outlines of, or that only a
    /// newer colour format draws.
    fn draws(&mut self, id: u64, unit: &str, language: Option<&str>) -> bool {
        let key = (id, unit.to_owned());
        if let Some(&known) = self.answers.get(&key) {
            return known;
        }
        let script = unit
            .chars()
            .map(|c| self.script(c))
            .find(|&s| s != HB_SCRIPT_COMMON && s != HB_SCRIPT_INHERITED)
            .unwrap_or(HB_SCRIPT_COMMON);
        let placed = self.shape_piece(id, unit, 0..unit.len(), script, language, false);
        let mut ink = false;
        let answer = placed.iter().all(|placed| {
            let at = unit.get(placed.byte as usize..).unwrap_or_default();
            if placed.glyph == 0 {
                return at.chars().next().is_some_and(is_ignorable);
            }
            if self.colored(id, placed.glyph) {
                ink = true;
                return true;
            }
            self.glyph_outline(id, placed.glyph).is_some_and(|outline| {
                ink |= !outline.is_empty();
                true
            })
        }) && (ink || unit.chars().all(is_blank));
        if self.answers.len() >= MAX_ANSWERS {
            self.answers.clear();
        }
        self.answers.insert(key, answer);
        answer
    }

    fn shape_piece(
        &mut self,
        id: u64,
        text: &str,
        piece: Range<usize>,
        script: u32,
        language: Option<&str>,
        rtl: bool,
    ) -> Vec<Placed> {
        let hb = &self.libraries.hb;
        let (Ok(length), Ok(start), Ok(part)) = (
            c_int::try_from(text.len()),
            c_uint::try_from(piece.start),
            c_int::try_from(piece.len()),
        ) else {
            return Vec::new();
        };
        let font = self.faces[id as usize].hb;
        // SAFETY: the buffer copies the text, of which the length is given. The
        // two lists it returns are as long as it says and are copied before it
        // is destroyed.
        unsafe {
            let buffer = (hb.hb_buffer_create)();
            (hb.hb_buffer_add_utf8)(buffer, text.as_ptr().cast(), length, start, part);
            (hb.hb_buffer_set_direction)(
                buffer,
                if rtl {
                    HB_DIRECTION_RTL
                } else {
                    HB_DIRECTION_LTR
                },
            );
            (hb.hb_buffer_set_script)(buffer, script);
            if let Some(language) = language {
                if let Ok(length) = c_int::try_from(language.len()) {
                    let language = (hb.hb_language_from_string)(language.as_ptr().cast(), length);
                    (hb.hb_buffer_set_language)(buffer, language);
                }
            }
            (hb.hb_buffer_set_flags)(buffer, HB_REMOVE_DEFAULT_IGNORABLES);
            (hb.hb_shape)(font, buffer, std::ptr::null(), 0);
            let (mut infos, mut positions) = (0, 0);
            let info = (hb.hb_buffer_get_glyph_infos)(buffer, &mut infos);
            let position = (hb.hb_buffer_get_glyph_positions)(buffer, &mut positions);
            let placed = if info.is_null() || position.is_null() || infos != positions {
                Vec::new()
            } else {
                std::slice::from_raw_parts(info, infos as usize)
                    .iter()
                    .zip(std::slice::from_raw_parts(position, infos as usize))
                    .map(|(info, position)| Placed {
                        glyph: info.codepoint,
                        byte: info.cluster,
                        advance: position.x_advance,
                        x: position.x_offset,
                        y: position.y_offset,
                    })
                    .collect()
            };
            (hb.hb_buffer_destroy)(buffer);
            placed
        }
    }

    /// `only`: the one face to use, instead of those that fontconfig lists.
    fn shape(&mut self, request: &ShapeRequest<'_>, only: Option<u64>) -> Shaped {
        let text = request.text;
        let language = request.language.and_then(fontconfig_language);
        let key = |emoji| ListKey {
            emoji,
            weight: request.weight,
            italic: request.italic,
            language: language.clone(),
        };
        let mut uncovered = Vec::new();
        // Neighbouring units of one face; `None` for what no font draws.
        let mut segments: Vec<(Option<u64>, Range<usize>)> = Vec::new();
        for unit in self.units(text) {
            let part = &text[unit.bytes.clone()];
            let previous = segments.last().and_then(|segment| segment.0);
            // Spaces, punctuation and digits stay with the face before them.
            let neutral = !unit.emoji
                && part
                    .chars()
                    .all(|c| matches!(self.script(c), HB_SCRIPT_COMMON | HB_SCRIPT_INHERITED));
            let invisible = part.chars().all(is_ignorable);
            let face = match previous {
                _ if only.is_some() => only,
                Some(id)
                    if invisible
                        || neutral
                            && !self.faces[id as usize].has(FT_FACE_FLAG_COLOR)
                            && self.draws(id, part, request.language) =>
                {
                    Some(id)
                }
                _ => self.choose(&key(unit.emoji), part, request.language),
            };
            if face.is_none() {
                let visible = part.char_indices().filter(|&(_, c)| !is_ignorable(c));
                let missing: Vec<usize> = visible
                    .clone()
                    .filter(|&(_, c)| !self.any_covers(&key(unit.emoji), c))
                    .map(|(at, _)| at)
                    .collect();
                // Each has a font, but no one font has them all.
                let missing = if missing.is_empty() {
                    visible.map(|(at, _)| at).collect()
                } else {
                    missing
                };
                uncovered.extend(missing.iter().map(|at| (unit.bytes.start + at) as u32));
            }
            match segments.last_mut() {
                Some((last, bytes)) if *last == face => bytes.end = unit.bytes.end,
                _ => segments.push((face, unit.bytes)),
            }
        }
        let mut pieces = Vec::new();
        for (face, bytes) in segments {
            let Some(id) = face else { continue };
            for (piece, script) in self.scripts(text, bytes) {
                let placed = self.shape_piece(
                    id,
                    text,
                    piece.clone(),
                    script,
                    request.language,
                    request.rtl,
                );
                if placed.is_empty() {
                    uncovered.extend(
                        text[piece.clone()]
                            .char_indices()
                            .filter(|&(_, c)| !is_ignorable(c))
                            .map(|(at, _)| (piece.start + at) as u32),
                    );
                }
                let mut glyphs = Vec::with_capacity(placed.len());
                for placed in placed {
                    if placed.glyph == 0 {
                        let at = text.get(placed.byte as usize..).unwrap_or_default();
                        if at.chars().next().is_some_and(|c| !is_ignorable(c)) {
                            uncovered.push(placed.byte);
                        }
                        continue;
                    }
                    glyphs.push(ShapedGlyph {
                        glyph_id: placed.glyph,
                        byte: placed.byte,
                        advance: placed.advance as f32 / 1000.0,
                        x_offset: placed.x as f32 / 1000.0,
                        y_offset: placed.y as f32 / 1000.0,
                    });
                }
                let split = shaped_text::split_by_color(glyphs, |glyph| self.colored(id, glyph));
                pieces.push(
                    split
                        .into_iter()
                        .map(|(color, glyphs)| ShapedRun {
                            face: FaceId(id),
                            color,
                            glyphs,
                        })
                        .collect::<Vec<_>>(),
                );
            }
        }
        // Pieces came in reading order; what is inside one is visual already.
        if request.rtl {
            pieces.reverse();
        }
        uncovered.sort_unstable();
        uncovered.dedup();
        Shaped {
            runs: pieces.into_iter().flatten().collect(),
            uncovered,
        }
    }

    /// `bytes` cut where the script changes: HarfBuzz shapes one at a time.
    /// Characters of no script of their own go with what is before them.
    fn scripts(&self, text: &str, bytes: Range<usize>) -> Vec<(Range<usize>, u32)> {
        let mut pieces: Vec<(Range<usize>, u32)> = Vec::new();
        for (at, c) in text[bytes.clone()].char_indices() {
            let (at, end) = (bytes.start + at, bytes.start + at + c.len_utf8());
            let script = self.script(c);
            let own = ![HB_SCRIPT_COMMON, HB_SCRIPT_INHERITED, HB_SCRIPT_UNKNOWN].contains(&script);
            match pieces.last_mut() {
                Some((piece, last)) if !own || *last == script => piece.end = end,
                Some((piece, last)) if *last == HB_SCRIPT_COMMON => {
                    (piece.end, *last) = (end, script);
                }
                _ => pieces.push((at..end, if own { script } else { HB_SCRIPT_COMMON })),
            }
        }
        pieces
    }

    /// The face, if it has the glyph.
    fn face_with(&self, id: u64, glyph: u32) -> Option<&Face> {
        let face = self.faces.get(usize::try_from(id).ok()?)?;
        u64::try_from(face.record().num_glyphs)
            .is_ok_and(|count| u64::from(glyph) < count)
            .then_some(face)
    }

    /// The fixed sizes of a font of pictures, the nearest that is not smaller
    /// first; `None` alone for a font that has any size.
    fn strikes(face: &Face, size_px: u32) -> Vec<Option<usize>> {
        let record = face.record();
        let sizes = if face.has(FT_FACE_FLAG_COLOR) && !record.available_sizes.is_null() {
            // SAFETY: FreeType holds that many sizes for as long as the face.
            unsafe {
                std::slice::from_raw_parts(
                    record.available_sizes,
                    usize::try_from(record.num_fixed_sizes).unwrap_or(0),
                )
            }
        } else {
            &[]
        };
        if sizes.is_empty() {
            return vec![None];
        }
        let wanted = size_px as c_long * 64;
        let mut order: Vec<usize> = (0..sizes.len()).collect();
        order.sort_by_key(|&i| {
            let ppem = sizes[i].y_ppem;
            (ppem < wanted, (ppem - wanted).abs())
        });
        order.into_iter().map(Some).collect()
    }

    /// Choose the size to load glyphs at, one of `strikes`, and give its pixels
    /// per em.
    fn set_size(&self, face: &Face, strike: Option<usize>, size_px: u32) -> Option<f32> {
        let ft = &self.libraries.ft;
        // SAFETY: a live face and, for a strike, an index it has.
        unsafe {
            match strike {
                Some(i) => ((ft.FT_Select_Size)(face.ft, i as c_int) == 0)
                    .then(|| (*face.record().available_sizes.add(i)).y_ppem as f32 / 64.0),
                None => {
                    ((ft.FT_Set_Pixel_Sizes)(face.ft, 0, size_px) == 0).then_some(size_px as f32)
                }
            }
        }
    }

    /// Load the coloured bitmap of a glyph, and give its pixels per em. A font
    /// may have a glyph in some of its sizes only, or in a format that FreeType
    /// does not read; FreeType then gives the outline, often empty. The next
    /// size is tried.
    fn load_colored(
        &self,
        face: &Face,
        glyph: u32,
        size_px: u32,
    ) -> Option<(*mut FtGlyphSlotRec, f32)> {
        let flags = FT_LOAD_COLOR | FT_LOAD_RENDER | FT_LOAD_NO_HINTING;
        Self::strikes(face, size_px).into_iter().find_map(|strike| {
            let ppem = self.set_size(face, strike, size_px)?;
            let slot = self.load(face, glyph, flags)?;
            // SAFETY: the slot of a live face, just loaded.
            let bitmap = unsafe { &(*slot).bitmap };
            (bitmap.pixel_mode == FT_PIXEL_MODE_BGRA && bitmap.width > 0 && bitmap.rows > 0)
                .then_some((slot, ppem))
        })
    }

    /// Load a glyph into the face's slot.
    fn load(&self, face: &Face, glyph: u32, flags: i32) -> Option<*mut FtGlyphSlotRec> {
        // SAFETY: a live face; a glyph it does not have is an error.
        let loaded = unsafe { (self.libraries.ft.FT_Load_Glyph)(face.ft, glyph, flags) } == 0;
        let slot = face.record().glyph;
        (loaded && !slot.is_null()).then_some(slot)
    }

    /// Whether the glyph is a picture, or has colour layers.
    fn colored(&mut self, id: u64, glyph: u32) -> bool {
        let Some(face) = self.face_with(id, glyph) else {
            return false;
        };
        if !face.has(FT_FACE_FLAG_COLOR) {
            return false;
        }
        if let Some(&known) = face.colored.get(&glyph) {
            return known;
        }
        let colored = self.painted(face, glyph) || self.load_colored(face, glyph, 32).is_some();
        self.faces[id as usize].colored.insert(glyph, colored);
        colored
    }

    /// Whether the glyph is one of COLR version 1 that can be drawn.
    fn painted(&self, face: &Face, glyph: u32) -> bool {
        let hb = &self.libraries.hb;
        self.libraries.paint.as_ref().is_some_and(|paint| {
            // SAFETY: a live font, whose face it holds.
            unsafe {
                (paint.hb_ot_color_glyph_has_paint)((hb.hb_font_get_face)(face.hb), glyph) != 0
            }
        })
    }

    fn paint(&self, face: &Face, glyph: u32, size: u32) -> Option<Picture> {
        let paint = self.libraries.paint.as_ref()?;
        // SAFETY: a live font, used under the lock that the caller holds, and
        // the callbacks made from the same table.
        let steps = unsafe { fontconfig_paint::steps(paint, self.paint, face.hb, glyph) }?;
        let em = u32::from(face.record().units_per_em);
        if em == 0 {
            return None;
        }
        let mut outlines = PaintOutlines {
            state: self,
            face,
            // From font units to HarfBuzz's 1000 per em.
            units: 1000.0 / em as f32,
        };
        let (frame, pixels) = fontconfig_paint::render(&steps, size as f32, &mut outlines)?;
        fit(
            &pixels,
            frame.width,
            frame.left,
            frame.top,
            size as f32,
            size as f32,
        )
    }

    /// Make the slot's outline bold or slanted, if fontconfig said so.
    fn synthesize(&self, face: &Face, slot: *mut FtGlyphSlotRec, em: u32) {
        let ft = &self.libraries.ft;
        // SAFETY: the outline of the slot, which holds one, and a live matrix.
        unsafe {
            if face.embolden {
                (ft.FT_Outline_Embolden)(&mut (*slot).outline, (em / 24) as c_long);
            }
            if let Some(matrix) = &face.matrix {
                (ft.FT_Outline_Transform)(&(*slot).outline, matrix);
            }
        }
    }

    /// The outline of a glyph that has no colours.
    fn glyph_outline(&self, id: u64, glyph: u32) -> Option<Vec<PathCommand>> {
        let face = self.face_with(id, glyph)?;
        // A font of pictures only has spaces left to give.
        if !face.has(FT_FACE_FLAG_SCALABLE) {
            return Some(Vec::new());
        }
        let slot = self.load(face, glyph, FT_LOAD_NO_SCALE)?;
        // SAFETY: the slot of a live face, just loaded.
        if unsafe { (*slot).format } != FT_GLYPH_FORMAT_OUTLINE {
            return None;
        }
        let em = u32::from(face.record().units_per_em);
        if em == 0 {
            return None;
        }
        self.synthesize(face, slot, em);
        let mut path = Path {
            commands: Vec::new(),
            scale: 1000.0 / em as f32,
        };
        let functions = FtOutlineFuncs {
            move_to,
            line_to,
            conic_to,
            cubic_to,
            shift: 0,
            delta: 0,
        };
        // SAFETY: the callbacks take the `Path` passed here, which outlives
        // the call.
        let failed = unsafe {
            (self.libraries.ft.FT_Outline_Decompose)(
                &mut (*slot).outline,
                &functions,
                (&mut path as *mut Path).cast(),
            )
        } != 0;
        if failed {
            return None;
        }
        if !path.commands.is_empty() {
            path.commands.push(PathCommand::Close);
        }
        Some(path.commands)
    }

    fn picture(&mut self, id: u64, glyph: u32, size_px: u32) -> Option<Picture> {
        let size = size_px.min(MAX_PICTURE_SIZE);
        let face = self.face_with(id, glyph)?;
        if size == 0 {
            return None;
        }
        if self.painted(face, glyph) {
            return self.paint(face, glyph, size);
        }
        let ft = &self.libraries.ft;
        let synthetic = face.embolden || face.matrix.is_some();
        let colored = if face.has(FT_FACE_FLAG_COLOR) {
            self.load_colored(face, glyph, size)
        } else {
            None
        };
        let (slot, ppem) = if let Some(colored) = colored {
            colored
        } else if synthetic && !face.has(FT_FACE_FLAG_COLOR) {
            let ppem = self.set_size(face, None, size)?;
            let slot = self.load(face, glyph, FT_LOAD_NO_BITMAP | FT_LOAD_NO_HINTING)?;
            // Embolden takes 64ths of a pixel.
            self.synthesize(face, slot, size * 64);
            // SAFETY: the slot just loaded; 0 is the grey rendering.
            if unsafe { (ft.FT_Render_Glyph)(slot, 0) } != 0 {
                return None;
            }
            (slot, ppem)
        } else {
            let ppem = self.set_size(face, Self::strikes(face, size)[0], size)?;
            let flags = FT_LOAD_COLOR | FT_LOAD_RENDER | FT_LOAD_NO_HINTING;
            (self.load(face, glyph, flags)?, ppem)
        };
        // SAFETY: the slot of a live face, whose bitmap stays until the next
        // load. Its rows are `pitch` apart, downwards from `buffer`.
        unsafe {
            let slot = &*slot;
            let bitmap = &slot.bitmap;
            let (width, rows) = (bitmap.width as usize, bitmap.rows as usize);
            let bytes = match bitmap.pixel_mode {
                FT_PIXEL_MODE_GRAY => 1,
                FT_PIXEL_MODE_BGRA => 4,
                _ => return None,
            };
            if bitmap.buffer.is_null()
                || width == 0
                || width > MAX_PICTURE_SIDE as usize
                || rows > MAX_PICTURE_SIDE as usize
                || (bitmap.pitch.unsigned_abs() as usize) < width * bytes
            {
                return None;
            }
            let mut pixels = Vec::with_capacity(width * rows);
            for row in 0..rows {
                let start = bitmap.buffer.offset(row as isize * bitmap.pitch as isize);
                let line = std::slice::from_raw_parts(start, width * bytes);
                pixels.extend(line.chunks_exact(bytes).map(|pixel| match *pixel {
                    [b, g, r, a] => [r, g, b, a],
                    // Black, as much as is covered.
                    _ => [0, 0, 0, pixel[0]],
                }));
            }
            fit(
                &pixels,
                width,
                slot.bitmap_left,
                slot.bitmap_top,
                ppem,
                size as f32,
            )
        }
    }
}

/// The glyph outlines that clip the paint of a face.
struct PaintOutlines<'a> {
    state: &'a State,
    face: &'a Face,
    units: f32,
}

impl PaintOutlines<'_> {
    fn outline(&self, glyph: u32) -> Option<*mut FtGlyphSlotRec> {
        let slot = self.state.load(self.face, glyph, FT_LOAD_NO_SCALE)?;
        // SAFETY: the slot of a live face, just loaded.
        (unsafe { (*slot).format } == FT_GLYPH_FORMAT_OUTLINE).then_some(slot)
    }
}

impl Outlines for PaintOutlines<'_> {
    fn bounds(&mut self, glyph: u32) -> Option<[f32; 4]> {
        let slot = self.outline(glyph)?;
        let mut bounds = FtBox::default();
        // SAFETY: the outline just loaded, and a place for its box.
        unsafe { (self.state.libraries.ft.FT_Outline_Get_CBox)(&(*slot).outline, &mut bounds) };
        Some(
            [bounds.x_min, bounds.y_min, bounds.x_max, bounds.y_max]
                .map(|edge| edge as f32 * self.units),
        )
    }

    fn cover(&mut self, glyph: u32, transform: Affine, frame: Frame) -> Option<Vec<u8>> {
        let slot = self.outline(glyph)?;
        let ft = &self.state.libraries.ft;
        let mut coverage = vec![0u8; frame.width * frame.height];
        let [xx, yx, xy, yy, dx, dy] = transform;
        // From font units to 64ths of a pixel, in 16.16.
        let fixed = |v: f32| (f64::from(v * self.units) * 64.0 * 65536.0).round() as c_long;
        let matrix = FtMatrix {
            xx: fixed(xx),
            xy: fixed(xy),
            yx: fixed(yx),
            yy: fixed(yy),
        };
        // The frame's lower left corner becomes the bitmap's.
        let bottom = frame.top - frame.height as i32;
        let x = ((dx - frame.left as f32) * 64.0).round() as c_long;
        let y = ((dy - bottom as f32) * 64.0).round() as c_long;
        let bitmap = FtBitmap {
            rows: frame.height as c_uint,
            width: frame.width as c_uint,
            pitch: frame.width as c_int,
            buffer: coverage.as_mut_ptr(),
            num_grays: 256,
            pixel_mode: FT_PIXEL_MODE_GRAY,
            palette_mode: 0,
            palette: std::ptr::null_mut(),
        };
        // SAFETY: the outline just loaded; the bitmap has a byte for each of
        // its pixels, and FreeType draws inside it only.
        let failed = unsafe {
            (ft.FT_Outline_Transform)(&(*slot).outline, &matrix);
            (ft.FT_Outline_Translate)(&(*slot).outline, x, y);
            (ft.FT_Outline_Get_Bitmap)(self.state.freetype, &mut (*slot).outline, &bitmap)
        } != 0;
        (!failed).then_some(coverage)
    }
}

/// What the callbacks of an outline fill.
struct Path {
    commands: Vec<PathCommand>,
    /// To 1000 per em.
    scale: f32,
}

/// The path and a point of it, as FreeType passes them.
///
/// # Safety
///
/// `path` is the `Path` given to `FT_Outline_Decompose`, borrowed by nothing
/// else during the call.
unsafe fn path<'a>(path: *mut c_void) -> &'a mut Path {
    &mut *path.cast::<Path>()
}

/// # Safety
///
/// `point` is a point FreeType passes to a callback.
unsafe fn scaled(path: &Path, point: *const FtVector) -> (f32, f32) {
    let point = &*point;
    (point.x as f32 * path.scale, point.y as f32 * path.scale)
}

unsafe extern "C" fn move_to(to: *const FtVector, user: *mut c_void) -> c_int {
    let path = path(user);
    let (x, y) = scaled(path, to);
    if !path.commands.is_empty() {
        path.commands.push(PathCommand::Close);
    }
    path.commands.push(PathCommand::MoveTo { x, y });
    0
}

unsafe extern "C" fn line_to(to: *const FtVector, user: *mut c_void) -> c_int {
    let path = path(user);
    let (x, y) = scaled(path, to);
    path.commands.push(PathCommand::LineTo { x, y });
    0
}

unsafe extern "C" fn conic_to(
    control: *const FtVector,
    to: *const FtVector,
    user: *mut c_void,
) -> c_int {
    let path = path(user);
    let ((cx, cy), (x, y)) = (scaled(path, control), scaled(path, to));
    path.commands.push(PathCommand::QuadTo { cx, cy, x, y });
    0
}

unsafe extern "C" fn cubic_to(
    first: *const FtVector,
    second: *const FtVector,
    to: *const FtVector,
    user: *mut c_void,
) -> c_int {
    let path = path(user);
    let ((c1x, c1y), (c2x, c2y)) = (scaled(path, first), scaled(path, second));
    let (x, y) = scaled(path, to);
    path.commands.push(PathCommand::CubicTo {
        c1x,
        c1y,
        c2x,
        c2y,
        x,
        y,
    });
    0
}

pub(crate) fn shape(request: &ShapeRequest<'_>) -> Shaped {
    if request.text.is_empty() {
        return Shaped::default();
    }
    match state() {
        Some(mut state) => state.shape(request, None),
        // Every character is listed, so that each is shown as a box.
        None => Shaped {
            runs: Vec::new(),
            uncovered: request
                .text
                .char_indices()
                .map(|(at, _)| at as u32)
                .collect(),
        },
    }
}

/// What the face lacks is uncovered: it is not taken from another face.
pub(crate) fn shape_in(request: &ShapeRequest<'_>, face: FaceId) -> Option<Shaped> {
    let mut state = state()?;
    let known = usize::try_from(face.0).is_ok_and(|at| at < state.faces.len());
    known.then(|| state.shape(request, Some(face.0)))
}

pub(crate) fn outline(face: FaceId, glyph: u32) -> Option<Vec<PathCommand>> {
    let mut state = state()?;
    if state.colored(face.0, glyph) {
        return None;
    }
    state.glyph_outline(face.0, glyph)
}

pub(crate) fn picture(face: FaceId, glyph: u32, size_px: u32) -> Option<Picture> {
    state()?.picture(face.0, glyph, size_px)
}

pub(crate) fn language() -> Option<String> {
    posix_language(["LC_ALL", "LC_CTYPE", "LANG"].map(|name| std::env::var(name).ok()))
}

pub(crate) fn line_breaks(text: &str, _language: Option<&str>) -> Option<Vec<usize>> {
    let mut soft = Vec::new();
    if text.chars().any(|c| ('\u{e00}'..='\u{e7f}').contains(&c)) {
        let thai = libraries()?.thai.as_ref()?;
        // libthai loads its dictionary at the first call, without a lock.
        static THAI: Mutex<()> = Mutex::new(());
        let _lock = THAI.lock().unwrap_or_else(PoisonError::into_inner);
        soft = thai_flags(text, |run| {
            let mut positions = vec![0; run.len()];
            // SAFETY: `run` ends with a zero, and there is room for as many
            // positions as told.
            let found =
                unsafe { (thai.th_brk)(run.as_ptr(), positions.as_mut_ptr(), positions.len()) };
            positions.truncate(usize::try_from(found).unwrap_or(0));
            positions
                .into_iter()
                .filter_map(|p| usize::try_from(p).ok())
                .collect()
        });
    }
    Some(shaped_text::breaks(text, &soft))
}

/// Whether fontconfig lists a font for every part of `text`: what a test asks
/// before it expects one.
pub(crate) fn has_font(text: &str, language: Option<&str>) -> bool {
    let Some(mut state) = state() else {
        return false;
    };
    let units = state.units(text);
    units.iter().all(|unit| {
        let key = ListKey {
            emoji: unit.emoji,
            weight: 400,
            italic: false,
            language: language.and_then(fontconfig_language),
        };
        let part = &text[unit.bytes.clone()];
        state.list(&key).is_some_and(|list| {
            state
                .fonts(list)
                .iter()
                .any(|&font| state.covers(font, part))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_locale_gives_the_language() {
        let of = |values: [Option<&str>; 3]| posix_language(values.map(|v| v.map(String::from)));
        assert_eq!(
            of([None, None, Some("ja_JP.UTF-8")]).as_deref(),
            Some("ja-JP")
        );
        assert_eq!(
            of([Some(""), Some("sr_RS@latin"), Some("de_DE")]).as_deref(),
            Some("sr-RS")
        );
        for none in ["C", "POSIX", "C.UTF-8"] {
            assert_eq!(of([Some(none), None, Some("de_DE")]), None, "{none}");
        }
        assert_eq!(of([None, None, None]), None);
    }

    #[test]
    fn languages_and_weights_as_fontconfig_names_them() {
        let of = |tag| fontconfig_language(tag);
        assert_eq!(of("zh-Hans").as_deref(), Some("zh-cn"));
        assert_eq!(of("zh-Hant").as_deref(), Some("zh-tw"));
        assert_eq!(of("zh-Hant-HK").as_deref(), Some("zh-hk"));
        assert_eq!(of("ja-JP").as_deref(), Some("ja"));
        assert_eq!(of("not a language"), None);
        assert_eq!(
            [100, 400, 449, 700, 1000].map(fontconfig_weight),
            [0, 80, 80, 200, 210]
        );
    }

    #[test]
    fn a_unit_is_what_one_font_draws() {
        let split = |text: &str| -> Vec<(String, bool)> {
            units(text, |c| c == '\u{301}')
                .into_iter()
                .map(|unit| (text[unit.bytes].to_owned(), unit.emoji))
                .collect()
        };
        let expected = |parts: &[(&str, bool)]| -> Vec<(String, bool)> {
            parts.iter().map(|&(p, e)| (p.to_owned(), e)).collect()
        };
        assert_eq!(
            split("a\u{301}1️⃣👍🏽★😀\u{200d}"),
            expected(&[
                ("a\u{301}", false),
                ("1️⃣", true),
                ("👍🏽", true),
                ("★", false),
                ("😀\u{200d}", true),
            ])
        );
        assert_eq!(split("⌚\u{fe0e}"), expected(&[("⌚\u{fe0e}", false)]));
        assert!(EMOJI_PRESENTATION
            .windows(2)
            .all(|pair| pair[0].1 < pair[1].0));
    }

    #[test]
    fn thai_goes_to_libthai_in_its_own_encoding() {
        // Two runs of Thai, the second after a character of two units.
        let text = "กข a𝄞ค๛";
        let asked = std::cell::RefCell::new(Vec::new());
        let flags = thai_flags(text, |run| {
            asked.borrow_mut().push(run.to_vec());
            vec![1, 9]
        });
        assert_eq!(
            asked.into_inner(),
            [vec![0xa1, 0xa2, 0], vec![0xa4, 0xfb, 0]]
        );
        let set: Vec<usize> = (0..flags.len()).filter(|&unit| flags[unit]).collect();
        assert_eq!(flags.len(), text.encode_utf16().count());
        assert_eq!(set, [1, 7]);
    }

    #[test]
    fn a_larger_bitmap_is_scaled_and_a_smaller_one_kept() {
        let red = [255, 0, 0, 255];
        // Four by four pixels of 8 per em, asked at 4: two by two.
        let picture = fit(&[red; 16], 4, 2, 6, 8.0, 4.0).unwrap();
        assert_eq!((picture.width, picture.height), (4, 4));
        assert_eq!((picture.left, picture.top), (0.0, 1.0));
        assert_eq!((picture.em_width, picture.em_height), (1.0, 1.0));
        let pixel = |x: usize, y: usize| picture.rgba[(y * 4 + x) * 4..][..4].to_vec();
        assert_eq!(
            (pixel(0, 0), pixel(1, 1), pixel(2, 2)),
            (vec![0; 4], red.to_vec(), red.to_vec())
        );
        // Half covered, in premultiplied colour, stays the same red.
        let picture = fit(&[red], 1, 0, 1, 2.0, 1.0).unwrap();
        assert!(picture.rgba.chunks(4).any(|p| p == [255, 0, 0, 64]));
        let kept = fit(&[red; 4], 2, 0, 2, 4.0, 64.0).unwrap();
        assert_eq!((kept.width, kept.em_width), (4, 1.0));
        assert_eq!(fit(&[], 0, 0, 0, 8.0, 8.0), None);
    }
}

/// What `tests/system_text.rs` asks, of this backend and the real libraries of
/// Homebrew.
#[cfg(all(test, target_os = "macos"))]
mod api {
    pub(super) use super::{language, line_breaks, outline, picture, shape, shape_in};
    pub(super) use crate::system_text::*;

    pub(super) const ALWAYS: &[&str] = &[];

    pub(super) fn has_font(tag: &str, text: &str) -> bool {
        super::has_font(text, Some(tag))
    }
}

#[cfg(all(test, target_os = "macos"))]
#[path = "../tests/system_text/properties.rs"]
mod properties;

/// Say that something is not tested here. Where the fonts are installed on
/// purpose, that is a failure.
#[cfg(test)]
fn skip(what: &str, why: &str) {
    assert!(
        std::env::var_os("MIKUI_REQUIRE_SYSTEM_FONTS").is_none(),
        "{what} would be skipped: {why}"
    );
    println!("SKIPPED {what}: {why}");
}

/// What is particular to fontconfig and FreeType, on this machine's fonts.
#[cfg(test)]
mod machine_tests {
    use super::*;

    #[test]
    fn a_text_asked_for_in_one_face_takes_nothing_from_another() {
        let request = |text| ShapeRequest {
            text,
            weight: 400,
            italic: false,
            language: Some("ja"),
            rtl: false,
        };
        if !has_font("日", Some("ja")) {
            return skip("one face", "no Japanese font");
        }
        let face = shape(&request("日")).runs[0].face;
        // No font has the second character; the third is found again.
        let shaped = shape_in(&request("日\u{10FFFD}日"), face).expect("a known face");
        assert_eq!(shaped.uncovered, [3]);
        assert!(shaped.runs.iter().all(|run| run.face == face));
        let bytes: Vec<_> = shaped
            .runs
            .iter()
            .flat_map(|run| run.glyphs.iter().map(|glyph| glyph.byte))
            .collect();
        assert_eq!(bytes, [0, 7]);
    }

    /// The character that has a font is not listed with the mark that has none.
    #[test]
    fn only_what_no_font_has_is_listed_of_a_cluster() {
        let uncovered = |text: &str| {
            let request = ShapeRequest {
                text,
                weight: 400,
                italic: false,
                language: None,
                rtl: false,
            };
            shape(&request).uncovered
        };
        // Marks that few fonts have.
        let marks = ['\u{1abf}', '\u{1ace}', '\u{1e4ec}', '\u{10efd}'];
        let mut tried = 0;
        for mark in marks {
            if uncovered(&mark.to_string()).is_empty() {
                continue;
            }
            for base in ["A", "क"] {
                if !uncovered(base).is_empty() {
                    continue;
                }
                let listed = uncovered(&format!("{base}{mark}"));
                assert_eq!(listed, [base.len() as u32], "{base} {mark:?}");
                tried += 1;
            }
        }
        if tried == 0 {
            skip(
                "a mark that no font has",
                "no libraries, or a font has them all",
            );
        }
    }

    /// Some fonts list characters whose outlines FreeType cannot read, such as
    /// PingFang of macOS. They are not chosen.
    #[test]
    fn a_font_that_gives_no_outline_is_not_chosen() {
        let Some(mut state) = state() else {
            skip("unreadable fonts", "no libraries");
            return;
        };
        let key = ListKey {
            emoji: false,
            weight: 400,
            italic: false,
            language: Some("zh-cn".into()),
        };
        let list = state.list(&key).expect("a list");
        let mut unreadable = Vec::new();
        for at in 0..state.fonts(list).len() {
            let font = state.fonts(list)[at];
            if state.covers(font, "直") {
                if let Some(id) = state.face(list, at, font) {
                    if !state.draws(id, "直", Some("zh-Hans")) {
                        unreadable.push(id);
                    }
                }
            }
        }
        if unreadable.is_empty() {
            println!("no font here gives no outline");
            return;
        }
        let chosen = state.choose(&key, "直", Some("zh-Hans"));
        assert!(chosen.is_none_or(|id| !unreadable.contains(&id)));
    }

    /// Both libraries draw the instance of a variable font that fontconfig
    /// names.
    #[test]
    fn a_variable_font_is_drawn_at_the_weight_asked_for() {
        let Some(mut state) = state() else {
            skip("variable fonts", "no libraries");
            return;
        };
        let key = |weight| ListKey {
            emoji: false,
            weight,
            italic: false,
            language: Some("en".into()),
        };
        let bold = state.list(&key(700)).expect("a list");
        let regular = state.list(&key(400)).expect("a list");
        let mut tried = 0;
        for at in 0..state.fonts(regular).len() {
            let font = state.fonts(regular)[at];
            let fc = &state.libraries.fc;
            let mut variable = 0;
            // SAFETY: a live pattern and a place for the result.
            let found =
                unsafe { (fc.FcPatternGetBool)(font, c"variable".as_ptr(), 0, &mut variable) } == 0;
            if !found || variable == 0 || !state.covers(font, "H") {
                continue;
            }
            let (Some(light), Some(heavy)) =
                (state.prepare(regular, font), state.prepare(bold, font))
            else {
                continue;
            };
            // A font may have no axis of weight.
            if light.variations == heavy.variations {
                continue;
            }
            let outlines: Vec<_> = [light, heavy]
                .iter()
                .filter_map(|key| {
                    let face = state.open(key)?;
                    state.faces.push(face);
                    let id = state.faces.len() as u64 - 1;
                    let placed = state.shape_piece(id, "H", 0..1, HB_SCRIPT_COMMON, None, false);
                    let glyph = placed.first()?.glyph;
                    let outline = state.glyph_outline(id, glyph)?;
                    (!outline.is_empty()).then_some((placed[0].advance, outline))
                })
                .collect();
            if let [light, heavy] = &outlines[..] {
                assert_ne!(light.1, heavy.1);
                tried += 1;
                if tried == 3 {
                    break;
                }
            }
        }
        if tried == 0 {
            // Not a skip where fonts are installed: theirs need not vary.
            println!("no variable font with a weight axis here");
        }
        println!("{tried} variable fonts");
    }
}

/// Fonts with one coloured glyph, made here: no machine can be expected to have
/// them.
#[cfg(test)]
mod painted_font {
    use super::*;

    fn words(values: &[i32]) -> Vec<u8> {
        values
            .iter()
            .flat_map(|&v| (v as u16).to_be_bytes())
            .collect()
    }

    fn longs(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_be_bytes()).collect()
    }

    const UNITS: i32 = 2048;

    type Table = (&'static [u8; 4], Vec<u8>);

    /// U+1F600 is glyph 1, which has no outline; glyph 2 is a square of one em.
    /// `colors` are the tables that give glyph 1 its colours.
    fn font(colors: Vec<Table>) -> Vec<u8> {
        let square = [
            words(&[1, 0, 0, UNITS, UNITS, 3, 0]),
            vec![1; 4],
            words(&[0, UNITS, 0, -UNITS, 0, 0, UNITS, 0]),
        ]
        .concat();
        let cmap = [
            words(&[0, 1, 3, 10]),
            longs(&[12]),
            words(&[12, 0]),
            longs(&[28, 0, 1, 0x1f600, 0x1f600, 1]),
        ]
        .concat();
        let head = [
            longs(&[0x0001_0000, 0, 0, 0x5f0f_3cf5]),
            words(&[0, UNITS]),
            vec![0; 16],
            words(&[0, 0, UNITS, UNITS, 0, 8, 2, 1, 0]),
        ]
        .concat();
        let hhea = [
            longs(&[0x0001_0000]),
            words(&[UNITS, 0, 0, UNITS, 0, 0, UNITS, 1, 0, 0, 0, 0, 0, 0, 0, 3]),
        ]
        .concat();
        let hmtx = words(&[UNITS, 0, UNITS, 0, UNITS, 0]);
        let loca = longs(&[0, 0, 0, square.len() as u32]);
        let maxp = [
            longs(&[0x0001_0000]),
            words(&[3, 4, 1, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0]),
        ]
        .concat();
        let mut tables = colors;
        tables.extend([
            (b"cmap", cmap),
            (b"glyf", square),
            (b"head", head),
            (b"hhea", hhea),
            (b"hmtx", hmtx),
            (b"loca", loca),
            (b"maxp", maxp),
        ]);
        tables.sort_by_key(|table| table.0);
        let count = tables.len() as i32;
        let power = count.ilog2() as i32;
        let range = 16 << power;
        let mut font = [
            longs(&[0x0001_0000]),
            words(&[count, range, power, count * 16 - range]),
        ]
        .concat();
        let mut offset = 12 + 16 * tables.len();
        let mut data = Vec::new();
        for (tag, table) in &tables {
            font.extend_from_slice(*tag);
            font.extend(longs(&[0, offset as u32, table.len() as u32]));
            data.extend_from_slice(table);
            data.resize(data.len().next_multiple_of(4), 0);
            offset = 12 + 16 * tables.len() + data.len();
        }
        font.extend(data);
        font
    }

    /// Glyph 1 paints glyph 2 with a gradient from red on the left to blue on
    /// the right.
    fn gradient() -> Vec<Table> {
        let colr = [
            words(&[1, 0]),
            longs(&[0, 0]),
            words(&[0]),
            longs(&[34, 0, 0, 0, 0]),
            // One base glyph, with its paint just after this list.
            longs(&[1]),
            words(&[1]),
            longs(&[10]),
            // PaintGlyph of glyph 2, then PaintLinearGradient and its line.
            vec![10, 0, 0, 6],
            words(&[2]),
            vec![4, 0, 0, 16],
            words(&[0, 0, UNITS, 0, 0, UNITS]),
            vec![0],
            words(&[2, 0, 0, 0x4000, 0x4000, 1, 0x4000]),
        ]
        .concat();
        let cpal = [
            words(&[0, 2, 1, 2]),
            longs(&[14]),
            words(&[0]),
            vec![0, 0, 255, 255, 255, 0, 0, 255],
        ]
        .concat();
        vec![(b"COLR", colr), (b"CPAL", cpal)]
    }

    /// One opaque red pixel.
    #[rustfmt::skip]
    const PNG: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d,
        0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
        0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00,
        0x10, 0x49, 0x44, 0x41, 0x54, 0x78, 0x01, 0x01, 0x05, 0x00, 0xfa, 0xff,
        0x00, 0xff, 0x00, 0x00, 0xff, 0x05, 0x00, 0x01, 0xff, 0xfa, 0x5c, 0x88,
        0xd1, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60,
        0x82,
    ];

    /// Glyph 1 is a picture at each of these pixels per em, in this format.
    fn pictures(strikes: [(i32, &[u8; 4]); 2]) -> Vec<Table> {
        // The size, the offsets of three glyphs and the end, and the picture.
        let length = 20 + 8 + PNG.len() as u32;
        let mut sbix = [words(&[1, 1]), longs(&[2, 16, 16 + length])].concat();
        for (ppem, format) in strikes {
            sbix.extend(words(&[ppem, 72]));
            sbix.extend(longs(&[20, 20, length, length]));
            sbix.extend(words(&[0, 0]));
            sbix.extend_from_slice(format);
            sbix.extend_from_slice(PNG);
        }
        vec![(b"sbix", sbix)]
    }

    /// The number of the face of such a font.
    fn open(state: &mut State, name: &str, colors: Vec<Table>) -> u64 {
        let file = format!("mikui-{name}-{}.ttf", std::process::id());
        let path = std::env::temp_dir().join(file);
        std::fs::write(&path, font(colors)).expect("a font file");
        let face = state.open(&FaceKey {
            file: CString::new(path.to_str().expect("a path")).expect("a name"),
            index: 0,
            variations: CString::default(),
            embolden: false,
            matrix: None,
        });
        std::fs::remove_file(&path).ok();
        state.faces.push(face.expect("a face"));
        state.faces.len() as u64 - 1
    }

    /// The emoji font of a system may have a glyph in some sizes only, or in a
    /// format of its own that FreeType does not read.
    #[test]
    fn a_picture_missing_in_one_size_is_taken_from_another() {
        let Some(mut state) = state() else {
            super::skip("sizes of pictures", "no libraries");
            return;
        };
        for (name, strikes, ppem) in [
            ("smaller", [(32, b"png "), (40, b"emjc")], 32.0f32),
            ("larger", [(32, b"emjc"), (40, b"png ")], 40.0),
        ] {
            let id = open(&mut state, name, pictures(strikes));
            assert!(state.colored(id, 1), "{name}");
            assert!(state.draws(id, "😀", None), "{name}");
            for size in [32, 40] {
                let picture = state.picture(id, 1, size);
                let picture = picture.unwrap_or_else(|| panic!("{name} at {size}"));
                // One pixel of the size that has it, and the clear edge.
                assert_eq!((picture.width, picture.height), (3, 3), "{name} at {size}");
                let em = 3.0 / ppem.min(size as f32);
                assert!((picture.em_width - em).abs() < 1e-6, "{name} at {size}");
                assert!(picture.rgba.chunks(4).any(|p| p[0] == 255 && p[3] > 0));
            }
        }
        // In no size: not coloured, and no picture.
        let none = pictures([(32, b"emjc"), (40, b"emjc")]);
        let id = open(&mut state, "none", none);
        assert!(!state.colored(id, 1));
        assert_eq!(state.picture(id, 1, 40), None);
    }

    #[test]
    fn a_colr_version_1_glyph_is_painted() {
        let Some(mut state) = state() else {
            super::skip("COLR version 1", "no libraries");
            return;
        };
        if state.paint.is_null() {
            super::skip("COLR version 1", "HarfBuzz is older than 7.0");
            return;
        }
        let id = open(&mut state, "colr", gradient());
        assert!(state.colored(id, 1));
        assert!(!state.colored(id, 2));
        assert!(state.draws(id, "😀", None));
        let picture = state.picture(id, 1, 64).expect("a picture");
        // One em, and the clear edge.
        assert_eq!((picture.width, picture.height), (66, 66));
        assert_eq!((picture.em_width, picture.top), (66.0 / 64.0, 65.0 / 64.0));
        let pixel = |x: usize| picture.rgba[(33 * 66 + x) * 4..][..4].to_vec();
        assert_eq!(pixel(0), [0; 4]);
        let (left, right) = (pixel(1), pixel(64));
        assert!(left[0] > 245 && left[2] < 10 && left[3] == 255, "{left:?}");
        assert!(
            right[2] > 245 && right[0] < 10 && right[3] == 255,
            "{right:?}"
        );
    }
}
