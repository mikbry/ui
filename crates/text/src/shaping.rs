//! Experimental horizontal source-cluster contract for #302.
//!
//! The line contract consumes supplied geometry; [`ligature`] implements one
//! explicitly selected GSUB operation; [`runs`] plans bounded uniform-face
//! logical spans without splitting clusters. This is not a complete OpenType shaper
//! or a bidi algorithm by itself. No production `TextSystem` path calls this module.
//! Source ranges are UTF-8 bytes, unlike the existing scalar-index clusters.
//! The optional `opentype-shaping` feature adds a bounded font-driven Latin
//! adapter and a bounded Latin/Arabic UAX #9 paragraph planner under
//! `shaping::opentype`; neither activates legacy layout paths.
//! See `docs/proposals/0002-text-shaping.md` for the integration contract.

use std::ops::Range;

use crate::{FontId, TextRenderClass};

pub mod ligature;
pub mod owned;
pub mod runs;

#[cfg(feature = "opentype-shaping")]
pub mod opentype;

/// Direction of a resolved horizontal shaping segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Ltr,
    Rtl,
}

/// Glyph data in left-to-right physical pen order within a cluster.
/// Offsets are applied once at paint time; advances alone measure the cluster.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClusterGlyph {
    pub glyph_id: u32,
    pub advance_px: f32,
    pub offset_x_px: f32,
    /// Screen coordinates: positive y is down from the baseline.
    pub offset_y_px: f32,
}

/// An indivisible shaping unit, with one resolved face and render lane.
/// Empty glyph lists retain source identity (e.g. removed controls).
/// A space with an advance must retain an advancing, possibly inkless glyph.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceCluster {
    pub bytes: Range<usize>,
    pub direction: Direction,
    pub font_id: FontId,
    pub render_class: TextRenderClass,
    pub glyphs: Vec<ClusterGlyph>,
}

/// A single unwrapped line with logical clusters and an explicit visual order.
/// No automatic segmentation, wrapping, fallback selection, or normalization.
#[derive(Debug, Clone)]
pub struct ClusterLine {
    source: String,
    clusters: Vec<SourceCluster>,
    visual_order: Vec<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ContractError {
    #[error("clusters must partition the source on UTF-8 boundaries")]
    SourcePartition,
    #[error("visual order must be a permutation of cluster indices")]
    VisualOrder,
    #[error("horizontal metrics must be finite with nonnegative advances")]
    Metrics,
}

/// Geometry shared by measurement, painting, and endpoint caret placement.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedCluster {
    pub logical_index: usize,
    pub left_px: f32,
    pub right_px: f32,
    /// Logical source start/end positions; reversed physically for RTL.
    pub source_start_x_px: f32,
    pub source_end_x_px: f32,
    /// Glyph IDs and baseline-relative positions, in paint order.
    pub glyphs: Vec<(u32, f32, f32)>,
}

