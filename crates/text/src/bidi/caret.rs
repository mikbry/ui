//! Shaper-independent line model for caret movement and selection.
//!
//! Input is one wrapped line (a byte range inside one paragraph of a
//! [`BidiInfo`]) and its logical *cluster boundaries*, supplied by whoever owns
//! shaping (the shaper's source clusters, or [`cluster_boundaries`] as a
//! stand-in). No advances or fonts are involved: positions are *slots*, the
//! `n + 1` edges between the `n` clusters in visual order, left to right.
//! A renderer maps slot `s` to the pen x of the `s`-th visual edge.
//!
//! Zero-width clusters (isolate and embedding controls, marks, separators)
//! are passed as invisible: they keep their place in the visual order but own
//! no slot, so their offsets share the neighbouring slot and navigation never
//! stops on them.
//!
//! A logical offset can sit at two slots (a split caret at a direction
//! boundary); [`Affinity`] picks which cluster it attaches to. Offsets at the
//! line ends also have a paragraph-direction position (`Downstream` at the end
//! of the line, `Upstream` at its start).

use std::ops::Range;

use super::{reorder_visual, BidiClass, BidiInfo};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Affinity {
    /// The offset is the logical end of the cluster before it.
    Upstream,
    /// The offset is the logical start of the cluster after it.
    Downstream,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClusterError {
    /// Boundaries are not sorted, character aligned, or do not span the line.
    Boundaries,
    /// A cluster contains characters of different resolved levels.
    SplitsRun,
}

/// A visually contiguous piece of a selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionSegment {
    /// Slot range `[first, last)` covered, in visual order.
    pub slots: Range<usize>,
    /// Logical byte ranges of the covered clusters, in visual order, merged
    /// where logically adjacent.
    pub bytes: Vec<Range<usize>>,
}

/// Stand-in cluster boundaries: every character boundary of `line`, except that
/// nonspacing marks stay with their base. The shaper's own clusters replace
/// this on the production path.
pub fn cluster_boundaries(info: &BidiInfo, line: Range<usize>) -> Vec<usize> {
    let mut out = vec![line.start];
    for (i, _) in info.text()[line.clone()].char_indices().skip(1) {
        let at = line.start + i;
        if info.classes()[at] != BidiClass::NSM {
            out.push(at);
        }
    }
    out.push(line.end);
    out
}

#[derive(Debug, Clone)]
pub struct CaretLine {
    line: Range<usize>,
    para_level: u8,
    clusters: Vec<Range<usize>>,
    levels: Vec<u8>,
    visible: Vec<bool>,
    /// visual position -> logical cluster index
    visual: Vec<usize>,
    /// Slot of each cluster's left edge (visible clusters visually before it).
    left_slot: Vec<usize>,
    visible_count: usize,
}

#[derive(Clone, Copy)]
struct Edge {
    offset: usize,
    level: u8,
    affinity: Affinity,
    slot: usize,
}

impl CaretLine {
    /// All clusters visible. See [`CaretLine::with_visibility`].
    pub fn new(
        info: &BidiInfo,
        line: Range<usize>,
        bounds: &[usize],
    ) -> Result<Self, ClusterError> {
        Self::with_visibility(
            info,
            line,
            bounds,
            &vec![true; bounds.len().saturating_sub(1)],
        )
    }

