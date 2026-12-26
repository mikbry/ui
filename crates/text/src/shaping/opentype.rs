//! Opt-in, CPU-only OpenType adapters. Legacy text layout bypasses them.
//!
//! `shape_latin_span` shapes an entire independent, unwrapped LTR span with default
//! features, `latn`/`und`, static fonts and no synthesis. Candidates are explicit
//! registered faces, tried in order for the WHOLE span. A failed candidate is
//! discarded, including its metrics. Exhaustion returns an error, never a
//! scalar split or a partly shaped line. The caller retains the original input
//! and may explicitly choose the existing bitmap/legacy layout as degradation.
//!
//! Its repertoire: printable ASCII, U+00A0..U+024F and U+0300..U+036F (except
//! U+034F and U+00AD). Combining marks must follow an alphabetic base. No controls, bidi,
//! contextual scripts, variation selectors, wrapping, or editing segmentation.
//! Caps reject a whole call; they never cut context. Output clusters are NOT
//! proof of safe line breaks, even when `uniform_runs` can group them.
//! [`bidi`] adds a separate bounded Latin/Arabic paragraph planner with UAX #9
//! ordering. [`layout_bidi_line`] converts one bounded paragraph to retained
//! measurement without widening `shape_latin_span` or installing a provider.

use super::{ClusterGlyph, ClusterLine, Direction, SourceCluster};
use crate::{CompositeTextSystem, FontId, TextSystem};
use harfrust::{Buffer, BufferFlags, ClusterLevel, Font, Script, ShapeOptions, ShaperFont};

mod layout;
pub use layout::{layout_latin_span, LatinLayout, LatinLayoutError};
pub mod bidi;
mod bidi_layout;
pub(crate) use bidi_layout::BidiLabelCache;
mod bidi_wrap;
pub use bidi_layout::{layout_bidi_line, BidiLayout, BidiLayoutError};
pub use bidi_wrap::{plan_wrapped_bidi_text, WrappedBidiPlan, WrappedLine};

/// Hard operational caps, not shaping or wrapping boundaries.
pub const MAX_SOURCE_BYTES: usize = 4096;
pub const MAX_CANDIDATES: usize = 8;
pub const MAX_FONT_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_OUTPUT_GLYPHS: usize = 16384;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ShapeError {
    #[error("source, bracket or candidate count exceeds the selected adapter's limits")]
    Limit,
    #[error("source is outside the selected adapter's supported repertoire or mark context")]
    UnsupportedSource,
    #[error("expected finite size in (0, 4096] pixels")]
    Size,
    #[error("no candidate can shape and outline the entire span within the contract")]
    NoUsableFace,
}

/// Shape one independent span, preserving byte ranges in the exact input.
///
/// Fonts come from the registry, binding glyph IDs and lanes to the same face
/// used for outlines. This deliberately does not consult the scalar fallback
/// chain/cache. No state or registry revision changes, and no shaping cache is
/// retained. Empty input returns an empty line after validating size and caps.
pub fn shape_latin_span(
    system: &CompositeTextSystem,
    source: &str,
    size_px: f32,
    candidates: &[FontId],
) -> Result<ClusterLine, ShapeError> {
    if source.len() > MAX_SOURCE_BYTES || candidates.len() > MAX_CANDIDATES {
        return Err(ShapeError::Limit);
    }
    if !size_px.is_finite() || !(0.0..=4096.0).contains(&size_px) || size_px == 0.0 {
        return Err(ShapeError::Size);
    }
    let mut base = false;
    for ch in source.chars() {
        if ('\u{300}'..='\u{36f}').contains(&ch) && ch != '\u{34f}' {
            if !base {
                return Err(ShapeError::UnsupportedSource);
            }
        } else if (' '..='~').contains(&ch)
            || (('\u{a0}'..='\u{24f}').contains(&ch) && ch != '\u{ad}')
        {
            base = ch.is_alphabetic();
        } else {
            return Err(ShapeError::UnsupportedSource);
        }
    }
    if source.is_empty() {
        return Ok(ClusterLine::new(String::new(), vec![], vec![]).expect("empty contract"));
    }
    for &font_id in candidates {
        if let Some(line) = try_face(system, source, size_px, font_id) {
            return Ok(line);
        }
    }
    Err(ShapeError::NoUsableFace)
}

fn try_face(
    system: &CompositeTextSystem,
    source: &str,
    size_px: f32,
    font_id: FontId,
) -> Option<ClusterLine> {
    shape_face(
        system,
        source,
        size_px,
        font_id,
        Direction::Ltr,
        Script::LATIN,
    )
}

