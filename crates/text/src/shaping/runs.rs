//! Experimental logical run planning over already resolved source clusters.
//!
//! This groups supplied face/lane/direction identities, not Unicode scripts or
//! fallback candidates. The caller must first isolate uniform size, variation,
//! language, feature and style spans: those properties are absent from this
//! contract. A cap is an operational boundary, not a safe shaping/line break.
//! Contextual shaping must not use these cuts without a separate safety stage.

use std::{num::NonZeroUsize, ops::Range};

use super::{ClusterLine, Direction, SourceCluster};
use crate::{FontId, TextRenderClass};

/// A borrowed, nonempty logical run. All ranges refer to the original line.
/// Multi-scalar and multi-glyph clusters are indivisible, even at the cap.
/// Empty glyph lists and advancing spaces retain their source identity.
#[derive(Debug)]
pub struct UniformRun<'a> {
    line: &'a ClusterLine,
    clusters: Range<usize>,
}

impl UniformRun<'_> {
    pub fn cluster_range(&self) -> Range<usize> {
        self.clusters.clone()
    }

    pub fn bytes(&self) -> Range<usize> {
        let clusters = self.clusters();
        clusters[0].bytes.start..clusters[clusters.len() - 1].bytes.end
    }

    pub fn source(&self) -> &str {
        &self.line.source()[self.bytes()]
    }

    /// Half-open scalar range in the original line, never rebased to this
    /// run. Counts the source prefix and run on demand (O(bytes.end)). This
    /// is an explicit legacy-domain conversion, not permission to split a
    /// multi-scalar cluster for wrapping or editing.
    pub fn scalar_range(&self) -> Range<usize> {
        let bytes = self.bytes();
        let start = self.line.source()[..bytes.start].chars().count();
        start..start + self.source().chars().count()
    }

    pub fn clusters(&self) -> &[SourceCluster] {
        &self.line.clusters()[self.clusters.clone()]
    }

    pub fn font_id(&self) -> FontId {
        self.clusters()[0].font_id
    }

    pub fn render_class(&self) -> TextRenderClass {
        self.clusters()[0].render_class
    }

    pub fn direction(&self) -> Direction {
        self.clusters()[0].direction
    }
}

impl ClusterLine {
    /// Partition in logical source order at face/lane/direction changes or
    /// `max_clusters`, whichever comes first. Empty input yields no runs.
    /// This borrows existing clusters, scans in O(cluster count), allocates
    /// nothing, and never normalizes, rebases, splits or copies source data.
    ///
    /// The line's visual permutation and geometry remain authoritative; these
    /// logical runs must not replace visual paint order or resolve bidi. A run
    /// is not proof of font coverage or suitability for a shaping operation.
    /// In particular, RTL planning does not make the LTR ligature operation
    /// accept RTL, and a cap may cut between ligature components.
    pub fn uniform_runs(&self, max_clusters: NonZeroUsize) -> impl Iterator<Item = UniformRun<'_>> {
        let mut start = 0;
        std::iter::from_fn(move || {
            let first = self.clusters().get(start)?;
            let mut end = start + 1;
            while end - start < max_clusters.get() {
                let Some(next) = self.clusters().get(end) else {
                    break;
                };
                if (next.font_id, next.render_class, next.direction)
                    != (first.font_id, first.render_class, first.direction)
                {
                    break;
                }
                end += 1;
            }
            let run = UniformRun {
                line: self,
                clusters: start..end,
            };
            start = end;
            Some(run)
        })
    }
}
