#![forbid(unsafe_code)]
//! # mikui-vector — backend-neutral 2D paths + Slug glyph encoder
//!
//! `mikui-vector` owns the **CPU/path** half of mikui's vector text lane: a
//! renderer-independent path/curve model and a deterministic Slug-style glyph
//! curve/band encoder. Per the Sprint 7 ownership ADR (#64) it sits one layer
//! above `mikui-text` and one layer below any GPU adapter:
//!
//! ```text
//! mikui-vector  ->  mikui-text          (this crate; no GPU)
//! mikui-wgpu  ->  mikui-vector + wgpu   (#66; GPU packing)
//! ```
//!
//! ## What this crate owns
//!
//! - [`path`] — a backend-neutral [`path::VectorPath`] of move/line/quadratic/
//!   cubic/close commands plus fill, transform, and bounds. General icons,
//!   strokes, and analytic primitives are *representable*; the glyph lane
//!   (Sprint 7) and the general Bézier lane (Sprint 8 §3.1 Wave 1) are both
//!   implemented end-to-end.
//! - [`stroke`] — the backend-neutral [`stroke::Stroke`] descriptor
//!   ([`stroke::LineCap`], [`stroke::LineJoin`], [`stroke::DashPattern`]) held
//!   alongside a [`path::VectorPath`].
//! - [`stroke_expand`] — CPU stroke expansion
//!   ([`stroke_expand::stroke_to_fill`]): a centreline path + [`stroke::Stroke`]
//!   lowered to a fillable [`path::VectorPath`] (caps, joins, dashing) the Slug
//!   coverage encoder can rasterize (Sprint 8 §3.1 Wave 1, #138).
//! - [`bezier`] — cubic→quadratic subdivision at a hard-coded
//!   [`bezier::CUBIC_SUBDIVISION_TOLERANCE_DEG`] tolerance, so the general
//!   encoder can lower arbitrary cubics for Slug (quadratic-only).
//! - [`encode`] — the deterministic [`encode::encode_vector_path`] encoder for
//!   *arbitrary* paths (cubics subdivided, bounds computed, NaN/Inf rejected)
//!   plus its content-derived [`encode::VectorPathKey`] and
//!   [`encode::VectorPathBlobCache`]. Emits the same [`slug::SlugGlyph`] record
//!   contract as the glyph lane.
//! - [`outline`] — the faithful 1:1 conversion of `mikui-text`'s resolved
//!   [`GlyphOutline`] into a [`path::VectorPath`]
//!   ([`outline::glyph_outline_to_path`]). Conversion never reapplies
//!   variation, synthesis, affine transform, or bounds — the outline arrives
//!   fully resolved from `mikui-text`.
//! - [`slug`] — the deterministic [`slug::encode_slug_glyph`] encoder and the
//!   [`slug::SlugBlobCache`], keyed by the collision-free
//!   [`slug::SlugGlyphKey`].
//! - [`color`], [`gradient`], [`paint`], [`document`] — the plain *data* of
//!   parsed vector art (#1250, moved from `mikui-svg`): the straight-alpha
//!   [`color::Color`], [`gradient::Gradient`] (kind + stops), the resolved
//!   [`paint::Paint`], and the render-ready [`document::Document`] /
//!   [`document::Shape`] / [`document::ViewBox`]. This crate still parses
//!   nothing: text parsing (`parse_svg`, `parse_color`, ...) stays in
//!   `mikui-svg`.
//! - [`arc`] — the SVG elliptical-arc → cubic geometry
//!   ([`arc::arc_to_cubics`]) and [`transform`] — the affine
//!   [`transform::compose`] helper.
//! - [`sfnt_bridge`] — the fallible SFNT → [`slug::SlugGlyph`] extraction
//!   bridge ([`sfnt_bridge::extract_slug_glyph`], #169): resolves an
//!   `mikui-text` [`SfntFace`] glyph outline, converts it, and encodes it
//!   through [`slug::SlugBlobCache::encode_with_units_per_em`], with a typed
//!   [`sfnt_bridge::TextExtractionError`] for composite glyphs, non-quadratic
//!   curves, and missing outline data.
//!
//! The canonical fixed-point identity values the key is built from
//! ([`VariationSettings`], [`Affine2Fixed`]) and the outline request/data
//! contract ([`GlyphOutline`], [`OutlineKey`]) are **owned by `mikui-text`**
//! (#61); this crate consumes and re-exports them, it does not redefine them.
//!
//! ## What this crate must NOT own
//!
//! No WGPU type, shader, buffer, bind group, device, queue, or surface appears
//! anywhere in this crate, and its dependency tree contains no WGPU crate. GPU
//! packing and ordered render lanes are #66's responsibility. Where a glyph or
//! a path is placed on the screen is plain data of this crate (`placed`), and
//! so is the quad of a placed glyph, with its flip to y-down screen pixels:
//! whichever backend draws it reads the same numbers.
//!
//! ## Two distinct caches
//!
//! This crate's [`slug::SlugBlobCache`] is primarily a **size-independent
//! outline cache**: the encoded curve/band blob depends only on font
//! identity, glyph id, variations, synthesis, and the outline-local affine —
//! never on pixel size or subpixel position, and not on hinting either as
//! long as [`slug::SlugGlyphKey::hint`] is `None` (every caller before #261,
//! and every caller that still doesn't request hinting). Opting into a
//! non-`HintingMode::None` mode (#261) folds the target pixel size into that
//! one key via [`slug::SlugHintSpec`], since a grid-fit outline is a function
//! of the size it was fit to — so a hinted cache's blob count grows with the
//! distinct sizes actually requested, instead of staying one-per-glyph. This
//! is still deliberately separate from `mikui-text`'s **size-dependent
//! bitmap raster cache** (`GlyphCacheKey` / `GlyphImage`), which always keys
//! on pixel size and subpixel variant because a rasterized bitmap *always*
//! changes with size.
//!
//! ## Contract for downstream consumers (#66)
//!
//! The records produced here — glyph bounds, quadratic curve records
//! `(p0, p1, p2)`, horizontal/vertical band ranges, and curve-index streams,
//! all in font units y-up — are the versioned contract. #66 may serialize and
//! GPU-pack them but may not reimplement or reinterpret the band algorithm.
//!
pub mod arc;
pub mod bezier;
pub mod color;
pub mod document;
pub mod encode;
pub mod gradient;
pub mod outline;
pub mod paint;
pub mod path;
pub mod placed;
pub mod sfnt_bridge;
pub mod slug;
pub mod stroke;
pub mod stroke_expand;
pub mod transform;

