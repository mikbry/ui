//! SFNT provider for TrueType and static OpenType CFF outlines.
//!
//! The SFNT container, metrics, style metadata, kerning, and TrueType
//! outlines are decoded here. Skrifa decodes static CFF outlines and
//! their Unicode maps. Both sources feed the same quadratic outline API.
//!
//! ## Deliberately narrow runtime scope
//!
//! - face index 0 of a single-font `sfnt` or a selected member of a `ttcf`
//!   collection,
//! - the SFNT table directory, validated for in-bounds offsets/lengths,
//! - `head` / `maxp` / `hhea` / `hmtx` for metrics, `cmap` **format 4** (the
//!   format the fixture's Unicode subtable uses), `loca` + `glyf` for simple
//!   TrueType quadratic outlines **and** composite (component) outlines
//!   (#660: a glyph built from one or more other glyphs placed by an
//!   explicit `(dx, dy)` offset — Lato's `:`/`;`/accented letters/`…` are
//!   all composite — see [`SfntFace::glyph_outline`]'s own doc for the
//!   exact supported shape and its one remaining decline), and minimal
//!   `name` data for the family (typographic family, name id 16, preferred
//!   over the compatibility family, id 1, when both are present — #181's
//!   grouping key for weight/style variants of one family),
//! - an optional `OS/2` table's `usWeightClass` / `fsSelection` italic bit
//!   (#181: selecting regular/semibold/bold/italic variants), defaulting to
//!   regular/upright (400, non-italic) when the table is absent or
//!   unreadable — never a hard parse failure,
//! - horizontal pair kerning from the `GPOS` `kern` feature, with the legacy
//!   `kern` table's version-0 format-0 horizontal subtables as a fallback,
//! - static `CFF ` Type 2 outlines, converted to quadratics, and Unicode
//!   character mapping via `cmap` format 4 or 12 for these faces,
//! - advances and simple-or-composite quadratic outlines, y-up in font units.
//!
//! Everything outside that slice is a **typed** [`SfntError`]: CFF2 outlines
//! ([`SfntError::UnsupportedOutlineFormat`]), color/bitmap glyph tables
//! ([`SfntError::UnsupportedColorGlyphs`]), a composite component placed by
//! point-matching rather than an explicit offset
//! ([`SfntError::CompositeGlyph`] — see [`SfntFace::glyph_outline`]'s own
//! doc), malformed/truncated tables ([`SfntError::Malformed`]), and
//! unmapped characters (`None` from [`SfntFace::glyph_index`], surfaced at
//! layout as bitmap fallback).
//!
//! ## Identity boundary
//!
//! [`SfntFace`] is a pure decoder — it never mints a [`FontId`](crate::FontId).
//! The provider adapter (`SfntProvider`) plugs into #62's registry, which owns
//! the shared [`FontIdAllocator`](crate::FontIdAllocator) and is the single
//! authority for the public [`FontId`](crate::FontId) /
//! [`TextRenderClass`](crate::TextRenderClass) of a face. Glyphs the face lacks
//! are split out at **layout time** into registry-validated bitmap-fallback
//! runs — never dropped, never silently substituted after layout.

use std::sync::Arc;

use crate::canonical::{Affine2Fixed, Fixed16_16};
use crate::outline::{GlyphOutline, OutlineBounds, OutlineCommand};

mod cff;
mod gpos;

/// Typed failure modes of the narrow SFNT decoder.
///
/// The variants map 1:1 to the "rejects unsupported/malformed inputs with typed
/// errors" acceptance criterion: each is a distinct, matchable reason the
/// fixture-narrow parser declined, never a generic catch-all.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SfntError {
    /// The byte blob is shorter than a structure it must contain, or a table
    /// offset/length points outside the blob. Carries a short static label for
    /// the structure that failed its bounds check.
    #[error("malformed or truncated SFNT: {0}")]
    Malformed(&'static str),
    /// The `sfnt` version tag is not one this decoder accepts (`0x00010000`,
    /// `true`, `OTTO`, or `ttcf`).
    #[error("unrecognized sfnt version: {0:#010x}")]
    UnknownSfntVersion(u32),
    /// A required table is absent from the directory.
    #[error("missing required SFNT table: {0}")]
    MissingTable(&'static str),
    /// The requested face index is past the end of a `ttcf` collection (or
    /// nonzero for a single-font file).
    #[error("face index {0} out of range")]
    FaceIndexOutOfRange(u32),
    /// The font uses an unsupported outline source, such as CFF2.
    #[error("unsupported SFNT outline format (expected TrueType or static OpenType CFF)")]
    UnsupportedOutlineFormat,
    /// The font's primary glyph source is a color or embedded-bitmap table
    /// (`CBDT`/`CBLC`/`sbix`/`COLR`), unsupported here.
    #[error("color/bitmap glyph tables are not supported by the narrow SFNT decoder")]
    UnsupportedColorGlyphs,
    /// No Unicode `cmap` subtable in a format this decoder understands
    /// (format 4 for TrueType, format 4 or 12 for CFF) was found.
    #[error("no supported Unicode cmap subtable found")]
    UnsupportedCmap,
    /// A glyph id was requested that is past `maxp.numGlyphs`.
    #[error("glyph id {0} out of range")]
    GlyphOutOfRange(u16),
    /// The glyph is a composite (component) glyph this decoder's limited
    /// composite support can't resolve: a component whose placement is
    /// point-matching (`ARGS_ARE_XY_VALUES` unset) rather than an explicit
    /// (dx, dy) offset — see [`SfntFace::glyph_outline`]'s own doc for what
    /// composite shape *is* supported.
    #[error(
        "point-matching composite glyph components are not supported by the narrow SFNT decoder"
    )]
    CompositeGlyph,
}

/// A four-byte big-endian read of an SFNT table tag.
fn read_tag(data: &[u8], off: usize) -> Result<[u8; 4], SfntError> {
    data.get(off..off + 4)
        .map(|s| [s[0], s[1], s[2], s[3]])
        .ok_or(SfntError::Malformed("table tag"))
}

fn read_u16(data: &[u8], off: usize) -> Result<u16, SfntError> {
    data.get(off..off + 2)
        .map(|s| u16::from_be_bytes([s[0], s[1]]))
        .ok_or(SfntError::Malformed("u16"))
}

fn read_i16(data: &[u8], off: usize) -> Result<i16, SfntError> {
    read_u16(data, off).map(|v| v as i16)
}

fn read_u32(data: &[u8], off: usize) -> Result<u32, SfntError> {
    data.get(off..off + 4)
        .map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or(SfntError::Malformed("u32"))
}

fn read_i8(data: &[u8], off: usize) -> Result<i8, SfntError> {
    data.get(off)
        .map(|&b| b as i8)
        .ok_or(SfntError::Malformed("i8"))
}

/// A signed 2.14 fixed-point value (14 fractional bits) — the component
/// transform scale format a composite `glyf` record stores.
fn read_f2dot14(data: &[u8], off: usize) -> Result<f32, SfntError> {
    Ok(read_i16(data, off)? as f32 / 16384.0)
}

/// Deepest a composite glyph may nest through its own components before
/// [`SfntFace::glyph_outline_with_depth`] gives up with a typed error — a
/// real font's own composites (an accented letter, `:`'s two `period`
/// references) are 1-2 deep; this is generous headroom. Bounds *depth*
/// only — a malformed or adversarial `glyf` table's real unbounded-work
/// risk is fan-out (many sibling components per level, `MORE_COMPONENTS`
/// looped, each of those recursing into more), which this alone does not
/// cap; see [`MAX_COMPOSITE_COMPONENTS`] for the budget that does.
const MAX_COMPOSITE_DEPTH: u8 = 8;

/// Most components [`SfntFace::glyph_outline_with_depth`] will decode in
/// total across one top-level [`SfntFace::glyph_outline`] call, shared
/// across the whole recursive call tree (not reset per recursive call) —
/// the actual bound on total decode work a malformed or adversarial
/// `glyf` table can force, regardless of how it's shaped between
/// [`MAX_COMPOSITE_DEPTH`]'s depth and `MORE_COMPONENTS`'s fan-out. A real
/// font's own composites use a small handful of components; this is
/// generous headroom, not a limit any real glyph should ever hit.
const MAX_COMPOSITE_COMPONENTS: u32 = 64;

/// Offset + length of one table within the blob, validated in bounds.
#[derive(Debug, Clone, Copy)]
struct TableRecord {
    offset: usize,
    length: usize,
}

impl TableRecord {
    /// The table's bytes, re-validated against the blob length.
    fn slice<'a>(&self, data: &'a [u8], name: &'static str) -> Result<&'a [u8], SfntError> {
        data.get(self.offset..self.offset + self.length)
            .ok_or(SfntError::Malformed(name))
    }
}

/// A located, validated `kern` version-0 format-0 horizontal subtable:
/// `nPairs` sorted `(left, right, value)` triples immediately following the
/// format-0 header, ready for binary search. Never constructed for a missing
/// `kern` table or an unsupported subtable (vertical, cross-stream, minimum,
/// or a format other than 0) — those degrade to "no kerning data" rather than
/// a parse failure. `override_values` (coverage bit 3) is retained — it
/// changes how [`SfntFace::kerning`] combines this subtable's contribution
/// with earlier ones, not whether the subtable is usable at all.
#[derive(Debug, Clone, Copy)]
struct KernSubtable {
    /// Offset of the first `(left, right, value)` triple.
    pairs_offset: usize,
    n_pairs: u16,
    /// Coverage bit 3: a pair value found here replaces the running total
    /// rather than adding to it (OpenType "override" semantics).
    override_values: bool,
}

#[derive(Debug, Clone)]
enum OutlineSource {
    TrueType {
        index_to_loc_long: bool,
        cmap_format4: TableRecord,
        loca: TableRecord,
        glyf: TableRecord,
    },
    Cff(cff::CffSource),
}

/// A decoded SFNT face with TrueType or static CFF outlines.
///
/// Owns its backing bytes via `Arc<[u8]>` so the parsed face is
/// `Send + Sync + 'static` and can live behind the registry's
/// `Arc<dyn TextSystem>` / provider boxes. Table offsets are validated at parse
/// time; individual glyph outlines are decoded on demand.
#[derive(Debug, Clone)]
pub struct SfntFace {
    data: Arc<[u8]>,
    #[cfg(feature = "opentype-shaping")]
    collection_index: u32,
    units_per_em: u16,
    num_glyphs: u16,
    number_of_h_metrics: u16,
    ascender: i16,
    descender: i16,
    line_gap: i16,
    outlines: OutlineSource,
    hmtx: TableRecord,
    family_name: Option<String>,
    /// `OS/2.usWeightClass`, or `400` (regular) when the table is absent or
    /// unreadable.
    weight_class: u16,
    /// `OS/2.fsSelection` bit 0, or `false` when the table is absent or
    /// unreadable.
    italic: bool,
    gpos_kerning: Option<(TableRecord, gpos::GposKerning)>,
    /// The `kern` table's usable format-0 horizontal subtables, in file
    /// order (empty if the face has none). [`SfntFace::kerning`] combines
    /// all of them per OpenType accumulation/override rules, not just the
    /// first.
    kern: Vec<KernSubtable>,
    /// Lazily computed cross-glyph alignment zones (#261 follow-up scope
    /// item 3), used by [`crate::hinting::HintingMode::Autohint`]. `Arc`
    /// (rather than a bare `OnceLock`) so a cheap `Clone` of this face —
    /// this type's whole design, per its own doc above — shares one
    /// computation instead of silently losing the cache. See
    /// [`SfntFace::blue_zones`].
    blue_zones: Arc<std::sync::OnceLock<crate::hinting::BlueZones>>,
}