impl ClusterLine {
    /// Validate supplied shaping output. Clusters partition the source in
    /// logical order; visual order is supplied by the caller's line bidi stage.
    pub fn new(
        source: String,
        clusters: Vec<SourceCluster>,
        visual_order: Vec<usize>,
    ) -> Result<Self, ContractError> {
        let mut end = 0;
        for cluster in &clusters {
            let range = &cluster.bytes;
            if range.start != end || range.start >= range.end || source.get(range.clone()).is_none()
            {
                return Err(ContractError::SourcePartition);
            }
            end = range.end;
        }
        if end != source.len() {
            return Err(ContractError::SourcePartition);
        }
        let mut seen = vec![false; clusters.len()];
        if visual_order.len() != clusters.len() {
            return Err(ContractError::VisualOrder);
        }
        for &index in &visual_order {
            let Some(entry) = seen.get_mut(index) else {
                return Err(ContractError::VisualOrder);
            };
            if std::mem::replace(entry, true) {
                return Err(ContractError::VisualOrder);
            }
        }
        let mut pen = 0.0_f32;
        for &index in &visual_order {
            for glyph in &clusters[index].glyphs {
                if !glyph.advance_px.is_finite()
                    || glyph.advance_px < 0.0
                    || !glyph.offset_x_px.is_finite()
                    || !glyph.offset_y_px.is_finite()
                    || !(pen + glyph.offset_x_px).is_finite()
                {
                    return Err(ContractError::Metrics);
                }
                pen += glyph.advance_px;
                if !pen.is_finite() {
                    return Err(ContractError::Metrics);
                }
            }
        }
        Ok(Self {
            source,
            clusters,
            visual_order,
        })
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn clusters(&self) -> &[SourceCluster] {
        &self.clusters
    }

    /// Convert one cluster to the legacy scalar domain explicitly. This does
    /// not make multi-scalar clusters compatible with legacy wrapping.
    pub fn scalar_range(&self, index: usize) -> Option<Range<usize>> {
        let bytes = &self.clusters.get(index)?.bytes;
        let start = self.source[..bytes.start].chars().count();
        Some(start..start + self.source[bytes.clone()].chars().count())
    }

    /// Shared positioning pass. Width is the final right edge, independent of
    /// ink offsets. Consumers retain logical_index to recover face and source.
    pub fn place(&self) -> Vec<PlacedCluster> {
        self.place_indices(&self.visual_order)
    }

    // The bidi planner supplies one validated paragraph's permutation here.
    // Every paragraph starts a fresh horizontal pen, retaining global indices.
    fn place_indices(&self, order: &[usize]) -> Vec<PlacedCluster> {
        let mut pen = 0.0;
        order
            .iter()
            .map(|&logical_index| {
                let cluster = &self.clusters[logical_index];
                let left_px = pen;
                let glyphs = cluster
                    .glyphs
                    .iter()
                    .map(|glyph| {
                        let placed = (glyph.glyph_id, pen + glyph.offset_x_px, glyph.offset_y_px);
                        pen += glyph.advance_px;
                        placed
                    })
                    .collect();
                let (source_start_x_px, source_end_x_px) = match cluster.direction {
                    Direction::Ltr => (left_px, pen),
                    Direction::Rtl => (pen, left_px),
                };
                PlacedCluster {
                    logical_index,
                    left_px,
                    right_px: pen,
                    source_start_x_px,
                    source_end_x_px,
                    glyphs,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glyph(glyph_id: u32, advance_px: f32) -> ClusterGlyph {
        ClusterGlyph {
            glyph_id,
            advance_px,
            offset_x_px: 0.0,
            offset_y_px: 0.0,
        }
    }

    fn cluster(
        bytes: Range<usize>,
        direction: Direction,
        glyphs: Vec<ClusterGlyph>,
    ) -> SourceCluster {
        SourceCluster {
            bytes,
            direction,
            font_id: FontId::BITMAP,
            render_class: TextRenderClass::Bitmap,
            glyphs,
        }
    }

    #[test]
    fn supplied_ligature_and_mark_share_measurement_paint_and_source() {
        // Synthetic IDs/metrics, not font-derived shaping: fi -> one glyph;
        // e + acute -> two glyphs with one source range and zero mark advance.
        let mut mark = glyph(31, 0.0);
        mark.offset_x_px = -4.0;
        mark.offset_y_px = -3.0;
        let line = ClusterLine::new(
            "fie\u{301}".into(),
            vec![
                cluster(0..2, Direction::Ltr, vec![glyph(10, 9.0)]),
                cluster(2..5, Direction::Ltr, vec![glyph(30, 6.0), mark]),
            ],
            vec![0, 1],
        )
        .unwrap();
        let placed = line.place();
        assert_eq!(placed[0].glyphs, vec![(10, 0.0, 0.0)]);
        assert_eq!(placed[1].glyphs, vec![(30, 9.0, 0.0), (31, 11.0, -3.0)]);
        assert_eq!(placed[1].right_px, 15.0);
        assert_eq!(line.scalar_range(1), Some(2..4));
        assert_eq!(
            line.source().get(line.clusters()[1].bytes.clone()),
            Some("e\u{301}")
        );
        assert_eq!(placed[1].source_start_x_px, 9.0);
        assert_eq!(placed[1].source_end_x_px, 15.0);
    }

    #[test]
    fn supplied_mixed_bidi_order_retains_logical_byte_ranges_and_rtl_edges() {
        let line = ClusterLine::new(
            "aאבz".into(),
            vec![
                cluster(0..1, Direction::Ltr, vec![glyph(1, 5.0)]),
                cluster(1..3, Direction::Rtl, vec![glyph(2, 7.0)]),
                cluster(3..5, Direction::Rtl, vec![glyph(3, 8.0)]),
                cluster(5..6, Direction::Ltr, vec![glyph(4, 5.0)]),
            ],
            vec![0, 2, 1, 3],
        )
        .unwrap();
        let placed = line.place();
        assert_eq!(
            placed.iter().map(|p| p.logical_index).collect::<Vec<_>>(),
            vec![0, 2, 1, 3]
        );
        assert_eq!(placed[1].glyphs, vec![(3, 5.0, 0.0)]);
        assert_eq!(placed[2].source_start_x_px, 20.0);
        assert_eq!(placed[2].source_end_x_px, 13.0);
        assert_eq!(line.scalar_range(2), Some(2..3));
        assert_eq!(placed[3].right_px, 25.0);
    }

    #[test]
    fn rejects_split_utf8_gaps_duplicate_order_and_invalid_metrics() {
        let make = |bytes, advance| cluster(bytes, Direction::Ltr, vec![glyph(1, advance)]);
        for clusters in [
            vec![make(0..1, 1.0), make(1..2, 1.0)],
            vec![make(1..2, 1.0)],
        ] {
            assert_eq!(
                ClusterLine::new("é".into(), clusters, vec![0]).unwrap_err(),
                ContractError::SourcePartition
            );
        }
        for order in [vec![0, 0], vec![0, 2], vec![0]] {
            assert_eq!(
                ClusterLine::new("ab".into(), vec![make(0..1, 1.0), make(1..2, 1.0)], order)
                    .unwrap_err(),
                ContractError::VisualOrder
            );
        }
        for advance in [f32::NAN, f32::INFINITY, -1.0] {
            assert_eq!(
                ClusterLine::new("a".into(), vec![make(0..1, advance)], vec![0]).unwrap_err(),
                ContractError::Metrics
            );
        }
        assert!(ClusterLine::new(String::new(), vec![], vec![])
            .unwrap()
            .place()
            .is_empty());
        let space = ClusterLine::new(" ".into(), vec![make(0..1, 4.0)], vec![0]).unwrap();
        assert_eq!(space.place()[0].right_px, 4.0);
    }
}
