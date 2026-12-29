//! [`crate::system_text`] with Core Text and Core Graphics, by hand-written
//! `extern "C"`: these are C interfaces, so no Objective-C is involved.
//!
//! Ownership follows Core Foundation's rule. What a `Create` or `Copy`
//! function returns is owned and held in a [`Cf`], which releases it once.
//! What a `Get` function returns is borrowed from its owner and never
//! released. Faces and base fonts are the exception: they are kept for as
//! long as the process lives, because a number handed out for a face may be
//! used at any later time. There are few of them.

use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::{null, NonNull};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use crate::system_text::{
    FaceId, PathCommand, Picture, ShapeRequest, Shaped, ShapedGlyph, ShapedRun,
};

type CFTypeRef = *const c_void;
type CFIndex = isize;

#[repr(C)]
#[derive(Clone, Copy)]
struct CFRange {
    location: CFIndex,
    length: CFIndex,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGAffineTransform {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    tx: f64,
    ty: f64,
}

#[repr(C)]
struct CGPathElement {
    kind: i32,
    points: *const CGPoint,
}

const NUMBER_SINT32: CFIndex = 3;
const NUMBER_SINT64: CFIndex = 4;
const NUMBER_DOUBLE: CFIndex = 13;
const TOKENIZER_UNIT_LINE_BREAK: usize = 3;
const TRAIT_ITALIC: u32 = 1 << 0;
const TRAIT_COLOR_GLYPHS: u32 = 1 << 13;
/// `kCGImageAlphaPremultipliedLast` in the default byte order: R, G, B, A.
const BITMAP_RGBA_PREMULTIPLIED: u32 = 1;
/// The glyph Core Text leaves where shaping removed one.
const DELETED_GLYPH: u16 = 0xFFFF;

/// The size of every kept font, so its lengths are thousandths of an em.
const EM: f64 = 1000.0;
/// Colour fonts do not scale linearly; this is the size their advances are
/// read at, and where their pictures are placed.
const COLOR_ADVANCE_SIZE: f64 = 16.0;
const MAX_PICTURE_SIZE: u32 = 1024;
const MAX_PICTURE_SIDE: f64 = 4096.0;

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;
    static kCFBooleanTrue: CFTypeRef;

