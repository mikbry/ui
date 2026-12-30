//! Owned OpenType shaper for the supported Latin and Arabic contract.
//!
//! This is a CPU-only, dependency-free (no HarfRust) implementation of the
//! parts of OpenType Layout the pinned fixture fonts need: normalization
//! against the cmap, Arabic joining, GSUB types 1/2/4/5/6, GPOS types
//! 1/2/3/4/6/7/8, GDEF glyph classes and lookup flags, and mark attachment.
//! It shapes one independent, unwrapped directional span per call and returns
//! the same [`ClusterLine`] contract as the opt-in HarfRust adapter, so the
//! two can be compared exactly. No `TextSystem` path calls this span shaper: the
//! existing provider stays active until exact fixture evidence and normal-entry
//! RTL verification permit the cutover. The provider uses only the ligature
//! substitution, for Latin text.
//!
//! Anything outside the covered lookup kinds fails the whole candidate face
//! (never a partial result), so fallback cannot silently change shaping.

use std::collections::BTreeMap;

use super::{ClusterGlyph, ClusterLine, Direction, SourceCluster};
use crate::{CompositeTextSystem, FontId, TextSystem};

mod buffer;
mod context;
mod font;
mod gpos;
mod gsub;
mod joining;
mod normalize;
mod normalize_data;
mod otl;

#[cfg(test)]
mod coverage;

use buffer::{Buffer, Glyph};
use font::LayoutFont;
use otl::{CLASS_BASE, CLASS_MARK};

/// Hard operational caps, matching the HarfRust adapter's.
pub const MAX_SOURCE_BYTES: usize = 4096;
pub const MAX_CANDIDATES: usize = 8;
pub const MAX_FONT_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_OUTPUT_GLYPHS: usize = 16384;
/// Lookup-application budget for one candidate face.
const MAX_LOOKUP_OPS: usize = 1 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OwnedShapeError {
    #[error("source or candidate count exceeds the shaper's limits")]
    Limit,
    #[error("source is outside the supported repertoire or mark context")]
    UnsupportedSource,
    #[error("expected finite size in (0, 4096] pixels")]
    Size,
    #[error("no candidate can shape and outline the entire span within the contract")]
    NoUsableFace,
}

/// Why one candidate face could not shape the span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fail {
    Unsupported,
    Malformed,
    Budget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    Latin,
    Arabic,
}

impl Script {
    fn tag(self) -> [u8; 4] {
        match self {
            Script::Latin => *b"latn",
            Script::Arabic => *b"arab",
        }
    }
}

// Per-glyph feature mask bits.
const M_GLOBAL: u32 = 1;
const M_ISOL: u32 = 1 << 1;
const M_FINA: u32 = 1 << 2;
const M_MEDI: u32 = 1 << 3;
const M_INIT: u32 = 1 << 4;
const M_RTLM: u32 = 1 << 5;

type Stage = Vec<([u8; 4], u32)>;

fn globals(tags: &[&[u8; 4]]) -> Stage {
    tags.iter().map(|t| (**t, M_GLOBAL)).collect()
}

/// Ordered GSUB feature stages (each stage's lookups run in index order).
fn stages(script: Script, rtl: bool) -> Vec<Stage> {
    let mut out = vec![globals(&[b"rvrn"])];
    let dir: &[&[u8; 4]] = if rtl { &[b"rtla"] } else { &[b"ltra", b"ltrm"] };
    let mut first = globals(dir);
    if rtl {
        first.push((*b"rtlm", M_RTLM));
    }
    match script {
        Script::Latin => {
            first.extend(globals(&[
                b"ccmp", b"locl", b"rlig", b"abvm", b"blwm", b"mark", b"mkmk", b"calt", b"clig",
                b"curs", b"dist", b"kern", b"liga", b"rclt",
            ]));
            out.push(first);
        }
        Script::Arabic => {
            out.push(first);
            out.push(globals(&[b"ccmp", b"locl"]));
            for (tag, bit) in [
                (b"isol", M_ISOL),
                (b"fina", M_FINA),
                (b"fin2", 0),
                (b"fin3", 0),
                (b"medi", M_MEDI),
                (b"med2", 0),
                (b"init", M_INIT),
            ] {
                out.push(vec![(*tag, bit)]);
            }
            out.push(globals(&[b"rlig"]));
            out.push(globals(&[b"calt"]));
            out.push(globals(&[
                b"liga", b"clig", b"mset", b"abvm", b"blwm", b"mark", b"mkmk", b"curs", b"dist",
                b"kern", b"rclt",
            ]));
        }
    }
    out
}

