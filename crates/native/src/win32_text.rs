//! [`crate::system_text`] with DirectWrite, and Uniscribe for line breaks.
//! What needs no call to the system is in [`crate::dwrite_text`].
//!
//! Faces are kept for as long as the process lives, because a number handed
//! out for one may be used at any later time. There are few of them.
//!
//! Every call that fails covers nothing: no result, never a panic.

use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::ops::Range;
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use windows::core::{implement, Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{DWRITE_E_NOCOLOR, ERROR_INSUFFICIENT_BUFFER, E_OUTOFMEMORY};
use windows::Win32::Globalization::{
    GetUserPreferredUILanguages, ScriptBreak, ScriptItemize, MUI_LANGUAGE_NAME, SCRIPT_ITEM,
    SCRIPT_LOGATTR,
};
use windows::Win32::Graphics::Direct2D::Common::{
    ID2D1SimplifiedGeometrySink, ID2D1SimplifiedGeometrySink_Impl, D2D1_BEZIER_SEGMENT,
    D2D1_FIGURE_BEGIN, D2D1_FIGURE_END, D2D1_FIGURE_END_CLOSED, D2D1_FILL_MODE, D2D1_PATH_SEGMENT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_TEXTURE_ALIASED_1x1, DWriteCreateFactory, IDWriteFactory2, IDWriteFontFace,
    IDWriteFontFace2, IDWriteFontFace5, IDWriteFontFallback, IDWriteFontFamily,
    IDWriteNumberSubstitution, IDWriteTextAnalysisSink, IDWriteTextAnalysisSink_Impl,
    IDWriteTextAnalysisSource, IDWriteTextAnalysisSource_Impl, IDWriteTextAnalyzer,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_AXIS_VALUE, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE, DWRITE_FONT_STYLE_ITALIC, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_GLYPH_OFFSET, DWRITE_GLYPH_RUN, DWRITE_GRID_FIT_MODE_DISABLED, DWRITE_LINE_BREAKPOINT,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_READING_DIRECTION,
    DWRITE_READING_DIRECTION_LEFT_TO_RIGHT, DWRITE_READING_DIRECTION_RIGHT_TO_LEFT,
    DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC, DWRITE_SCRIPT_ANALYSIS,
    DWRITE_SHAPING_GLYPH_PROPERTIES, DWRITE_SHAPING_TEXT_PROPERTIES,
    DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows_core::OutRef;
use windows_numerics::Vector2;

use crate::dwrite_text::{self, Layer, Placed, Utf16};
use crate::shaped_text;
use crate::system_text::{FaceId, PathCommand, Picture, ShapeRequest, Shaped, ShapedRun};

/// The size lengths are asked at, so they are thousandths of an em.
const EM: f32 = 1000.0;
const MAX_PICTURE_SIZE: u32 = 1024;
/// The palette index of a layer that takes the colour of the text.
const TEXT_COLOR: u16 = 0xFFFF;
const EMOJI_FAMILY: PCWSTR = windows::core::w!("Segoe UI Emoji");

struct System {
    factory: IDWriteFactory2,
    fallback: IDWriteFontFallback,
    analyzer: IDWriteTextAnalyzer,
    /// Segoe UI Emoji, if it is installed.
    emoji: Option<IDWriteFontFamily>,
}

// SAFETY: these come from the shared DirectWrite factory, whose objects may be
// used from any thread. No COM apartment is needed.
unsafe impl Send for System {}
// SAFETY: as above.
unsafe impl Sync for System {}

fn system() -> Option<&'static System> {
    static SYSTEM: OnceLock<Option<System>> = OnceLock::new();
    SYSTEM
        .get_or_init(|| {
            // SAFETY: plain creation calls.
            unsafe {
                let factory: IDWriteFactory2 =
                    DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
                let fallback = factory.GetSystemFontFallback().ok()?;
                let analyzer = factory.CreateTextAnalyzer().ok()?;
                let emoji = emoji_family(&factory);
                Some(System {
                    factory,
                    fallback,
                    analyzer,
                    emoji,
                })
            }
        })
        .as_ref()
}

fn emoji_family(factory: &IDWriteFactory2) -> Option<IDWriteFontFamily> {
    let (mut fonts, mut index, mut exists) = (None, 0, false.into());
    // SAFETY: each result has its place.
    unsafe {
        factory.GetSystemFontCollection(&mut fonts, false).ok()?;
        let fonts = fonts?;
        fonts
            .FindFamilyName(EMOJI_FAMILY, &mut index, &mut exists)
            .ok()?;
        exists.as_bool().then(|| fonts.GetFontFamily(index).ok())?
    }
}

/// What makes two font face objects the same face.
#[derive(Clone, PartialEq, Eq, Hash)]
struct FaceKey {
    /// The file's reference key.
    file: Vec<u8>,
    index: u32,
    simulations: i32,
    /// Axis and value of a variable font.
    axes: Vec<(u32, u32)>,
    scale: u32,
}

#[derive(Clone)]
struct Face {
    face: IDWriteFontFace,
    /// What the system's fallback says to multiply the size by.
    scale: f32,
}

// SAFETY: see `System`.
unsafe impl Send for Face {}

#[derive(Default)]
struct Faces {
    ids: HashMap<FaceKey, u64>,
    list: Vec<Face>,
}

fn faces() -> MutexGuard<'static, Faces> {
    static FACES: OnceLock<Mutex<Faces>> = OnceLock::new();
    // The table is only added to, so it stays good after a panic.
    FACES
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

fn face(id: FaceId) -> Option<Face> {
    faces().list.get(usize::try_from(id.0).ok()?).cloned()
}

fn face_key(face: &IDWriteFontFace, scale: f32) -> Option<FaceKey> {
    // SAFETY: each call gets the room it was told of. The reference key is
    // borrowed from `file` and copied while it lives.
    unsafe {
        let mut count = 0;
        face.GetFiles(&mut count, None).ok()?;
        let mut files = vec![None; count as usize];
        face.GetFiles(&mut count, Some(files.as_mut_ptr())).ok()?;
        let file = files.first()?.as_ref()?;
        let (mut key, mut size) = (std::ptr::null_mut(), 0);
        file.GetReferenceKey(&mut key, &mut size).ok()?;
        if key.is_null() {
            return None;
        }
        let file = std::slice::from_raw_parts(key.cast::<u8>(), size as usize).to_vec();
        let mut axes = Vec::new();
        if let Ok(variable) = face.cast::<IDWriteFontFace5>() {
            let mut values =
                vec![DWRITE_FONT_AXIS_VALUE::default(); variable.GetFontAxisValueCount() as usize];
            variable.GetFontAxisValues(&mut values).ok()?;
            axes = values
                .iter()
                .map(|axis| (axis.axisTag.0, axis.value.to_bits()))
                .collect();
        }
        Some(FaceKey {
            file,
            index: face.GetIndex(),
            simulations: face.GetSimulations().0,
            axes,
            scale: scale.to_bits(),
        })
    }
}

fn register(face: &IDWriteFontFace, scale: f32) -> Option<FaceId> {
    let key = face_key(face, scale)?;
    // One lock over finding and adding, so a face gets one number.
    let mut faces = faces();
    let next = faces.list.len() as u64;
    let id = *faces.ids.entry(key).or_insert(next);
    if id == next {
        faces.list.push(Face {
            face: face.clone(),
            scale,
        });
    }
    Some(FaceId(id))
}

/// The text as DirectWrite reads it.
#[implement(IDWriteTextAnalysisSource)]
struct Source {
    units: Rc<[u16]>,
    /// Ends with a zero.
    locale: Vec<u16>,
    direction: DWRITE_READING_DIRECTION,
}

// The pointers handed out stay good while the source lives.
impl IDWriteTextAnalysisSource_Impl for Source_Impl {
    fn GetTextAtPosition(
        &self,
        position: u32,
        text: *mut *mut u16,
        length: *mut u32,
    ) -> windows::core::Result<()> {
        let rest = self.units.get(position as usize..).unwrap_or_default();
        // SAFETY: DirectWrite gives places for both results.
        unsafe {
            *text = if rest.is_empty() {
                std::ptr::null_mut()
            } else {
                rest.as_ptr().cast_mut()
            };
            *length = rest.len() as u32;
        }
        Ok(())
    }

    fn GetTextBeforePosition(
        &self,
        position: u32,
        text: *mut *mut u16,
        length: *mut u32,
    ) -> windows::core::Result<()> {
        let before = self.units.get(..position as usize).unwrap_or_default();
        // SAFETY: as above.
        unsafe {
            *text = if before.is_empty() {
                std::ptr::null_mut()
            } else {
                before.as_ptr().cast_mut()
            };
            *length = before.len() as u32;
        }
        Ok(())
    }

    fn GetParagraphReadingDirection(&self) -> DWRITE_READING_DIRECTION {
        self.direction
    }

    fn GetLocaleName(
        &self,
        position: u32,
        length: *mut u32,
        locale: *mut *mut u16,
    ) -> windows::core::Result<()> {
        // SAFETY: as above.
        unsafe {
            *length = (self.units.len() as u32).saturating_sub(position);
            *locale = self.locale.as_ptr().cast_mut();
        }
        Ok(())
    }

    fn GetNumberSubstitution(
        &self,
        position: u32,
        length: *mut u32,
        substitution: OutRef<'_, IDWriteNumberSubstitution>,
    ) -> windows::core::Result<()> {
        // SAFETY: as above.
        unsafe { *length = (self.units.len() as u32).saturating_sub(position) };
        substitution.write(None)
    }
}

type Scripts = Rc<RefCell<Vec<(Range<usize>, DWRITE_SCRIPT_ANALYSIS)>>>;

/// Takes what `AnalyzeScript` finds.
#[implement(IDWriteTextAnalysisSink)]
struct Sink {
    scripts: Scripts,
    /// One byte for each unit, from `AnalyzeLineBreakpoints`.
    breaks: Rc<RefCell<Vec<u8>>>,
}

impl IDWriteTextAnalysisSink_Impl for Sink_Impl {
    fn SetScriptAnalysis(
        &self,
        position: u32,
        length: u32,
        analysis: *const DWRITE_SCRIPT_ANALYSIS,
    ) -> windows::core::Result<()> {
        // SAFETY: DirectWrite gives one analysis, good for this call.
        if let Some(analysis) = unsafe { analysis.as_ref() } {
            let start = position as usize;
            self.scripts
                .borrow_mut()
                .push((start..start + length as usize, *analysis));
        }
        Ok(())
    }

    fn SetLineBreakpoints(
        &self,
        _: u32,
        length: u32,
        points: *const DWRITE_LINE_BREAKPOINT,
    ) -> windows::core::Result<()> {
        if !points.is_null() {
            // SAFETY: DirectWrite gives `length` of them, good for this call.
            let points = unsafe { std::slice::from_raw_parts(points, length as usize) };
            self.breaks
                .borrow_mut()
                .extend(points.iter().map(|point| point._bitfield));
        }
        Ok(())
    }

    fn SetBidiLevel(&self, _: u32, _: u32, _: u8, _: u8) -> windows::core::Result<()> {
        Ok(())
    }

    fn SetNumberSubstitution(
        &self,
        _: u32,
        _: u32,
        _: windows_core::Ref<'_, IDWriteNumberSubstitution>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn source(utf16: &Utf16, language: Option<&str>, rtl: bool) -> IDWriteTextAnalysisSource {
    Source {
        units: utf16.units.as_slice().into(),
        locale: wide(dwrite_text::locale(language)),
        direction: if rtl {
            DWRITE_READING_DIRECTION_RIGHT_TO_LEFT
        } else {
            DWRITE_READING_DIRECTION_LEFT_TO_RIGHT
        },
    }
    .into()
}

/// Units of a text, with their font and its scale; `None` for no font.
struct Part {
    units: Range<usize>,
    font: Option<(IDWriteFontFace, f32)>,
    /// An emoji sequence, which is never divided.
    sequence: bool,
}

fn weight(request: &ShapeRequest<'_>) -> DWRITE_FONT_WEIGHT {
    DWRITE_FONT_WEIGHT(i32::from(request.weight.clamp(1, 999)))
}

fn style(request: &ShapeRequest<'_>) -> DWRITE_FONT_STYLE {
    if request.italic {
        DWRITE_FONT_STYLE_ITALIC
    } else {
        DWRITE_FONT_STYLE_NORMAL
    }
}

/// The emoji font, if it has every character of `sequence` that draws. It is
/// asked by name: the fallback can give the digit of a keycap a font of text,
/// in which the sequence is no picture.
fn emoji_font(
    system: &System,
    sequence: &str,
    request: &ShapeRequest<'_>,
) -> Option<(IDWriteFontFace, f32)> {
    // SAFETY: plain calls on live objects.
    unsafe {
        let font = system
            .emoji
            .as_ref()?
            .GetFirstMatchingFont(weight(request), DWRITE_FONT_STRETCH_NORMAL, style(request))
            .ok()?;
        let whole = sequence
            .chars()
            .filter(|&c| !shaped_text::is_ignorable(c))
            .all(|c| font.HasCharacter(c.into()).is_ok_and(|has| has.as_bool()));
        if !whole {
            return None;
        }
        Some((font.CreateFontFace().ok()?, 1.0))
    }
}

/// The fonts that cover the units `range`, in reading order.
fn map(
    system: &System,
    source: &IDWriteTextAnalysisSource,
    range: Range<usize>,
    family: PCWSTR,
    request: &ShapeRequest<'_>,
) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut start = range.start;
    while start < range.end {
        let (mut length, mut font, mut scale) = (0, None, 1.0);
        // SAFETY: `source` and `family` live across the call, and the three
        // results have their places.
        let mapped = unsafe {
            system.fallback.MapCharacters(
                source,
                start as u32,
                (range.end - start) as u32,
                None,
                family,
                weight(request),
                style(request),
                DWRITE_FONT_STRETCH_NORMAL,
                &mut length,
                &mut font,
                &mut scale,
            )
        };
        if mapped.is_err() || length == 0 {
            parts.push(Part {
                units: start..range.end,
                font: None,
                sequence: false,
            });
            break;
        }
        let end = range.end.min(start + length as usize);
        // SAFETY: a plain call on a live font.
        let face = font.and_then(|font| unsafe { font.CreateFontFace() }.ok());
        parts.push(Part {
            units: start..end,
            font: face.map(|face| (face, scale)),
            sequence: false,
        });
        start = end;
    }
    parts
}

/// The fonts of a whole text. An emoji sequence is set in one font.
fn fonts(
    system: &System,
    source: &IDWriteTextAnalysisSource,
    utf16: &Utf16,
    request: &ShapeRequest<'_>,
) -> Vec<Part> {
    let mut parts = Vec::new();
    for (range, sequence) in dwrite_text::segments(request.text, utf16) {
        if sequence {
            let bytes = utf16.byte(range.start) as usize..utf16.byte(range.end) as usize;
            let font = emoji_font(system, &request.text[bytes], request).or_else(|| {
                map(system, source, range.clone(), EMOJI_FAMILY, request)
                    .into_iter()
                    .find_map(|part| part.font)
            });
            parts.push(Part {
                units: range,
                font,
                sequence: true,
            });
        } else {
            let family = windows::core::w!("Segoe UI");
            parts.extend(map(system, source, range, family, request));
        }
    }
    parts
}

/// The glyphs of the units `piece`: their clusters and places, in reading
/// order.
fn shape_piece(
    system: &System,
    units: &[u16],
    face: &IDWriteFontFace,
    scale: f32,
    analysis: &DWRITE_SCRIPT_ANALYSIS,
    locale: &[u16],
    rtl: bool,
) -> Option<(Vec<u16>, Vec<Placed>)> {
    let length = units.len() as u32;
    let text = PCWSTR(units.as_ptr());
    let locale = PCWSTR(locale.as_ptr());
    let mut clusters = vec![0u16; units.len()];
    let mut text_properties = vec![DWRITE_SHAPING_TEXT_PROPERTIES::default(); units.len()];
    let mut room = units.len() * 3 / 2 + 16;
    let (glyphs, properties) = loop {
        let mut glyphs = vec![0u16; room];
        let mut properties = vec![DWRITE_SHAPING_GLYPH_PROPERTIES::default(); room];
        let mut count = 0;
        // SAFETY: the buffers for the text have `length` places and those for
        // glyphs `room`, as told.
        let shaped = unsafe {
            system.analyzer.GetGlyphs(
                text,
                length,
                face,
                false,
                rtl,
                analysis,
                locale,
                None,
                None,
                None,
                0,
                room as u32,
                clusters.as_mut_ptr(),
                text_properties.as_mut_ptr(),
                glyphs.as_mut_ptr(),
                properties.as_mut_ptr(),
                &mut count,
            )
        };
        match shaped {
            Ok(()) => {
                glyphs.truncate(count as usize);
                properties.truncate(count as usize);
                break (glyphs, properties);
            }
            Err(error)
                if error.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult()
                    && room < usize::from(u16::MAX) =>
            {
                room *= 2;
            }
            Err(_) => return None,
        }
    };
    let mut advances = vec![0.0f32; glyphs.len()];
    let mut offsets = vec![DWRITE_GLYPH_OFFSET::default(); glyphs.len()];
    // SAFETY: the same text and glyphs, with a place for each glyph's results.
    unsafe {
        system
            .analyzer
            .GetGlyphPlacements(
                text,
                clusters.as_ptr(),
                text_properties.as_mut_ptr(),
                length,
                glyphs.as_ptr(),
                properties.as_ptr(),
                glyphs.len() as u32,
                face,
                EM * scale,
                false,
                rtl,
                analysis,
                locale,
                None,
                None,
                0,
                advances.as_mut_ptr(),
                offsets.as_mut_ptr(),
            )
            .ok()?;
    }
    let placed = glyphs
        .into_iter()
        .zip(advances)
        .zip(offsets)
        .map(|((glyph, advance), offset)| Placed {
            glyph,
            advance,
            along: offset.advanceOffset,
            up: offset.ascenderOffset,
        })
        .collect();
    Some((clusters, placed))
}

/// Call `use_run` with one glyph of `face` as a glyph run.
fn with_glyph_run<T>(
    face: &IDWriteFontFace,
    em: f32,
    glyph: u16,
    use_run: impl FnOnce(&DWRITE_GLYPH_RUN) -> T,
) -> T {
    let advance = 0.0f32;
    let offset = DWRITE_GLYPH_OFFSET::default();
    let mut run = DWRITE_GLYPH_RUN {
        fontFace: ManuallyDrop::new(Some(face.clone())),
        fontEmSize: em,
        glyphCount: 1,
        glyphIndices: &glyph,
        glyphAdvances: &advance,
        glyphOffsets: &offset,
        isSideways: false.into(),
        bidiLevel: 0,
    };
    let result = use_run(&run);
    // SAFETY: the clone above, dropped once.
    unsafe { ManuallyDrop::drop(&mut run.fontFace) };
    result
}

fn is_color_font(face: &IDWriteFontFace) -> bool {
    face.cast::<IDWriteFontFace2>()
        // SAFETY: a plain call on a live face.
        .is_ok_and(|face| unsafe { face.IsColorFont() }.as_bool())
}

/// Whether the glyph has colour layers.
fn has_color(system: &System, face: &IDWriteFontFace, glyph: u16) -> bool {
    with_glyph_run(face, EM, glyph, |run| {
        // SAFETY: `run` and what it points to live across the call.
        unsafe {
            system.factory.TranslateColorGlyphRun(
                0.0,
                0.0,
                run,
                None,
                DWRITE_MEASURING_MODE_NATURAL,
                None,
                0,
            )
        }
        .is_ok()
    })
}

pub(crate) fn shape(request: &ShapeRequest<'_>) -> Shaped {
    // A failed call covers nothing, and says so.
    try_shape(request, None).unwrap_or_else(|| Shaped {
        runs: Vec::new(),
        uncovered: request
            .text
            .char_indices()
            .map(|(at, _)| at as u32)
            .collect(),
    })
}

/// What the face lacks is uncovered: it is not taken from another face.
pub(crate) fn shape_in(request: &ShapeRequest<'_>, id: FaceId) -> Option<Shaped> {
    try_shape(request, Some(face(id)?))
}

/// `only`: the one face to use, instead of those of the system's fallback.
fn try_shape(request: &ShapeRequest<'_>, only: Option<Face>) -> Option<Shaped> {
    if request.text.is_empty() {
        return Some(Shaped::default());
    }
    let system = system()?;
    let utf16 = Utf16::new(request.text);
    let mut language = request.language;
    let mut text_source = source(&utf16, language, request.rtl);
    let scripts = Scripts::default();
    let sink: IDWriteTextAnalysisSink = Sink {
        scripts: Rc::clone(&scripts),
        breaks: Rc::default(),
    }
    .into();
    // SAFETY: source and sink live across the call.
    unsafe {
        system
            .analyzer
            .AnalyzeScript(&text_source, 0, utf16.units.len() as u32, &sink)
            .ok()?;
    }
    let mut scripts = scripts.take();
    scripts.sort_by_key(|(range, _)| range.start);

    let mut parts = match only {
        Some(Face { face, scale }) => dwrite_text::segments(request.text, &utf16)
            .into_iter()
            .map(|(units, sequence)| Part {
                units,
                font: Some((face.clone(), scale)),
                sequence,
            })
            .collect(),
        None => fonts(system, &text_source, &utf16, request),
    };
    // A locale that the system does not take must not hide its fonts.
    if language.is_some() && parts.iter().all(|part| part.font.is_none()) {
        language = None;
        text_source = source(&utf16, language, request.rtl);
        parts = fonts(system, &text_source, &utf16, request);
    }

    let locale = wide(dwrite_text::locale(language));
    let mut pieces = Vec::new();
    let mut uncovered = Vec::new();
    for part in parts {
        let Some((font, scale)) = part.font else {
            dwrite_text::lacking(request.text, &utf16, part.units, &mut uncovered);
            continue;
        };
        let Some(id) = register(&font, scale) else {
            dwrite_text::lacking(request.text, &utf16, part.units, &mut uncovered);
            continue;
        };
        for (script, analysis) in &scripts {
            let units = &part.units;
            let both = if !part.sequence {
                units.start.max(script.start)..units.end.min(script.end)
            } else if script.contains(&units.start) {
                units.clone()
            } else {
                continue;
            };
            for piece in dwrite_text::pieces(&utf16.units, both) {
                let shaped = shape_piece(
                    system,
                    &utf16.units[piece.clone()],
                    &font,
                    scale,
                    analysis,
                    &locale,
                    request.rtl,
                );
                let Some((clusters, placed)) = shaped else {
                    dwrite_text::lacking(request.text, &utf16, piece, &mut uncovered);
                    continue;
                };
                let glyphs = dwrite_text::assemble(
                    request.text,
                    &utf16,
                    piece.start,
                    &clusters,
                    &placed,
                    request.rtl,
                    &mut uncovered,
                );
                // A font without any colour is asked once, not for each glyph.
                let colored = is_color_font(&font);
                let split = shaped_text::split_by_color(glyphs, |glyph| {
                    colored && has_color(system, &font, glyph as u16)
                });
                pieces.push(
                    split
                        .into_iter()
                        .map(|(color, glyphs)| ShapedRun {
                            face: id,
                            color,
                            glyphs,
                        })
                        .collect::<Vec<_>>(),
                );
            }
        }
    }
    // Pieces came in reading order; what is inside one is visual already.
    if request.rtl {
        pieces.reverse();
    }
    uncovered.sort_unstable();
    uncovered.dedup();
    let runs = pieces.into_iter().flatten().collect();
    Some(Shaped { runs, uncovered })
}

/// The face and the glyph as DirectWrite names it, if the face has it.
fn glyph_of(id: FaceId, glyph: u32) -> Option<(Face, u16)> {
    let face = face(id)?;
    let glyph = u16::try_from(glyph).ok()?;
    // SAFETY: a plain call on a live face.
    let count = unsafe { face.face.GetGlyphCount() };
    (glyph < count).then_some((face, glyph))
}

/// Takes the figures of an outline. DirectWrite's y goes down.
#[implement(ID2D1SimplifiedGeometrySink)]
struct Outline {
    commands: Rc<RefCell<Vec<PathCommand>>>,
}

impl ID2D1SimplifiedGeometrySink_Impl for Outline_Impl {
    fn SetFillMode(&self, _: D2D1_FILL_MODE) {}

    fn SetSegmentFlags(&self, _: D2D1_PATH_SEGMENT) {}

    fn BeginFigure(&self, start: &Vector2, _: D2D1_FIGURE_BEGIN) {
        self.commands.borrow_mut().push(PathCommand::MoveTo {
            x: start.X,
            y: -start.Y,
        });
    }

    fn AddLines(&self, points: *const Vector2, count: u32) {
        if points.is_null() {
            return;
        }
        // SAFETY: DirectWrite gives `count` points, good for this call.
        let points = unsafe { std::slice::from_raw_parts(points, count as usize) };
        self.commands
            .borrow_mut()
            .extend(points.iter().map(|point| PathCommand::LineTo {
                x: point.X,
                y: -point.Y,
            }));
    }

    fn AddBeziers(&self, beziers: *const D2D1_BEZIER_SEGMENT, count: u32) {
        if beziers.is_null() {
            return;
        }
        // SAFETY: as above.
        let beziers = unsafe { std::slice::from_raw_parts(beziers, count as usize) };
        self.commands
            .borrow_mut()
            .extend(beziers.iter().map(|bezier| PathCommand::CubicTo {
                c1x: bezier.point1.X,
                c1y: -bezier.point1.Y,
                c2x: bezier.point2.X,
                c2y: -bezier.point2.Y,
                x: bezier.point3.X,
                y: -bezier.point3.Y,
            }));
    }

    fn EndFigure(&self, end: D2D1_FIGURE_END) {
        if end == D2D1_FIGURE_END_CLOSED {
            self.commands.borrow_mut().push(PathCommand::Close);
        }
    }

    fn Close(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

pub(crate) fn outline(id: FaceId, glyph: u32) -> Option<Vec<PathCommand>> {
    let (face, glyph) = glyph_of(id, glyph)?;
    // A colour glyph is a picture.
    if has_color(system()?, &face.face, glyph) {
        return None;
    }
    let commands = Rc::new(RefCell::new(Vec::new()));
    let sink: ID2D1SimplifiedGeometrySink = Outline {
        commands: Rc::clone(&commands),
    }
    .into();
    // SAFETY: one glyph index and the sink live across the call.
    unsafe {
        face.face
            .GetGlyphRunOutline(EM * face.scale, &glyph, None, None, 1, false, false, &sink)
            .ok()?;
    }
    Some(commands.take())
}

/// How much of each pixel one glyph run covers, painted in `color`; `None`
/// when a call fails.
fn layer(
    system: &System,
    run: &DWRITE_GLYPH_RUN,
    x: f32,
    y: f32,
    color: [f32; 4],
) -> Option<Layer> {
    // SAFETY: `run` and what it points to live across the calls, and the
    // texture has a byte for each pixel of its bounds.
    unsafe {
        let analysis = system
            .factory
            .CreateGlyphRunAnalysis(
                run,
                None,
                DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
                DWRITE_MEASURING_MODE_NATURAL,
                DWRITE_GRID_FIT_MODE_DISABLED,
                DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                x,
                y,
            )
            .ok()?;
        // With grayscale antialiasing this texture has one byte per pixel.
        let bounds = analysis
            .GetAlphaTextureBounds(DWRITE_TEXTURE_ALIASED_1x1)
            .ok()?;
        let width = u32::try_from(bounds.right - bounds.left).ok()?;
        let height = u32::try_from(bounds.bottom - bounds.top).ok()?;
        if width > 4096 || height > 4096 {
            return None;
        }
        let mut coverage = vec![0u8; width as usize * height as usize];
        if !coverage.is_empty() {
            analysis
                .CreateAlphaTexture(DWRITE_TEXTURE_ALIASED_1x1, &bounds, &mut coverage)
                .ok()?;
        }
        Some(Layer {
            left: bounds.left,
            top: bounds.top,
            width,
            coverage,
            color,
        })
    }
}

/// The colour layers of a glyph, or the glyph itself in black.
fn layers(system: &System, run: &DWRITE_GLYPH_RUN) -> Option<Vec<Layer>> {
    const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
    // SAFETY: `run` lives across the call.
    let colors = unsafe {
        system.factory.TranslateColorGlyphRun(
            0.0,
            0.0,
            run,
            None,
            DWRITE_MEASURING_MODE_NATURAL,
            None,
            0,
        )
    };
    let colors = match colors {
        Ok(colors) => colors,
        Err(error) if error.code() == DWRITE_E_NOCOLOR => {
            return Some(vec![layer(system, run, 0.0, 0.0, BLACK)?]);
        }
        Err(_) => return None,
    };
    let mut layers = Vec::new();
    // SAFETY: each run is borrowed from the enumerator until it moves on.
    unsafe {
        while colors.MoveNext().ok()?.as_bool() {
            let part = colors.GetCurrentRun().ok()?.as_ref()?;
            let color = if part.paletteIndex == TEXT_COLOR {
                BLACK
            } else {
                let color = part.runColor;
                [color.r, color.g, color.b, color.a]
            };
            layers.push(layer(
                system,
                &part.glyphRun,
                part.baselineOriginX,
                part.baselineOriginY,
                color,
            )?);
        }
    }
    Some(layers)
}

pub(crate) fn picture(id: FaceId, glyph: u32, size_px: u32) -> Option<Picture> {
    let (face, glyph) = glyph_of(id, glyph)?;
    if size_px == 0 {
        return None;
    }
    let system = system()?;
    let size = size_px.min(MAX_PICTURE_SIZE) as f32;
    let layers = with_glyph_run(&face.face, size * face.scale, glyph, |run| {
        layers(system, run)
    })?;
    dwrite_text::compose(&layers, size)
}

pub(crate) fn language() -> Option<String> {
    let (mut count, mut length) = (0, 0);
    // SAFETY: the first call asks the length of the list, the second fills a
    // buffer of that length.
    unsafe {
        GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut length).ok()?;
        let mut list = vec![0u16; length as usize];
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            Some(PWSTR(list.as_mut_ptr())),
            &mut length,
        )
        .ok()?;
        dwrite_text::first_string(&list)
    }
}

/// Uniscribe, which divides Thai, Lao and Khmer into words. In the one Thai text
/// compared, `AnalyzeLineBreakpoints` of DirectWrite gives the same breaks.
pub(crate) fn line_breaks(text: &str, _language: Option<&str>) -> Option<Vec<usize>> {
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.is_empty() {
        return Some(Vec::new());
    }
    let mut room = 16;
    let (items, count) = loop {
        // One place more than the call is told of: it ends the list.
        let mut items = vec![SCRIPT_ITEM::default(); room + 1];
        let mut count = 0;
        // SAFETY: `items` has one place more than the slice given.
        let found = unsafe { ScriptItemize(&units, None, None, &mut items[..room], &mut count) };
        match found {
            Ok(()) => break (items, usize::try_from(count).ok()?),
            Err(error) if error.code() == E_OUTOFMEMORY && room <= units.len() => room *= 2,
            Err(_) => return None,
        }
    };
    let mut soft = vec![false; units.len()];
    for pair in items.get(..=count)?.windows(2) {
        let start = usize::try_from(pair[0].iCharPos).ok()?;
        let end = usize::try_from(pair[1].iCharPos).ok()?;
        let part = units.get(start..end)?;
        if part.is_empty() {
            continue;
        }
        let mut attributes = vec![SCRIPT_LOGATTR::default(); part.len()];
        // SAFETY: a place for each unit of `part`.
        unsafe {
            ScriptBreak(
                PCWSTR(part.as_ptr()),
                i32::try_from(part.len()).ok()?,
                &pair[0].a,
                attributes.as_mut_ptr(),
            )
            .ok()?;
        }
        // The first unit of an item is flagged whatever stands before it.
        for (soft, attribute) in soft[start..end].iter_mut().zip(attributes).skip(1) {
            *soft = attribute._bitfield & 1 != 0;
        }
    }
    Some(shaped_text::breaks(text, &soft))
}

/// Whether the system has a font for every part of `text`: what a test asks
/// before it expects one.
pub(crate) fn has_font(text: &str, language: Option<&str>) -> bool {
    let request = ShapeRequest {
        text,
        weight: 400,
        italic: false,
        language,
        rtl: false,
    };
    let utf16 = Utf16::new(text);
    system().is_some_and(|system| {
        let source = source(&utf16, language, false);
        fonts(system, &source, &utf16, &request)
            .iter()
            .all(|part| part.font.is_some())
    })
}

/// Where `AnalyzeLineBreakpoints` of DirectWrite lets a line start, in bytes:
/// for a test to show next to [`line_breaks`].
pub(crate) fn directwrite_breaks(text: &str) -> Option<Vec<usize>> {
    let system = system()?;
    let utf16 = Utf16::new(text);
    let breaks = Rc::<RefCell<Vec<u8>>>::default();
    let sink: IDWriteTextAnalysisSink = Sink {
        scripts: Scripts::default(),
        breaks: Rc::clone(&breaks),
    }
    .into();
    // SAFETY: source and sink live across the call.
    unsafe {
        system
            .analyzer
            .AnalyzeLineBreakpoints(
                &source(&utf16, Some("th"), false),
                0,
                utf16.units.len() as u32,
                &sink,
            )
            .ok()?;
    }
    // The lowest two bits say what holds before the unit: 1 is "may break".
    let breaks = breaks.borrow();
    Some(
        (1..breaks.len())
            .filter(|&unit| breaks[unit] & 3 == 1)
            .map(|unit| utf16.byte(unit) as usize)
            .collect(),
    )
}