    fn CFRetain(value: CFTypeRef) -> CFTypeRef;
    fn CFRelease(value: CFTypeRef);
    fn CFStringCreateWithCharacters(alloc: CFTypeRef, chars: *const u16, len: CFIndex)
        -> CFTypeRef;
    fn CFStringGetLength(string: CFTypeRef) -> CFIndex;
    fn CFStringGetCharacters(string: CFTypeRef, range: CFRange, buffer: *mut u16);
    fn CFNumberCreate(alloc: CFTypeRef, kind: CFIndex, value: *const c_void) -> CFTypeRef;
    fn CFNumberGetValue(number: CFTypeRef, kind: CFIndex, value: *mut c_void) -> u8;
    fn CFDictionaryCreate(
        alloc: CFTypeRef,
        keys: *const CFTypeRef,
        values: *const CFTypeRef,
        count: CFIndex,
        key_callbacks: *const u8,
        value_callbacks: *const u8,
    ) -> CFTypeRef;
    fn CFDictionaryGetValue(dictionary: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
    fn CFDictionaryGetCount(dictionary: CFTypeRef) -> CFIndex;
    fn CFDictionaryGetKeysAndValues(
        dictionary: CFTypeRef,
        keys: *mut CFTypeRef,
        values: *mut CFTypeRef,
    );
    fn CFArrayGetCount(array: CFTypeRef) -> CFIndex;
    fn CFArrayGetValueAtIndex(array: CFTypeRef, index: CFIndex) -> CFTypeRef;
    fn CFAttributedStringCreate(
        alloc: CFTypeRef,
        string: CFTypeRef,
        attributes: CFTypeRef,
    ) -> CFTypeRef;
    fn CFLocaleCreate(alloc: CFTypeRef, identifier: CFTypeRef) -> CFTypeRef;
    fn CFLocaleCopyPreferredLanguages() -> CFTypeRef;
    fn CFStringTokenizerCreate(
        alloc: CFTypeRef,
        string: CFTypeRef,
        range: CFRange,
        options: usize,
        locale: CFTypeRef,
    ) -> CFTypeRef;
    fn CFStringTokenizerAdvanceToNextToken(tokenizer: CFTypeRef) -> usize;
    fn CFStringTokenizerGetCurrentTokenRange(tokenizer: CFTypeRef) -> CFRange;
}

#[link(name = "CoreText", kind = "framework")]
extern "C" {
    static kCTFontAttributeName: CFTypeRef;
    static kCTLanguageAttributeName: CFTypeRef;
    static kCTFontFamilyNameAttribute: CFTypeRef;
    static kCTFontTraitsAttribute: CFTypeRef;
    static kCTFontWeightTrait: CFTypeRef;
    static kCTFontSymbolicTrait: CFTypeRef;
    static kCTTypesetterOptionForcedEmbeddingLevel: CFTypeRef;
    static kCTTypesetterOptionAllowUnboundedLayout: CFTypeRef;

    fn CTFontDescriptorCreateWithAttributes(attributes: CFTypeRef) -> CFTypeRef;
    fn CTFontCreateWithFontDescriptor(
        descriptor: CFTypeRef,
        size: f64,
        matrix: *const CGAffineTransform,
    ) -> CFTypeRef;
    fn CTFontCreateCopyWithAttributes(
        font: CFTypeRef,
        size: f64,
        matrix: *const CGAffineTransform,
        attributes: CFTypeRef,
    ) -> CFTypeRef;
    fn CTFontCopyPostScriptName(font: CFTypeRef) -> CFTypeRef;
    fn CTFontCopyVariation(font: CFTypeRef) -> CFTypeRef;
    fn CTFontGetMatrix(font: CFTypeRef) -> CGAffineTransform;
    fn CTFontGetSymbolicTraits(font: CFTypeRef) -> u32;
    fn CTFontGetGlyphCount(font: CFTypeRef) -> CFIndex;
    fn CTFontGetAdvancesForGlyphs(
        font: CFTypeRef,
        orientation: u32,
        glyphs: *const u16,
        advances: *mut CGSize,
        count: CFIndex,
    ) -> f64;
    fn CTFontGetBoundingRectsForGlyphs(
        font: CFTypeRef,
        orientation: u32,
        glyphs: *const u16,
        rects: *mut CGRect,
        count: CFIndex,
    ) -> CGRect;
    fn CTFontCreatePathForGlyph(
        font: CFTypeRef,
        glyph: u16,
        transform: *const CGAffineTransform,
    ) -> CFTypeRef;
    fn CTFontDrawGlyphs(
        font: CFTypeRef,
        glyphs: *const u16,
        positions: *const CGPoint,
        count: usize,
        context: CFTypeRef,
    );
    fn CTTypesetterCreateWithAttributedStringAndOptions(
        string: CFTypeRef,
        options: CFTypeRef,
    ) -> CFTypeRef;
    fn CTTypesetterCreateLine(typesetter: CFTypeRef, range: CFRange) -> CFTypeRef;
    fn CTLineGetGlyphRuns(line: CFTypeRef) -> CFTypeRef;
    fn CTRunGetGlyphCount(run: CFTypeRef) -> CFIndex;
    fn CTRunGetAttributes(run: CFTypeRef) -> CFTypeRef;
    fn CTRunGetGlyphs(run: CFTypeRef, range: CFRange, buffer: *mut u16);
    fn CTRunGetPositions(run: CFTypeRef, range: CFRange, buffer: *mut CGPoint);
    fn CTRunGetAdvances(run: CFTypeRef, range: CFRange, buffer: *mut CGSize);
    fn CTRunGetStringIndices(run: CFTypeRef, range: CFRange, buffer: *mut CFIndex);
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    static kCGColorSpaceSRGB: CFTypeRef;

    fn CGColorSpaceCreateWithName(name: CFTypeRef) -> CFTypeRef;
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: CFTypeRef,
        bitmap_info: u32,
    ) -> CFTypeRef;
    fn CGPathApply(
        path: CFTypeRef,
        info: *mut c_void,
        function: unsafe extern "C" fn(*mut c_void, *const CGPathElement),
    );
}