/// Resolved horizontal/vertical line metrics for the face, in font units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SfntMetrics {
    pub units_per_em: u16,
    pub ascender: i16,
    pub descender: i16,
    pub line_gap: i16,
}

impl SfntFace {
    #[cfg(feature = "opentype-shaping")]
    pub(crate) fn shaping_source(&self) -> (&Arc<[u8]>, u32) {
        (&self.data, self.collection_index)
    }

    /// Decode face `index` from a single-font `sfnt` or a `ttcf` collection.
    ///
    /// Validates the table directory and every required table's bounds up
    /// front; returns a typed [`SfntError`] for anything outside the narrow
    /// supported slice. `index` must be `0` for a single-font file.
    pub fn parse(bytes: Arc<[u8]>, index: u32) -> Result<Self, SfntError> {
        let table_dir = Self::table_directory_offset(&bytes, index)?;
        let tables = Self::read_table_directory(&bytes, table_dir)?;

        let find = |tag: &[u8; 4]| tables.iter().find(|(t, _)| t == tag).map(|(_, r)| *r);

        let otto = read_tag(&bytes, table_dir)? == *b"OTTO";
        let truetype = find(b"glyf").zip(find(b"loca")).filter(|_| !otto);
        let has_cff = find(b"CFF ").is_some();
        if truetype.is_none() && !(otto && has_cff) {
            if has_cff || find(b"CFF2").is_some() {
                return Err(SfntError::UnsupportedOutlineFormat);
            }
            if find(b"CBDT").is_some()
                || find(b"CBLC").is_some()
                || find(b"sbix").is_some()
                || find(b"COLR").is_some()
            {
                return Err(SfntError::UnsupportedColorGlyphs);
            }
            return Err(SfntError::MissingTable(if otto {
                "CFF "
            } else {
                "glyf/loca"
            }));
        }

        let head = find(b"head").ok_or(SfntError::MissingTable("head"))?;
        let maxp = find(b"maxp").ok_or(SfntError::MissingTable("maxp"))?;
        let hhea = find(b"hhea").ok_or(SfntError::MissingTable("hhea"))?;
        let hmtx = find(b"hmtx").ok_or(SfntError::MissingTable("hmtx"))?;
        let cmap = find(b"cmap").ok_or(SfntError::MissingTable("cmap"))?;

        // `head`: units-per-em (offset 18).
        let head_bytes = head.slice(&bytes, "head")?;
        let units_per_em = read_u16(head_bytes, 18)?;
        if units_per_em == 0 {
            return Err(SfntError::Malformed("head.unitsPerEm == 0"));
        }

        let num_glyphs = read_u16(maxp.slice(&bytes, "maxp")?, 4)?;

        // `hhea`: ascender (4), descender (6), lineGap (8), numberOfHMetrics
        // (34) — the count of full advance entries in `hmtx`.
        let hhea_bytes = hhea.slice(&bytes, "hhea")?;
        let ascender = read_i16(hhea_bytes, 4)?;
        let descender = read_i16(hhea_bytes, 6)?;
        let line_gap = read_i16(hhea_bytes, 8)?;
        let number_of_h_metrics = read_u16(hhea_bytes, 34)?;
        if number_of_h_metrics == 0 {
            return Err(SfntError::Malformed("hhea.numberOfHMetrics == 0"));
        }

        let outlines = if let Some((glyf, loca)) = truetype {
            let index_to_loc_long = match read_i16(head_bytes, 50)? {
                0 => false,
                1 => true,
                _ => return Err(SfntError::Malformed("head.indexToLocFormat")),
            };
            OutlineSource::TrueType {
                index_to_loc_long,
                cmap_format4: Self::find_unicode_cmap_format4(&bytes, cmap)?,
                loca,
                glyf,
            }
        } else {
            OutlineSource::Cff(cff::CffSource::parse(&bytes, index)?)
        };
        let family_name = find(b"name").and_then(|name| Self::read_family_name(&bytes, name).ok());
        let (weight_class, italic) = find(b"OS/2")
            .and_then(|os2| Self::read_os2(&bytes, os2).ok())
            .unwrap_or((400, false));
        let gpos_kerning = find(b"GPOS").and_then(|table| {
            let kerning = gpos::GposKerning::parse(table.slice(&bytes, "GPOS").ok()?)?;
            Some((table, kerning))
        });
        let kern = find(b"kern")
            .and_then(|k| Self::find_kern_subtables(&bytes, k).ok())
            .unwrap_or_default();

        Ok(Self {
            #[cfg(feature = "opentype-shaping")]
            collection_index: index,
            data: bytes,
            units_per_em,
            num_glyphs,
            number_of_h_metrics,
            ascender,
            descender,
            line_gap,
            outlines,
            hmtx,
            family_name,
            weight_class,
            italic,
            gpos_kerning,
            kern,
            blue_zones: Arc::new(std::sync::OnceLock::new()),
        })
    }

    /// Offset of the table directory for face `index`, handling the `ttcf`
    /// collection header. A single-font file accepts only index 0.
    fn table_directory_offset(data: &[u8], index: u32) -> Result<usize, SfntError> {
        let version = read_u32(data, 0)?;
        match version {
            // `ttcf`: collection header — numFonts (8), offsets[] (12..).
            0x7474_6366 => {
                let num_fonts = read_u32(data, 8)?;
                if index >= num_fonts {
                    return Err(SfntError::FaceIndexOutOfRange(index));
                }
                let entry = (index as usize)
                    .checked_mul(4)
                    .and_then(|offset| offset.checked_add(12))
                    .filter(|&offset| offset <= data.len().saturating_sub(4))
                    .ok_or(SfntError::Malformed("collection face offsets"))?;
                let off = read_u32(data, entry)? as usize;
                if off > data.len().saturating_sub(12) {
                    return Err(SfntError::Malformed("collection face directory"));
                }
                // The per-face offset table itself carries an sfnt version.
                match read_u32(data, off)? {
                    0x0001_0000 | 0x7472_7565 | 0x4F54_544F => Ok(off),
                    other => Err(SfntError::UnknownSfntVersion(other)),
                }
            }
            // Single-font TrueType, legacy TrueType, or OpenType CFF.
            0x0001_0000 | 0x7472_7565 | 0x4F54_544F => {
                if index != 0 {
                    return Err(SfntError::FaceIndexOutOfRange(index));
                }
                Ok(0)
            }
            other => Err(SfntError::UnknownSfntVersion(other)),
        }
    }

    /// Parse the `(tag, record)` list of the table directory at `dir_off`,
    /// validating every record's bounds against the blob.
    fn read_table_directory(
        data: &[u8],
        dir_off: usize,
    ) -> Result<Vec<([u8; 4], TableRecord)>, SfntError> {
        let num_tables = read_u16(data, dir_off + 4)? as usize;
        let mut tables = Vec::with_capacity(num_tables);
        for i in 0..num_tables {
            let rec = dir_off + 12 + i * 16;
            let tag = read_tag(data, rec)?;
            let offset = read_u32(data, rec + 8)? as usize;
            let length = read_u32(data, rec + 12)? as usize;
            // Validate in-bounds now so later table reads can trust the record.
            if offset
                .checked_add(length)
                .is_none_or(|end| end > data.len())
            {
                return Err(SfntError::Malformed("table record out of bounds"));
            }
            tables.push((tag, TableRecord { offset, length }));
        }
        Ok(tables)
    }

    /// Locate a Unicode `cmap` format-4 subtable, preferring Windows BMP
    /// (platform 3 / encoding 1) then Unicode (platform 0). Returns the
    /// subtable as a [`TableRecord`].
    fn find_unicode_cmap_format4(data: &[u8], cmap: TableRecord) -> Result<TableRecord, SfntError> {
        let base = cmap.offset;
        let num_subtables = read_u16(data, base + 2)? as usize;
        let mut best: Option<usize> = None;
        let mut best_rank = u8::MAX;
        for i in 0..num_subtables {
            let rec = base + 4 + i * 8;
            let platform = read_u16(data, rec)?;
            let encoding = read_u16(data, rec + 2)?;
            let sub_off = base + read_u32(data, rec + 4)? as usize;
            // Only Unicode-capable subtables, and only format 4.
            let unicode = matches!((platform, encoding), (3, 1) | (3, 10) | (0, _));
            if !unicode {
                continue;
            }
            if read_u16(data, sub_off).unwrap_or(0) != 4 {
                continue;
            }
            // Prefer Windows BMP (rank 0), then any Unicode platform (rank 1).
            let rank = if platform == 3 { 0 } else { 1 };
            if rank < best_rank {
                best_rank = rank;
                best = Some(sub_off);
            }
        }
        let sub_off = best.ok_or(SfntError::UnsupportedCmap)?;
        // The subtable's own length field bounds the format-4 arrays.
        let length = read_u16(data, sub_off + 2)? as usize;
        if sub_off + length > data.len() {
            return Err(SfntError::Malformed("cmap subtable out of bounds"));
        }
        Ok(TableRecord {
            offset: sub_off,
            length,
        })
    }

    /// Read the grouping family name: the typographic family (name id 16) —
    /// which groups weight/style variants beyond the four RIBBI styles
    /// (regular/bold/italic/bold-italic) under one caller-facing name, e.g.
    /// "Open Sans" for both its Regular and SemiBold statics — preferred over
    /// the compatibility family (name id 1), which several non-RIBBI statics
    /// instead bake the style into (e.g. "Open Sans SemiBold"). Either way,
    /// prefers a Windows UTF-16BE record then a Macintosh Roman record.
    /// Best-effort: a font with an unreadable name table simply reports
    /// `None`.
    fn read_family_name(data: &[u8], name: TableRecord) -> Result<String, SfntError> {
        if let Ok(typographic) = Self::read_name_record(data, name, 16) {
            return Ok(typographic);
        }
        Self::read_name_record(data, name, 1)
    }