/// Shape one independent directional span with the owned shaper.
///
/// Candidates are tried in order for the WHOLE span; a failed candidate is
/// discarded entirely. Exhaustion returns [`OwnedShapeError::NoUsableFace`].
pub fn shape_span(
    system: &CompositeTextSystem,
    source: &str,
    size_px: f32,
    candidates: &[FontId],
    direction: Direction,
    script: Script,
) -> Result<ClusterLine, OwnedShapeError> {
    if source.len() > MAX_SOURCE_BYTES || candidates.len() > MAX_CANDIDATES {
        return Err(OwnedShapeError::Limit);
    }
    if !size_px.is_finite() || !(0.0..=4096.0).contains(&size_px) || size_px == 0.0 {
        return Err(OwnedShapeError::Size);
    }
    validate(source, script)?;
    if source.is_empty() {
        return Ok(ClusterLine::new(String::new(), vec![], vec![]).expect("empty contract"));
    }
    for &font_id in candidates {
        if let Some(line) = try_face(system, source, size_px, font_id, direction, script) {
            return Ok(line);
        }
    }
    Err(OwnedShapeError::NoUsableFace)
}

fn validate(source: &str, script: Script) -> Result<(), OwnedShapeError> {
    let mut base = false;
    for ch in source.chars() {
        let ok = match script {
            Script::Latin => {
                if ('\u{300}'..='\u{36f}').contains(&ch) && ch != '\u{34f}' {
                    if !base {
                        return Err(OwnedShapeError::UnsupportedSource);
                    }
                    continue;
                }
                if (' '..='~').contains(&ch)
                    || (('\u{a0}'..='\u{24f}').contains(&ch) && ch != '\u{ad}')
                {
                    base = ch.is_alphabetic();
                    continue;
                }
                false
            }
            Script::Arabic => {
                if matches!(ch, '\u{064b}'..='\u{065f}' | '\u{0670}') {
                    if !base {
                        return Err(OwnedShapeError::UnsupportedSource);
                    }
                    continue;
                }
                if matches!(ch, '\u{0621}'..='\u{063a}' | '\u{0640}'..='\u{064a}') {
                    base = true;
                    continue;
                }
                base = false;
                matches!(
                    ch,
                    '\u{060c}' | '\u{061b}' | '\u{061f}' | '\u{0660}'
                        ..='\u{0669}' | '\u{a0}' | '\u{ab}' | '\u{bb}'
                ) || (' '..='~').contains(&ch) && !ch.is_ascii_alphabetic()
            }
        };
        if !ok {
            return Err(OwnedShapeError::UnsupportedSource);
        }
    }
    Ok(())
}

