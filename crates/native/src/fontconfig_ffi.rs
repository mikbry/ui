//! The libraries of [`crate::fontconfig_text`], loaded at run time: fontconfig,
//! FreeType, HarfBuzz and, for Thai, libthai. Nothing is linked, so a system
//! without them still starts the application.
//!
//! They are loaded once and never unloaded. Structures are declared only where
//! no function reads them, as the headers of the oldest supported versions have
//! them: HarfBuzz 2.7, fontconfig 2.13 and FreeType 2.11.

use std::ffi::{c_char, c_int, c_long, c_uint, c_void, CStr};
use std::sync::OnceLock;

extern "C" {
    fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// The same number on Linux and macOS.
const RTLD_NOW: c_int = 2;

/// The file names of the four libraries.
pub(crate) struct Names {
    pub(crate) fontconfig: &'static CStr,
    pub(crate) freetype: &'static CStr,
    pub(crate) harfbuzz: &'static CStr,
    pub(crate) thai: &'static CStr,
}

#[cfg(not(target_os = "macos"))]
pub(crate) const NAMES: Names = Names {
    fontconfig: c"libfontconfig.so.1",
    freetype: c"libfreetype.so.6",
    harfbuzz: c"libharfbuzz.so.0",
    thai: c"libthai.so.0",
};

/// Those of Homebrew, for the tests.
#[cfg(target_os = "macos")]
pub(crate) const NAMES: Names = Names {
    fontconfig: c"/opt/homebrew/lib/libfontconfig.1.dylib",
    freetype: c"/opt/homebrew/lib/libfreetype.6.dylib",
    harfbuzz: c"/opt/homebrew/lib/libharfbuzz.0.dylib",
    thai: c"/opt/homebrew/lib/libthai.0.dylib",
};

fn open(file: &CStr) -> Option<*mut c_void> {
    // SAFETY: a zero-terminated name. These libraries have no initializer that
    // asks anything of the caller.
    let handle = unsafe { dlopen(file.as_ptr(), RTLD_NOW) };
    (!handle.is_null()).then_some(handle)
}

/// A table of the functions of one library, each named as its symbol. Every one
/// of the first list must be there; those of `optional` are newer than the
/// oldest supported version.
macro_rules! library {
    (
        $table:ident {
            $(fn $name:ident($($argument:ty),*) $(-> $result:ty)?;)*
        }
        $(optional {
            $(fn $newer:ident($($newer_argument:ty),*) $(-> $newer_result:ty)?;)*
        })?
    ) => {
        #[allow(non_snake_case)]
        pub(crate) struct $table {
            $(pub(crate) $name: unsafe extern "C" fn($($argument),*) $(-> $result)?,)*
            $($(pub(crate) $newer:
                Option<unsafe extern "C" fn($($newer_argument),*) $(-> $newer_result)?>,)*)?
        }

        impl $table {
            fn load(file: &CStr) -> Option<Self> {
                let handle = open(file)?;
                let find = |name: &str| {
                    let name = std::ffi::CString::new(name).ok()?;
                    // SAFETY: a live handle and a zero-terminated name.
                    let symbol = unsafe { dlsym(handle, name.as_ptr()) };
                    (!symbol.is_null()).then_some(symbol)
                };
                Some(Self {
                    // SAFETY: the symbol of this name is a C function of this
                    // signature, as the library's header declares it.
                    $($name: unsafe {
                        std::mem::transmute::<
                            *mut c_void,
                            unsafe extern "C" fn($($argument),*) $(-> $result)?,
                        >(find(stringify!($name))?)
                    },)*
                    // SAFETY: as above.
                    $($($newer: find(stringify!($newer)).map(|symbol| unsafe {
                        std::mem::transmute::<
                            *mut c_void,
                            unsafe extern "C" fn($($newer_argument),*) $(-> $newer_result)?,
                        >(symbol)
                    }),)*)?
                })
            }
        }
    };
}

pub(crate) type FcConfig = c_void;
pub(crate) type FcPattern = c_void;
pub(crate) type FcCharSet = c_void;

#[repr(C)]
pub(crate) struct FcFontSet {
    pub(crate) nfont: c_int,
    pub(crate) sfont: c_int,
    pub(crate) fonts: *mut *mut FcPattern,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct FcMatrix {
    pub(crate) xx: f64,
    pub(crate) xy: f64,
    pub(crate) yx: f64,
    pub(crate) yy: f64,
}

library! {
    Fontconfig {
        fn FcInitLoadConfigAndFonts() -> *mut FcConfig;
        fn FcPatternCreate() -> *mut FcPattern;
        fn FcPatternDestroy(*mut FcPattern);
        fn FcPatternAddString(*mut FcPattern, *const c_char, *const c_char) -> c_int;
        fn FcPatternAddInteger(*mut FcPattern, *const c_char, c_int) -> c_int;
        fn FcPatternGetString(*const FcPattern, *const c_char, c_int, *mut *const c_char) -> c_int;
        fn FcPatternGetInteger(*const FcPattern, *const c_char, c_int, *mut c_int) -> c_int;
        fn FcPatternGetBool(*const FcPattern, *const c_char, c_int, *mut c_int) -> c_int;
        fn FcPatternGetCharSet(*const FcPattern, *const c_char, c_int, *mut *const FcCharSet) -> c_int;
        fn FcPatternGetMatrix(*const FcPattern, *const c_char, c_int, *mut *const FcMatrix) -> c_int;
        fn FcCharSetHasChar(*const FcCharSet, u32) -> c_int;
        fn FcConfigSubstitute(*mut FcConfig, *mut FcPattern, c_int) -> c_int;
        fn FcDefaultSubstitute(*mut FcPattern);
        fn FcFontSort(*mut FcConfig, *mut FcPattern, c_int, *mut *mut FcCharSet, *mut c_int) -> *mut FcFontSet;
        fn FcFontSetDestroy(*mut FcFontSet);
        fn FcFontRenderPrepare(*mut FcConfig, *mut FcPattern, *mut FcPattern) -> *mut FcPattern;
    }
    optional {
        fn FcWeightFromOpenType(c_int) -> c_int;
    }
}

pub(crate) type HbBlob = c_void;
pub(crate) type HbFace = c_void;
pub(crate) type HbFont = c_void;
pub(crate) type HbBuffer = c_void;
pub(crate) type HbUnicode = c_void;
pub(crate) type HbLanguage = *const c_void;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct HbVariation {
    pub(crate) tag: u32,
    pub(crate) value: f32,
}

#[repr(C)]
pub(crate) struct HbGlyphInfo {
    pub(crate) codepoint: u32,
    pub(crate) mask: u32,
    pub(crate) cluster: u32,
    var1: u32,
    var2: u32,
}

#[repr(C)]
pub(crate) struct HbGlyphPosition {
    pub(crate) x_advance: i32,
    pub(crate) y_advance: i32,
    pub(crate) x_offset: i32,
    pub(crate) y_offset: i32,
    var: u32,
}

pub(crate) type PaintFuncs = c_void;
pub(crate) type HbColorLine = c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct HbColorStop {
    pub(crate) offset: f32,
    pub(crate) is_foreground: c_int,
    /// `0xBBGGRRAA`.
    pub(crate) color: u32,
}

/// HarfBuzz 7.0 and later, for COLR version 1. Each setter takes a callback,
/// its data, and what destroys that.
type Setter = *const c_void;

library! {
    Paint {
        fn hb_ot_color_glyph_has_paint(*mut HbFace, u32) -> c_int;
        fn hb_font_paint_glyph(*mut HbFont, u32, *mut PaintFuncs, *mut c_void, c_uint, u32);
        fn hb_paint_funcs_create() -> *mut PaintFuncs;
        fn hb_paint_funcs_set_push_transform_func(*mut PaintFuncs, Setter, *mut c_void, Setter);
        fn hb_paint_funcs_set_pop_transform_func(*mut PaintFuncs, Setter, *mut c_void, Setter);
        fn hb_paint_funcs_set_push_clip_glyph_func(*mut PaintFuncs, Setter, *mut c_void, Setter);
        fn hb_paint_funcs_set_push_clip_rectangle_func(*mut PaintFuncs, Setter, *mut c_void, Setter);
        fn hb_paint_funcs_set_pop_clip_func(*mut PaintFuncs, Setter, *mut c_void, Setter);
        fn hb_paint_funcs_set_color_func(*mut PaintFuncs, Setter, *mut c_void, Setter);
        fn hb_paint_funcs_set_linear_gradient_func(*mut PaintFuncs, Setter, *mut c_void, Setter);
        fn hb_paint_funcs_set_radial_gradient_func(*mut PaintFuncs, Setter, *mut c_void, Setter);
        fn hb_paint_funcs_set_sweep_gradient_func(*mut PaintFuncs, Setter, *mut c_void, Setter);
        fn hb_paint_funcs_set_push_group_func(*mut PaintFuncs, Setter, *mut c_void, Setter);
        fn hb_paint_funcs_set_pop_group_func(*mut PaintFuncs, Setter, *mut c_void, Setter);
        fn hb_color_line_get_color_stops(*mut HbColorLine, c_uint, *mut c_uint, *mut HbColorStop) -> c_uint;
        fn hb_color_line_get_extend(*mut HbColorLine) -> c_int;
    }
}

library! {
    Harfbuzz {
        fn hb_blob_create_from_file(*const c_char) -> *mut HbBlob;
        fn hb_blob_get_length(*mut HbBlob) -> c_uint;
        fn hb_blob_destroy(*mut HbBlob);
        fn hb_face_create(*mut HbBlob, c_uint) -> *mut HbFace;
        fn hb_face_destroy(*mut HbFace);
        fn hb_face_get_glyph_count(*const HbFace) -> c_uint;
        fn hb_font_get_face(*mut HbFont) -> *mut HbFace;
        fn hb_font_create(*mut HbFace) -> *mut HbFont;
        fn hb_font_destroy(*mut HbFont);
        fn hb_ot_font_set_funcs(*mut HbFont);
        fn hb_font_set_scale(*mut HbFont, c_int, c_int);
        fn hb_font_set_variations(*mut HbFont, *const HbVariation, c_uint);
        fn hb_variation_from_string(*const c_char, c_int, *mut HbVariation) -> c_int;
        fn hb_font_set_var_named_instance(*mut HbFont, c_uint);
        fn hb_font_get_var_coords_normalized(*mut HbFont, *mut c_uint) -> *const c_int;
        fn hb_buffer_create() -> *mut HbBuffer;
        fn hb_buffer_destroy(*mut HbBuffer);
        fn hb_buffer_add_utf8(*mut HbBuffer, *const c_char, c_int, c_uint, c_int);
        fn hb_buffer_set_direction(*mut HbBuffer, c_int);
        fn hb_buffer_set_script(*mut HbBuffer, u32);
        fn hb_buffer_set_language(*mut HbBuffer, HbLanguage);
        fn hb_buffer_set_flags(*mut HbBuffer, c_uint);
        fn hb_buffer_get_glyph_infos(*mut HbBuffer, *mut c_uint) -> *const HbGlyphInfo;
        fn hb_buffer_get_glyph_positions(*mut HbBuffer, *mut c_uint) -> *const HbGlyphPosition;
        fn hb_language_from_string(*const c_char, c_int) -> HbLanguage;
        fn hb_shape(*mut HbFont, *mut HbBuffer, *const c_void, c_uint);
        fn hb_unicode_funcs_get_default() -> *mut HbUnicode;
        fn hb_unicode_script(*mut HbUnicode, u32) -> u32;
        fn hb_unicode_general_category(*mut HbUnicode, u32) -> c_int;
    }
}

pub(crate) type FtLibrary = *mut c_void;
pub(crate) type FtFace = *mut FtFaceRec;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct FtMatrix {
    pub(crate) xx: c_long,
    pub(crate) xy: c_long,
    pub(crate) yx: c_long,
    pub(crate) yy: c_long,
}

#[repr(C)]
pub(crate) struct FtVector {
    pub(crate) x: c_long,
    pub(crate) y: c_long,
}

#[repr(C)]
pub(crate) struct FtBitmap {
    pub(crate) rows: c_uint,
    pub(crate) width: c_uint,
    /// Bytes from a row to the one below it; negative when rows go up.
    pub(crate) pitch: c_int,
    pub(crate) buffer: *const u8,
    pub(crate) num_grays: u16,
    pub(crate) pixel_mode: u8,
    pub(crate) palette_mode: u8,
    pub(crate) palette: *mut c_void,
}

#[repr(C)]
pub(crate) struct FtOutline {
    n_contours: u16,
    n_points: u16,
    points: *mut FtVector,
    tags: *mut u8,
    contours: *mut c_void,
    flags: c_int,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct FtBox {
    pub(crate) x_min: c_long,
    pub(crate) y_min: c_long,
    pub(crate) x_max: c_long,
    pub(crate) y_max: c_long,
}

#[repr(C)]
pub(crate) struct FtOutlineFuncs {
    pub(crate) move_to: unsafe extern "C" fn(*const FtVector, *mut c_void) -> c_int,
    pub(crate) line_to: unsafe extern "C" fn(*const FtVector, *mut c_void) -> c_int,
    pub(crate) conic_to:
        unsafe extern "C" fn(*const FtVector, *const FtVector, *mut c_void) -> c_int,
    pub(crate) cubic_to: unsafe extern "C" fn(
        *const FtVector,
        *const FtVector,
        *const FtVector,
        *mut c_void,
    ) -> c_int,
    pub(crate) shift: c_int,
    pub(crate) delta: c_long,
}

/// The start of `FT_GlyphSlotRec`, up to its outline.
#[repr(C)]
pub(crate) struct FtGlyphSlotRec {
    library: FtLibrary,
    face: FtFace,
    next: *mut c_void,
    glyph_index: c_uint,
    generic: [*mut c_void; 2],
    metrics: [c_long; 8],
    linear_advances: [c_long; 2],
    advance: FtVector,
    pub(crate) format: c_uint,
    pub(crate) bitmap: FtBitmap,
    pub(crate) bitmap_left: c_int,
    pub(crate) bitmap_top: c_int,
    pub(crate) outline: FtOutline,
}

/// The start of `FT_FaceRec`, up to its glyph slot.
#[repr(C)]
pub(crate) struct FtFaceRec {
    num_faces: c_long,
    face_index: c_long,
    pub(crate) face_flags: c_long,
    style_flags: c_long,
    pub(crate) num_glyphs: c_long,
    family_name: *const c_char,
    style_name: *const c_char,
    pub(crate) num_fixed_sizes: c_int,
    pub(crate) available_sizes: *const FtBitmapSize,
    num_charmaps: c_int,
    charmaps: *mut c_void,
    generic: [*mut c_void; 2],
    bbox: [c_long; 4],
    pub(crate) units_per_em: u16,
    metrics: [i16; 7],
    pub(crate) glyph: *mut FtGlyphSlotRec,
}

#[repr(C)]
pub(crate) struct FtBitmapSize {
    height: i16,
    width: i16,
    size: c_long,
    x_ppem: c_long,
    /// In 64ths of a pixel.
    pub(crate) y_ppem: c_long,
}

library! {
    Freetype {
        fn FT_Init_FreeType(*mut FtLibrary) -> c_int;
        fn FT_New_Face(FtLibrary, *const c_char, c_long, *mut FtFace) -> c_int;
        fn FT_Done_Face(FtFace) -> c_int;
        fn FT_Load_Glyph(FtFace, c_uint, i32) -> c_int;
        fn FT_Render_Glyph(*mut FtGlyphSlotRec, c_int) -> c_int;
        fn FT_Set_Pixel_Sizes(FtFace, c_uint, c_uint) -> c_int;
        fn FT_Select_Size(FtFace, c_int) -> c_int;
        fn FT_Set_Var_Blend_Coordinates(FtFace, c_uint, *const c_long) -> c_int;
        fn FT_Outline_Decompose(*mut FtOutline, *const FtOutlineFuncs, *mut c_void) -> c_int;
        fn FT_Outline_Embolden(*mut FtOutline, c_long) -> c_int;
        fn FT_Outline_Transform(*const FtOutline, *const FtMatrix);
        fn FT_Outline_Translate(*const FtOutline, c_long, c_long);
        fn FT_Outline_Get_CBox(*const FtOutline, *mut FtBox);
        fn FT_Outline_Get_Bitmap(FtLibrary, *mut FtOutline, *const FtBitmap) -> c_int;
    }
}

library! {
    Thai {
        fn th_brk(*const u8, *mut c_int, usize) -> c_int;
    }
}

/// The three libraries that nothing works without, and libthai if it is there.
pub(crate) struct Libraries {
    pub(crate) fc: Fontconfig,
    pub(crate) hb: Harfbuzz,
    pub(crate) ft: Freetype,
    pub(crate) thai: Option<Thai>,
    pub(crate) paint: Option<Paint>,
}

pub(crate) fn load(names: &Names) -> Option<Libraries> {
    Some(Libraries {
        fc: Fontconfig::load(names.fontconfig)?,
        hb: Harfbuzz::load(names.harfbuzz)?,
        ft: Freetype::load(names.freetype)?,
        thai: Thai::load(names.thai),
        paint: Paint::load(names.harfbuzz),
    })
}

/// The libraries of this system, loaded once for the process.
pub(crate) fn libraries() -> Option<&'static Libraries> {
    static LIBRARIES: OnceLock<Option<Libraries>> = OnceLock::new();
    LIBRARIES.get_or_init(|| load(&NAMES)).as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_library_loads_nothing() {
        for missing in 0..3 {
            let mut names = Names { ..NAMES };
            let wrong = c"libmikui-not-there.so.0";
            match missing {
                0 => names.fontconfig = wrong,
                1 => names.freetype = wrong,
                _ => names.harfbuzz = wrong,
            }
            assert!(load(&names).is_none(), "{missing}");
        }
    }

    #[test]
    fn a_missing_symbol_loads_nothing() {
        // A library that is there and has none of them.
        assert!(Harfbuzz::load(NAMES.freetype).is_none());
    }

    /// The numbers `offsetof` gives for the headers, on a 64-bit system.
    #[cfg(target_pointer_width = "64")]
    #[test]
    fn structures_are_laid_out_as_in_the_headers() {
        use std::mem::{offset_of, size_of};
        assert_eq!(offset_of!(FtFaceRec, face_flags), 16);
        assert_eq!(offset_of!(FtFaceRec, num_glyphs), 32);
        assert_eq!(offset_of!(FtFaceRec, num_fixed_sizes), 56);
        assert_eq!(offset_of!(FtFaceRec, available_sizes), 64);
        assert_eq!(offset_of!(FtFaceRec, units_per_em), 136);
        assert_eq!(offset_of!(FtFaceRec, glyph), 152);
        assert_eq!(size_of::<FtBitmapSize>(), 32);
        assert_eq!(offset_of!(FtBitmapSize, y_ppem), 24);
        assert_eq!(offset_of!(FtGlyphSlotRec, format), 144);
        assert_eq!(offset_of!(FtGlyphSlotRec, bitmap), 152);
        assert_eq!(offset_of!(FtGlyphSlotRec, bitmap_left), 192);
        assert_eq!(offset_of!(FtGlyphSlotRec, bitmap_top), 196);
        assert_eq!(offset_of!(FtGlyphSlotRec, outline), 200);
        assert_eq!(size_of::<FtBitmap>(), 40);
        assert_eq!(offset_of!(FtBitmap, pixel_mode), 26);
        assert_eq!(size_of::<FtOutline>(), 40);
        assert_eq!(size_of::<FtMatrix>(), 32);
        assert_eq!(size_of::<FcMatrix>(), 32);
        assert_eq!(size_of::<FcFontSet>(), 16);
        assert_eq!(size_of::<HbGlyphInfo>(), 20);
        assert_eq!(size_of::<HbGlyphPosition>(), 20);
        assert_eq!(size_of::<HbVariation>(), 8);
    }
}
