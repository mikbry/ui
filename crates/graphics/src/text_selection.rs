//! Where the characters of a laid-out text are: the geometry behind selecting
//! it. Pure functions over [`LayoutRun`]s, with no scene and no tree.
//!
//! Points and rectangles are relative to the text's origin. Offsets are byte
//! offsets into the source the runs were laid out from, always on a character
//! boundary and never between a base and its combining mark.
//!
//! Lines are told apart by their baseline, which every run of a line shares
//! whatever its face. A run's `origin_y_px` is no substitute: it differs
//! between faces on one line. Line `n` has the line box from `n` to `n + 1`
//! line heights, so the highlights of adjacent lines touch.
//!
//! Characters without a glyph (spaces dropped at a wrap or at the start of a
//! line, `"\n"`, controls, the part cut by an ellipsis) add no rectangle, and
//! their offsets belong to the edge of the nearest line. An ellipsis stands for
//! the text it hides: it is highlighted when a range reaches into that text. When a range runs
//! past the end of a line to the next one, the highlight ends at the last
//! glyph of the line.

use std::ops::Range;

use mikui_text::bidi::reorder_visual;
use mikui_text::LayoutRun;
use unicode_segmentation::UnicodeSegmentation;

use crate::types::{Point, Rect, Size};

/// Bytes of the source that are shaped together, and their bidi level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SourceCluster {
    pub bytes: Range<usize>,
    pub level: u8,
}

/// The clusters of a layout, as [`TextLines`] takes them.
pub(crate) fn source_clusters(clusters: &[mikui_text::TextCluster]) -> Vec<SourceCluster> {
    clusters
        .iter()
        .map(|cluster| SourceCluster {
            bytes: cluster.bytes.clone(),
            level: cluster.level,
        })
        .collect()
}

/// The edges of a cluster with its next glyph in visual order, each given as
/// the pen before and after it. A cluster goes from the pen before its first
/// glyph to the pen after its last: not from the smallest x to the largest, as
/// a mark can move the pen back.
pub(crate) fn pen_edges(cluster: Option<(f32, f32)>, glyph: (f32, f32)) -> (f32, f32) {
    (cluster.map_or(glyph.0, |edges| edges.0), glyph.1)
}

/// The glyphs of one cluster on one line.
#[derive(Debug, Clone)]
struct Piece {
    cluster: usize,
    left: f32,
    right: f32,
}

#[derive(Debug, Clone)]
struct Line {
    /// Left to right. Empty on a line that shows no character of the source.
    pieces: Vec<Piece>,
    /// The offset shown at each edge between pieces, left to right: one more
    /// than there are pieces.
    slots: Vec<usize>,
    baseline: f32,
    top: f32,
    bottom: f32,
    /// The left and right edge of an ellipsis, and the source bytes it hides.
    ellipsis: Option<(f32, f32, Range<usize>)>,
}

/// Lines of one laid-out text, able to answer where a source offset is.
#[derive(Debug, Clone)]
pub(crate) struct TextLines {
    source_len: usize,
    /// In source order.
    clusters: Vec<SourceCluster>,
    /// The cluster of each character of the source.
    cluster_of_char: Vec<Option<usize>>,
    lines: Vec<Line>,
}

impl TextLines {
    /// `source` is the text the runs were laid out from; `line_height` the
    /// height of a line box. Glyph clusters are character indices of `source`.
    /// Every character is read left to right.
    pub(crate) fn new(source: &str, runs: &[LayoutRun], line_height: f32) -> Self {
        let clusters: Vec<_> = source
            .char_indices()
            .map(|(start, ch)| SourceCluster {
                bytes: start..start + ch.len_utf8(),
                level: 0,
            })
            .collect();
        Self::with_clusters(source, runs, line_height, &clusters)
    }

    /// As [`Self::new`], when clusters can span several characters or run
    /// right to left: the byte range and level of each, as the bidi layout
    /// gives them. A glyph's cluster is the first character of its range.
    pub(crate) fn with_clusters(
        source: &str,
        runs: &[LayoutRun],
        line_height: f32,
        clusters: &[SourceCluster],
    ) -> Self {
        Self::build(source, runs, line_height, clusters, None)
    }

