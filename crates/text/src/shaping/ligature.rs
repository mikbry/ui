//! Experimental GSUB type 4 / format 1 operation, before positioning.
//!
//! The caller selects one lookup for one resolved face and LTR span. This
//! module does not select scripts, languages, features, variations, or fonts.
//! Only zero lookup flags and Coverage formats 1/2 are supported; no GDEF
//! filtering, contextual lookups, or mark skipping. One type 7 extension
//! wrapper around type 4 is supported, as used by the checked-in Lato fonts.

use super::{ClusterGlyph, ClusterLine, ContractError, Direction, SourceCluster};
use crate::{FontId, SfntFace, TextRenderClass};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LigatureError {
    #[error("malformed ligature lookup or glyph outside resolved face")]
    Malformed,
    #[error("expected type 4 (or type 7 wrapping type 4), format 1, zero flags and Coverage 1/2")]
    UnsupportedLookup,
    #[error("expected an unpositioned, single-face LTR span in logical order")]
    UnsupportedInput,
    #[error("invalid size or resulting geometry")]
    Metrics,
}

#[derive(Debug, Clone)]
struct Rule {
    components: Vec<u16>,
    replacement: u16,
}

/// One selected lookup, bound to its resolved face identity and metrics.
/// Subtables and ligatures retain font order (first match wins, not longest).
#[derive(Debug, Clone)]
pub struct LigatureLookup {
    rules: Vec<Rule>,
    face: SfntFace,
    font_id: FontId,
    render_class: TextRenderClass,
}

impl LigatureLookup {
    /// Decode bytes beginning at a GSUB Lookup table, not a GSUB header.
    /// Offsets are relative to their owning structure. Decoding work is
    /// bounded by the supplied byte length, including aliased offset arrays.
    /// The caller must bind the bytes and identity to the same resolved face.
    pub fn parse(
        data: &[u8],
        face: &SfntFace,
        font_id: FontId,
        render_class: TextRenderClass,
    ) -> Result<Self, LigatureError> {
        let kind = word(data, 0)?;
        if !matches!(kind, 4 | 7) || word(data, 2)? != 0 {
            return Err(LigatureError::UnsupportedLookup);
        }
        let offsets = words(data, 4)?;
        let mut budget = data.len();
        let mut rules = Vec::new();
        for offset in offsets {
            let mut sub = child(data, offset, 6 + 2 * usize::from(word(data, 4)?))?;
            if kind == 7 {
                if word(sub, 0)? != 1 || word(sub, 2)? != 4 {
                    return Err(LigatureError::UnsupportedLookup);
                }
                let offset = (u32::from(word(sub, 4)?) << 16) | u32::from(word(sub, 6)?);
                let offset = usize::try_from(offset).map_err(|_| LigatureError::Malformed)?;
                if offset < 8 {
                    return Err(LigatureError::Malformed);
                }
                sub = sub.get(offset..).ok_or(LigatureError::Malformed)?;
            }
            if word(sub, 0)? != 1 {
                return Err(LigatureError::UnsupportedLookup);
            }
            let sets = words(sub, 4)?;
            spend(&mut budget, sets.len())?;
            let coverage = child(sub, word(sub, 2)?, 6 + 2 * sets.len())?;
            let firsts = coverage_glyphs(coverage, &mut budget)?;
            if firsts.len() != sets.len() || firsts.iter().any(|&g| g >= face.num_glyphs()) {
                return Err(LigatureError::Malformed);
            }
            for (first, offset) in firsts.into_iter().zip(sets) {
                let set = child(sub, offset, 6 + 2 * usize::from(word(sub, 4)?))?;
                let ligatures = words(set, 0)?;
                spend(&mut budget, ligatures.len())?;
                for offset in &ligatures {
                    let lig = child(set, *offset, 2 + 2 * ligatures.len())?;
                    let replacement = word(lig, 0)?;
                    let count = usize::from(word(lig, 2)?);
                    if count < 2 {
                        return Err(LigatureError::Malformed);
                    }
                    spend(&mut budget, count)?;
                    let mut components = vec![first];
                    for i in 0..count - 1 {
                        components.push(word(lig, 4 + 2 * i)?);
                    }
                    if components
                        .iter()
                        .chain([&replacement])
                        .any(|&g| g >= face.num_glyphs())
                    {
                        return Err(LigatureError::Malformed);
                    }
                    rules.push(Rule {
                        components,
                        replacement,
                    });
                }
            }
        }
        Ok(Self {
            rules,
            face: face.clone(),
            font_id,
            render_class,
        })
    }