    /// `line` must be non-empty, character aligned and inside one paragraph.
    /// `bounds` lists ascending cluster boundaries from `line.start` to
    /// `line.end` inclusive; `visible[i]` is false for zero-width clusters.
    pub fn with_visibility(
        info: &BidiInfo,
        line: Range<usize>,
        bounds: &[usize],
        visible: &[bool],
    ) -> Result<Self, ClusterError> {
        let text = info.text();
        if line.is_empty()
            || line.end > text.len()
            || !text.is_char_boundary(line.start)
            || !text.is_char_boundary(line.end)
            || bounds.first() != Some(&line.start)
            || bounds.last() != Some(&line.end)
            || bounds.windows(2).any(|w| w[0] >= w[1])
            || bounds.iter().any(|&b| !text.is_char_boundary(b))
            || visible.len() != bounds.len() - 1
        {
            return Err(ClusterError::Boundaries);
        }
        let para = info
            .paragraph_at(line.start)
            .ok_or(ClusterError::Boundaries)?;
        if line.end > para.range.end {
            return Err(ClusterError::Boundaries);
        }
        let byte_levels = info.line_levels(line.clone());
        let clusters: Vec<Range<usize>> = bounds.windows(2).map(|w| w[0]..w[1]).collect();
        let mut levels = Vec::with_capacity(clusters.len());
        for c in &clusters {
            let first = byte_levels[c.start - line.start];
            if byte_levels[c.start - line.start..c.end - line.start]
                .iter()
                .any(|&l| l != first)
            {
                return Err(ClusterError::SplitsRun);
            }
            levels.push(first);
        }
        Ok(Self::build(
            line,
            para.level,
            clusters,
            levels,
            visible.to_vec(),
        ))
    }