/// Whether [`shape_face`] takes this face at all.
fn shapeable(system: &CompositeTextSystem, font_id: FontId) -> bool {
    let Some(face) = system.sfnt_face(font_id) else {
        return false;
    };
    let (data, index) = face.shaping_source();
    if data.len() > MAX_FONT_BYTES {
        return false;
    }
    let backing: std::sync::Arc<dyn AsRef<[u8]> + Send + Sync> = std::sync::Arc::new(data.clone());
    Font::new(backing, index)
        .is_some_and(|font| font.axes().is_empty() && font.units_per_em() == face.units_per_em())
}

// Shared source-cluster/outline contract for independent directional spans.
fn shape_face(
    system: &CompositeTextSystem,
    source: &str,
    size_px: f32,
    font_id: FontId,
    direction: Direction,
    script: Script,
) -> Option<ClusterLine> {
    let face = system.sfnt_face(font_id)?;
    let (data, index) = face.shaping_source();
    if data.len() > MAX_FONT_BYTES {
        return None;
    }
    // Blob accepts an Arc of a sized AsRef wrapper; retain the registry's
    // bytes through another Arc without copying the font payload.
    let backing: std::sync::Arc<dyn AsRef<[u8]> + Send + Sync> = std::sync::Arc::new(data.clone());
    let font = Font::new(backing, index)?;
    // Variations need a shared outline/shaping location contract first.
    if !font.axes().is_empty() || font.units_per_em() != face.units_per_em() {
        return None;
    }
    let shaper = ShaperFont::new(&font);
    let mut buffer = Buffer::new();
    buffer.push_str(source); // HarfRust assigns original UTF-8 byte offsets.
    buffer.set_direction(match direction {
        Direction::Ltr => harfrust::Direction::LeftToRight,
        Direction::Rtl => harfrust::Direction::RightToLeft,
    });
    buffer.set_script(Some(script));
    buffer.set_language(Some("und".parse().ok()?));
    buffer.set_cluster_level(ClusterLevel::MonotoneGraphemes);
    buffer.set_flags(BufferFlags::BEGINNING_OF_TEXT | BufferFlags::END_OF_TEXT);
    harfrust::shape(&shaper, &mut buffer, ShapeOptions::default()).ok()?;
    // HarfRust reports resource exhaustion through the buffer, separately
    // from shape()'s API/configuration errors. Never accept partial output.
    if !buffer.allocation_successful() {
        return None;
    }
    let infos = buffer.glyph_infos();
    let positions = buffer.glyph_positions();
    if infos.is_empty() || infos.len() > MAX_OUTPUT_GLYPHS || infos.len() != positions.len() {
        return None;
    }
    let scale = size_px / f32::from(face.units_per_em());
    let mut clusters: Vec<SourceCluster> = Vec::new();
    for (info, pos) in infos.iter().zip(positions) {
        let start = usize::try_from(info.cluster).ok()?;
        if start >= source.len() || !source.is_char_boundary(start) || pos.y_advance != 0 {
            return None;
        }
        // Check the actual shaped glyph, not cmap coverage. A failed outline
        // discards this face's WHOLE result. A valid empty space is accepted.
        let id = u16::try_from(info.glyph_id).ok()?;
        if id == 0 || id >= face.num_glyphs() {
            return None;
        }
        face.glyph_outline(id).ok()?;
        if clusters.last().is_none_or(|c| c.bytes.start != start) {
            if let Some(last) = clusters.last() {
                if match direction {
                    Direction::Ltr => start <= last.bytes.start,
                    Direction::Rtl => start >= last.bytes.start,
                } {
                    return None;
                }
            }
            clusters.push(SourceCluster {
                bytes: start..source.len(),
                direction,
                font_id,
                render_class: system.render_class(font_id)?,
                glyphs: Vec::new(),
            });
        }
        clusters.last_mut()?.glyphs.push(ClusterGlyph {
            glyph_id: info.glyph_id,
            advance_px: pos.x_advance as f32 * scale,
            offset_x_px: pos.x_offset as f32 * scale,
            offset_y_px: -(pos.y_offset as f32) * scale,
        });
    }
    if direction == Direction::Rtl {
        // Reverse cluster groups only. Glyphs inside a grapheme retain the
        // engine's physical pen order, including mark attachment offsets.
        clusters.reverse();
    }
    if clusters.first()?.bytes.start != 0 {
        return None;
    }
    for i in 0..clusters.len() - 1 {
        clusters[i].bytes.end = clusters[i + 1].bytes.start;
    }
    let mut order: Vec<_> = (0..clusters.len()).collect();
    if direction == Direction::Rtl {
        order.reverse();
    }
    ClusterLine::new(source.to_owned(), clusters, order).ok()
}