    /// Read one `name` table record (by name id) as UTF-8, preferring a
    /// Windows UTF-16BE record then a Macintosh Roman record.
    fn read_name_record(
        data: &[u8],
        name: TableRecord,
        target_id: u16,
    ) -> Result<String, SfntError> {
        let base = name.offset;
        let count = read_u16(data, base + 2)? as usize;
        let string_offset = base + read_u16(data, base + 4)? as usize;
        let mut mac_fallback: Option<String> = None;
        for i in 0..count {
            let rec = base + 6 + i * 12;
            let platform = read_u16(data, rec)?;
            let _encoding = read_u16(data, rec + 2)?;
            let name_id = read_u16(data, rec + 6)?;
            if name_id != target_id {
                continue;
            }
            let length = read_u16(data, rec + 8)? as usize;
            let str_off = string_offset + read_u16(data, rec + 10)? as usize;
            let raw = data
                .get(str_off..str_off + length)
                .ok_or(SfntError::Malformed("name string"))?;
            match platform {
                // Windows: UTF-16BE.
                3 => {
                    // `as_chunks` stabilized in Rust 1.88, below the workspace's
                    // 1.87 MSRV — `chunks_exact` stays the MSRV-compatible choice.
                    // `unknown_lints` keeps this buildable on clippy versions that
                    // predate the `chunks_exact_to_as_chunks` lint (e.g. local dev
                    // toolchains older than CI's floating `stable`).
                    #[allow(unknown_lints, clippy::chunks_exact_to_as_chunks)]
                    let units: Vec<u16> = raw
                        .chunks_exact(2)
                        .map(|c| u16::from_be_bytes([c[0], c[1]]))
                        .collect();
                    if let Ok(s) = String::from_utf16(&units) {
                        return Ok(s);
                    }
                }
                // Macintosh Roman (ASCII subset for Latin names) — kept as a
                // fallback so a Windows record always wins when present.
                1 if mac_fallback.is_none() && raw.is_ascii() => {
                    mac_fallback = Some(String::from_utf8_lossy(raw).into_owned());
                }
                _ => {}
            }
        }
        mac_fallback.ok_or(SfntError::MissingTable("name record"))
    }

    /// Read `OS/2.usWeightClass` (offset 4) and the italic bit of
    /// `fsSelection` (offset 62, bit 0), the OpenType conventions for a
    /// face's numeric weight and upright/italic style. Requires the table to
    /// be at least 64 bytes (through `fsSelection`) — every OS/2 version
    /// since the original 1.0 spec satisfies this.
    fn read_os2(data: &[u8], os2: TableRecord) -> Result<(u16, bool), SfntError> {
        let bytes = os2.slice(data, "OS/2")?;
        if bytes.len() < 64 {
            return Err(SfntError::Malformed("OS/2 too short"));
        }
        let weight_class = read_u16(bytes, 4)?;
        let fs_selection = read_u16(bytes, 62)?;
        let italic = fs_selection & 0x0001 != 0;
        Ok((weight_class, italic))
    }

    /// Locate every usable `kern` subtable: version-0 header, format-0,
    /// flagged horizontal, and neither cross-stream nor minimum. Unlike a
    /// kerning subtable, a **minimum** subtable (coverage bit 1) defines a
    /// floor the glyphs' natural advance must not fall below, not an
    /// adjustment to apply — folding its value in as if it were ordinary
    /// kerning would apply that floor as a kern instead, over-tightening the
    /// pair. This decoder doesn't implement minimum-constraint semantics, so
    /// those subtables are skipped entirely (degrading to "no kerning data
    /// from this subtable") rather than misread.
    ///
    /// Vertical, cross-stream, or non-format-0 subtables are skipped too.
    /// Every other subtable is collected, in file order: OpenType defines a
    /// `kern` table's subtables as cumulative (see [`SfntFace::kerning`]),
    /// not "first match wins" — a font can legitimately ship more than one
    /// horizontal format-0 subtable (e.g. a base set plus an
    /// override/supplement).
    fn find_kern_subtables(data: &[u8], kern: TableRecord) -> Result<Vec<KernSubtable>, SfntError> {
        let base = kern.offset;
        let table_end = base + kern.length;
        let version = read_u16(data, base)?;
        if version != 0 {
            // The legacy Apple `kern` table (version 1.0, i.e. a leading
            // `0x0001_0000`) uses an entirely different subtable layout this
            // narrow decoder does not parse.
            return Err(SfntError::Malformed("kern.version"));
        }
        let n_tables = read_u16(data, base + 2)?;
        let mut cursor = base + 4;
        let mut subtables = Vec::new();
        for _ in 0..n_tables {
            if cursor + 6 > table_end {
                return Err(SfntError::Malformed("kern subtable header"));
            }
            let sub_version = read_u16(data, cursor)?;
            let length = read_u16(data, cursor + 2)? as usize;
            let coverage = read_u16(data, cursor + 4)?;
            let sub_end = cursor
                .checked_add(length)
                .ok_or(SfntError::Malformed("kern subtable length"))?;
            // `6` (subtable header) is the floor for any subtable; a format-0
            // body additionally needs its own 8-byte header
            // (nPairs/searchRange/entrySelector/rangeShift), checked below
            // only on the branch that reads it.
            if length < 6 || sub_end > table_end {
                return Err(SfntError::Malformed("kern subtable bounds"));
            }

            // Coverage: bit 0 horizontal, bit 1 minimum, bit 2 cross-stream,
            // bit 3 override; bits 8-15 hold the subtable format for a
            // version-0 `kern` table.
            let horizontal = coverage & 0x0001 != 0;
            let minimum = coverage & 0x0002 != 0;
            let cross_stream = coverage & 0x0004 != 0;
            let override_values = coverage & 0x0008 != 0;
            let format = coverage >> 8;
            if sub_version == 0 && format == 0 && horizontal && !cross_stream && !minimum {
                let format0_base = cursor + 6;
                // The format-0 header itself (nPairs + 3 reserved fields) must
                // fit before `nPairs` is trusted.
                if format0_base + 8 > sub_end {
                    return Err(SfntError::Malformed("kern format-0 header"));
                }
                let n_pairs = read_u16(data, format0_base)?;
                let pairs_offset = format0_base + 8; // skip nPairs/searchRange/entrySelector/rangeShift
                let pairs_end = pairs_offset
                    .checked_add(n_pairs as usize * 6)
                    .ok_or(SfntError::Malformed("kern pairs length"))?;
                if pairs_end > sub_end {
                    return Err(SfntError::Malformed("kern pairs out of bounds"));
                }
                subtables.push(KernSubtable {
                    pairs_offset,
                    n_pairs,
                    override_values,
                });
            }
            cursor = sub_end;
        }
        Ok(subtables)
    }

    /// Font design units per em.
    pub fn units_per_em(&self) -> u16 {
        self.units_per_em
    }

    /// This face's cross-glyph alignment zones (#261 follow-up scope item 3),
    /// computed once on first use from a fixed reference-glyph set (see
    /// [`crate::hinting::compute_blue_zones`]) and cached for the lifetime of
    /// every clone of this face (see the field's own doc).
    pub fn blue_zones(&self) -> &crate::hinting::BlueZones {
        self.blue_zones
            .get_or_init(|| crate::hinting::compute_blue_zones(self))
    }

    /// Number of glyphs in the face (`maxp.numGlyphs`).
    pub fn num_glyphs(&self) -> u16 {
        self.num_glyphs
    }

    /// Resolved line metrics, in font units.
    pub fn metrics(&self) -> SfntMetrics {
        SfntMetrics {
            units_per_em: self.units_per_em,
            ascender: self.ascender,
            descender: self.descender,
            line_gap: self.line_gap,
        }
    }

    /// The family name from the `name` table, if it was readable.
    pub fn family_name(&self) -> Option<&str> {
        self.family_name.as_deref()
    }

    /// `OS/2.usWeightClass` (OpenType convention: 100 thin .. 900 black, 400
    /// regular). `400` when the face carries no `OS/2` table.
    pub fn weight_class(&self) -> u16 {
        self.weight_class
    }

    /// Whether `OS/2.fsSelection`'s italic bit is set. `false` when the face
    /// carries no `OS/2` table.
    pub fn is_italic(&self) -> bool {
        self.italic
    }

    /// Kerning adjustment (font design units, added to the pen position
    /// between `left` and `right`). Negative values pull the pair closer.
    ///
    /// A usable `GPOS` `kern` feature takes precedence for the whole face,
    /// including pairs with no match. For each lookup, the first matching
    /// PairPos subtable contributes the first glyph's design-unit xAdvance.
    /// The pair API uses the Latin default language system, falling back to
    /// the default script. Glyph filtering, placement and device adjustments
    /// require more information than this adjacent-glyph API takes.
    ///
    /// With no usable GPOS pair lookups, legacy `kern` subtables accumulate
    /// in file order. A matching override subtable replaces the running total.
    pub fn kerning(&self, left: u16, right: u16) -> i16 {
        if let Some((table, kerning)) = &self.gpos_kerning {
            let data = &self.data[table.offset..table.offset + table.length];
            return kerning.adjustment(data, left, right);
        }
        let key = ((left as u32) << 16) | (right as u32);
        let mut total: i32 = 0;
        for sub in &self.kern {
            if let Some(value) = Self::lookup_kern_pair(&self.data, sub, key) {
                if sub.override_values {
                    total = value as i32;
                } else {
                    total += value as i32;
                }
            }
        }
        total.clamp(i16::MIN as i32, i16::MAX as i32) as i16
    }

