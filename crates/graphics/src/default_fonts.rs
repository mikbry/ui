//! The default text face (#1197): Lato Regular, Medium and Bold
//! (SIL Open Font License 1.1) embedded in the crate under
//! `assets/fonts/lato/` and registered on a [`CompositeTextSystem`].
//!
//! A default [`crate::WgpuApp`] / [`crate::Mikui`] starts on these faces
//! through the Slug lane. The 5×7 bitmap face stays available as an explicit
//! choice ([`crate::Mikui::with_bitmap_text`], [`crate::WgpuApp::with_text_system`])
//! and is the only path under `--no-default-features` (ADR 0002 fallback).
//!
//! The font bytes live in one `'static` each and are wrapped once into an
//! `Arc<[u8]>`, so every text system built here shares the same 1.9 MB.

use mikui_text::{CompositeTextSystem, FontId};
use std::sync::{Arc, OnceLock};

static REGULAR_BYTES: &[u8] = include_bytes!("../assets/fonts/lato/Lato-Regular.ttf");
static MEDIUM_BYTES: &[u8] = include_bytes!("../assets/fonts/lato/Lato-Medium.ttf");
static BOLD_BYTES: &[u8] = include_bytes!("../assets/fonts/lato/Lato-Bold.ttf");

/// The Lato Regular font file (TrueType), as embedded in the crate.
pub fn lato_regular_bytes() -> &'static [u8] {
    REGULAR_BYTES
}

/// The Lato Medium font file (TrueType), as embedded in the crate.
pub fn lato_medium_bytes() -> &'static [u8] {
    MEDIUM_BYTES
}

/// The Lato Bold font file (TrueType), as embedded in the crate.
pub fn lato_bold_bytes() -> &'static [u8] {
    BOLD_BYTES
}

/// The default text system and the three face ids registered on it.
#[derive(Debug)]
pub struct DefaultFonts {
    /// Bitmap + Lato Regular/Medium/Bold. Hand it to
    /// [`crate::Mikui::with_slug_font_weights`] with the ids below.
    pub text_system: CompositeTextSystem,
    /// Lato Regular — body text.
    pub regular: FontId,
    /// Lato Medium — themed button labels.
    pub medium: FontId,
    /// Lato Bold — `font-semibold`/`font-bold` runs.
    pub bold: FontId,
}

/// The three default face ids (all `Slug`-class on the matching system).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DefaultFontIds {
    pub regular: FontId,
    pub medium: FontId,
    pub bold: FontId,
}

fn shared_bytes(cell: &'static OnceLock<Arc<[u8]>>, bytes: &'static [u8]) -> Arc<[u8]> {
    Arc::clone(cell.get_or_init(|| Arc::from(bytes)))
}

fn build() -> DefaultFonts {
    static REGULAR: OnceLock<Arc<[u8]>> = OnceLock::new();
    static MEDIUM: OnceLock<Arc<[u8]>> = OnceLock::new();
    static BOLD: OnceLock<Arc<[u8]>> = OnceLock::new();
    let mut text_system = CompositeTextSystem::new();
    let mut register = |cell: &'static OnceLock<Arc<[u8]>>, bytes: &'static [u8], name: &str| {
        text_system
            .register_sfnt_face(shared_bytes(cell, bytes), 0)
            .unwrap_or_else(|error| panic!("embedded {name} face must decode: {error:?}"))
    };
    let regular = register(&REGULAR, REGULAR_BYTES, "Lato-Regular");
    let bold = register(&BOLD, BOLD_BYTES, "Lato-Bold");
    let medium = register(&MEDIUM, MEDIUM_BYTES, "Lato-Medium");
    DefaultFonts {
        text_system,
        regular,
        medium,
        bold,
    }
}

/// Build the default text system: Lato Regular, Medium and Bold registered
/// next to the built-in bitmap face. Use it for hosts that assemble their own
/// application:
///
/// ```ignore
/// let fonts = mikui_graphics::default_fonts();
/// let app = Mikui::new()?.with_slug_font_weights(
///     fonts.text_system, fonts.regular, Some(fonts.bold), Some(fonts.medium),
/// )?;
/// ```
///
/// The font bytes are shared between calls; only the (small) registry is
/// rebuilt.
pub fn default_fonts() -> DefaultFonts {
    build()
}

/// One process-wide default text system, shared by every default
/// [`crate::WgpuApp`] so building many apps (tests) parses the faces once.
#[doc(hidden)]
pub fn shared() -> (Arc<CompositeTextSystem>, DefaultFontIds) {
    static SHARED: OnceLock<(Arc<CompositeTextSystem>, DefaultFontIds)> = OnceLock::new();
    let (system, ids) = SHARED.get_or_init(|| {
        let fonts = build();
        (
            Arc::new(fonts.text_system),
            DefaultFontIds {
                regular: fonts.regular,
                medium: fonts.medium,
                bold: fonts.bold,
            },
        )
    });
    (Arc::clone(system), *ids)
}
