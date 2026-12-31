//! Bounded CPU-only Latin/Arabic paragraph planning. See
//! `docs/reports/302-bidi-shaped-line-planner.md` for repertoire and refusals.
//! Each paragraph is one unwrapped line. The opt-in `layout_bidi_line` bridge
//! consumes one paragraph; no default provider uses this API. UAX #9 levels/order come from the owned
//! [`crate::bidi`] resolver, shaping/L3/L4 from HarfRust. Source is never reordered, normalized or stripped before shaping.

use std::ops::Range;

use crate::bidi::{reorder_visual, BaseDirection, BidiInfo};
use harfrust::Script;

use super::{
    shape_face, shapeable, ShapeError, MAX_CANDIDATES, MAX_OUTPUT_GLYPHS, MAX_SOURCE_BYTES,
};
use crate::shaping::{ClusterLine, Direction, PlacedCluster, SourceCluster};
use crate::{CompositeTextSystem, FontId, TextSystem};

/// Conservative whole-input budget, below UAX #9's 63-opening-bracket stack.
/// Also keeps inputs inside bounded planner budgets.
pub const MAX_OPEN_BRACKETS: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParagraphDirection {
    /// UAX #9 P2/P3, independently for each paragraph (LTR when no strong text).
    Auto,
    Ltr,
    Rtl,
}