    /// Apply once from left to right, skipping consumed input. Replacement
    /// glyphs are not revisited in this lookup. Input is never mutated.
    ///
    /// Input advances must already use `size_px`; output uses the replacement
    /// glyph's hmtx advance at that size, never the sum of component advances.
    /// All input clusters must belong to this face/lane, be LTR, and contain
    /// at most one glyph with zero offsets. Empty source clusters are barriers.
    /// A later positioning stage must apply kerning/mark attachment.
    pub fn apply(&self, line: &ClusterLine, size_px: f32) -> Result<ClusterLine, LigatureError> {
        if !size_px.is_finite() || size_px <= 0.0 {
            return Err(LigatureError::Metrics);
        }
        if line.visual_order.iter().copied().ne(0..line.clusters.len())
            || line.clusters.iter().any(|c| {
                c.direction != Direction::Ltr
                    || c.font_id != self.font_id
                    || c.render_class != self.render_class
                    || c.glyphs.len() > 1
                    || c.glyphs.iter().any(|g| {
                        g.offset_x_px != 0.0
                            || g.offset_y_px != 0.0
                            || g.glyph_id >= u32::from(self.face.num_glyphs())
                    })
            })
        {
            return Err(LigatureError::UnsupportedInput);
        }
        let mut output = Vec::new();
        let mut index = 0;
        while index < line.clusters.len() {
            let matched = self.rules.iter().find(|rule| {
                line.clusters
                    .get(index..index + rule.components.len())
                    .is_some_and(|span| {
                        span.iter().zip(&rule.components).all(|(c, &g)| {
                            c.glyphs
                                .first()
                                .is_some_and(|glyph| glyph.glyph_id == u32::from(g))
                        })
                    })
            });
            if let Some(rule) = matched {
                let end = index + rule.components.len();
                output.push(SourceCluster {
                    bytes: line.clusters[index].bytes.start..line.clusters[end - 1].bytes.end,
                    direction: Direction::Ltr,
                    font_id: self.font_id,
                    render_class: self.render_class,
                    glyphs: vec![ClusterGlyph {
                        glyph_id: u32::from(rule.replacement),
                        advance_px: f32::from(self.face.advance_width(rule.replacement))
                            * (size_px / f32::from(self.face.units_per_em())),
                        offset_x_px: 0.0,
                        offset_y_px: 0.0,
                    }],
                });
                index = end;
            } else {
                output.push(line.clusters[index].clone());
                index += 1;
            }
        }
        let order = (0..output.len()).collect();
        ClusterLine::new(line.source.clone(), output, order).map_err(|error| match error {
            ContractError::Metrics => LigatureError::Metrics,
            _ => LigatureError::UnsupportedInput,
        })
    }
}

fn word(data: &[u8], offset: usize) -> Result<u16, LigatureError> {
    let bytes = data
        .get(offset..offset + 2)
        .ok_or(LigatureError::Malformed)?;
    Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn words(data: &[u8], offset: usize) -> Result<Vec<u16>, LigatureError> {
    let count = usize::from(word(data, offset)?);
    let bytes = data
        .get(offset + 2..offset + 2 + count * 2)
        .ok_or(LigatureError::Malformed)?;
    Ok((0..count)
        .map(|i| u16::from_be_bytes([bytes[2 * i], bytes[2 * i + 1]]))
        .collect())
}

fn child(data: &[u8], offset: u16, minimum: usize) -> Result<&[u8], LigatureError> {
    let offset = usize::from(offset);
    if offset < minimum {
        return Err(LigatureError::Malformed);
    }
    data.get(offset..).ok_or(LigatureError::Malformed)
}

fn spend(budget: &mut usize, amount: usize) -> Result<(), LigatureError> {
    *budget = budget.checked_sub(amount).ok_or(LigatureError::Malformed)?;
    Ok(())
}

fn coverage_glyphs(data: &[u8], budget: &mut usize) -> Result<Vec<u16>, LigatureError> {
    let glyphs = match word(data, 0)? {
        1 => {
            let glyphs = words(data, 2)?;
            spend(budget, glyphs.len())?;
            glyphs
        }
        2 => {
            let count = usize::from(word(data, 2)?);
            spend(budget, count)?;
            let mut glyphs = Vec::new();
            for i in 0..count {
                let start = word(data, 4 + i * 6)?;
                let end = word(data, 6 + i * 6)?;
                if start > end || usize::from(word(data, 8 + i * 6)?) != glyphs.len() {
                    return Err(LigatureError::Malformed);
                }
                spend(budget, usize::from(end) - usize::from(start) + 1)?;
                glyphs.extend(start..=end);
            }
            glyphs
        }
        _ => return Err(LigatureError::UnsupportedLookup),
    };
    if glyphs.windows(2).any(|w| w[0] >= w[1]) {
        return Err(LigatureError::Malformed);
    }
    Ok(glyphs)
}