fn try_face(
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
    let font = LayoutFont::parse(data, index)?;
    // Variations need a shared outline/shaping location contract first.
    if font.variable {
        return None;
    }
    let rtl = direction == Direction::Rtl;
    let glyph = |c: char| face.glyph_index(c).unwrap_or(0);

    // Mirror paired punctuation by code point when the font maps the partner;
    // otherwise the glyph is tagged for the `rtlm` feature.
    let mirrored: String = source
        .chars()
        .map(|c| match normalize::mirror(c) {
            Some(m) if rtl && glyph(m) != 0 => m,
            _ => c,
        })
        .collect();
    let mut chars = normalize::normalize(&mirrored, script == Script::Arabic, &glyph);
    if chars.is_empty() || chars.len() > MAX_OUTPUT_GLYPHS {
        return None;
    }
    // A span whose direction differs from its script's native direction is
    // shaped in the native direction over reversed graphemes (marks stay
    // behind their base), exactly as the output order is then used as is.
    let native_rtl = script == Script::Arabic;
    if rtl != native_rtl {
        chars = reverse_graphemes(chars);
    }

    let types: Vec<_> = chars.iter().map(|n| normalize::joining(n.cp)).collect();
    let actions = if script == Script::Arabic {
        joining::actions(&types)
    } else {
        vec![joining::Action::None; chars.len()]
    };
    let mut buf: Buffer = Vec::with_capacity(chars.len());
    for (n, action) in chars.iter().zip(&actions) {
        let mut mask = M_GLOBAL
            | match action {
                joining::Action::Isol => M_ISOL,
                joining::Action::Fina => M_FINA,
                joining::Action::Medi => M_MEDI,
                joining::Action::Init => M_INIT,
                joining::Action::None => 0,
            };
        let original = source.get(n.cluster as usize..)?.chars().next()?;
        if rtl && normalize::mirror(original).is_some() && glyph(normalize::mirror(original)?) == 0
        {
            mask |= M_RTLM;
        }
        let class = if font.gdef.has_glyph_classes() {
            font.gdef.glyph_class(n.gid)
        } else if normalize::is_mark(n.cp) {
            CLASS_MARK
        } else {
            CLASS_BASE
        };
        buf.push(Glyph {
            gid: n.gid,
            cluster: n.cluster,
            mask,
            class,
            lig_id: 0,
            lig_comp: 0,
            adv: i32::from(face.advance_width(n.gid)),
            x_off: 0,
            y_off: 0,
            attach_type: buffer::ATTACH_NONE,
            attach_chain: 0,
        });
    }

    let plan = stages(script, rtl);
    let tag = script.tag();
    if let Some(table) = font.gsub {
        let engine = gsub::Gsub::new(table, &font.gdef, MAX_LOOKUP_OPS);
        if let Some(features) = table.feature_indices(&[tag]) {
            for stage in &plan {
                for (lookup, mask) in lookups_for(&table, &features, stage) {
                    engine.apply(lookup, mask, &mut buf).ok()?;
                    if buf.len() > MAX_OUTPUT_GLYPHS {
                        return None;
                    }
                }
            }
        }
    }
    // Advances come from the final glyphs, after substitution.
    for g in &mut buf {
        g.adv = i32::from(face.advance_width(g.gid));
    }
    if let Some(table) = font.gpos {
        let engine = gpos::Gpos::new(table, &font.gdef, MAX_LOOKUP_OPS, native_rtl);
        let features = table.feature_indices(&[tag]);
        // Without a GPOS `kern` feature a legacy `kern` table would apply
        // through a fallback path the owned shaper does not implement.
        let has_kern_feature = features
            .as_ref()
            .is_some_and(|fs| fs.iter().any(|&fi| table.feature_tag(fi) == Some(*b"kern")));
        if font.has_kern_table && !has_kern_feature && legacy_kerning_applies(face, &buf) {
            return None;
        }
        if let Some(features) = features {
            let mut all: Stage = Vec::new();
            for stage in &plan {
                all.extend(stage.iter().copied());
            }
            for (lookup, mask) in lookups_for(&table, &features, &all) {
                engine.apply(lookup, mask, &mut buf).ok()?;
            }
        }
        // Marks carry no advance of their own (zeroed after positioning),
        // then attachments fold into final offsets.
        for g in &mut buf {
            if g.class == CLASS_MARK {
                g.adv = 0;
            }
        }
        engine.propagate(&mut buf);
    } else {
        // No GPOS: legacy kerning and fallback mark positioning would apply.
        if (font.has_kern_table && legacy_kerning_applies(face, &buf))
            || buf.iter().any(|g| g.class == CLASS_MARK)
        {
            return None;
        }
    }
    // Output order: right-to-left shaping runs logically, paints reversed.
    if native_rtl {
        buf.reverse();
    }
    build_line(system, face, source, size_px, font_id, direction, buf)
}

