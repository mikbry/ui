//! # mikui-text — domain-neutral text system trait + from-scratch bitmap prototype.
//!
//! `mikui-text` owns the contract every mikui backend uses to lay out and
//! rasterize text. The crate owns TrueType and static OpenType CFF decoding,
//! character mapping, font registration, layout, and the outline contract
//! behind the same [`SfntFace`] API.
//! Optional `opentype-shaping` exposes an isolated CPU Latin adapter under
//! `shaping::opentype`, using HarfRust. It does not change `TextSystem` defaults.
//!
//! ## Layers
//!
//! - [`TextSystem`] / [`LayoutRun`] / [`LayoutGlyph`] / [`GlyphCacheKey`] /
//!   [`GlyphImage`] — the call shape every implementation honours.
//! - [`TextEngine`] / [`PreparedText`] / [`TextLayout`] — cached preparation
//!   separated from width-dependent layout, so a string can be laid out at
//!   many widths without re-preparing it.
//! - [`BitmapTextSystem`] — Sprint 2 implementation: 5×7 ASCII bit-pattern
//!   port of an earlier reference prototype, behind the trait so it can
//!   be swapped out without touching renderer code.
//! - [`CompositeTextSystem`] — the font registry + backend-neutral router
//!   that lets bitmap and Slug (and, from #67, outline) faces coexist in one
//!   scene. It mints globally unique public [`FontId`] values through a
//!   registry-owned [`FontIdAllocator`], keeps provider-local face IDs
//!   private, and routes every request to the owning provider by reverse
//!   lookup — the router itself never constructs a [`FontId`].
//! - [`SystemFonts`] — the operating system's fonts, which a host may attach
//!   for characters that no registered face has.
//!
//! The bitmap implementation is permanent debug-fallback and visual
//! regression oracle — when Sprint 3+ Slug-style rendering lands it stays
//! shipping, it just stops being the default.
//!
//! ## Identity & render-lane domain
//!
//! [`FontId`] is the single, opaque, globally-unique public face identity,
//! minted only by a [`FontIdAllocator`] (raw `1..=u64::MAX`) or the reserved
//! [`FontId::BITMAP`] (raw `0`). Outline-affecting state is carried in
//! canonical fixed-point form ([`VariationSettings`], [`Affine2Fixed`]) so it
//! keys a cache directly — never as a pre-hashed summary. Each [`LayoutRun`]
//! carries a [`TextRenderClass`] render-lane signal (bitmap is the
//! compatibility default), and the renderer-neutral [`OutlineKey`] /
//! [`GlyphOutline`] contract lets a face expose vector outlines (default:
//! [`TextError::UnsupportedOutline`]) without dragging renderer types into
//! this crate.
//!
//! ## Render class is resolved, not switched
//!
//! [`TextRenderClass`] is selected by **font/style resolution** — i.e. which
//! face a [`FontQuery`] resolves to — and is carried per-[`LayoutRun`]. It is
//! **not** a renderer-global switch: a bitmap face and a Slug face can be live
//! in the same scene at the same time, and the renderer dispatches per run
//! rather than flipping a global mode. Font *source* ([`FontSource`]) is
//! modeled separately from render class — the two axes are orthogonal.

#![forbid(unsafe_code)]

pub mod bidi;
pub mod bitmap;
pub mod canonical;
pub mod composite;
mod directed;
pub mod engine;
mod fallback;
pub mod font_id;
pub mod hinting;
mod layout_store;
pub mod outline;
pub mod sfnt;
pub mod shaping;
pub mod system;
pub mod system_fonts;
mod system_layout;
#[doc(hidden)]
pub use system_layout::{may_break_before, wrap_clusters};
pub mod weight;
pub mod wrap;

pub use bitmap::{
    bitmap_glyph, bitmap_scale, cache_key_for, max_glyphs_for_width, measure_line_width,
    normalize_bitmap_char, wrap_text_lines, BitmapTextSystem, BITMAP_FAMILY, GLYPH_ADVANCE_PX,
    GLYPH_CELL_HEIGHT_PX, GLYPH_CELL_WIDTH_PX, REFERENCE_FONT_SIZE_PX,
};
pub use canonical::{Affine2Fixed, Fixed16_16, OpenTypeTag, VariationAxis, VariationSettings};
pub use composite::{CompositeTextSystem, FontSource, SfntRegisterError};
pub use engine::{layout_width_px, LineMetrics, PreparedText, TextEngine, TextLayout};
pub use fallback::FallbackError;
pub use font_id::{FontId, FontIdAllocator};
pub use hinting::{compute_blue_zones, hint_outline, hint_outline_with_zones, BlueZones};
#[doc(hidden)]
pub use layout_store::{LayoutOwner, LayoutScope, LayoutStore};
pub use outline::{cubic_to_quadratics, GlyphOutline, OutlineBounds, OutlineCommand, OutlineKey};
pub use sfnt::{SfntError, SfntFace, SfntMetrics};
pub use system::{
    FontQuery, FontRegistryRevision, GlyphCacheKey, GlyphFormat, GlyphImage, HintingMode,
    LayoutGlyph, LayoutRun, LayoutSpec, PartLayout, ShapedGlyph, ShapedText, TextAlign,
    TextCluster, TextError, TextRenderClass, TextSystem,
};
pub use system_fonts::{
    MissingGlyph, MissingGlyphHook, SystemFaceKey, SystemFonts, SystemGlyph, SystemPicture,
    SystemRequest, SystemRun, SystemShaped,
};
pub use weight::{outset_outline, system_text_outset};