    /// Binary search `sub`'s sorted `(left, right, value)` triples for
    /// `key` (`left << 16 | right`), returning the pair's value if present.
    fn lookup_kern_pair(data: &[u8], sub: &KernSubtable, key: u32) -> Option<i16> {
        let mut lo = 0usize;
        let mut hi = sub.n_pairs as usize;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let off = sub.pairs_offset + mid * 6;
            let entry_left = read_u16(data, off).unwrap_or(0);
            let entry_right = read_u16(data, off + 2).unwrap_or(0);
            let entry_key = ((entry_left as u32) << 16) | (entry_right as u32);
            match entry_key.cmp(&key) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Some(read_i16(data, off + 4).unwrap_or(0)),
            }
        }
        None
    }

    /// Map a Unicode scalar to a glyph id, or `None` if
    /// the character is unmapped (the layout-time bitmap-fallback boundary).
    pub fn glyph_index(&self, ch: char) -> Option<u16> {
        let glyph = match &self.outlines {
            OutlineSource::TrueType { cmap_format4, .. } => {
                self.cmap_format4_lookup(*cmap_format4, u16::try_from(ch as u32).ok()?)
            }
            OutlineSource::Cff(source) => source.glyph_index(&self.data, ch),
        };
        glyph.filter(|&g| g != 0)
    }

    /// Format-4 segment search. Layout mirrors the Apple/Microsoft spec:
    /// `segCountX2` (6), then `endCode[]`, a reserved pad, `startCode[]`,
    /// `idDelta[]`, and `idRangeOffset[]`.
    fn cmap_format4_lookup(&self, table: TableRecord, cp: u16) -> Option<u16> {
        let data = &self.data;
        let base = table.offset;
        let seg_count = read_u16(data, base + 6).ok()? as usize / 2;
        let end_codes = base + 14;
        let start_codes = end_codes + seg_count * 2 + 2;
        let id_deltas = start_codes + seg_count * 2;
        let id_range_offsets = id_deltas + seg_count * 2;

        for seg in 0..seg_count {
            let end = read_u16(data, end_codes + seg * 2).ok()?;
            if cp > end {
                continue;
            }
            let start = read_u16(data, start_codes + seg * 2).ok()?;
            if cp < start {
                return None; // Segments are sorted; a gap means unmapped.
            }
            let delta = read_u16(data, id_deltas + seg * 2).ok()?;
            let range_offset_addr = id_range_offsets + seg * 2;
            let range_offset = read_u16(data, range_offset_addr).ok()?;
            if range_offset == 0 {
                return Some(((cp as u32 + delta as u32) & 0xFFFF) as u16);
            }
            // Indirect: index into the glyph-id array that trails the
            // idRangeOffset table.
            let glyph_addr = range_offset_addr + range_offset as usize + (cp - start) as usize * 2;
            let glyph = read_u16(data, glyph_addr).ok()?;
            if glyph == 0 {
                return Some(0);
            }
            return Some(((glyph as u32 + delta as u32) & 0xFFFF) as u16);
        }
        None
    }

    /// Horizontal advance width of `glyph_id`, in font units. Per the `hmtx`
    /// spec, ids at or beyond `numberOfHMetrics` reuse the last full advance
    /// (monospaced tail).
    pub fn advance_width(&self, glyph_id: u16) -> u16 {
        let metric = glyph_id.min(self.number_of_h_metrics - 1) as usize;
        let off = self.hmtx.offset + metric * 4;
        read_u16(&self.data, off).unwrap_or(0)
    }

    /// `(offset, length)` of `glyph_id` within the `glyf` table, from `loca`.
    fn glyf_range(&self, glyph_id: u16) -> Result<(usize, usize), SfntError> {
        if glyph_id >= self.num_glyphs {
            return Err(SfntError::GlyphOutOfRange(glyph_id));
        }
        let gid = glyph_id as usize;
        let OutlineSource::TrueType {
            index_to_loc_long,
            loca,
            glyf,
            ..
        } = self.outlines
        else {
            unreachable!("glyf_range is only called for TrueType outlines");
        };
        let (start, end) = if index_to_loc_long {
            let o = loca.offset;
            (
                read_u32(&self.data, o + gid * 4)? as usize,
                read_u32(&self.data, o + (gid + 1) * 4)? as usize,
            )
        } else {
            // Short loca stores half-offsets.
            let o = loca.offset;
            (
                read_u16(&self.data, o + gid * 2)? as usize * 2,
                read_u16(&self.data, o + (gid + 1) * 2)? as usize * 2,
            )
        };
        if end < start {
            return Err(SfntError::Malformed("loca offsets out of order"));
        }
        Ok((glyf.offset + start, end - start))
    }

    /// Decode the outline of `glyph_id` into a fully-resolved
    /// [`GlyphOutline`], font units **y-up**, with `ink_bounds` matching the
    /// emitted points.
    ///
    /// An empty glyph (e.g. the space glyph: `loca[gid] == loca[gid+1]`)
    /// resolves to an outline with no commands and zero bounds.
    ///
    /// Static CFF decoding retains fractional font units. Cubic curves are
    /// converted to quadratic segments with a maximum approximation error
    /// of 0.0001 em.
    ///
    /// A TrueType composite (component) glyph — `:`/`;` in Lato, built from two
    /// `period`-component references rather than their own contours, is the
    /// repro that motivated this — is decomposed: each component's own
    /// glyph is decoded (recursively, through a nested composite, up to
    /// `MAX_COMPOSITE_DEPTH`), transformed by its `(a, b, c, d, dx, dy)`
    /// record via `apply_transform` (honoring `SCALED_COMPONENT_OFFSET`
    /// when set — the offset is itself run through the component's own
    /// linear part first), and the results concatenated. The one composite
    /// shape this declines, with [`SfntError::CompositeGlyph`], is a
    /// component placed by **point matching** (`ARGS_ARE_XY_VALUES` unset,
    /// i.e. "align my point N to the compound's point M") rather than an
    /// explicit `(dx, dy)` — real but rare, and matching an anchor point
    /// across two already-decoded outlines is meaningfully more machinery
    /// than this narrow decoder's "own the stack" scope has taken on so far.
    pub fn glyph_outline(&self, glyph_id: u16) -> Result<GlyphOutline, SfntError> {
        if let OutlineSource::Cff(source) = &self.outlines {
            if glyph_id >= self.num_glyphs {
                return Err(SfntError::GlyphOutOfRange(glyph_id));
            }
            return source.glyph_outline(&self.data, self.units_per_em, glyph_id);
        }
        let mut budget = MAX_COMPOSITE_COMPONENTS;
        self.glyph_outline_with_depth(glyph_id, 0, &mut budget)
    }

    fn glyph_outline_with_depth(
        &self,
        glyph_id: u16,
        depth: u8,
        budget: &mut u32,
    ) -> Result<GlyphOutline, SfntError> {
        let (offset, length) = self.glyf_range(glyph_id)?;
        if length == 0 {
            // No contour data — a blank glyph (space). Valid, draws nothing.
            return Ok(GlyphOutline {
                units_per_em: self.units_per_em,
                ink_bounds: OutlineBounds::default(),
                commands: Vec::new(),
            });
        }
        let number_of_contours = read_i16(&self.data, offset)?;
        if number_of_contours < 0 {
            if depth >= MAX_COMPOSITE_DEPTH {
                return Err(SfntError::Malformed("composite glyph nested too deep"));
            }
            return self.decode_composite_glyph(offset, length, depth, budget);
        }
        self.decode_simple_glyph(offset, number_of_contours as usize)
    }

    /// Decode a composite-glyph body (header already read at `offset`,
    /// `offset + length` the glyph's own end per `loca`) into its
    /// components' concatenated outline commands — see
    /// [`SfntFace::glyph_outline`]'s own doc for the supported shape and the
    /// one kind of component (point-matching placement) this declines.
    ///
    /// Every component-record field read is bounds-checked against
    /// `offset + length`, not just against the whole file: `read_u16`/
    /// `read_i16`/`read_i8` alone would happily read past a short/malformed
    /// `loca` entry into whatever bytes follow in the file (the next glyph,
    /// or past `glyf` into the next table) and return *some* value — wrong,
    /// but not an `Err` — rather than the typed decode failure a truncated
    /// record should produce.
    ///
    /// `budget` caps the *total* number of components decoded across the
    /// whole call tree, not just its depth — `MAX_COMPOSITE_DEPTH` alone
    /// bounds how deep a chain of single-component composites can nest,
    /// but a component record can hold many sibling components per level
    /// (`MORE_COMPONENTS`, looped), so depth alone leaves fan-out
    /// unbounded: a handful of malformed composites each referencing a
    /// handful of others, nested a few levels deep, multiplies out fast. A
    /// shared, decrementing budget (rather than one reset per recursive
    /// call) is what actually bounds total decode work regardless of how
    /// it's shaped between depth and fan-out.
    fn decode_composite_glyph(
        &self,
        offset: usize,
        length: usize,
        depth: u8,
        budget: &mut u32,
    ) -> Result<GlyphOutline, SfntError> {
        const ARG_1_AND_2_ARE_WORDS: u16 = 0x0001;
        const ARGS_ARE_XY_VALUES: u16 = 0x0002;
        const MORE_COMPONENTS: u16 = 0x0020;
        const WE_HAVE_A_SCALE: u16 = 0x0008;
        const WE_HAVE_AN_X_AND_Y_SCALE: u16 = 0x0040;
        const WE_HAVE_A_TWO_BY_TWO: u16 = 0x0080;
        const SCALED_COMPONENT_OFFSET: u16 = 0x0800;

        fn require(cursor: usize, n: usize, end: usize) -> Result<(), SfntError> {
            if cursor + n > end {
                Err(SfntError::Malformed("composite component record truncated"))
            } else {
                Ok(())
            }
        }

        let data = &self.data;
        let end = offset + length;
        let mut cursor = offset + 10; // past numberOfContours + xMin/yMin/xMax/yMax
        let mut commands = Vec::new();
        loop {
            *budget = budget.checked_sub(1).ok_or(SfntError::Malformed(
                "composite glyph has too many components",
            ))?;
            require(cursor, 4, end)?; // flags + glyphIndex
            let flags = read_u16(data, cursor)?;
            cursor += 2;
            let component_glyph_id = read_u16(data, cursor)?;
            cursor += 2;

            if flags & ARGS_ARE_XY_VALUES == 0 {
                // Point-matching placement: not supported (see this
                // method's own doc).
                return Err(SfntError::CompositeGlyph);
            }
            let (dx, dy) = if flags & ARG_1_AND_2_ARE_WORDS != 0 {
                require(cursor, 4, end)?;
                let dx = read_i16(data, cursor)? as f32;
                cursor += 2;
                let dy = read_i16(data, cursor)? as f32;
                cursor += 2;
                (dx, dy)
            } else {
                require(cursor, 2, end)?;
                let dx = read_i8(data, cursor)? as f32;
                cursor += 1;
                let dy = read_i8(data, cursor)? as f32;
                cursor += 1;
                (dx, dy)
            };

            let (a, b, c, d) = if flags & WE_HAVE_A_SCALE != 0 {
                require(cursor, 2, end)?;
                let s = read_f2dot14(data, cursor)?;
                cursor += 2;
                (s, 0.0, 0.0, s)
            } else if flags & WE_HAVE_AN_X_AND_Y_SCALE != 0 {
                require(cursor, 4, end)?;
                let sx = read_f2dot14(data, cursor)?;
                cursor += 2;
                let sy = read_f2dot14(data, cursor)?;
                cursor += 2;
                (sx, 0.0, 0.0, sy)
            } else if flags & WE_HAVE_A_TWO_BY_TWO != 0 {
                require(cursor, 8, end)?;
                let a = read_f2dot14(data, cursor)?;
                cursor += 2;
                let b = read_f2dot14(data, cursor)?;
                cursor += 2;
                let c = read_f2dot14(data, cursor)?;
                cursor += 2;
                let d = read_f2dot14(data, cursor)?;
                cursor += 2;
                (a, b, c, d)
            } else {
                (1.0, 0.0, 0.0, 1.0)
            };

            // "Scaled": the raw (dx, dy) offset is itself run through the
            // component's own linear part before translating. "Unscaled"
            // (the common default, and what this takes absent the bit):
            // the offset is used exactly as stored.
            let (tx, ty) = if flags & SCALED_COMPONENT_OFFSET != 0 {
                (a * dx + c * dy, b * dx + d * dy)
            } else {
                (dx, dy)
            };

            let mut component =
                self.glyph_outline_with_depth(component_glyph_id, depth + 1, budget)?;
            let to_fixed = |v: f32| {
                Fixed16_16::from_f32(v)
                    .map_err(|_| SfntError::Malformed("composite transform out of range"))
            };
            let transform = Affine2Fixed {
                a: to_fixed(a)?,
                b: to_fixed(b)?,
                c: to_fixed(c)?,
                d: to_fixed(d)?,
                tx: to_fixed(tx)?,
                ty: to_fixed(ty)?,
            };
            apply_transform(&mut component, transform);
            commands.extend(component.commands);

            if flags & MORE_COMPONENTS == 0 {
                break;
            }
        }

        Ok(GlyphOutline {
            units_per_em: self.units_per_em,
            ink_bounds: bounds_of(&commands),
            commands,
        })
    }

    /// Decode a simple-glyph body (header already read) into outline commands.
    fn decode_simple_glyph(
        &self,
        offset: usize,
        contours: usize,
    ) -> Result<GlyphOutline, SfntError> {
        let data = &self.data;
        // Header is 10 bytes (numberOfContours + xMin/yMin/xMax/yMax).
        let mut cursor = offset + 10;

        // endPtsOfContours[contours]; the last entry + 1 is the point count.
        let mut end_pts = Vec::with_capacity(contours);
        for _ in 0..contours {
            end_pts.push(read_u16(data, cursor)?);
            cursor += 2;
        }
        let num_points = end_pts.last().map(|&e| e as usize + 1).unwrap_or(0);

        // Skip TrueType hinting instructions.
        let instruction_len = read_u16(data, cursor)? as usize;
        cursor += 2 + instruction_len;

        // Flags, run-length expanded via the REPEAT bit.
        const ON_CURVE: u8 = 0x01;
        const X_SHORT: u8 = 0x02;
        const Y_SHORT: u8 = 0x04;
        const REPEAT: u8 = 0x08;
        const X_SAME_OR_POS: u8 = 0x10;
        const Y_SAME_OR_POS: u8 = 0x20;

        let mut flags = Vec::with_capacity(num_points);
        while flags.len() < num_points {
            let flag = *data.get(cursor).ok_or(SfntError::Malformed("glyf flags"))?;
            cursor += 1;
            flags.push(flag);
            if flag & REPEAT != 0 {
                let repeat = *data
                    .get(cursor)
                    .ok_or(SfntError::Malformed("glyf repeat"))?;
                cursor += 1;
                for _ in 0..repeat {
                    if flags.len() >= num_points {
                        break;
                    }
                    flags.push(flag);
                }
            }
        }

        // X then Y deltas, each either short (u8 + sign bit) or i16, or "same".
        let mut xs = Vec::with_capacity(num_points);
        let mut x = 0i32;
        for &flag in &flags {
            if flag & X_SHORT != 0 {
                let d = *data.get(cursor).ok_or(SfntError::Malformed("glyf x"))? as i32;
                cursor += 1;
                x += if flag & X_SAME_OR_POS != 0 { d } else { -d };
            } else if flag & X_SAME_OR_POS == 0 {
                x += read_i16(data, cursor)? as i32;
                cursor += 2;
            }
            xs.push(x);
        }
        let mut ys = Vec::with_capacity(num_points);
        let mut y = 0i32;
        for &flag in &flags {
            if flag & Y_SHORT != 0 {
                let d = *data.get(cursor).ok_or(SfntError::Malformed("glyf y"))? as i32;
                cursor += 1;
                y += if flag & Y_SAME_OR_POS != 0 { d } else { -d };
            } else if flag & Y_SAME_OR_POS == 0 {
                y += read_i16(data, cursor)? as i32;
                cursor += 2;
            }
            ys.push(y);
        }

        // Walk each contour into quadratic commands, inserting the implied
        // on-curve midpoints between consecutive off-curve points.
        let mut commands = Vec::new();
        let mut start_pt = 0usize;
        for &end in &end_pts {
            let end = end as usize;
            if end < start_pt || end >= num_points {
                return Err(SfntError::Malformed("glyf contour endpoint"));
            }
            emit_contour(
                &mut commands,
                &xs[start_pt..=end],
                &ys[start_pt..=end],
                &flags[start_pt..=end],
                ON_CURVE,
            );
            start_pt = end + 1;
        }

        let ink_bounds = bounds_of(&commands);
        Ok(GlyphOutline {
            units_per_em: self.units_per_em,
            ink_bounds,
            commands,
        })
    }
}

