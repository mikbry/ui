//! Width-driven wrapping of bidi paragraphs with paragraph context preserved.
//!
//! Unlike planning each wrapped fragment alone (which loses the paragraph's
//! direction and bracket/isolate context), the whole text is resolved once with
//! the owned [`crate::bidi`] resolver. Each line then applies L1 to its own
//! range, is itemized, shaped with the same HarfRust path as
//! [`plan_bidi_text`](super::bidi::plan_bidi_text), and reordered (L2)
//! independently. All byte ranges stay global to the original source.
//!
//! Break policy: after a run of spaces (spaces hang past the width and are not
//! measured), else between clusters when one word exceeds the width; a line
//! always makes progress. Width is assumed to grow with the prefix, so each line
//! is found by binary search over break opportunities (kerning that shrinks a
//! longer prefix is not modelled).

use std::ops::Range;

use crate::bidi::{
    bidi_class, reorder_visual, Affinity, BaseDirection, BidiClass, BidiInfo, CaretLine,
};
use crate::shaping::{ClusterLine, Direction, PlacedCluster, SourceCluster};
use crate::{CompositeTextSystem, FontId};

use super::bidi::{itemize, shape_items, validate_scripts, ParagraphDirection, PlannedRun};
use super::{shape_face, ShapeError, MAX_CANDIDATES, MAX_OUTPUT_GLYPHS, MAX_SOURCE_BYTES};
use harfrust::Script;

/// One wrapped line. Cluster indices are line-local; byte ranges are global.
#[derive(Debug, Clone)]
pub struct WrappedLine {
    bytes: Range<usize>,
    paragraph: usize,
    direction: Direction,
    runs: Vec<PlannedRun>,
    levels: Vec<u8>,
    line: ClusterLine,
    caret: CaretLine,
    width_px: f32,
}

impl WrappedLine {
    /// Global byte range of the line, including any hanging spaces and a
    /// trailing paragraph separator.
    pub fn bytes(&self) -> Range<usize> {
        self.bytes.clone()
    }

    /// Index of the paragraph this line belongs to.
    pub fn paragraph(&self) -> usize {
        self.paragraph
    }

    /// Direction of the whole paragraph (not just this line's text).
    pub fn paragraph_direction(&self) -> Direction {
        self.direction
    }

    pub fn runs(&self) -> &[PlannedRun] {
        &self.runs
    }

    /// Resolved level of each logical cluster after L1.
    pub fn cluster_levels(&self) -> &[u8] {
        &self.levels
    }

    pub fn cluster_count(&self) -> usize {
        self.line.clusters().len()
    }

    /// Global logical byte range of line-local cluster `index`.
    pub fn cluster_bytes(&self, index: usize) -> Range<usize> {
        let c = &self.line.clusters()[index].bytes;
        self.bytes.start + c.start..self.bytes.start + c.end
    }

    pub fn clusters(&self) -> &[SourceCluster] {
        self.line.clusters()
    }

    /// Placement in visual order from x = 0 (`logical_index` is line-local).
    pub fn place(&self) -> Vec<PlacedCluster> {
        self.line.place()
    }

    /// Advance of the line with trailing spaces and controls hanging, i.e. the
    /// width that is compared with the wrap limit.
    pub fn width_px(&self) -> f32 {
        self.width_px
    }

    /// Full advance including hanging spaces.
    pub fn advance_px(&self) -> f32 {
        self.place().last().map_or(0.0, |c| c.right_px)
    }

    /// Caret/selection model for this line over the shaper's own clusters.
    pub fn caret(&self) -> &CaretLine {
        &self.caret
    }

    /// x of each caret slot, left to right (`slot_count` entries). Zero-width
    /// clusters own no slot.
    pub fn slot_positions(&self) -> Vec<f32> {
        let placed = self.place();
        let mut xs: Vec<f32> = placed
            .iter()
            .filter(|c| !self.line.clusters()[c.logical_index].glyphs.is_empty())
            .map(|c| c.left_px)
            .collect();
        xs.push(placed.last().map_or(0.0, |c| c.right_px));
        xs
    }

    /// Offset and affinity for a click at `x`: the nearest caret slot, with
    /// ties going to the left. The same geometry paints the caret
    /// (`slot_for_offset` + `slot_positions`).
    pub fn hit_test(&self, x: f32) -> (usize, Affinity) {
        let xs = self.slot_positions();
        let slot = xs
            .iter()
            .enumerate()
            .min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs()))
            .map_or(0, |(i, _)| i);
        self.caret
            .offset_for_slot(slot)
            .unwrap_or((self.bytes.start, Affinity::Downstream))
    }

    /// x of the caret for `offset` with `affinity`.
    pub fn caret_x(&self, offset: usize, affinity: Affinity) -> Option<f32> {
        let slot = self.caret.slot_for_offset(offset, affinity)?;
        self.slot_positions().get(slot).copied()
    }

    /// Highlight rectangles `[x0, x1)` for the logical selection, one per
    /// visual piece (possibly several for mixed-direction text).
    pub fn selection_rects(&self, range: Range<usize>) -> Option<Vec<(f32, f32)>> {
        let xs = self.slot_positions();
        Some(
            self.caret
                .selection(range)?
                .into_iter()
                .map(|s| (xs[s.slots.start], xs[s.slots.end]))
                .collect(),
        )
    }
}