impl From<BaseDirection> for ParagraphDirection {
    fn from(base: BaseDirection) -> Self {
        match base {
            BaseDirection::Auto => Self::Auto,
            BaseDirection::Ltr => Self::Ltr,
            BaseDirection::Rtl => Self::Rtl,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanScript {
    Latin,
    Arabic,
    Hebrew,
    /// Directional formatting/marks and paragraph separators; no ink/advance.
    Invisible,
}

/// A logical, independent shaping segment. Ranges refer to the original input
/// and global logical cluster array. This is not a safe wrapping/editing cut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedRun {
    pub bytes: Range<usize>,
    pub clusters: Range<usize>,
    /// Resolved embedding level after UAX #9 L1, not just its parity.
    pub level: u8,
    pub script: PlanScript,
}

#[derive(Debug, Clone)]
pub struct PlannedParagraph {
    /// Includes the paragraph separator, if present, with its empty cluster.
    pub bytes: Range<usize>,
    pub direction: Direction,
    pub runs: Vec<PlannedRun>,
    /// Visual-to-logical permutation into `BidiPlan::clusters`, including
    /// invisible clusters. Paragraphs themselves stay in logical order.
    pub visual_order: Vec<usize>,
}

/// Immutable font-derived geometry and original UTF-8 source. All nonempty
/// results of the public planner use one successfully validated candidate face
/// for the WHOLE input; only the crate's label path mixes faces.
#[derive(Debug, Clone)]
pub struct BidiPlan {
    line: ClusterLine,
    paragraphs: Vec<PlannedParagraph>,
}

impl BidiPlan {
    pub fn source(&self) -> &str {
        self.line.source()
    }

    pub fn clusters(&self) -> &[SourceCluster] {
        self.line.clusters()
    }

    pub fn paragraphs(&self) -> &[PlannedParagraph] {
        &self.paragraphs
    }

    /// Physical left-to-right placement, starting at x=0 for each paragraph.
    /// Glyph offsets apply once; logical indices/ranges remain global.
    pub fn place_paragraph(&self, index: usize) -> Option<Vec<PlacedCluster>> {
        Some(
            self.line
                .place_indices(&self.paragraphs.get(index)?.visual_order),
        )
    }
}

/// Which face shapes each byte of the source.
pub(super) enum Faces {
    /// The public planners: one face for the whole input.
    One(FontId),
    /// Labels: a face for each character.
    PerByte(Vec<FontId>),
}

impl Faces {
    /// `bytes` cut where the face changes.
    fn stretches(&self, bytes: Range<usize>) -> Vec<(Range<usize>, FontId)> {
        match self {
            Faces::One(font) => vec![(bytes, *font)],
            Faces::PerByte(faces) => {
                let mut start = bytes.start;
                faces[bytes]
                    .chunk_by(|a, b| a == b)
                    .map(|chunk| {
                        let range = start..start + chunk.len();
                        start = range.end;
                        (range, chunk[0])
                    })
                    .collect()
            }
        }
    }
}

pub(super) struct Item {
    bytes: Range<usize>,
    level: u8,
    script: PlanScript,
}

/// Plan each complete paragraph as one horizontal, unwrapped line. Supports
/// only the documented Latin/Arabic repertoire, default features, `und`, static
/// faces and no synthesis. No width, variation, clipping or renderer seam.
/// Caps and unsupported source refuse the entire input before trying fonts.
/// A missing shaped glyph or failed outline discards the candidate's complete
/// plan; no scalar repair, partial plan or bitmap success is returned.
pub fn plan_bidi_text(
    system: &CompositeTextSystem,
    source: &str,
    size_px: f32,
    candidates: &[FontId],
    direction: ParagraphDirection,
) -> Result<BidiPlan, ShapeError> {
    plan_bidi_text_inner(system, source, size_px, candidates, direction, false, None)
}

/// The label form: a wider repertoire, and `candidates` (primary first) are
/// chosen character by character. `levels`: of each byte, if `source` is a part
/// of a longer text of one paragraph.
pub(super) fn plan_bidi_label(
    system: &CompositeTextSystem,
    source: &str,
    size_px: f32,
    candidates: &[FontId],
    direction: ParagraphDirection,
    levels: Option<&[u8]>,
) -> Result<BidiPlan, ShapeError> {
    plan_bidi_text_inner(system, source, size_px, candidates, direction, true, levels)
}

fn plan_bidi_text_inner(
    system: &CompositeTextSystem,
    source: &str,
    size_px: f32,
    candidates: &[FontId],
    direction: ParagraphDirection,
    label: bool,
    given: Option<&[u8]>,
) -> Result<BidiPlan, ShapeError> {
    if source.len() > MAX_SOURCE_BYTES || candidates.len() > MAX_CANDIDATES {
        return Err(ShapeError::Limit);
    }
    if !size_px.is_finite() || !(0.0..=4096.0).contains(&size_px) || size_px == 0.0 {
        return Err(ShapeError::Size);
    }
    validate_scripts(source, label)?;
    let base = match direction {
        ParagraphDirection::Auto => BaseDirection::Auto,
        ParagraphDirection::Ltr => BaseDirection::Ltr,
        ParagraphDirection::Rtl => BaseDirection::Rtl,
    };
    let bidi = BidiInfo::new(source, base);
    // Resolve UBA once, independently of font fallback. Never reverse UTF-8
    // bytes or feed display-order text back into the shaper.
    let items: Vec<Vec<Item>> = bidi
        .paragraphs()
        .iter()
        .map(|p| {
            let levels = given.map_or_else(
                || bidi.line_levels(p.range.clone()),
                |levels| levels[p.range.clone()].to_vec(),
            );
            itemize(source, p.range.clone(), &levels)
        })
        .collect();
    if source.is_empty() {
        return Ok(BidiPlan {
            line: ClusterLine::new(String::new(), vec![], vec![]).expect("empty contract"),
            paragraphs: vec![],
        });
    }
    if label {
        return label_faces(system, source, size_px, candidates)
            .and_then(|faces| try_plan(system, source, size_px, &faces, &bidi, &items))
            .ok_or(ShapeError::NoUsableFace);
    }
    for &font_id in candidates {
        // Validate static face identity/budgets even for all-control input. A
        // usable space is part of this planner's face contract; it is not painted.
        if shape_face(system, " ", size_px, font_id, Direction::Ltr, Script::LATIN).is_none() {
            continue;
        }
        let faces = Faces::One(font_id);
        if let Some(plan) = try_plan(system, source, size_px, &faces, &bidi, &items) {
            return Ok(plan);
        }
    }
    Err(ShapeError::NoUsableFace)
}

/// Give each character the first candidate that has it, as a browser does with
/// a font list: a base and its marks stay together, and so do joined Arabic
/// letters as far as one face has them. `None` if no face has a character.
pub(super) fn label_faces(
    system: &CompositeTextSystem,
    source: &str,
    size_px: f32,
    candidates: &[FontId],
) -> Option<Faces> {
    let primary = *candidates.first()?;
    let usable: Vec<FontId> = candidates
        .iter()
        .copied()
        .filter(|&id| shapeable(system, id))
        .collect();
    // Bit `i` is set if `usable[i]` has the unit; MAX_CANDIDATES fits a u8.
    let coverage = |unit: &str| -> u8 {
        let mask = |has: &dyn Fn(FontId) -> bool| {
            usable
                .iter()
                .enumerate()
                .filter(|(_, &id)| has(id))
                .fold(0_u8, |mask, (i, _)| mask | 1 << i)
        };
        let mapped = mask(&|id| {
            system
                .sfnt_face(id)
                .is_some_and(|face| unit.chars().all(|ch| face.glyph_index(ch).is_some()))
        });
        if mapped != 0 {
            return mapped;
        }
        // The shaper may still compose or substitute what no face maps.
        mask(&|id| shape_face(system, unit, size_px, id, Direction::Ltr, Script::COMMON).is_some())
    };
    let mut faces = vec![primary; source.len()];
    // The joined stretch so far and the faces that have all of it.
    let (mut joined, mut common) = (0..0, 0_u8);
    let mut joins_next = false;
    let mut chars = source.char_indices().peekable();
    let mut assign = |bytes: Range<usize>, mask: u8| {
        if !bytes.is_empty() {
            faces[bytes].fill(usable[mask.trailing_zeros() as usize]);
        }
    };
    while let Some((start, ch)) = chars.next() {
        let mut end = start + ch.len_utf8();
        while let Some((at, mark)) = chars.next_if(|&(_, c)| arabic_mark(c) || latin_mark(c)) {
            end = at + mark.len_utf8();
        }
        if invisible(ch) {
            assign(std::mem::replace(&mut joined, end..end), common);
            joins_next = false;
            continue;
        }
        let mask = coverage(&source[start..end]);
        if mask == 0 {
            return None;
        }
        if joins_next && joins_previous(ch) && common & mask != 0 {
            joined.end = end;
            common &= mask;
        } else {
            assign(std::mem::replace(&mut joined, start..end), common);
            common = mask;
        }
        joins_next = joins_following(ch);
    }
    assign(joined, common);
    Some(Faces::PerByte(faces))
}

fn try_plan(
    system: &CompositeTextSystem,
    source: &str,
    size: f32,
    faces: &Faces,
    bidi: &BidiInfo,
    items: &[Vec<Item>],
) -> Option<BidiPlan> {
    let mut clusters = Vec::new();
    let mut paragraphs = Vec::new();
    let mut all_order = Vec::new();
    let mut glyph_count = 0;
    for (p, items) in bidi.paragraphs().iter().zip(items) {
        let start = clusters.len();
        let (levels, runs) = shape_items(
            system,
            source,
            size,
            faces,
            items,
            &mut clusters,
            &mut glyph_count,
        )?;
        // L2 operates on indivisible shaped clusters, after L1 reset and
        // script itemization. L3 mark order/attachment stays inside HarfRust's
        // monotone grapheme groups; RTL glyphs already carry L4 mirroring.
        let visual_order: Vec<_> = reorder_visual(&levels)
            .into_iter()
            .map(|i| start + i)
            .collect();
        all_order.extend_from_slice(&visual_order);
        paragraphs.push(PlannedParagraph {
            bytes: p.range.clone(),
            direction: if p.level % 2 == 1 {
                Direction::Rtl
            } else {
                Direction::Ltr
            },
            runs,
            visual_order,
        });
    }
    Some(BidiPlan {
        line: ClusterLine::new(source.to_owned(), clusters, all_order).ok()?,
        paragraphs,
    })
}

/// Shape itemized runs of one paragraph or line into `clusters` (global byte
/// ranges). Returns each new cluster's level and the planned runs, whose
/// `clusters` ranges index `clusters` as passed in.
pub(super) fn shape_items(
    system: &CompositeTextSystem,
    source: &str,
    size: f32,
    faces: &Faces,
    items: &[Item],
    clusters: &mut Vec<SourceCluster>,
    glyph_count: &mut usize,
) -> Option<(Vec<u8>, Vec<PlannedRun>)> {
    let mut levels: Vec<u8> = Vec::new();
    let mut runs = Vec::new();
    for item in items {
        for (bytes, font) in faces.stretches(item.bytes.clone()) {
            let cluster_start = clusters.len();
            let direction = if item.level % 2 == 1 {
                Direction::Rtl
            } else {
                Direction::Ltr
            };
            if item.script == PlanScript::Invisible {
                clusters.push(SourceCluster {
                    bytes: bytes.clone(),
                    direction,
                    font_id: font,
                    render_class: system.render_class(font)?,
                    glyphs: vec![],
                });
            } else {
                let shaped = shape_face(
                    system,
                    &source[bytes.clone()],
                    size,
                    font,
                    direction,
                    match item.script {
                        PlanScript::Arabic => Script::ARABIC,
                        PlanScript::Hebrew => Script::HEBREW,
                        _ => Script::LATIN,
                    },
                )?;
                for mut cluster in shaped.clusters {
                    cluster.bytes.start += bytes.start;
                    cluster.bytes.end += bytes.start;
                    *glyph_count += cluster.glyphs.len();
                    if *glyph_count > MAX_OUTPUT_GLYPHS {
                        return None;
                    }
                    clusters.push(cluster);
                }
            }
            levels.extend(std::iter::repeat_n(
                item.level,
                clusters.len() - cluster_start,
            ));
            runs.push(PlannedRun {
                bytes,
                clusters: cluster_start..clusters.len(),
                level: item.level,
                script: item.script,
            });
        }
    }
    Some((levels, runs))
}

/// `levels` is indexed relative to `bytes.start`.
pub(super) fn itemize(source: &str, bytes: Range<usize>, levels: &[u8]) -> Vec<Item> {
    let units: Vec<_> = source[bytes.clone()]
        .char_indices()
        .map(|(i, ch)| (bytes.start + i, ch, script(ch)))
        .collect();
    let mut items: Vec<Item> = Vec::new();
    let mut start = 0;
    while start < units.len() {
        let level = levels[units[start].0 - bytes.start];
        let mut end = start + 1;
        if units[start].2 != Some(PlanScript::Invisible) {
            while end < units.len()
                && levels[units[end].0 - bytes.start] == level
                && units[end].2 != Some(PlanScript::Invisible)
            {
                end += 1;
            }
        }
        // Common punctuation/numbers/spaces inherit the preceding script in
        // this level span; leading common uses its first explicit script, or
        // Latin when none exists. Never inherit across a control/level change.
        let mut active = units[start..end]
            .iter()
            .find_map(|u| u.2)
            .unwrap_or(PlanScript::Latin);
        for &(byte, ch, explicit) in &units[start..end] {
            active = explicit.unwrap_or(active);
            if let Some(last) = items.last_mut().filter(|last| {
                active != PlanScript::Invisible
                    && last.script == active
                    && last.level == level
                    && last.bytes.end == byte
            }) {
                last.bytes.end += ch.len_utf8();
            } else {
                items.push(Item {
                    bytes: byte..byte + ch.len_utf8(),
                    level,
                    script: active,
                });
            }
        }
        start = end;
    }
    items
}

pub(super) fn invisible(ch: char) -> bool {
    matches!(ch, '\n' | '\r' | '\u{2029}' | '\u{061c}' | '\u{200e}' | '\u{200f}'
        | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn arabic_mark(ch: char) -> bool {
    matches!(ch, '\u{064b}'..='\u{065f}' | '\u{0670}')
}

fn arabic_letter(ch: char) -> bool {
    matches!(ch, '\u{0621}'..='\u{063a}' | '\u{0640}'..='\u{064a}')
}

fn latin_mark(ch: char) -> bool {
    ('\u{0300}'..='\u{036f}').contains(&ch) && ch != '\u{034f}'
}

/// Unicode joining type D, within the Arabic letters accepted here.
fn joins_following(ch: char) -> bool {
    arabic_letter(ch)
        && !matches!(ch, '\u{0621}'..='\u{0625}' | '\u{0627}' | '\u{0629}'
            | '\u{062f}'..='\u{0632}' | '\u{0648}')
}

/// Joining type D or R.
fn joins_previous(ch: char) -> bool {
    arabic_letter(ch) && ch != '\u{0621}'
}

fn hebrew_letter(ch: char) -> bool {
    matches!(ch, '\u{05d0}'..='\u{05ea}')
}

fn script(ch: char) -> Option<PlanScript> {
    if invisible(ch) {
        Some(PlanScript::Invisible)
    } else if arabic_letter(ch)
        || arabic_mark(ch)
        || matches!(ch, '\u{0660}'..='\u{0669}' | '\u{066b}' | '\u{066c}' | '\u{06f0}'..='\u{06f9}')
    {
        Some(PlanScript::Arabic)
    } else if hebrew_letter(ch) || matches!(ch, '\u{05f3}' | '\u{05f4}') {
        Some(PlanScript::Hebrew)
    } else if ch.is_alphabetic() || ('\u{0300}'..='\u{036f}').contains(&ch) {
        Some(PlanScript::Latin)
    } else {
        None
    }
}

pub(super) fn validate_scripts(source: &str, label: bool) -> Result<(), ShapeError> {
    let mut base = None;
    let mut opens = 0;
    let mut arabic_before_control = false;
    let mut control_after_arabic = false;
    for ch in source.chars() {
        if matches!(ch, '(' | '[' | '{') {
            opens += 1;
            if opens > MAX_OPEN_BRACKETS {
                return Err(ShapeError::Limit);
            }
        }
        // These are independent shaping buffers with BOT/EOT. Transparent
        // formatting controls can otherwise require Arabic joining context
        // across buffers, which this bounded planner does not yet supply.
        if invisible(ch) {
            if matches!(ch, '\r' | '\n' | '\u{2029}') {
                arabic_before_control = false;
                control_after_arabic = false;
            } else if arabic_before_control {
                control_after_arabic = true;
            }
        } else if arabic_letter(ch) {
            if control_after_arabic {
                return Err(ShapeError::UnsupportedSource);
            }
            arabic_before_control = true;
        } else if !arabic_mark(ch) {
            arabic_before_control = false;
            control_after_arabic = false;
        }
        if invisible(ch) {
            base = None;
        } else if ('\u{0300}'..='\u{036f}').contains(&ch) && ch != '\u{034f}' {
            if base != Some(PlanScript::Latin) {
                return Err(ShapeError::UnsupportedSource);
            }
        } else if arabic_mark(ch) {
            if base != Some(PlanScript::Arabic) {
                return Err(ShapeError::UnsupportedSource);
            }
        } else if arabic_letter(ch) {
            base = Some(PlanScript::Arabic);
        } else if label && hebrew_letter(ch) {
            base = Some(PlanScript::Hebrew);
        } else if (' '..='~').contains(&ch)
            || (('\u{a0}'..='\u{24f}').contains(&ch) && ch != '\u{ad}')
        {
            base = ch.is_alphabetic().then_some(PlanScript::Latin);
        } else if matches!(
            ch,
            '\u{060c}' | '\u{061b}' | '\u{061f}' | '\u{0660}'..='\u{0669}'
        ) || (label && label_only(ch))
        {
            base = None;
        } else {
            return Err(ShapeError::UnsupportedSource);
        }
    }
    Ok(())
}

/// What labels take beyond the public planners' repertoire: Hebrew geresh and
/// gershayim, Arabic decimal and thousands separators, Persian digits, and the
/// dashes, quotes, bullet and ellipsis that interface text uses.
fn label_only(ch: char) -> bool {
    matches!(ch, '\u{05f3}' | '\u{05f4}' | '\u{066b}' | '\u{066c}' | '\u{06f0}'..='\u{06f9}'
        | '\u{2010}'..='\u{2015}' | '\u{2018}'..='\u{201f}' | '\u{2022}' | '\u{2026}')
}