/// One owned Core Foundation object, released when dropped.
struct Cf(NonNull<c_void>);

impl Cf {
    /// Take over what a `Create` or `Copy` function returned; `None` for null.
    ///
    /// # Safety
    ///
    /// `value` must be null or a Core Foundation object that the caller owns
    /// and does not release itself.
    unsafe fn owned(value: CFTypeRef) -> Option<Cf> {
        NonNull::new(value.cast_mut()).map(Cf)
    }

    fn get(&self) -> CFTypeRef {
        self.0.as_ptr()
    }
}

impl Drop for Cf {
    fn drop(&mut self) {
        // SAFETY: `owned` took over one reference, given up only here.
        unsafe { CFRelease(self.get()) }
    }
}

// SAFETY: only fonts are kept in statics. A `CTFont` is immutable and Core
// Text documents that font objects may be used from several threads at once.
unsafe impl Send for Cf {}
// SAFETY: as above.
unsafe impl Sync for Cf {}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // The tables are only added to, so they stay good after a panic.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn string(units: &[u16]) -> Option<Cf> {
    // SAFETY: pointer and length describe `units`, which Core Foundation
    // copies; the result is owned.
    unsafe {
        Cf::owned(CFStringCreateWithCharacters(
            null(),
            units.as_ptr(),
            units.len() as CFIndex,
        ))
    }
}

/// # Safety
///
/// `value` must be a live `CFString`.
unsafe fn rust_string(value: CFTypeRef) -> String {
    let length = CFStringGetLength(value);
    let mut units = vec![0u16; length.max(0) as usize];
    let range = CFRange {
        location: 0,
        length,
    };
    CFStringGetCharacters(value, range, units.as_mut_ptr());
    String::from_utf16_lossy(&units)
}

fn number<T>(kind: CFIndex, value: T) -> Option<Cf> {
    // SAFETY: every caller passes the Rust type that `kind` names, and the
    // value is copied before the call returns.
    unsafe { Cf::owned(CFNumberCreate(null(), kind, (&raw const value).cast())) }
}

/// A dictionary that keeps its own references to the keys and values.
///
/// # Safety
///
/// Every key and value must be a live Core Foundation object.
unsafe fn dictionary(entries: &[(CFTypeRef, CFTypeRef)]) -> Option<Cf> {
    let keys: Vec<CFTypeRef> = entries.iter().map(|entry| entry.0).collect();
    let values: Vec<CFTypeRef> = entries.iter().map(|entry| entry.1).collect();
    Cf::owned(CFDictionaryCreate(
        null(),
        keys.as_ptr(),
        values.as_ptr(),
        entries.len() as CFIndex,
        &raw const kCFTypeDictionaryKeyCallBacks,
        &raw const kCFTypeDictionaryValueCallBacks,
    ))
}

/// Apple's weight values for 100 to 900.
const WEIGHTS: [f64; 9] = [-0.8, -0.6, -0.4, 0.0, 0.23, 0.3, 0.4, 0.56, 0.62];