/// Wrapped paragraphs. Lines are in logical order; paragraphs never share a
/// line.
#[derive(Debug, Clone)]
pub struct WrappedBidiPlan {
    source: String,
    info: BidiInfo,
    lines: Vec<WrappedLine>,
    font: Option<FontId>,
}

impl WrappedBidiPlan {
    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn info(&self) -> &BidiInfo {
        &self.info
    }

    pub fn lines(&self) -> &[WrappedLine] {
        &self.lines
    }

    /// The face selected for the whole input (`None` for empty text).
    pub fn font(&self) -> Option<FontId> {
        self.font
    }

    /// Index of the line holding `offset` (a line owns its end offset only for
    /// the last line of the text).
    pub fn line_at(&self, offset: usize) -> Option<usize> {
        self.lines
            .iter()
            .position(|l| l.bytes.contains(&offset))
            .or_else(|| (offset == self.source.len()).then(|| self.lines.len().checked_sub(1))?)
    }
}

/// Plan `source` as lines no wider than `max_width_px` (hanging spaces not
/// counted). Same repertoire, caps, whole-input face retry and refusal rules as
/// `plan_bidi_text`; a wrapped plan is never partial.
pub fn plan_wrapped_bidi_text(
    system: &CompositeTextSystem,
    source: &str,
    size_px: f32,
    candidates: &[FontId],
    direction: ParagraphDirection,
    max_width_px: f32,
) -> Result<WrappedBidiPlan, ShapeError> {
    wrap_bidi_text(
        system,
        source,
        size_px,
        candidates,
        direction,
        max_width_px,
        false,
    )
}

pub(super) fn wrap_bidi_label(
    system: &CompositeTextSystem,
    source: &str,
    size_px: f32,
    font: FontId,
    max_width_px: f32,
) -> Result<WrappedBidiPlan, ShapeError> {
    wrap_bidi_text(
        system,
        source,
        size_px,
        &[font],
        ParagraphDirection::Auto,
        max_width_px,
        true,
    )
}

fn wrap_bidi_text(
    system: &CompositeTextSystem,
    source: &str,
    size_px: f32,
    candidates: &[FontId],
    direction: ParagraphDirection,
    max_width_px: f32,
    allow_hebrew: bool,
) -> Result<WrappedBidiPlan, ShapeError> {
    if source.len() > MAX_SOURCE_BYTES || candidates.len() > MAX_CANDIDATES {
        return Err(ShapeError::Limit);
    }
    if !size_px.is_finite()
        || !(0.0..=4096.0).contains(&size_px)
        || size_px == 0.0
        || !max_width_px.is_finite()
        || max_width_px <= 0.0
    {
        return Err(ShapeError::Size);
    }
    validate_scripts(source, allow_hebrew)?;
    let base = match direction {
        ParagraphDirection::Auto => BaseDirection::Auto,
        ParagraphDirection::Ltr => BaseDirection::Ltr,
        ParagraphDirection::Rtl => BaseDirection::Rtl,
    };
    let info = BidiInfo::new(source, base);
    if source.is_empty() {
        return Ok(WrappedBidiPlan {
            source: String::new(),
            info,
            lines: Vec::new(),
            font: None,
        });
    }
    for &font in candidates {
        if let Some(lines) = wrap_with(system, source, size_px, font, &info, max_width_px) {
            return Ok(WrappedBidiPlan {
                source: source.to_owned(),
                info,
                lines,
                font: Some(font),
            });
        }
    }
    Err(ShapeError::NoUsableFace)
}

fn wrap_with(
    system: &CompositeTextSystem,
    source: &str,
    size: f32,
    font: FontId,
    info: &BidiInfo,
    max_width: f32,
) -> Option<Vec<WrappedLine>> {
    shape_face(system, " ", size, font, Direction::Ltr, Script::LATIN)?;
    let mut lines = Vec::new();
    let mut glyphs = 0;
    for (pi, para) in info.paragraphs().iter().enumerate() {
        let mut pos = para.range.start;
        while pos < para.range.end {
            let line = best_line(system, source, size, font, info, pi, pos, max_width)?;
            pos = line.bytes.end;
            glyphs += line
                .line
                .clusters()
                .iter()
                .map(|c| c.glyphs.len())
                .sum::<usize>();
            if glyphs > MAX_OUTPUT_GLYPHS {
                return None;
            }
            lines.push(line);
        }
    }
    Some(lines)
}