pub use bezier::{subdivide_cubic, SubdivisionError, CUBIC_SUBDIVISION_TOLERANCE_DEG};
pub use color::Color;
pub use document::{Document, Shape, ViewBox};
pub use encode::{encode_vector_path, VectorPathBlobCache, VectorPathEncodeError, VectorPathKey};
pub use gradient::{normalize_stops, Gradient, GradientKind, Stop};
pub use outline::glyph_outline_to_path;
pub use paint::Paint;
pub use path::{Affine2, Bounds, FillRule, PathCommand, Vec2, VectorPath};
pub use placed::{
    GlyphQuad, GradientUnits, PathPaint, PlacedGradientPath, PlacedSlugGlyph, PlacedStroke,
    PlacedVectorPath,
};
pub use sfnt_bridge::{extract_slug_glyph, TextExtractionError};
pub use slug::{
    encode_slug_glyph, BandRange, GlyphBounds, SlugBlobCache, SlugConfig, SlugCurve,
    SlugEncodeError, SlugGlyph, SlugGlyphKey, SlugHintSpec,
};
pub use stroke::{DashPattern, LineCap, LineJoin, Stroke};
pub use stroke_expand::stroke_to_fill;

// Re-export the `mikui-text`-owned identity + outline contract this crate keys
// on and consumes, so downstream consumers need not also name `mikui-text` for
// these types. `mikui-text` remains their single source of truth (#61).
pub use mikui_text::{
    Affine2Fixed, Fixed16_16, FontId, FontIdAllocator, GlyphOutline, HintingMode, LayoutGlyph,
    LayoutRun, OpenTypeTag, OutlineBounds, OutlineCommand, OutlineKey, SfntError, SfntFace,
    SfntMetrics, TextRenderClass, VariationAxis, VariationSettings,
};