fn create_base_font(weight: f64, italic: bool) -> Option<Cf> {
    // Not the interface font: its advances depend on the size.
    let family: Vec<u16> = "Helvetica Neue".encode_utf16().collect();
    let family = string(&family)?;
    let weight = number(NUMBER_DOUBLE, weight)?;
    let symbolic = number(NUMBER_SINT32, if italic { TRAIT_ITALIC as i32 } else { 0 })?;
    // SAFETY: the keys are Core Text's constants and the values live until
    // each dictionary has retained them.
    unsafe {
        let traits = dictionary(&[
            (kCTFontWeightTrait, weight.get()),
            (kCTFontSymbolicTrait, symbolic.get()),
        ])?;
        let attributes = dictionary(&[
            (kCTFontFamilyNameAttribute, family.get()),
            (kCTFontTraitsAttribute, traits.get()),
        ])?;
        let descriptor = Cf::owned(CTFontDescriptorCreateWithAttributes(attributes.get()))?;
        Cf::owned(CTFontCreateWithFontDescriptor(descriptor.get(), EM, null()))
    }
}

/// The font a text is set in before the system swaps in fonts that have its
/// characters. Kept: one for each weight and slant asked for.
fn base_font(weight: u16, italic: bool) -> Option<CFTypeRef> {
    static FONTS: OnceLock<Mutex<HashMap<(usize, bool), Cf>>> = OnceLock::new();
    let step = usize::from(weight.clamp(100, 900) + 50) / 100 - 1;
    let mut fonts = lock(FONTS.get_or_init(Default::default));
    if let Some(font) = fonts.get(&(step, italic)) {
        return Some(font.get());
    }
    let font = create_base_font(WEIGHTS[step], italic)?;
    let value = font.get();
    fonts.insert((step, italic), font);
    Some(value)
}

/// What makes two font objects the same face.
#[derive(PartialEq, Eq, Hash)]
struct FaceKey {
    name: String,
    /// Axis and value, by axis.
    variation: Vec<(i64, u64)>,
    /// A slanted copy of a face is another face.
    matrix: [u64; 4],
}

#[derive(Clone, Copy)]
struct Face {
    /// At size [`EM`]; never released.
    font: CFTypeRef,
    color: bool,
}

// SAFETY: see `Cf`: the pointer is an immutable font that is never released.
unsafe impl Send for Face {}

#[derive(Default)]
struct Faces {
    ids: HashMap<FaceKey, u64>,
    list: Vec<Face>,
}

fn faces() -> MutexGuard<'static, Faces> {
    static FACES: OnceLock<Mutex<Faces>> = OnceLock::new();
    lock(FACES.get_or_init(Default::default))
}

fn face(id: FaceId) -> Option<Face> {
    faces().list.get(usize::try_from(id.0).ok()?).copied()
}

/// # Safety
///
/// `font` must be a live `CTFont`.
unsafe fn face_key(font: CFTypeRef) -> Option<FaceKey> {
    let name = Cf::owned(CTFontCopyPostScriptName(font))?;
    let mut variation = Vec::new();
    if let Some(axes) = Cf::owned(CTFontCopyVariation(font)) {
        let count = CFDictionaryGetCount(axes.get()).max(0) as usize;
        let mut keys = vec![null(); count];
        let mut values = vec![null(); count];
        CFDictionaryGetKeysAndValues(axes.get(), keys.as_mut_ptr(), values.as_mut_ptr());
        for (key, value) in keys.into_iter().zip(values) {
            // The dictionary maps numbers to numbers.
            let (mut axis, mut setting) = (0i64, 0f64);
            CFNumberGetValue(key, NUMBER_SINT64, (&raw mut axis).cast());
            CFNumberGetValue(value, NUMBER_DOUBLE, (&raw mut setting).cast());
            variation.push((axis, setting.to_bits()));
        }
        variation.sort_unstable();
    }
    let matrix = CTFontGetMatrix(font);
    Some(FaceKey {
        name: rust_string(name.get()),
        variation,
        matrix: [matrix.a, matrix.b, matrix.c, matrix.d].map(f64::to_bits),
    })
}