    fn build(
        source: &str,
        runs: &[LayoutRun],
        line_height: f32,
        clusters: &[SourceCluster],
        given: Option<u8>,
    ) -> Self {
        let clusters = whole_graphemes(source, clusters);
        let mut next = 0;
        let cluster_of_char: Vec<Option<usize>> = source
            .char_indices()
            .map(|(at, _)| {
                while clusters.get(next).is_some_and(|c| c.bytes.end <= at) {
                    next += 1;
                }
                clusters
                    .get(next)
                    .filter(|c| c.bytes.contains(&at))
                    .map(|_| next)
            })
            .collect();

        let paragraphs: Vec<usize> = std::iter::once(0)
            .chain(source.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        let paragraph_of = |at: usize| paragraphs.partition_point(|&start| start <= at) - 1;
        let paragraph_end = |index: usize| {
            paragraphs
                .get(index + 1)
                .map_or(source.len(), |next| next - 1)
        };

        let line_height = if line_height.is_finite() {
            line_height.max(1.0)
        } else {
            1.0
        };
        let mut lines: Vec<Line> = Vec::new();
        // The paragraph of the line above, and where its text ended.
        let mut above: Option<(usize, usize)> = None;
        for runs in runs.chunk_by(|a, b| a.line_y_baseline_px == b.line_y_baseline_px) {
            let mut pieces: Vec<Piece> = Vec::new();
            let mut cut = false;
            let mut dots: Option<(f32, f32)> = None;
            for run in runs {
                for glyph in &run.glyphs {
                    let Some(&cluster) = cluster_of_char.get(glyph.cluster as usize) else {
                        cut = true;
                        let left = run.origin_x_px + glyph.x_px;
                        let right = left + glyph.x_advance_px;
                        dots =
                            Some(dots.map_or((left, right), |(l, r)| (l.min(left), r.max(right))));
                        continue;
                    };
                    let Some(cluster) = cluster else { continue };
                    let left = run.origin_x_px + glyph.x_px;
                    pieces.push(Piece {
                        cluster,
                        left,
                        right: left + glyph.x_advance_px,
                    });
                }
            }
            // One piece for each cluster; one without width is no target.
            pieces.sort_by_key(|piece| piece.cluster);
            pieces.dedup_by(|next, piece| {
                let same = next.cluster == piece.cluster;
                if same {
                    (piece.left, piece.right) =
                        pen_edges(Some((piece.left, piece.right)), (next.left, next.right));
                }
                same
            });
            pieces.retain(|piece| piece.right > piece.left);
            let slots = slot_offsets(&clusters, &pieces, given);
            pieces.sort_by(|a, b| a.left.total_cmp(&b.left));

            let start = pieces.iter().map(|p| clusters[p.cluster].bytes.start).min();
            let end = pieces.iter().map(|p| clusters[p.cluster].bytes.end).max();
            let mut kept_end = end;
            let slots = if let (Some(start), Some(end)) = (start, end) {
                above = Some((paragraph_of(start), end));
                slots
            } else {
                let offset = {
                    // Only an ellipsis: it follows the kept text above when
                    // that paragraph still has text to cut.
                    let cut_from_above = above.filter(|&(index, end)| {
                        cut && !source[end..paragraph_end(index).max(end)].trim().is_empty()
                    });
                    if let Some((_, end)) = cut_from_above {
                        end
                    } else {
                        let index = above
                            .map_or(0, |(index, _)| index + 1)
                            .min(paragraphs.len() - 1);
                        above = Some((index, paragraph_end(index)));
                        paragraphs[index]
                    }
                };
                kept_end = Some(offset);
                vec![offset]
            };
            let index = lines.len() as f32;
            lines.push(Line {
                pieces,
                slots,
                baseline: runs[0].line_y_baseline_px,
                top: index * line_height,
                bottom: (index + 1.0) * line_height,
                // Up to the next line's text, which is found below.
                ellipsis: dots
                    .zip(kept_end)
                    .map(|((left, right), end)| (left, right, end..source.len())),
            });
        }
        let mut next_start = source.len();
        for line in lines.iter_mut().rev() {
            if let Some((_, _, hidden)) = &mut line.ellipsis {
                hidden.end = next_start.max(hidden.start);
            }
            if let Some(start) = line
                .pieces
                .iter()
                .map(|p| clusters[p.cluster].bytes.start)
                .min()
            {
                next_start = start;
            }
        }

        Self {
            source_len: source.len(),
            clusters,
            cluster_of_char,
            lines,
        }
    }

    /// As [`Self::with_clusters`], for one unwrapped line of an editor. A
    /// cluster of several graphemes, as a ligature is, is divided evenly
    /// among them, so that the caret reaches each. `given`: the level of a
    /// paragraph whose direction did not come from its text.
    pub(crate) fn for_editing(
        source: &str,
        runs: &[LayoutRun],
        line_height: f32,
        clusters: &[SourceCluster],
        given: Option<u8>,
    ) -> Self {
        let (runs, clusters) = divided(source, runs, clusters);
        Self::build(source, &runs, line_height, &clusters, given)
    }

    /// Where the caret is before each character of `source`, and after the
    /// last, on a line that is not wrapped: at the edge a click gives the
    /// offset for, so that it stays where one clicked. Else, as at the other
    /// side of a change of direction, before the character there, else after
    /// the one before it.
    pub(crate) fn offsets(&self, source: &str) -> Vec<f32> {
        let Some(line) = self.lines.first() else {
            return vec![0.0; source.chars().count() + 1];
        };
        let bytes = |piece: &Piece| &self.clusters[piece.cluster].bytes;
        // By byte offset: the edge of a slot, else of the piece there.
        let mut at_offset: Vec<Option<f32>> = vec![None; source.len() + 1];
        if let Some(last) = line.pieces.last() {
            for (slot, &offset) in line.slots.iter().enumerate() {
                let x = line.pieces.get(slot).map_or(last.right, |piece| piece.left);
                at_offset[offset].get_or_insert(x);
            }
        }
        // The far edge of the piece whose bytes end at an offset.
        let mut after: Vec<Option<f32>> = vec![None; source.len() + 1];
        for piece in &line.pieces {
            let (leading, trailing) = self.reading_edges(piece);
            for offset in bytes(piece).clone() {
                at_offset[offset].get_or_insert(leading);
            }
            after[bytes(piece).end] = Some(trailing);
        }
        let first = line
            .pieces
            .iter()
            .min_by_key(|piece| bytes(piece).start)
            .map_or(0.0, |piece| self.reading_edges(piece).0);
        let mut before = None;
        let mut offsets = Vec::new();
        for (offset, (x, end)) in at_offset.into_iter().zip(after).enumerate() {
            before = end.or(before);
            if source.is_char_boundary(offset) {
                offsets.push(x.or(before).unwrap_or(first));
            }
        }
        offsets
    }

    /// The edge of `piece` that is read first, then the other one.
    fn reading_edges(&self, piece: &Piece) -> (f32, f32) {
        if self.clusters[piece.cluster].level.is_multiple_of(2) {
            (piece.left, piece.right)
        } else {
            (piece.right, piece.left)
        }
    }

    /// One of [`Self::offsets`], found by itself: what they are checked
    /// against.
    #[cfg(test)]
    fn x_of(&self, offset: usize) -> f32 {
        let Some(line) = self.lines.first() else {
            return 0.0;
        };
        if let Some(slot) = line.slots.iter().position(|&at| at == offset) {
            if let Some(piece) = line.pieces.get(slot) {
                return piece.left;
            }
            if let Some(last) = line.pieces.last() {
                return last.right;
            }
        }
        let bytes = |piece: &Piece| &self.clusters[piece.cluster].bytes;
        if let Some(piece) = line.pieces.iter().find(|p| bytes(p).contains(&offset)) {
            return self.reading_edges(piece).0;
        }
        let before = line
            .pieces
            .iter()
            .filter(|piece| bytes(piece).end <= offset)
            .max_by_key(|piece| bytes(piece).end);
        if let Some(piece) = before {
            return self.reading_edges(piece).1;
        }
        line.pieces
            .iter()
            .min_by_key(|piece| bytes(piece).start)
            .map_or(0.0, |piece| self.reading_edges(piece).0)
    }

    /// The right edge of the widest line.
    pub(crate) fn width(&self) -> f32 {
        self.lines
            .iter()
            .flat_map(|line| &line.pieces)
            .fold(0.0, |width, piece| width.max(piece.right))
    }

    /// Set the boxes of lines that are not all one line height, as rich text
    /// lays them out: `(baseline, top, bottom)` of each.
    pub(crate) fn with_line_boxes(mut self, boxes: &[(f32, f32, f32)]) -> Self {
        for line in &mut self.lines {
            if let Some(&(_, top, bottom)) = boxes.iter().find(|b| b.0 == line.baseline) {
                (line.top, line.bottom) = (top, bottom);
            }
        }
        self
    }

    /// As [`Self::offset_at`], with a point above or below the lines taken on
    /// the first or the last of them.
    pub(crate) fn offset_near(&self, point: Point) -> usize {
        let (Some(first), Some(last)) = (self.lines.first(), self.lines.last()) else {
            return 0;
        };
        let y = point.y.max(first.top).min(last.bottom - 0.5).max(first.top);
        self.offset_at(Point::new(point.x, y))
    }

    /// The source offset nearest to `point`. Above the first line: the start;
    /// below the last: the end. Left or right of a line: that line's edge.
    pub(crate) fn offset_at(&self, point: Point) -> usize {
        // A NaN coordinate counts as the start of its axis.
        if point.y.is_nan() || point.y < 0.0 {
            return 0;
        }
        let Some(line) = self.lines.iter().find(|line| point.y < line.bottom) else {
            return self.source_len;
        };
        let pieces = &line.pieces;
        let Some(last) = pieces.last() else {
            return line.slots[0];
        };
        // The edges between the pieces, left to right.
        let edge = |slot: usize| pieces.get(slot).map_or(last.right, |piece| piece.left);
        let x = if point.x.is_nan() {
            edge(0)
        } else {
            point.x.clamp(edge(0), last.right.max(edge(0)))
        };
        let slot = (0..=pieces.len())
            .min_by(|&a, &b| (edge(a) - x).abs().total_cmp(&(edge(b) - x).abs()))
            .unwrap_or(0);
        line.slots[slot]
    }

    /// The start of the character under `point`, which is what a double click
    /// picks. Beside the characters it is [`Self::offset_at`].
    pub(crate) fn offset_under(&self, point: Point) -> usize {
        self.lines
            .iter()
            .find(|line| point.y >= line.top && point.y < line.bottom)
            .and_then(|line| {
                line.pieces
                    .iter()
                    .find(|piece| point.x >= piece.left && point.x < piece.right)
            })
            .map_or_else(
                || self.offset_at(point),
                |piece| self.clusters[piece.cluster].bytes.start,
            )
    }

    /// Highlight rectangles of a source byte range, relative to the text's
    /// origin: merged pieces per line, in visual order.
    pub(crate) fn highlight(&self, range: Range<usize>) -> Vec<Rect> {
        let mut rects = Vec::new();
        for line in &self.lines {
            let top = line.top;
            let height = line.bottom - top;
            let first = rects.len();
            let selected = |piece: &Piece| overlaps(&self.clusters[piece.cluster].bytes, &range);
            for group in line.pieces.chunk_by(|a, b| selected(a) == selected(b)) {
                if !selected(&group[0]) {
                    continue;
                }
                let left = group[0].left;
                let right = group.iter().fold(left, |right, p| right.max(p.right));
                rects.push(Rect::new(
                    Point::new(left, top),
                    Size::new(right - left, height),
                ));
            }
            if let Some((left, right, hidden)) = &line.ellipsis {
                if overlaps(hidden, &range) {
                    // One box with a highlight that reaches the dots.
                    let touching = rects[first..].iter_mut().find(|rect| {
                        rect.origin.x <= *right + 0.5 && rect.width_end() >= *left - 0.5
                    });
                    if let Some(rect) = touching {
                        let end = rect.width_end().max(*right);
                        rect.origin.x = rect.origin.x.min(*left);
                        rect.size.width = end - rect.origin.x;
                    } else {
                        rects.push(Rect::new(
                            Point::new(*left, top),
                            Size::new(right - left, height),
                        ));
                    }
                }
            }
        }
        rects
    }

    /// Whether a glyph of the line with this baseline is selected: by its
    /// cluster, or, for an ellipsis, when the range reaches the text it hides.
    pub(crate) fn selects(&self, baseline: f32, cluster: u32, range: &Range<usize>) -> bool {
        if (cluster as usize) < self.cluster_of_char.len() {
            return self.contains(cluster, range);
        }
        self.lines
            .iter()
            .find(|line| line.baseline == baseline)
            .and_then(|line| line.ellipsis.as_ref())
            .is_some_and(|(_, _, hidden)| overlaps(hidden, range))
    }

    /// Whether the glyph (by its cluster) is inside a source byte range: used
    /// to colour it. A range that takes part of a cluster takes all of it.
    pub(crate) fn contains(&self, cluster: u32, range: &Range<usize>) -> bool {
        self.cluster_of_char
            .get(cluster as usize)
            .copied()
            .flatten()
            .is_some_and(|index| overlaps(&self.clusters[index].bytes, range))
    }
}

/// One glyph and one cluster for each grapheme of an unwrapped line: the box
/// of each given cluster in equal parts, from the side it is read from.
fn divided(
    source: &str,
    runs: &[LayoutRun],
    clusters: &[SourceCluster],
) -> (Vec<LayoutRun>, Vec<SourceCluster>) {
    let clusters = whole_graphemes(source, clusters);
    let starts: Vec<usize> = source.char_indices().map(|(at, _)| at).collect();
    let mut boxes: Vec<Option<(f32, f32)>> = vec![None; clusters.len()];
    let mut model = None;
    for run in runs {
        for glyph in &run.glyphs {
            let Some(&at) = starts.get(glyph.cluster as usize) else {
                continue;
            };
            let index = clusters.partition_point(|cluster| cluster.bytes.end <= at);
            let Some(found) = boxes.get_mut(index) else {
                continue;
            };
            let left = run.origin_x_px + glyph.x_px;
            *found = Some(pen_edges(*found, (left, left + glyph.x_advance_px)));
            model.get_or_insert((run, *glyph));
        }
    }
    let mut parts = Vec::new();
    let mut glyphs = Vec::new();
    for (cluster, found) in clusters.iter().zip(boxes) {
        let graphemes: Vec<_> = source[cluster.bytes.clone()]
            .grapheme_indices(true)
            .collect();
        for (index, (at, grapheme)) in graphemes.iter().enumerate() {
            let start = cluster.bytes.start + at;
            parts.push(SourceCluster {
                bytes: start..start + grapheme.len(),
                level: cluster.level,
            });
            let (Some((left, right)), Some((run, glyph))) = (found, model) else {
                continue;
            };
            let width = (right - left) / graphemes.len() as f32;
            let from_left = if cluster.level.is_multiple_of(2) {
                index
            } else {
                graphemes.len() - 1 - index
            };
            let mut glyph = glyph;
            glyph.cluster = starts.partition_point(|&at| at < start) as u32;
            glyph.x_px = left + width * from_left as f32 - run.origin_x_px;
            glyph.x_advance_px = width;
            glyphs.push(glyph);
        }
    }
    let line = model.map(|(run, _)| LayoutRun {
        glyphs,
        ..run.clone()
    });
    (line.into_iter().collect(), parts)
}

/// The offset at each edge of a line's pieces, by the rule of
/// [`mikui_text::bidi::CaretLine`]. Clusters are placed in visual order; one
/// without width takes no room, but its edges still count. Where edges with
/// different offsets meet, the higher level wins, so the caret stays with the
/// embedded text, and a tie goes to the left. `pieces` are in cluster order.
///
/// With a `given` paragraph level, as Chrome places the caret of a field: the
/// lower level wins, and the two ends of the line are the paragraph's.
fn slot_offsets(clusters: &[SourceCluster], pieces: &[Piece], given: Option<u8>) -> Vec<usize> {
    let (Some(first), Some(last)) = (pieces.first(), pieces.last()) else {
        return Vec::new();
    };
    let line = &clusters[first.cluster..=last.cluster];
    let levels: Vec<u8> = line.iter().map(|cluster| cluster.level).collect();
    let mut best: Vec<Option<(u8, usize)>> = vec![None; pieces.len() + 1];
    if let Some(level) = given {
        let start = clusters[0].bytes.start;
        let end = clusters[clusters.len() - 1].bytes.end;
        let (left, right) = if level.is_multiple_of(2) {
            (start, end)
        } else {
            (end, start)
        };
        best[0] = Some((level, left));
        best[pieces.len()] = Some((level, right));
    }
    let mut slot = 0;
    for index in reorder_visual(&levels) {
        let SourceCluster { bytes, level } = &line[index];
        let (left, right) = if level.is_multiple_of(2) {
            (bytes.start, bytes.end)
        } else {
            (bytes.end, bytes.start)
        };
        let mut offer = |slot: usize, offset: usize| {
            let wins = |other: u8| match given {
                Some(_) => *level < other,
                None => *level > other,
            };
            if best[slot].is_none_or(|(other, _)| wins(other)) {
                best[slot] = Some((*level, offset));
            }
        };
        offer(slot, left);
        slot += usize::from(
            pieces
                .binary_search_by_key(&(first.cluster + index), |piece| piece.cluster)
                .is_ok(),
        );
        offer(slot, right);
    }
    best.into_iter()
        .map(|edge| edge.map_or(0, |(_, offset)| offset))
        .collect()
}

fn overlaps(cluster: &Range<usize>, range: &Range<usize>) -> bool {
    !range.is_empty() && range.start < cluster.end && cluster.start < range.end
}

/// `clusters` in source order, with those that split a grapheme (a base and
/// its combining marks) joined. A `"\n"` stays apart.
fn whole_graphemes(source: &str, clusters: &[SourceCluster]) -> Vec<SourceCluster> {
    let mut clusters = clusters.to_vec();
    clusters.sort_by_key(|cluster| cluster.bytes.start);
    let mut boundaries = source.grapheme_indices(true).map(|(at, _)| at).peekable();
    let mut joined: Vec<SourceCluster> = Vec::with_capacity(clusters.len());
    for cluster in clusters {
        let at = cluster.bytes.start;
        while boundaries.next_if(|&boundary| boundary < at).is_some() {}
        let splits = boundaries.peek() != Some(&at);
        match joined.last_mut() {
            Some(last) if splits && !source[last.bytes.start..cluster.bytes.end].contains('\n') => {
                last.bytes.end = last.bytes.end.max(cluster.bytes.end);
            }
            _ => joined.push(cluster),
        }
    }
    joined
}

/// The clusters of a bidi line, for [`TextLines::with_clusters`].
#[cfg(feature = "opentype-shaping")]
pub(crate) fn bidi_clusters(
    layout: &mikui_text::shaping::opentype::BidiLayout,
) -> Vec<SourceCluster> {
    let ranges = layout.source_ranges();
    let mut clusters: Vec<_> = ranges
        .iter()
        .map(|(bytes, _)| SourceCluster {
            bytes: bytes.clone(),
            level: 0,
        })
        .collect();
    for run in layout.plan().paragraphs().iter().flat_map(|p| &p.runs) {
        for cluster in &mut clusters[run.clusters.clone()] {
            cluster.level = run.level;
        }
    }
    clusters
}

#[cfg(test)]
mod tests;