/// Break opportunities in `(pos, end]`: after each run of spaces, and the end.
fn space_breaks(source: &str, pos: usize, end: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut prev_space = false;
    for (i, c) in source[pos..end].char_indices() {
        let at = pos + i;
        if prev_space && c != ' ' {
            out.push(at);
        }
        prev_space = c == ' ';
    }
    if out.last() != Some(&end) {
        out.push(end);
    }
    out
}

/// Character boundaries in `(pos, end]` that do not split a mark from its base.
fn cluster_breaks(info: &BidiInfo, pos: usize, end: usize) -> Vec<usize> {
    let mut out: Vec<usize> = info.text()[pos..end]
        .char_indices()
        .skip(1)
        .map(|(i, _)| pos + i)
        .filter(|&at| info.classes()[at] != BidiClass::NSM)
        .collect();
    out.push(end);
    out
}

#[allow(clippy::too_many_arguments)]
fn best_line(
    system: &CompositeTextSystem,
    source: &str,
    size: f32,
    font: FontId,
    info: &BidiInfo,
    paragraph: usize,
    pos: usize,
    max_width: f32,
) -> Option<WrappedLine> {
    let end = info.paragraphs()[paragraph].range.end;
    let try_end = |e: usize| shape_line(system, source, size, font, info, paragraph, pos..e);
    for breaks in [
        space_breaks(source, pos, end),
        cluster_breaks(info, pos, end),
    ] {
        // Largest break whose measured width fits (binary search).
        let (mut lo, mut hi) = (0, breaks.len());
        let mut best: Option<WrappedLine> = None;
        while lo < hi {
            let mid = (lo + hi) / 2;
            let line = try_end(breaks[mid])?;
            if line.width_px <= max_width {
                best = Some(line);
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        if best.is_some() {
            return best;
        }
    }
    // Nothing fits (one cluster wider than the limit): progress by one cluster.
    try_end(cluster_breaks(info, pos, end)[0])
}

fn hanging(source: &str, bytes: &Range<usize>) -> bool {
    source[bytes.clone()].chars().all(|c| {
        matches!(
            bidi_class(c),
            BidiClass::WS
                | BidiClass::B
                | BidiClass::S
                | BidiClass::BN
                | BidiClass::LRE
                | BidiClass::RLE
                | BidiClass::LRO
                | BidiClass::RLO
                | BidiClass::PDF
                | BidiClass::LRI
                | BidiClass::RLI
                | BidiClass::FSI
                | BidiClass::PDI
        ) || c == '\u{200E}'
            || c == '\u{200F}'
            || c == '\u{061C}'
    })
}

fn shape_line(
    system: &CompositeTextSystem,
    source: &str,
    size: f32,
    font: FontId,
    info: &BidiInfo,
    paragraph: usize,
    bytes: Range<usize>,
) -> Option<WrappedLine> {
    // Paragraph context first (levels from the whole text), then L1 for this
    // line, then script itemization.
    let levels = info.line_levels(bytes.clone());
    let items = itemize(source, bytes.clone(), &levels);
    let mut global = Vec::new();
    let mut glyphs = 0;
    let (cluster_levels, runs) =
        shape_items(system, source, size, font, &items, &mut global, &mut glyphs)?;
    let order = reorder_visual(&cluster_levels);
    let start = bytes.start;
    let mut bounds: Vec<usize> = global.iter().map(|c| c.bytes.start).collect();
    bounds.push(bytes.end);
    let visible: Vec<bool> = global.iter().map(|c| !c.glyphs.is_empty()).collect();
    let caret = CaretLine::with_visibility(info, bytes.clone(), &bounds, &visible).ok()?;
    let mut local = global;
    for c in &mut local {
        c.bytes = c.bytes.start - start..c.bytes.end - start;
    }
    // Measure: total advance minus the hanging logical suffix.
    let advance = |c: &SourceCluster| c.glyphs.iter().map(|g| g.advance_px).sum::<f32>();
    let mut width: f32 = local.iter().map(advance).sum();
    for c in local.iter().rev() {
        if hanging(&source[bytes.clone()], &c.bytes) {
            width -= advance(c);
        } else {
            break;
        }
    }
    let line = ClusterLine::new(source[bytes.clone()].to_owned(), local, order).ok()?;
    Some(WrappedLine {
        paragraph,
        direction: if info.paragraphs()[paragraph].level % 2 == 1 {
            Direction::Rtl
        } else {
            Direction::Ltr
        },
        runs,
        levels: cluster_levels,
        line,
        caret,
        width_px: width.max(0.0),
        bytes,
    })
}