/// The number of a font of a run; `None` for the font that stands for "no
/// font has this".
///
/// # Safety
///
/// `font` must be a live `CTFont` of size [`EM`].
unsafe fn register(font: CFTypeRef) -> Option<(FaceId, bool)> {
    let key = face_key(font)?;
    if key.name.contains("LastResort") {
        return None;
    }
    // One lock over finding and adding, so a face gets one number.
    let mut faces = faces();
    let id = match faces.ids.get(&key) {
        Some(&id) => id,
        None => {
            let id = faces.list.len() as u64;
            let color = CTFontGetSymbolicTraits(font) & TRAIT_COLOR_GLYPHS != 0;
            // The run only lends its font; keep it for the process.
            faces.list.push(Face {
                font: CFRetain(font),
                color,
            });
            faces.ids.insert(key, id);
            id
        }
    };
    Some((FaceId(id), faces.list[id as usize].color))
}

/// Advance of each colour glyph at a text size, in em, over its advance at
/// the kept size.
///
/// # Safety
///
/// `font` must be a live `CTFont` of size [`EM`].
unsafe fn color_advance_scales(font: CFTypeRef, glyphs: &[u16]) -> Option<Vec<f64>> {
    let small = Cf::owned(CTFontCreateCopyWithAttributes(
        font,
        COLOR_ADVANCE_SIZE,
        null(),
        null(),
    ))?;
    let count = glyphs.len() as CFIndex;
    let mut large = vec![CGSize::default(); glyphs.len()];
    let mut read = large.clone();
    CTFontGetAdvancesForGlyphs(font, 0, glyphs.as_ptr(), large.as_mut_ptr(), count);
    CTFontGetAdvancesForGlyphs(small.get(), 0, glyphs.as_ptr(), read.as_mut_ptr(), count);
    Some(
        large
            .iter()
            .zip(&read)
            .map(|(large, read)| {
                if large.width > 0.0 {
                    (read.width / COLOR_ADVANCE_SIZE) / (large.width / EM)
                } else {
                    1.0
                }
            })
            .collect(),
    )
}

pub(crate) fn shape(request: &ShapeRequest<'_>) -> Shaped {
    // A failed call covers nothing, and says so.
    let shaped =
        base_font(request.weight, request.italic).and_then(|font| try_shape(request, font));
    shaped.unwrap_or_else(|| Shaped {
        runs: Vec::new(),
        uncovered: request
            .text
            .char_indices()
            .map(|(at, _)| at as u32)
            .collect(),
    })
}

pub(crate) fn shape_in(request: &ShapeRequest<'_>, id: FaceId) -> Option<Shaped> {
    try_shape(request, face(id)?.font)
}

