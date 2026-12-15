//! Shaper-independent line model for caret movement and selection.
//!
//! Input is one wrapped line (a byte range inside one paragraph of a
//! [`BidiInfo`]) and its logical *cluster boundaries*, supplied by whoever owns
//! shaping (the shaper's source clusters, or [`cluster_boundaries`] as a
//! stand-in). No advances or fonts are involved: positions are *slots*, the
//! `n + 1` edges between the `n` clusters in visual order, left to right.
//! A renderer maps slot `s` to the pen x of the `s`-th visual edge.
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
    /// visual position -> logical cluster index
    visual: Vec<usize>,
    /// logical cluster index -> visual position
    vpos: Vec<usize>,
}

#[derive(Clone, Copy)]
struct Edge {
    offset: usize,
    level: u8,
    affinity: Affinity,
}

impl CaretLine {
    /// `line` must be non-empty, character aligned and inside one paragraph.
    /// `bounds` lists ascending cluster boundaries from `line.start` to
    /// `line.end` inclusive.
    pub fn new(
        info: &BidiInfo,
        line: Range<usize>,
        bounds: &[usize],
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
        let visual = reorder_visual(&levels);
        let mut vpos = vec![0; visual.len()];
        for (v, &i) in visual.iter().enumerate() {
            vpos[i] = v;
        }
        Ok(Self {
            line,
            para_level: para.level,
            clusters,
            levels,
            visual,
            vpos,
        })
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

    /// Number of caret slots: clusters + 1.
    pub fn slot_count(&self) -> usize {
        self.clusters.len() + 1
    }

    fn rtl_para(&self) -> bool {
        self.para_level % 2 == 1
    }

    fn right_edge(&self, idx: usize) -> Edge {
        let c = &self.clusters[idx];
        if self.levels[idx].is_multiple_of(2) {
            Edge {
                offset: c.end,
                level: self.levels[idx],
                affinity: Affinity::Upstream,
            }
        } else {
            Edge {
                offset: c.start,
                level: self.levels[idx],
                affinity: Affinity::Downstream,
            }
        }
    }

    fn left_edge(&self, idx: usize) -> Edge {
        let c = &self.clusters[idx];
        if self.levels[idx].is_multiple_of(2) {
            Edge {
                offset: c.start,
                level: self.levels[idx],
                affinity: Affinity::Downstream,
            }
        } else {
            Edge {
                offset: c.end,
                level: self.levels[idx],
                affinity: Affinity::Upstream,
            }
        }
    }

    /// Logical offset and affinity shown at `slot`. Where two clusters meet
    /// with different logical offsets, the higher-level cluster wins (the
    /// caret stays attached to the embedded run); ties go to the left one.
    pub fn offset_for_slot(&self, slot: usize) -> Option<(usize, Affinity)> {
        let n = self.clusters.len();
        if slot > n {
            return None;
        }
        let left = if slot == 0 {
            let (offset, affinity) = if self.rtl_para() {
                (self.line.end, Affinity::Upstream)
            } else {
                (self.line.start, Affinity::Downstream)
            };
            Edge {
                offset,
                level: self.para_level,
                affinity,
            }
        } else {
            self.right_edge(self.visual[slot - 1])
        };
        let right = if slot == n {
            let (offset, affinity) = if self.rtl_para() {
                (self.line.start, Affinity::Downstream)
            } else {
                (self.line.end, Affinity::Upstream)
            };
            Edge {
                offset,
                level: self.para_level,
                affinity,
            }
        } else {
            self.left_edge(self.visual[slot])
        };
        // Equal offsets are the same caret; otherwise the higher level wins.
        let pick = if left.offset == right.offset || right.level > left.level {
            right
        } else {
            left
        };
        Some((pick.offset, pick.affinity))
    }

    /// Slot where `offset` is drawn for `affinity`; `None` if `offset` is not
    /// a cluster boundary of this line.
    pub fn slot_for_offset(&self, offset: usize, affinity: Affinity) -> Option<usize> {
        let n = self.clusters.len();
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
                let v = self.vpos[prev];
                Some(if self.levels[prev].is_multiple_of(2) {
                    v + 1
                } else {
                    v
                })
            }
            Affinity::Downstream => {
                if at_end {
                    return Some(if self.rtl_para() { 0 } else { n });
                }
                let next = found?;
                let v = self.vpos[next];
                Some(if self.levels[next].is_multiple_of(2) {
                    v
                } else {
                    v + 1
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
    /// must be cluster boundaries). Empty when nothing on this line is selected.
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
        let mut chosen: Vec<usize> = (0..self.clusters.len())
            .filter(|&i| self.clusters[i].start >= start && self.clusters[i].end <= end)
            .map(|i| self.vpos[i])
            .collect();
        chosen.sort_unstable();
        let mut out: Vec<SelectionSegment> = Vec::new();
        for v in chosen {
            let c = self.clusters[self.visual[v]].clone();
            match out.last_mut() {
                Some(seg) if seg.slots.end == v => {
                    seg.slots.end = v + 1;
                    let cur = seg.bytes.last_mut().expect("nonempty");
                    if cur.end == c.start {
                        cur.end = c.end;
                    } else if c.end == cur.start {
                        cur.start = c.start;
                    } else {
                        seg.bytes.push(c);
                    }
                }
                _ => out.push(SelectionSegment {
                    slots: v..v + 1,
                    bytes: vec![c],
                }),
            }
        }
        Some(out)
    }
}