/// A point as `(x, y, on_curve)` in font units.
#[derive(Clone, Copy)]
struct Pt {
    x: f32,
    y: f32,
    on: bool,
}

fn midpoint(a: Pt, b: Pt) -> Pt {
    Pt {
        x: (a.x + b.x) / 2.0,
        y: (a.y + b.y) / 2.0,
        on: true,
    }
}

/// Emit one closed contour's [`OutlineCommand`]s, following the TrueType rule
/// that two consecutive off-curve points imply an on-curve midpoint between
/// them. Produces `MoveTo … (QuadTo|LineTo)* Close`.
fn emit_contour(out: &mut Vec<OutlineCommand>, xs: &[i32], ys: &[i32], flags: &[u8], on_bit: u8) {
    let n = xs.len();
    if n == 0 {
        return;
    }
    let pts: Vec<Pt> = (0..n)
        .map(|i| Pt {
            x: xs[i] as f32,
            y: ys[i] as f32,
            on: flags[i] & on_bit != 0,
        })
        .collect();

    // Establish an on-curve starting point. If the first point is off-curve,
    // use the last on-curve point, or the implied midpoint of the first/last
    // off-curve pair when the contour is all-off-curve.
    let (start, start_index) = if pts[0].on {
        (pts[0], 1)
    } else if pts[n - 1].on {
        (pts[n - 1], 0)
    } else {
        (midpoint(pts[n - 1], pts[0]), 0)
    };

    out.push(OutlineCommand::MoveTo {
        x: start.x,
        y: start.y,
    });

    let mut pending: Option<Pt> = None;
    // Iterate the contour points once, wrapping back to `start` to close.
    for step in 0..n {
        let idx = (start_index + step) % n;
        let p = pts[idx];
        if p.on {
            match pending.take() {
                Some(ctrl) => out.push(OutlineCommand::QuadTo {
                    cx: ctrl.x,
                    cy: ctrl.y,
                    x: p.x,
                    y: p.y,
                }),
                None => out.push(OutlineCommand::LineTo { x: p.x, y: p.y }),
            }
        } else {
            match pending.take() {
                // Two off-curve in a row: emit through their implied midpoint.
                Some(ctrl) => {
                    let mid = midpoint(ctrl, p);
                    out.push(OutlineCommand::QuadTo {
                        cx: ctrl.x,
                        cy: ctrl.y,
                        x: mid.x,
                        y: mid.y,
                    });
                    pending = Some(p);
                }
                None => pending = Some(p),
            }
        }
    }
    // Close back onto the start point, flushing any trailing control point.
    // With no pending control, MoveTo already sits on `start` and Close
    // re-joins it, so no explicit segment is needed.
    if let Some(ctrl) = pending.take() {
        out.push(OutlineCommand::QuadTo {
            cx: ctrl.x,
            cy: ctrl.y,
            x: start.x,
            y: start.y,
        });
    }
    out.push(OutlineCommand::Close);
}

/// Axis-aligned bounds over every on- and off-curve point an outline emits.
/// Control points are included so the bounds enclose the curve's control hull,
/// matching the convention an outline rasterizer reports.
///
/// `pub(crate)` so [`crate::hinting`] can recompute bounds for a grid-fit
/// outline using the exact same convention `apply_transform` already uses
/// for a transformed one, instead of duplicating this scan.
pub(crate) fn bounds_of(commands: &[OutlineCommand]) -> OutlineBounds {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut acc = |x: f32, y: f32| {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    };
    for cmd in commands {
        match *cmd {
            OutlineCommand::MoveTo { x, y } | OutlineCommand::LineTo { x, y } => acc(x, y),
            OutlineCommand::QuadTo { cx, cy, x, y } => {
                acc(cx, cy);
                acc(x, y);
            }
            OutlineCommand::Close => {}
        }
    }
    if min_x > max_x {
        OutlineBounds::default()
    } else {
        OutlineBounds {
            min_x,
            min_y,
            max_x,
            max_y,
        }
    }
}

/// Apply a canonical outline-local affine to a resolved outline in place,
/// recomputing `ink_bounds` from the transformed points so they stay matched.
/// A no-op when `transform` is the identity (the static-Abel slice).
pub(crate) fn apply_transform(outline: &mut GlyphOutline, transform: Affine2Fixed) {
    if transform.is_identity() {
        return;
    }
    let a = transform.a.to_f32();
    let b = transform.b.to_f32();
    let c = transform.c.to_f32();
    let d = transform.d.to_f32();
    let tx = transform.tx.to_f32();
    let ty = transform.ty.to_f32();
    let map = |x: f32, y: f32| (a * x + c * y + tx, b * x + d * y + ty);
    for cmd in &mut outline.commands {
        match cmd {
            OutlineCommand::MoveTo { x, y } | OutlineCommand::LineTo { x, y } => {
                let (nx, ny) = map(*x, *y);
                *x = nx;
                *y = ny;
            }
            OutlineCommand::QuadTo { cx, cy, x, y } => {
                let (ncx, ncy) = map(*cx, *cy);
                let (nx, ny) = map(*x, *y);
                *cx = ncx;
                *cy = ncy;
                *x = nx;
                *y = ny;
            }
            _ => {}
        }
    }
    outline.ink_bounds = bounds_of(&outline.commands);
}

/// Synthetic-SFNT test fixtures, shared with `composite.rs`'s tests (#181's
/// weight/italic/kerning resolution needs more than one hand-built face, and
/// duplicating this byte-assembly in two files would drift). `pub(crate)` and
/// `#[cfg(test)]`-gated: invisible outside the crate and absent from a
/// non-test build.
#[cfg(test)]
pub(crate) mod test_support {
    use super::*;

    pub(crate) fn push16(b: &mut Vec<u8>, v: u16) {
        b.extend_from_slice(&v.to_be_bytes());
    }
    pub(crate) fn push32(b: &mut Vec<u8>, v: u32) {
        b.extend_from_slice(&v.to_be_bytes());
    }