/// `font` is a kept font: a base font or a registered face.
fn try_shape(request: &ShapeRequest<'_>, font: CFTypeRef) -> Option<Shaped> {
    if request.text.is_empty() {
        return Some(Shaped::default());
    }
    // Core Text counts UTF-16 units; keep the byte where each one's
    // character starts.
    let mut units = Vec::with_capacity(request.text.len());
    let mut bytes = Vec::with_capacity(request.text.len());
    for (byte, character) in request.text.char_indices() {
        let mut buffer = [0; 2];
        for &unit in character.encode_utf16(&mut buffer).iter() {
            units.push(unit);
            bytes.push(byte as u32);
        }
    }
    let text = string(&units)?;
    let language = request
        .language
        .and_then(|language| string(&language.encode_utf16().collect::<Vec<_>>()));
    let level = number(NUMBER_SINT32, i32::from(request.rtl))?;

    // SAFETY: every object passed in is alive for the whole call that uses it.
    let line = unsafe {
        let mut attributes = vec![(kCTFontAttributeName, font)];
        if let Some(language) = &language {
            attributes.push((kCTLanguageAttributeName, language.get()));
        }
        let attributes = dictionary(&attributes)?;
        let attributed = Cf::owned(CFAttributedStringCreate(
            null(),
            text.get(),
            attributes.get(),
        ))?;
        let options = dictionary(&[
            (kCTTypesetterOptionForcedEmbeddingLevel, level.get()),
            (kCTTypesetterOptionAllowUnboundedLayout, kCFBooleanTrue),
        ])?;
        let typesetter = Cf::owned(CTTypesetterCreateWithAttributedStringAndOptions(
            attributed.get(),
            options.get(),
        ))?;
        let whole = CFRange {
            location: 0,
            length: 0,
        };
        Cf::owned(CTTypesetterCreateLine(typesetter.get(), whole))?
    };

    // SAFETY: the runs, their attributes and fonts are borrowed from `line`,
    // which outlives the loop. Each buffer holds the run's glyph count, and a
    // range of length 0 means the whole run.
    unsafe {
        let line_runs = CTLineGetGlyphRuns(line.get());
        let mut runs = Vec::new();
        let mut uncovered = Vec::new();
        // Where the glyphs so far leave the pen, the uncovered ones too.
        let mut pen = 0.0;
        for index in 0..CFArrayGetCount(line_runs) {
            let run = CFArrayGetValueAtIndex(line_runs, index);
            let count = CTRunGetGlyphCount(run).max(0) as usize;
            if count == 0 {
                continue;
            }
            let all = CFRange {
                location: 0,
                length: 0,
            };
            let mut glyphs = vec![0u16; count];
            let mut positions = vec![CGPoint::default(); count];
            let mut advances = vec![CGSize::default(); count];
            let mut indices = vec![0 as CFIndex; count];
            CTRunGetGlyphs(run, all, glyphs.as_mut_ptr());
            CTRunGetPositions(run, all, positions.as_mut_ptr());
            CTRunGetAdvances(run, all, advances.as_mut_ptr());
            CTRunGetStringIndices(run, all, indices.as_mut_ptr());

            let font = CFDictionaryGetValue(CTRunGetAttributes(run), kCTFontAttributeName);
            let face = if font.is_null() { None } else { register(font) };
            let scales = match face {
                Some((_, true)) => color_advance_scales(font, &glyphs),
                _ => None,
            };
            let mut shaped = Vec::with_capacity(count);
            for glyph in 0..count {
                let x_offset = positions[glyph].x - pen;
                pen += advances[glyph].width;
                if glyphs[glyph] == DELETED_GLYPH {
                    continue;
                }
                let Some(&byte) = bytes.get(indices[glyph] as usize) else {
                    continue;
                };
                if face.is_none() || glyphs[glyph] == 0 {
                    uncovered.push(byte);
                    continue;
                }
                let scale = scales.as_ref().map_or(1.0, |scales| scales[glyph]);
                shaped.push(ShapedGlyph {
                    glyph_id: u32::from(glyphs[glyph]),
                    byte,
                    advance: (advances[glyph].width * scale / EM) as f32,
                    x_offset: (x_offset / EM) as f32,
                    y_offset: (positions[glyph].y / EM) as f32,
                });
            }
            if let Some((face, color)) = face {
                if !shaped.is_empty() {
                    runs.push(ShapedRun {
                        face,
                        color,
                        glyphs: shaped,
                    });
                }
            }
        }
        uncovered.sort_unstable();
        uncovered.dedup();
        Some(Shaped { runs, uncovered })
    }
}

/// The glyph as Core Graphics names it, if the face has it.
fn glyph_of(face: Face, glyph: u32) -> Option<u16> {
    let glyph = u16::try_from(glyph).ok()?;
    // SAFETY: a registered font is never released.
    let count = unsafe { CTFontGetGlyphCount(face.font) };
    ((glyph as CFIndex) < count).then_some(glyph)
}

