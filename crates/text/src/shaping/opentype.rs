//! Opt-in, CPU-only OpenType adapters. No legacy `TextSystem` calls them.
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

use super::{ClusterLine, Direction};
use crate::{CompositeTextSystem, FontId};
use harfrust::Script;

mod layout;
pub use layout::{layout_latin_span, LatinLayout, LatinLayoutError};
pub mod bidi;
mod bidi_layout;
pub use bidi_layout::{layout_bidi_line, BidiLayout, BidiLayoutError};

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

// Shared source-cluster/outline contract for independent directional spans.
// The owned shaper produces it; `script` is only the Latin/Arabic selector
// callers already pass (any other script fails the candidate face).
fn shape_face(
    system: &CompositeTextSystem,
    source: &str,
    size_px: f32,
    font_id: FontId,
    direction: Direction,
    script: Script,
) -> Option<ClusterLine> {
    let owned_script = if script == Script::LATIN {
        super::owned::Script::Latin
    } else if script == Script::ARABIC {
        super::owned::Script::Arabic
    } else {
        return None;
    };
    super::owned::shape_face(system, source, size_px, font_id, direction, owned_script)
}