/// The ligatures a browser forms by default in one Latin span of `face`, from
/// its `rlig`, `liga` and `clig` lookups: `(first index, glyphs taken,
/// replacement)`. A face without them, or with a table outside the covered
/// kinds, has none.
pub(crate) fn latin_ligatures(face: &crate::SfntFace, gids: &[u16]) -> Vec<(usize, usize, u16)> {
    let ligatures = || {
        let (data, index) = face.shaping_source();
        let font = LayoutFont::parse(data, index)?;
        let table = font.gsub?;
        let features = table.feature_indices(&[Script::Latin.tag()])?;
        let lookups = lookups_for(&table, &features, &globals(&[b"rlig", b"liga", b"clig"]));
        let mut buf: Buffer = gids
            .iter()
            .enumerate()
            .map(|(i, &gid)| Glyph {
                gid,
                cluster: i as u32,
                mask: M_GLOBAL,
                class: if font.gdef.has_glyph_classes() {
                    font.gdef.glyph_class(gid)
                } else {
                    CLASS_BASE
                },
                lig_id: 0,
                lig_comp: 0,
                adv: 0,
                x_off: 0,
                y_off: 0,
                attach_type: buffer::ATTACH_NONE,
                attach_chain: 0,
            })
            .collect();
        let engine = gsub::Gsub::new(table, &font.gdef, MAX_LOOKUP_OPS);
        for (lookup, mask) in lookups {
            engine.apply(lookup, mask, &mut buf).ok()?;
        }
        let mut out = Vec::new();
        for (at, glyph) in buf.iter().enumerate() {
            let start = glyph.cluster as usize;
            let end = buf.get(at + 1).map_or(gids.len(), |g| g.cluster as usize);
            let shared = at > 0 && buf[at - 1].cluster == glyph.cluster;
            if !shared && end >= start + 2 && glyph.gid < face.num_glyphs() {
                out.push((start, end - start, glyph.gid));
            }
        }
        Some(out)
    };
    ligatures().unwrap_or_default()
}

/// Lookup index -> union of mask bits, over features of `stage` the font lists.
fn lookups_for(table: &otl::LayoutTable, features: &[u16], stage: &Stage) -> BTreeMap<u16, u32> {
    let mut out = BTreeMap::new();
    for &fi in features {
        let Some(tag) = table.feature_tag(fi) else {
            continue;
        };
        for (want, bits) in stage {
            if *want == tag && *bits != 0 {
                for l in table.feature_lookups(fi).unwrap_or_default() {
                    *out.entry(l).or_insert(0) |= bits;
                }
            }
        }
    }
    out
}

/// Same acceptance rules and cluster grouping as the HarfRust adapter.
fn build_line(
    system: &CompositeTextSystem,
    face: &crate::SfntFace,
    source: &str,
    size_px: f32,
    font_id: FontId,
    direction: Direction,
    buf: Buffer,
) -> Option<ClusterLine> {
    if buf.is_empty() || buf.len() > MAX_OUTPUT_GLYPHS {
        return None;
    }
    let scale = size_px / f32::from(face.units_per_em());
    let mut clusters: Vec<SourceCluster> = Vec::new();
    for g in &buf {
        let start = usize::try_from(g.cluster).ok()?;
        if start >= source.len() || !source.is_char_boundary(start) {
            return None;
        }
        if g.gid == 0 || g.gid >= face.num_glyphs() {
            return None;
        }
        face.glyph_outline(g.gid).ok()?;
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
            glyph_id: u32::from(g.gid),
            advance_px: g.adv as f32 * scale,
            offset_x_px: g.x_off as f32 * scale,
            offset_y_px: -(g.y_off as f32) * scale,
        });
    }
    if direction == Direction::Rtl {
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

/// Reverse the order of grapheme clusters, keeping each cluster's scalars in
/// their original order.
fn reverse_graphemes(chars: Vec<normalize::NChar>) -> Vec<normalize::NChar> {
    let mut groups: Vec<Vec<normalize::NChar>> = Vec::new();
    for c in chars {
        match groups.last_mut() {
            Some(g) if g[0].cluster == c.cluster => g.push(c),
            _ => groups.push(vec![c]),
        }
    }
    groups.into_iter().rev().flatten().collect()
}

/// Whether the face's legacy `kern` table would adjust any adjacent pair.
/// HarfRust applies that table (with its own offset rules) when GPOS has no
/// `kern` feature; the owned shaper refuses such a face instead of guessing.
/// Only the horizontal format-0 pairs the SFNT reader exposes are detected.
fn legacy_kerning_applies(face: &crate::SfntFace, buf: &Buffer) -> bool {
    buf.windows(2)
        .any(|w| face.kerning(w[0].gid, w[1].gid) != 0)
}