/// # Safety
///
/// `info` must be the `Vec<PathCommand>` given to `CGPathApply`, and
/// `element` one of its elements.
unsafe extern "C" fn collect(info: *mut c_void, element: *const CGPathElement) {
    let commands = &mut *info.cast::<Vec<PathCommand>>();
    let element = &*element;
    // Each kind of element has its own number of points.
    let point = |index: usize| {
        let point = *element.points.add(index);
        (point.x as f32, point.y as f32)
    };
    commands.push(match element.kind {
        0 => {
            let (x, y) = point(0);
            PathCommand::MoveTo { x, y }
        }
        1 => {
            let (x, y) = point(0);
            PathCommand::LineTo { x, y }
        }
        2 => {
            let ((cx, cy), (x, y)) = (point(0), point(1));
            PathCommand::QuadTo { cx, cy, x, y }
        }
        3 => {
            let ((c1x, c1y), (c2x, c2y), (x, y)) = (point(0), point(1), point(2));
            PathCommand::CubicTo {
                c1x,
                c1y,
                c2x,
                c2y,
                x,
                y,
            }
        }
        _ => PathCommand::Close,
    });
}

pub(crate) fn outline(id: FaceId, glyph: u32) -> Option<Vec<PathCommand>> {
    let face = face(id)?;
    let glyph = glyph_of(face, glyph)?;
    // SAFETY: the font is never released. The path reflects the font's size
    // and matrix already, so no transform is given. It is owned here, and
    // `collect` gets the vector it expects for as long as `CGPathApply` runs.
    unsafe {
        let Some(path) = Cf::owned(CTFontCreatePathForGlyph(face.font, glyph, null())) else {
            // A space; but a colour glyph without a path is a picture.
            return (!face.color).then(Vec::new);
        };
        let mut commands: Vec<PathCommand> = Vec::new();
        CGPathApply(path.get(), (&raw mut commands).cast(), collect);
        Some(commands)
    }
}

/// A copy of `font` at `size` and the box of `glyph` in it; `None` for a
/// glyph with nothing to draw.
///
/// # Safety
///
/// `font` must be a live `CTFont`.
unsafe fn font_and_bounds(font: CFTypeRef, glyph: u16, size: f64) -> Option<(Cf, CGRect)> {
    let font = Cf::owned(CTFontCreateCopyWithAttributes(font, size, null(), null()))?;
    let mut bounds = CGRect::default();
    CTFontGetBoundingRectsForGlyphs(font.get(), 0, &glyph, &mut bounds, 1);
    (bounds.size.width > 0.0 && bounds.size.height > 0.0).then_some((font, bounds))
}