    /// A minimal format-4 cmap mapping `'A'` (U+0041) to glyph id 1, plus the
    /// mandatory `0xFFFF` terminator segment.
    pub(crate) fn cmap_a_to_1() -> Vec<u8> {
        let mut c = Vec::new();
        push16(&mut c, 0); // version
        push16(&mut c, 1); // numTables
        push16(&mut c, 3); // platform: Windows
        push16(&mut c, 1); // encoding: BMP
        push32(&mut c, 12); // subtable offset (right after this record)
                            // Format-4 subtable.
        push16(&mut c, 4); // format
        push16(&mut c, 32); // length
        push16(&mut c, 0); // language
        push16(&mut c, 4); // segCountX2 (2 segments)
        push16(&mut c, 0); // searchRange
        push16(&mut c, 0); // entrySelector
        push16(&mut c, 0); // rangeShift
        push16(&mut c, 0x41); // endCode[0]
        push16(&mut c, 0xFFFF); // endCode[1]
        push16(&mut c, 0); // reservedPad
        push16(&mut c, 0x41); // startCode[0]
        push16(&mut c, 0xFFFF); // startCode[1]
        push16(&mut c, 1u16.wrapping_sub(0x41)); // idDelta[0]: 0x41 -> 1
        push16(&mut c, 1); // idDelta[1]
        push16(&mut c, 0); // idRangeOffset[0]
        push16(&mut c, 0); // idRangeOffset[1]
        c
    }

    /// Assemble a minimal but valid two-glyph TrueType font (glyph 0 blank,
    /// glyph 1 = `glyf`) around the shared header/metric/cmap tables. `glyf`
    /// must have even length (short-loca half-offset constraint).
    pub(crate) fn synth_font(glyf: &[u8]) -> Arc<[u8]> {
        synth_font_with_extra(glyf, Vec::new())
    }

    /// A minimal `OS/2` table (version 0, zero-filled) with `usWeightClass`
    /// and the `fsSelection` italic bit set.
    pub(crate) fn os2_table(weight_class: u16, italic: bool) -> Vec<u8> {
        let mut os2 = vec![0u8; 64];
        os2[4..6].copy_from_slice(&weight_class.to_be_bytes());
        let fs_selection: u16 = if italic { 0x0001 } else { 0x0000 };
        os2[62..64].copy_from_slice(&fs_selection.to_be_bytes());
        os2
    }

    /// A minimal `kern` table (version 0) with one format-0 horizontal
    /// subtable holding `pairs`, pre-sorted by `(left, right)` as the format
    /// requires.
    pub(crate) fn kern_table_format0(pairs: &[(u16, u16, i16)]) -> Vec<u8> {
        kern_table_multi(&[(0, pairs)])
    }