    /// A line with no characters: empty text, a blank last line after a
    /// trailing separator, or an empty field. One slot, one offset.
    pub fn empty(offset: usize, para_level: u8) -> Self {
        Self::build(
            offset..offset,
            para_level,
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
    }

    fn build(
        line: Range<usize>,
        para_level: u8,
        clusters: Vec<Range<usize>>,
        levels: Vec<u8>,
        visible: Vec<bool>,
    ) -> Self {
        let visual = reorder_visual(&levels);
        let mut left_slot = vec![0; visual.len()];
        let mut seen = 0;
        for &i in &visual {
            left_slot[i] = seen;
            seen += usize::from(visible[i]);
        }
        Self {
            line,
            para_level,
            clusters,
            levels,
            visible,
            visual,
            left_slot,
            visible_count: seen,
        }
    }

    pub fn line(&self) -> Range<usize> {
        self.line.clone()
    }

    /// Logical clusters as byte ranges.
    pub fn clusters(&self) -> &[Range<usize>] {
        &self.clusters
    }

    /// Resolved (post-L1) level of each logical cluster.
    pub fn levels(&self) -> &[u8] {
        &self.levels
    }

    /// Logical cluster index at each visual position.
    pub fn visual_order(&self) -> &[usize] {
        &self.visual
    }

    /// Cluster byte ranges, left to right.
    pub fn visual_clusters(&self) -> Vec<Range<usize>> {
        self.visual
            .iter()
            .map(|&i| self.clusters[i].clone())
            .collect()
    }

    /// Number of caret slots: visible clusters + 1.
    pub fn slot_count(&self) -> usize {
        self.visible_count + 1
    }

    fn rtl_para(&self) -> bool {
        self.para_level % 2 == 1
    }

    fn even(&self, idx: usize) -> bool {
        self.levels[idx].is_multiple_of(2)
    }

    fn right_slot(&self, idx: usize) -> usize {
        self.left_slot[idx] + usize::from(self.visible[idx])
    }

    /// Offset/affinity shown at the cluster's right edge.
    fn right_edge(&self, idx: usize) -> Edge {
        let c = &self.clusters[idx];
        let (offset, affinity) = if self.even(idx) {
            (c.end, Affinity::Upstream)
        } else {
            (c.start, Affinity::Downstream)
        };
        Edge {
            offset,
            level: self.levels[idx],
            affinity,
            slot: self.right_slot(idx),
        }
    }

    fn left_edge(&self, idx: usize) -> Edge {
        let c = &self.clusters[idx];
        let (offset, affinity) = if self.even(idx) {
            (c.start, Affinity::Downstream)
        } else {
            (c.end, Affinity::Upstream)
        };
        Edge {
            offset,
            level: self.levels[idx],
            affinity,
            slot: self.left_slot[idx],
        }
    }

    /// Logical offset and affinity shown at `slot`. Where several edges meet
    /// with different logical offsets, the highest level wins (the caret stays
    /// attached to the embedded run); ties go to the visually leftmost edge (edges are considered left to right).
    pub fn offset_for_slot(&self, slot: usize) -> Option<(usize, Affinity)> {
        if slot > self.visible_count {
            return None;
        }
        let (start_edge, end_edge) = if self.rtl_para() {
            (self.line.end, Affinity::Upstream)
        } else {
            (self.line.start, Affinity::Downstream)
        };
        // Virtual edges at the line ends hold the paragraph-direction offsets.
        let mut best = (slot == 0).then_some(Edge {
            offset: start_edge,
            level: self.para_level,
            affinity: end_edge,
            slot: 0,
        });
        let consider = |best: &mut Option<Edge>, e: Edge| {
            if e.slot == slot && best.is_none_or(|b| e.level > b.level) {
                *best = Some(e);
            }
        };
        for v in 0..self.visual.len() {
            let i = self.visual[v];
            consider(&mut best, self.left_edge(i));
            consider(&mut best, self.right_edge(i));
        }
        if slot == self.visible_count {
            let (offset, affinity) = if self.rtl_para() {
                (self.line.start, Affinity::Downstream)
            } else {
                (self.line.end, Affinity::Upstream)
            };
            consider(
                &mut best,
                Edge {
                    offset,
                    level: self.para_level,
                    affinity,
                    slot,
                },
            );
        }
        best.map(|e| (e.offset, e.affinity))
    }

    /// Slot where `offset` is drawn for `affinity`; `None` if `offset` is not
    /// a cluster boundary of this line.
    pub fn slot_for_offset(&self, offset: usize, affinity: Affinity) -> Option<usize> {
        let n = self.visible_count;
        if self.clusters.is_empty() {
            return (offset == self.line.start).then_some(0);
        }
        let found = self.clusters.iter().position(|c| c.start == offset);
        let at_end = offset == self.line.end;
        if !at_end && found.is_none() {
            return None;
        }
        match affinity {
            Affinity::Upstream => {
                if offset == self.line.start {
                    return Some(if self.rtl_para() { n } else { 0 });
                }
                let prev = self.clusters.iter().position(|c| c.end == offset)?;
                Some(if self.even(prev) {
                    self.right_slot(prev)
                } else {
                    self.left_slot[prev]
                })
            }
            Affinity::Downstream => {
                if at_end {
                    return Some(if self.rtl_para() { 0 } else { n });
                }
                let next = found?;
                Some(if self.even(next) {
                    self.left_slot[next]
                } else {
                    self.right_slot(next)
                })
            }
        }
    }

    /// One visual step. `None` at the visual end of the line.
    pub fn move_visual(
        &self,
        offset: usize,
        affinity: Affinity,
        dir: Move,
    ) -> Option<(usize, Affinity)> {
        let slot = self.slot_for_offset(offset, affinity)?;
        let next = match dir {
            Move::Left => slot.checked_sub(1)?,
            Move::Right => slot + 1,
        };
        self.offset_for_slot(next)
    }

    /// Visual pieces of the selection `range` (clipped to this line; both ends
    /// must be cluster boundaries). Zero-width clusters add no geometry and no
    /// bytes. `None` when an end is not a cluster boundary.
    pub fn selection(&self, range: Range<usize>) -> Option<Vec<SelectionSegment>> {
        let start = range.start.max(self.line.start);
        let end = range.end.min(self.line.end);
        let ok = |o: usize| o == self.line.end || self.clusters.iter().any(|c| c.start == o);
        if start >= end {
            return Some(Vec::new());
        }
        if !ok(start) || !ok(end) {
            return None;
        }
        let mut out: Vec<SelectionSegment> = Vec::new();
        for &i in &self.visual {
            let c = &self.clusters[i];
            if !self.visible[i] || c.start < start || c.end > end {
                continue;
            }
            let slot = self.left_slot[i];
            match out.last_mut() {
                Some(seg) if seg.slots.end == slot => {
                    seg.slots.end = slot + 1;
                    let cur = seg.bytes.last_mut().expect("nonempty");
                    if cur.end == c.start {
                        cur.end = c.end;
                    } else if c.end == cur.start {
                        cur.start = c.start;
                    } else {
                        seg.bytes.push(c.clone());
                    }
                }
                _ => out.push(SelectionSegment {
                    slots: slot..slot + 1,
                    bytes: vec![c.clone()],
                }),
            }
        }
        Some(out)
    }
}