pub(crate) fn picture(id: FaceId, glyph: u32, size_px: u32) -> Option<Picture> {
    let face = face(id)?;
    let glyph = glyph_of(face, glyph)?;
    if size_px == 0 {
        return None;
    }
    let wanted = f64::from(size_px.min(MAX_PICTURE_SIZE));
    // SAFETY: the registered font is never released; every object made here
    // is owned by a `Cf`. `rgba` has `height` rows of `width * 4` bytes, as
    // the context is told, and is declared before it so it outlives it.
    unsafe {
        // The glyph's box in em where its advance was read, and the size at
        // which it has that many pixels for each em of the text.
        let (_, placed) = font_and_bounds(face.font, glyph, COLOR_ADVANCE_SIZE)?;
        let (_, plain) = font_and_bounds(face.font, glyph, wanted)?;
        let grown = (placed.size.width / COLOR_ADVANCE_SIZE) / (plain.size.width / wanted);
        let size = (wanted * grown).min(f64::from(MAX_PICTURE_SIZE));
        let (font, bounds) = font_and_bounds(face.font, glyph, size)?;
        // Whole pixels around the bounds, and one clear pixel more.
        let left = bounds.origin.x.floor() - 1.0;
        let bottom = bounds.origin.y.floor() - 1.0;
        let width = (bounds.origin.x + bounds.size.width).ceil() + 1.0 - left;
        let height = (bounds.origin.y + bounds.size.height).ceil() + 1.0 - bottom;
        if !(width <= MAX_PICTURE_SIDE && height <= MAX_PICTURE_SIDE) {
            return None;
        }
        let (columns, rows) = (width as usize, height as usize);
        let mut rgba = vec![0u8; columns * rows * 4];
        {
            let space = Cf::owned(CGColorSpaceCreateWithName(kCGColorSpaceSRGB))?;
            let context = Cf::owned(CGBitmapContextCreate(
                rgba.as_mut_ptr().cast(),
                columns,
                rows,
                8,
                columns * 4,
                space.get(),
                BITMAP_RGBA_PREMULTIPLIED,
            ))?;
            let position = CGPoint {
                x: -left,
                y: -bottom,
            };
            CTFontDrawGlyphs(font.get(), &glyph, &position, 1, context.get());
        }
        unpremultiply(&mut rgba);
        // Em of the text for each pixel of the picture.
        let across = placed.size.width / COLOR_ADVANCE_SIZE / bounds.size.width;
        let up = placed.size.height / COLOR_ADVANCE_SIZE / bounds.size.height;
        let x = placed.origin.x / COLOR_ADVANCE_SIZE;
        let y = placed.origin.y / COLOR_ADVANCE_SIZE;
        Some(Picture {
            width: columns as u32,
            height: rows as u32,
            left: (x + (left - bounds.origin.x) * across) as f32,
            top: (y + (bottom + height - bounds.origin.y) * up) as f32,
            em_width: (width * across) as f32,
            em_height: (height * up) as f32,
            rgba,
        })
    }
}

fn unpremultiply(rgba: &mut [u8]) {
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = u32::from(pixel[3]);
        if alpha == 0 {
            continue;
        }
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
        }
    }
}

pub(crate) fn language() -> Option<String> {
    // SAFETY: the array is owned here and its strings are borrowed from it
    // while it lives.
    unsafe {
        let languages = Cf::owned(CFLocaleCopyPreferredLanguages())?;
        if CFArrayGetCount(languages.get()) == 0 {
            return None;
        }
        Some(rust_string(CFArrayGetValueAtIndex(languages.get(), 0)))
    }
}

pub(crate) fn line_breaks(text: &str, language: Option<&str>) -> Option<Vec<usize>> {
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.is_empty() {
        return Some(Vec::new());
    }
    let value = string(&units)?;
    let language = language.and_then(|name| string(&name.encode_utf16().collect::<Vec<_>>()));
    // SAFETY: the string and the locale outlive the tokenizer that reads
    // them; all three are owned here.
    unsafe {
        let locale = match &language {
            Some(language) => Cf::owned(CFLocaleCreate(null(), language.get())),
            None => None,
        };
        let range = CFRange {
            location: 0,
            length: units.len() as CFIndex,
        };
        let tokenizer = Cf::owned(CFStringTokenizerCreate(
            null(),
            value.get(),
            range,
            TOKENIZER_UNIT_LINE_BREAK,
            locale.as_ref().map_or(null(), Cf::get),
        ))?;
        // Tokens come in order, so one walk turns UTF-16 units into bytes.
        let mut characters = text.char_indices();
        let mut unit = 0;
        let mut breaks = Vec::new();
        while CFStringTokenizerAdvanceToNextToken(tokenizer.get()) != 0 {
            let token = CFStringTokenizerGetCurrentTokenRange(tokenizer.get());
            let end = (token.location + token.length).max(0) as usize;
            while unit < end {
                let Some((_, character)) = characters.next() else {
                    break;
                };
                unit += character.len_utf16();
            }
            let byte = characters.clone().next().map(|(byte, _)| byte);
            if let Some(byte) = byte {
                if byte > 0 && breaks.last() != Some(&byte) {
                    breaks.push(byte);
                }
            }
        }
        Some(breaks)
    }
}