    /// One format-0 subtable's `(extra_coverage, pairs)` input to
    /// [`kern_table_multi`]: `extra_coverage` ORed onto the mandatory
    /// horizontal bit, and `pairs` pre-sorted by `(left, right)`.
    pub(crate) type KernSubtableSpec<'a> = (u16, &'a [(u16, u16, i16)]);

    /// A `kern` table (version 0) with one or more format-0 subtables —
    /// `extra_coverage` is ORed onto the mandatory horizontal bit (`0x0001`),
    /// e.g. `0x0002` (minimum) or `0x0008` (override) — shared by the
    /// subtable-accumulation/override/minimum-skip regression tests below.
    pub(crate) fn kern_table_multi(subtables: &[KernSubtableSpec]) -> Vec<u8> {
        let mut kern = Vec::new();
        push16(&mut kern, 0); // kern table version
        push16(&mut kern, subtables.len() as u16); // nTables
        for &(extra_coverage, pairs) in subtables {
            let mut sub = Vec::new();
            push16(&mut sub, pairs.len() as u16); // nPairs
            push16(&mut sub, 0); // searchRange
            push16(&mut sub, 0); // entrySelector
            push16(&mut sub, 0); // rangeShift
            for &(left, right, value) in pairs {
                push16(&mut sub, left);
                push16(&mut sub, right);
                sub.extend_from_slice(&value.to_be_bytes());
            }
            push16(&mut kern, 0); // subtable version
            push16(&mut kern, (6 + sub.len()) as u16); // length (header + body)
            push16(&mut kern, 0x0001 | extra_coverage); // coverage: horizontal + extra
            kern.extend_from_slice(&sub);
        }
        kern
    }

    /// As [`synth_font`], with additional tables (e.g. `OS/2`, `kern`)
    /// appended beside the required set.
    pub(crate) fn synth_font_with_extra(glyf: &[u8], extra: Vec<([u8; 4], Vec<u8>)>) -> Arc<[u8]> {
        assert_eq!(glyf.len() % 2, 0, "glyf length must be even for short loca");

        let mut head = vec![0u8; 54];
        head[18..20].copy_from_slice(&1000u16.to_be_bytes()); // unitsPerEm
                                                              // indexToLocFormat (offset 50) stays 0 = short.

        let mut maxp = vec![0u8; 6];
        maxp[4..6].copy_from_slice(&2u16.to_be_bytes()); // numGlyphs

        let mut hhea = vec![0u8; 36];
        hhea[4..6].copy_from_slice(&800i16.to_be_bytes()); // ascender
        hhea[6..8].copy_from_slice(&(-200i16).to_be_bytes()); // descender
        hhea[34..36].copy_from_slice(&2u16.to_be_bytes()); // numberOfHMetrics

        let mut hmtx = Vec::new();
        push16(&mut hmtx, 500); // gid0 advance
        push16(&mut hmtx, 0);
        push16(&mut hmtx, 600); // gid1 advance
        push16(&mut hmtx, 0);

        let mut loca = Vec::new();
        push16(&mut loca, 0); // gid0 start (empty)
        push16(&mut loca, 0); // gid1 start
        push16(&mut loca, (glyf.len() / 2) as u16); // end

        let mut tables: Vec<([u8; 4], Vec<u8>)> = vec![
            (*b"cmap", cmap_a_to_1()),
            (*b"glyf", glyf.to_vec()),
            (*b"head", head),
            (*b"hhea", hhea),
            (*b"hmtx", hmtx),
            (*b"loca", loca),
            (*b"maxp", maxp),
        ];
        tables.extend(extra);

        let num = tables.len();
        let mut out = Vec::new();
        push32(&mut out, 0x0001_0000); // sfnt version
        push16(&mut out, num as u16);
        push16(&mut out, 0); // searchRange
        push16(&mut out, 0); // entrySelector
        push16(&mut out, 0); // rangeShift

        let mut offset = 12 + num * 16;
        let mut data = Vec::new();
        let mut records = Vec::new();
        for (tag, bytes) in &tables {
            records.push((*tag, offset as u32, bytes.len() as u32));
            data.extend_from_slice(bytes);
            offset += bytes.len();
        }
        for (tag, off, len) in records {
            out.extend_from_slice(&tag);
            push32(&mut out, 0); // checksum (unused)
            push32(&mut out, off);
            push32(&mut out, len);
        }
        out.extend_from_slice(&data);
        Arc::from(out.into_boxed_slice())
    }

    /// Like [`synth_font`], but with `glyphs.len()` glyphs rather than
    /// `synth_font`'s own fixed gid0-blank/gid1-body shape — for a
    /// composite-glyph test, whose component must reference a real,
    /// independently-decodable glyph at some gid other than the blank 0.
    /// `glyphs[i]` becomes gid `i`; each entry's own byte length must be
    /// even (short `loca`'s own unit).
    pub(crate) fn synth_font_with_glyphs(glyphs: &[Vec<u8>]) -> Arc<[u8]> {
        let mut glyf = Vec::new();
        let mut loca = Vec::new();
        push16(&mut loca, 0);
        for g in glyphs {
            assert_eq!(
                g.len() % 2,
                0,
                "each glyph's length must be even for short loca"
            );
            glyf.extend_from_slice(g);
            push16(&mut loca, (glyf.len() / 2) as u16);
        }

        let mut head = vec![0u8; 54];
        head[18..20].copy_from_slice(&1000u16.to_be_bytes()); // unitsPerEm

        let mut maxp = vec![0u8; 6];
        maxp[4..6].copy_from_slice(&(glyphs.len() as u16).to_be_bytes()); // numGlyphs

        let mut hhea = vec![0u8; 36];
        hhea[4..6].copy_from_slice(&800i16.to_be_bytes()); // ascender
        hhea[6..8].copy_from_slice(&(-200i16).to_be_bytes()); // descender
        hhea[34..36].copy_from_slice(&(glyphs.len() as u16).to_be_bytes()); // numberOfHMetrics

        let mut hmtx = Vec::new();
        for _ in glyphs {
            push16(&mut hmtx, 500); // advance
            push16(&mut hmtx, 0);
        }

        let tables: Vec<([u8; 4], Vec<u8>)> = vec![
            (*b"cmap", cmap_a_to_1()),
            (*b"glyf", glyf),
            (*b"head", head),
            (*b"hhea", hhea),
            (*b"hmtx", hmtx),
            (*b"loca", loca),
            (*b"maxp", maxp),
        ];

        let num = tables.len();
        let mut out = Vec::new();
        push32(&mut out, 0x0001_0000); // sfnt version
        push16(&mut out, num as u16);
        push16(&mut out, 0); // searchRange
        push16(&mut out, 0); // entrySelector
        push16(&mut out, 0); // rangeShift

        let mut offset = 12 + num * 16;
        let mut data = Vec::new();
        let mut records = Vec::new();
        for (tag, bytes) in &tables {
            records.push((*tag, offset as u32, bytes.len() as u32));
            data.extend_from_slice(bytes);
            offset += bytes.len();
        }
        for (tag, off, len) in records {
            out.extend_from_slice(&tag);
            push32(&mut out, 0); // checksum (unused)
            push32(&mut out, off);
            push32(&mut out, len);
        }
        out.extend_from_slice(&data);
        Arc::from(out.into_boxed_slice())
    }

    /// A simple triangular glyph: three on-curve points (0,0)->(100,0)->(0,100).
    pub(crate) fn triangle_glyf() -> Vec<u8> {
        let mut g = Vec::new();
        push16(&mut g, 1); // numberOfContours
        push16(&mut g, 0); // xMin
        push16(&mut g, 0); // yMin
        push16(&mut g, 100); // xMax
        push16(&mut g, 100); // yMax
        push16(&mut g, 2); // endPtsOfContours[0] (3 points: indices 0..=2)
        push16(&mut g, 0); // instructionLength
        g.push(0x01); // flags: on-curve
        g.push(0x01);
        g.push(0x01);
        // x deltas as i16: 0, +100, -100
        push16(&mut g, 0);
        push16(&mut g, 100);
        push16(&mut g, (-100i16) as u16);
        // y deltas as i16: 0, 0, +100
        push16(&mut g, 0);
        push16(&mut g, 0);
        push16(&mut g, 100);
        if g.len() % 2 != 0 {
            g.push(0);
        }
        g
    }

    /// A minimal Windows-platform `name` table with one UTF-16BE record per
    /// `(name_id, value)` pair.
    pub(crate) fn windows_name_table(entries: &[(u16, &str)]) -> Vec<u8> {
        let strings: Vec<Vec<u8>> = entries
            .iter()
            .map(|(_, s)| s.encode_utf16().flat_map(|u| u.to_be_bytes()).collect())
            .collect();

        let mut header = Vec::new();
        push16(&mut header, 0); // format
        push16(&mut header, entries.len() as u16); // count
        let records_len = entries.len() * 12;
        push16(&mut header, (6 + records_len) as u16); // stringOffset

        let mut records = Vec::new();
        let mut string_storage = Vec::new();
        let mut string_cursor = 0u16;
        for ((name_id, _), bytes) in entries.iter().zip(&strings) {
            push16(&mut records, 3); // platform: Windows
            push16(&mut records, 1); // encoding: UTF-16BE
            push16(&mut records, 0x0409); // language: en-US
            push16(&mut records, *name_id);
            push16(&mut records, bytes.len() as u16);
            push16(&mut records, string_cursor);
            string_storage.extend_from_slice(bytes);
            string_cursor += bytes.len() as u16;
        }

        let mut out = header;
        out.extend_from_slice(&records);
        out.extend_from_slice(&string_storage);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::*;
    use super::*;

    #[test]
    fn synthetic_font_decodes_units_advance_and_cmap() {
        let face = SfntFace::parse(synth_font(&triangle_glyf()), 0).unwrap();
        assert_eq!(face.units_per_em(), 1000);
        assert_eq!(face.num_glyphs(), 2);
        assert_eq!(face.glyph_index('A'), Some(1));
        assert_eq!(face.glyph_index('Z'), None); // unmapped -> fallback boundary
        assert_eq!(face.advance_width(1), 600);
        assert_eq!(
            face.metrics(),
            SfntMetrics {
                units_per_em: 1000,
                ascender: 800,
                descender: -200,
                line_gap: 0,
            }
        );
    }

    #[test]
    fn simple_glyph_decodes_to_lines_and_matching_bounds() {
        let face = SfntFace::parse(synth_font(&triangle_glyf()), 0).unwrap();
        let outline = face.glyph_outline(1).unwrap();
        assert_eq!(outline.units_per_em, 1000);
        // First three points are on-curve, so the contour is all lines.
        assert!(outline
            .commands
            .iter()
            .all(|c| !matches!(c, OutlineCommand::QuadTo { .. })));
        assert!(matches!(
            outline.commands.first(),
            Some(OutlineCommand::MoveTo { .. })
        ));
        assert!(matches!(
            outline.commands.last(),
            Some(OutlineCommand::Close)
        ));
        // Bounds match the emitted points.
        assert_eq!(outline.ink_bounds.min_x, 0.0);
        assert_eq!(outline.ink_bounds.min_y, 0.0);
        assert_eq!(outline.ink_bounds.max_x, 100.0);
        assert_eq!(outline.ink_bounds.max_y, 100.0);
    }

    #[test]
    fn empty_glyph_resolves_to_blank_outline() {
        // gid 0 is blank (loca[0] == loca[1]); a blank glyph has no commands.
        let face = SfntFace::parse(synth_font(&triangle_glyf()), 0).unwrap();
        let outline = face.glyph_outline(0).unwrap();
        assert!(outline.commands.is_empty());
        assert_eq!(outline.ink_bounds, OutlineBounds::default());
    }

    #[test]
    fn point_matching_composite_component_is_typed_rejection() {
        // numberOfContours = -1 marks a composite glyph. Its one component
        // has flags = 0: `ARGS_ARE_XY_VALUES` unset marks it point-matching
        // placement — the one composite shape `glyph_outline`'s own doc
        // says this decoder declines (everything else about a composite,
        // including a real (dx, dy)-placed component, is decoded — see
        // `composite_glyph_with_dx_dy_offset_decodes_its_component`).
        let mut glyf = Vec::new();
        push16(&mut glyf, (-1i16) as u16);
        push16(&mut glyf, 0); // xMin
        push16(&mut glyf, 0); // yMin
        push16(&mut glyf, 50); // xMax
        push16(&mut glyf, 50); // yMax
        push16(&mut glyf, 0); // component flags: point-matching, byte args, no scale, last component
        push16(&mut glyf, 0); // component glyphIndex (gid 0, blank — never reached)
        let face = SfntFace::parse(synth_font(&glyf), 0).unwrap();
        assert_eq!(face.glyph_outline(1), Err(SfntError::CompositeGlyph));
    }

    /// A composite glyph with exactly one component, placed by an explicit
    /// `(dx, dy)` offset (`ARGS_ARE_XY_VALUES` set) and no scale/rotation —
    /// `glyph_outline`'s supported shape. The component re-decodes gid 2
    /// (the triangle fixture [`triangle_glyf`] decodes standalone — see
    /// `simple_glyph_decodes_to_lines_and_matching_bounds`), translated by
    /// `(10, 20)`; its own translated corner (0,0)+(10,20) confirms the
    /// transform actually applied, not just that decoding didn't error.
    #[test]
    fn composite_glyph_with_dx_dy_offset_decodes_its_component() {
        let mut composite = Vec::new();
        push16(&mut composite, (-1i16) as u16); // numberOfContours: composite
        push16(&mut composite, 10); // xMin (bbox is advisory; not relied on below)
        push16(&mut composite, 20); // yMin
        push16(&mut composite, 110); // xMax
        push16(&mut composite, 120); // yMax
                                     // One component: ARG_1_AND_2_ARE_WORDS | ARGS_ARE_XY_VALUES, dx/dy
                                     // as i16 words, no scale bits (identity 2×2), last component.
        push16(&mut composite, 0x0001 | 0x0002);
        push16(&mut composite, 1); // component glyphIndex: gid 1, the triangle
        push16(&mut composite, 10i16 as u16); // dx
        push16(&mut composite, 20i16 as u16); // dy

        let face = SfntFace::parse(
            synth_font_with_glyphs(&[Vec::new(), triangle_glyf(), composite]),
            0,
        )
        .unwrap();
        let outline = face.glyph_outline(2).unwrap();
        assert_eq!(
            outline.commands.first(),
            Some(&OutlineCommand::MoveTo { x: 10.0, y: 20.0 }),
            "the component's own (0, 0) start point must land at the composite's (dx, dy)"
        );
        assert_eq!(outline.ink_bounds.min_x, 10.0);
        assert_eq!(outline.ink_bounds.min_y, 20.0);
        assert_eq!(outline.ink_bounds.max_x, 110.0);
        assert_eq!(outline.ink_bounds.max_y, 120.0);
    }

    /// Pins the composite transform's exact field orientation — `x' = a*x +
    /// c*y + tx`, `y' = b*x + d*y + ty` — with a deliberately non-symmetric,
    /// non-diagonal `WE_HAVE_A_TWO_BY_TWO` matrix (`a=0, b=1, c=-1, d=0`,
    /// i.e. `x'=-y, y'=x`): every real Lato composite this decoder's own
    /// oracle-parity test (`sfnt_oracle.rs`'s
    /// `composite_glyph_outline_parity_for_lato_colon_and_semicolon`)
    /// checks only ever uses a plain `(dx, dy)` offset with an *identity*
    /// linear part (no scale/2×2 bits at all) — a transposed `a`/`b`/`c`/`d`
    /// reading would pass that oracle check silently. Also exercises
    /// `SCALED_COMPONENT_OFFSET`: the stored `(dx, dy) = (10, 0)` must
    /// itself be run through the *same* matrix before translating, not
    /// used as a raw offset.
    #[test]
    fn composite_glyph_two_by_two_matrix_and_scaled_offset_match_the_spec_s_orientation() {
        let mut composite = Vec::new();
        push16(&mut composite, (-1i16) as u16); // numberOfContours: composite
        push16(&mut composite, 0); // xMin (bbox is advisory)
        push16(&mut composite, 0); // yMin
        push16(&mut composite, 0); // xMax
        push16(&mut composite, 0); // yMax
                                   // ARG_1_AND_2_ARE_WORDS | ARGS_ARE_XY_VALUES | WE_HAVE_A_TWO_BY_TWO
                                   // | SCALED_COMPONENT_OFFSET, last component.
        push16(&mut composite, 0x0001 | 0x0002 | 0x0080 | 0x0800);
        push16(&mut composite, 1); // component glyphIndex: gid 1, the triangle
        push16(&mut composite, 10i16 as u16); // dx
        push16(&mut composite, 0); // dy
        push16(&mut composite, 0); // a = 0.0 (F2Dot14)
        push16(&mut composite, 16384); // b = 1.0 (F2Dot14)
        push16(&mut composite, (-16384i16) as u16); // c = -1.0 (F2Dot14)
        push16(&mut composite, 0); // d = 0.0 (F2Dot14)

        let face = SfntFace::parse(
            synth_font_with_glyphs(&[Vec::new(), triangle_glyf(), composite]),
            0,
        )
        .unwrap();
        let outline = face.glyph_outline(2).unwrap();
        // Triangle corners (0,0)->(100,0)->(0,100). The matrix sends
        // (x,y) -> (-y, x); the *scaled* offset is the matrix applied to
        // (10, 0) -> (0, 10), added after.
        let mut points: Vec<(f32, f32)> = outline
            .commands
            .iter()
            .filter_map(|c| match *c {
                OutlineCommand::MoveTo { x, y } | OutlineCommand::LineTo { x, y } => Some((x, y)),
                OutlineCommand::QuadTo { .. } | OutlineCommand::Close => None,
            })
            .collect();
        points.truncate(3); // drop the triangle's own closing repeat (last == first)
        assert_eq!(points, vec![(0.0, 10.0), (0.0, 110.0), (-100.0, 10.0)]);
    }

    #[test]
    fn composite_glyph_nested_past_the_depth_limit_is_a_typed_error() {
        // A self-referential composite — gid 1's only component is gid 1
        // itself — can never terminate; `MAX_COMPOSITE_DEPTH` must cut it
        // off with a typed error rather than recursing until the stack
        // overflows.
        let mut glyf = Vec::new();
        push16(&mut glyf, (-1i16) as u16);
        push16(&mut glyf, 0);
        push16(&mut glyf, 0);
        push16(&mut glyf, 50);
        push16(&mut glyf, 50);
        push16(&mut glyf, 0x0001 | 0x0002); // dx/dy as words, ARGS_ARE_XY_VALUES
        push16(&mut glyf, 1); // component glyphIndex: itself
        push16(&mut glyf, 0); // dx
        push16(&mut glyf, 0); // dy
        let face = SfntFace::parse(synth_font(&glyf), 0).unwrap();
        assert_eq!(
            face.glyph_outline(1),
            Err(SfntError::Malformed("composite glyph nested too deep"))
        );
    }

    #[test]
    fn composite_glyph_truncated_mid_record_is_a_typed_error_not_a_garbage_read() {
        // One component sets `MORE_COMPONENTS`, claiming a second follows —
        // but the glyph's own `loca`-recorded length ends exactly where
        // that claim is made, with no second record's bytes actually
        // present. Without a bounds check scoped to this glyph's own
        // length (not just the whole file), the next read would silently
        // consume bytes belonging to whatever comes after `glyf` in the
        // file and return a bogus-but-not-`Err` component instead of this
        // typed rejection.
        let mut composite = Vec::new();
        push16(&mut composite, (-1i16) as u16); // numberOfContours: composite
        push16(&mut composite, 0);
        push16(&mut composite, 0);
        push16(&mut composite, 50);
        push16(&mut composite, 50);
        // ARG_1_AND_2_ARE_WORDS | ARGS_ARE_XY_VALUES | MORE_COMPONENTS (lies).
        push16(&mut composite, 0x0001 | 0x0002 | 0x0020);
        push16(&mut composite, 1); // component glyphIndex: gid 1, the triangle
        push16(&mut composite, 0); // dx
        push16(&mut composite, 0); // dy
                                   // No second component record — the glyph's own data ends here.

        let face = SfntFace::parse(
            synth_font_with_glyphs(&[Vec::new(), triangle_glyf(), composite]),
            0,
        )
        .unwrap();
        assert_eq!(
            face.glyph_outline(2),
            Err(SfntError::Malformed("composite component record truncated"))
        );
    }

    /// `MAX_COMPOSITE_DEPTH` bounds nesting depth but not fan-out — many
    /// sibling components at one level via repeated `MORE_COMPONENTS`
    /// never nest at all, so depth alone would let this through.
    /// `MAX_COMPOSITE_COMPONENTS` is the budget that actually catches it:
    /// one component short of the limit decodes cleanly (pinning the
    /// boundary, not just "some large number eventually errors"), and one
    /// component over it is the typed rejection.
    fn composite_with_n_sibling_components(n: u16) -> Vec<u8> {
        let mut composite = Vec::new();
        push16(&mut composite, (-1i16) as u16); // numberOfContours: composite
        push16(&mut composite, 0);
        push16(&mut composite, 0);
        push16(&mut composite, 50);
        push16(&mut composite, 50);
        for i in 0..n {
            let more = if i + 1 < n { 0x0020 } else { 0 }; // MORE_COMPONENTS
            push16(&mut composite, 0x0001 | 0x0002 | more);
            push16(&mut composite, 1); // component glyphIndex: gid 1, the triangle
            push16(&mut composite, i); // dx (distinct per sibling)
            push16(&mut composite, 0); // dy
        }
        composite
    }

    #[test]
    fn composite_glyph_at_the_component_budget_decodes_every_sibling() {
        let composite = composite_with_n_sibling_components(MAX_COMPOSITE_COMPONENTS as u16);
        let face = SfntFace::parse(
            synth_font_with_glyphs(&[Vec::new(), triangle_glyf(), composite]),
            0,
        )
        .unwrap();
        let outline = face.glyph_outline(2).unwrap();
        let move_tos = outline
            .commands
            .iter()
            .filter(|c| matches!(c, OutlineCommand::MoveTo { .. }))
            .count();
        assert_eq!(move_tos as u32, MAX_COMPOSITE_COMPONENTS);
    }

    #[test]
    fn composite_glyph_one_sibling_past_the_component_budget_is_a_typed_error() {
        let composite = composite_with_n_sibling_components(MAX_COMPOSITE_COMPONENTS as u16 + 1);
        let face = SfntFace::parse(
            synth_font_with_glyphs(&[Vec::new(), triangle_glyf(), composite]),
            0,
        )
        .unwrap();
        assert_eq!(
            face.glyph_outline(2),
            Err(SfntError::Malformed(
                "composite glyph has too many components"
            ))
        );
    }

    #[test]
    fn glyph_out_of_range_is_typed_rejection() {
        let face = SfntFace::parse(synth_font(&triangle_glyf()), 0).unwrap();
        assert_eq!(face.glyph_outline(2), Err(SfntError::GlyphOutOfRange(2)));
    }

    #[test]
    fn cff2_outlines_rejected_with_typed_error() {
        let bytes = Arc::from(*b"OTTO\0\x01\0\0\0\0\0\0CFF2\0\0\0\0\0\0\0\x1c\0\0\0\0");
        assert_eq!(
            SfntFace::parse(bytes, 0).unwrap_err(),
            SfntError::UnsupportedOutlineFormat
        );
    }

    #[test]
    fn unknown_version_and_truncation_are_typed_rejections() {
        let unknown: Arc<[u8]> = Arc::from(vec![0u8; 8].into_boxed_slice());
        assert_eq!(
            SfntFace::parse(unknown, 0).unwrap_err(),
            SfntError::UnknownSfntVersion(0)
        );
        let truncated: Arc<[u8]> = Arc::from(vec![0u8; 3].into_boxed_slice());
        assert!(matches!(
            SfntFace::parse(truncated, 0),
            Err(SfntError::Malformed(_))
        ));
    }

    #[test]
    fn nonzero_face_index_on_single_font_is_rejected() {
        assert_eq!(
            SfntFace::parse(synth_font(&triangle_glyf()), 1).unwrap_err(),
            SfntError::FaceIndexOutOfRange(1)
        );
    }

    // ---- #181: weight / italic from OS/2 ----------------------------------

    #[test]
    fn weight_and_italic_default_to_regular_without_os2() {
        let face = SfntFace::parse(synth_font(&triangle_glyf()), 0).unwrap();
        assert_eq!(face.weight_class(), 400);
        assert!(!face.is_italic());
    }

    #[test]
    fn weight_and_italic_read_from_os2() {
        let bytes = synth_font_with_extra(&triangle_glyf(), vec![(*b"OS/2", os2_table(600, true))]);
        let face = SfntFace::parse(bytes, 0).unwrap();
        assert_eq!(face.weight_class(), 600);
        assert!(face.is_italic());
    }

    #[test]
    fn upright_os2_reports_non_italic() {
        let bytes =
            synth_font_with_extra(&triangle_glyf(), vec![(*b"OS/2", os2_table(700, false))]);
        let face = SfntFace::parse(bytes, 0).unwrap();
        assert_eq!(face.weight_class(), 700);
        assert!(!face.is_italic());
    }

    // ---- #181: kerning -----------------------------------------------------

    #[test]
    fn kerning_defaults_to_zero_without_kern_table() {
        let face = SfntFace::parse(synth_font(&triangle_glyf()), 0).unwrap();
        assert_eq!(face.kerning(1, 1), 0);
    }

    #[test]
    fn kerning_pair_is_found_by_binary_search() {
        let bytes = synth_font_with_extra(
            &triangle_glyf(),
            vec![(
                *b"kern",
                kern_table_format0(&[(0, 1, -5), (1, 0, -20), (1, 1, -40)]),
            )],
        );
        let face = SfntFace::parse(bytes, 0).unwrap();
        assert_eq!(face.kerning(0, 1), -5);
        assert_eq!(face.kerning(1, 0), -20);
        assert_eq!(face.kerning(1, 1), -40);
        // Unlisted pair: no kerning, not an error.
        assert_eq!(face.kerning(5, 6), 0);
    }

    #[test]
    fn minimum_subtable_is_not_applied_as_kerning() {
        // Coverage 0x0002 (minimum) ORed onto the mandatory horizontal bit
        // 0x0001 yields 0x0003: a minimum-constraint subtable, not a
        // kerning one. Its -200 must not land as a kerning adjustment.
        let bytes = synth_font_with_extra(
            &triangle_glyf(),
            vec![(*b"kern", kern_table_multi(&[(0x0002, &[(0, 1, -200)])]))],
        );
        let face = SfntFace::parse(bytes, 0).unwrap();
        assert_eq!(face.kerning(0, 1), 0);
    }

    #[test]
    fn two_ordinary_subtables_accumulate() {
        // Two independent horizontal format-0 subtables both carrying the
        // same pair: OpenType defines accumulation (sum), not "first wins".
        let bytes = synth_font_with_extra(
            &triangle_glyf(),
            vec![(
                *b"kern",
                kern_table_multi(&[(0, &[(0, 1, -10)]), (0, &[(0, 1, -20)])]),
            )],
        );
        let face = SfntFace::parse(bytes, 0).unwrap();
        assert_eq!(face.kerning(0, 1), -30);
    }

    #[test]
    fn override_subtable_replaces_rather_than_adds() {
        // Coverage bit 3 (0x0008) on the second subtable: its value for the
        // pair replaces the running total instead of adding to it.
        let bytes = synth_font_with_extra(
            &triangle_glyf(),
            vec![(
                *b"kern",
                kern_table_multi(&[(0, &[(0, 1, -10)]), (0x0008, &[(0, 1, -5)])]),
            )],
        );
        let face = SfntFace::parse(bytes, 0).unwrap();
        assert_eq!(face.kerning(0, 1), -5);
    }

    #[test]
    fn override_subtable_without_a_matching_pair_leaves_the_total_untouched() {
        // The override subtable has no entry for (0, 1): it must not zero
        // out or otherwise disturb the first subtable's contribution.
        let bytes = synth_font_with_extra(
            &triangle_glyf(),
            vec![(
                *b"kern",
                kern_table_multi(&[(0, &[(0, 1, -10)]), (0x0008, &[(2, 3, -99)])]),
            )],
        );
        let face = SfntFace::parse(bytes, 0).unwrap();
        assert_eq!(face.kerning(0, 1), -10);
    }

    // ---- #181: typographic family (name id 16) grouping -------------------

    #[test]
    fn typographic_family_is_preferred_over_compatibility_family() {
        let bytes = synth_font_with_extra(
            &triangle_glyf(),
            vec![(
                *b"name",
                windows_name_table(&[(1, "Open Sans SemiBold"), (16, "Open Sans")]),
            )],
        );
        let face = SfntFace::parse(bytes, 0).unwrap();
        assert_eq!(face.family_name(), Some("Open Sans"));
    }

    #[test]
    fn compatibility_family_is_used_when_no_typographic_family() {
        let bytes = synth_font_with_extra(
            &triangle_glyf(),
            vec![(*b"name", windows_name_table(&[(1, "Abel")]))],
        );
        let face = SfntFace::parse(bytes, 0).unwrap();
        assert_eq!(face.family_name(), Some("Abel"));
    }

    #[test]
    fn kern_table_with_only_a_vertical_subtable_yields_no_kerning() {
        // coverage = 0x0000: horizontal bit clear.
        let mut sub = Vec::new();
        push16(&mut sub, 1); // nPairs
        push16(&mut sub, 0);
        push16(&mut sub, 0);
        push16(&mut sub, 0);
        push16(&mut sub, 0); // left
        push16(&mut sub, 1); // right
        sub.extend_from_slice(&(-9i16).to_be_bytes());

        let mut kern = Vec::new();
        push16(&mut kern, 0); // version
        push16(&mut kern, 1); // nTables
        push16(&mut kern, 0); // subtable version
        push16(&mut kern, (6 + sub.len()) as u16); // length
        push16(&mut kern, 0x0000); // coverage: vertical (horizontal bit clear)
        kern.extend_from_slice(&sub);

        let bytes = synth_font_with_extra(&triangle_glyf(), vec![(*b"kern", kern)]);
        let face = SfntFace::parse(bytes, 0).unwrap();
        assert_eq!(face.kerning(0, 1), 0);
    }
}
