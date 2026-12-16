//! Contextual (GSUB 5/6, GPOS 7/8) rule matching. Produces the matched input
//! positions and nested lookup records; the caller applies them.

use super::buffer::{Buffer, Matcher};
use super::otl::{offset16, u16_at, ClassDef, Coverage};

/// One matched rule: input glyph positions and (sequenceIndex, lookupIndex).
pub(super) struct Match {
    pub(super) positions: Vec<usize>,
    pub(super) records: Vec<(u16, u16)>,
}

type Pred<'p> = &'p dyn Fn(usize, u16) -> bool;

/// Match `count` further glyphs forward from `from`; `eq(k, gid)` tests the
/// k-th (0-based) following glyph.
fn forward(buf: &Buffer, m: &Matcher, from: usize, count: usize, eq: Pred) -> Option<Vec<usize>> {
    let mut at = from;
    let mut out = Vec::with_capacity(count);
    for k in 0..count {
        at = m.next(buf, at, |g| eq(k, g.gid))?;
        out.push(at);
    }
    Some(out)
}

fn backward(buf: &Buffer, m: &Matcher, from: usize, count: usize, eq: Pred) -> Option<()> {
    let mut at = from;
    for k in 0..count {
        at = m.prev(buf, at, |g| eq(k, g.gid))?;
    }
    Some(())
}

fn records(d: &[u8], at: usize, n: usize) -> Option<Vec<(u16, u16)>> {
    (0..n)
        .map(|i| Some((u16_at(d, at + i * 4)?, u16_at(d, at + i * 4 + 2)?)))
        .collect()
}

fn array(d: &[u8], at: usize, n: usize) -> Option<Vec<u16>> {
    (0..n).map(|i| u16_at(d, at + i * 2)).collect()
}

/// Test one rule given its glyph-or-class arrays and return the match.
#[allow(clippy::too_many_arguments)]
fn run_rule(
    buf: &Buffer,
    m: &Matcher,
    i: usize,
    back: &[u16],
    input_rest: &[u16],
    ahead: &[u16],
    recs: Vec<(u16, u16)>,
    eq: &dyn Fn(u16, u16) -> bool,
) -> Option<Match> {
    let rest = forward(buf, m, i, input_rest.len(), &|k, gid| {
        eq(input_rest[k], gid)
    })?;
    let last = rest.last().copied().unwrap_or(i);
    // HarfRust matches context with an all-ones mask; only input uses `m`.
    let ctx = Matcher {
        mask: u32::MAX,
        ..*m
    };
    backward(buf, &ctx, i, back.len(), &|k, gid| eq(back[k], gid))?;
    forward(buf, &ctx, last, ahead.len(), &|k, gid| eq(ahead[k], gid))?;
    let mut positions = vec![i];
    positions.extend(rest);
    Some(Match {
        positions,
        records: recs,
    })
}

/// Match a sequence-context subtable (GSUB 5 / GPOS 7).
pub(super) fn match_context(sub: &[u8], buf: &Buffer, m: &Matcher, i: usize) -> Option<Match> {
    let gid = buf.get(i)?.gid;
    match u16_at(sub, 0)? {
        1 => {
            let cov = Coverage::new(offset16(sub, 2)?)?;
            let set = sub.get(usize::from(u16_at(sub, 6 + cov.index(gid)? * 2)?)..)?;
            let n = usize::from(u16_at(set, 0)?);
            (0..n).find_map(|r| {
                let rule = set.get(usize::from(u16_at(set, 2 + r * 2)?)..)?;
                let glyphs = usize::from(u16_at(rule, 0)?);
                let nrec = usize::from(u16_at(rule, 2)?);
                let rest = array(rule, 4, glyphs.checked_sub(1)?)?;
                let recs = records(rule, 4 + (glyphs - 1) * 2, nrec)?;
                run_rule(buf, m, i, &[], &rest, &[], recs, &|a, b| a == b)
            })
        }
        2 => {
            let cov = Coverage::new(offset16(sub, 2)?)?;
            cov.index(gid)?;
            let classes = ClassDef::new(offset16(sub, 4)?)?;
            let cls = usize::from(classes.class(gid));
            let off = usize::from(u16_at(sub, 8 + cls * 2)?);
            if off == 0 {
                return None;
            }
            let set = sub.get(off..)?;
            let n = usize::from(u16_at(set, 0)?);
            (0..n).find_map(|r| {
                let rule = set.get(usize::from(u16_at(set, 2 + r * 2)?)..)?;
                let glyphs = usize::from(u16_at(rule, 0)?);
                let nrec = usize::from(u16_at(rule, 2)?);
                let rest = array(rule, 4, glyphs.checked_sub(1)?)?;
                let recs = records(rule, 4 + (glyphs - 1) * 2, nrec)?;
                run_rule(buf, m, i, &[], &rest, &[], recs, &|want, g| {
                    classes.class(g) == want
                })
            })
        }
        3 => {
            let glyphs = usize::from(u16_at(sub, 2)?);
            let nrec = usize::from(u16_at(sub, 4)?);
            let covs: Vec<Coverage> = (0..glyphs)
                .map(|k| {
                    sub.get(usize::from(u16_at(sub, 6 + k * 2)?)..)
                        .and_then(Coverage::new)
                })
                .collect::<Option<_>>()?;
            if !covs.first()?.contains(gid) {
                return None;
            }
            let recs = records(sub, 6 + glyphs * 2, nrec)?;
            let rest = forward(buf, m, i, glyphs - 1, &|k, g| covs[k + 1].contains(g))?;
            let mut positions = vec![i];
            positions.extend(rest);
            Some(Match {
                positions,
                records: recs,
            })
        }
        _ => None,
    }
}

/// Match a chained-context subtable (GSUB 6 / GPOS 8).
pub(super) fn match_chain(sub: &[u8], buf: &Buffer, m: &Matcher, i: usize) -> Option<Match> {
    let gid = buf.get(i)?.gid;
    match u16_at(sub, 0)? {
        1 => {
            let cov = Coverage::new(offset16(sub, 2)?)?;
            let set = sub.get(usize::from(u16_at(sub, 6 + cov.index(gid)? * 2)?)..)?;
            let n = usize::from(u16_at(set, 0)?);
            (0..n).find_map(|r| {
                let rule = set.get(usize::from(u16_at(set, 2 + r * 2)?)..)?;
                let (back, input, ahead, recs) = chain_rule(rule)?;
                run_rule(buf, m, i, &back, &input, &ahead, recs, &|a, b| a == b)
            })
        }
        2 => {
            let cov = Coverage::new(offset16(sub, 2)?)?;
            cov.index(gid)?;
            let back_cd = ClassDef::new_opt(offset16(sub, 4));
            let input_cd = ClassDef::new_opt(offset16(sub, 6));
            let ahead_cd = ClassDef::new_opt(offset16(sub, 8));
            let cls = usize::from(input_cd.class(gid));
            let off = usize::from(u16_at(sub, 12 + cls * 2)?);
            if off == 0 {
                return None;
            }
            let set = sub.get(off..)?;
            let n = usize::from(u16_at(set, 0)?);
            (0..n).find_map(|r| {
                let rule = set.get(usize::from(u16_at(set, 2 + r * 2)?)..)?;
                let (back, input, ahead, recs) = chain_rule(rule)?;
                // Three class spaces: compare each part through its own def.
                let rest = forward(buf, m, i, input.len(), &|k, g| {
                    input_cd.class(g) == input[k]
                })?;
                let last = rest.last().copied().unwrap_or(i);
                let ctx = Matcher {
                    mask: u32::MAX,
                    ..*m
                };
                backward(buf, &ctx, i, back.len(), &|k, g| {
                    back_cd.class(g) == back[k]
                })?;
                forward(buf, &ctx, last, ahead.len(), &|k, g| {
                    ahead_cd.class(g) == ahead[k]
                })?;
                let mut positions = vec![i];
                positions.extend(rest);
                Some(Match {
                    positions,
                    records: recs,
                })
            })
        }
        3 => {
            let nb = usize::from(u16_at(sub, 2)?);
            let cov_at = |at: usize| -> Option<Coverage> {
                sub.get(usize::from(u16_at(sub, at)?)..)
                    .and_then(Coverage::new)
            };
            let back: Vec<Coverage> = (0..nb).map(|k| cov_at(4 + k * 2)).collect::<Option<_>>()?;
            let ni_at = 4 + nb * 2;
            let ni = usize::from(u16_at(sub, ni_at)?);
            let input: Vec<Coverage> = (0..ni)
                .map(|k| cov_at(ni_at + 2 + k * 2))
                .collect::<Option<_>>()?;
            let na_at = ni_at + 2 + ni * 2;
            let na = usize::from(u16_at(sub, na_at)?);
            let ahead: Vec<Coverage> = (0..na)
                .map(|k| cov_at(na_at + 2 + k * 2))
                .collect::<Option<_>>()?;
            let nrec_at = na_at + 2 + na * 2;
            let recs = records(sub, nrec_at + 2, usize::from(u16_at(sub, nrec_at)?))?;
            if !input.first()?.contains(gid) {
                return None;
            }
            let rest = forward(buf, m, i, ni - 1, &|k, g| input[k + 1].contains(g))?;
            let last = rest.last().copied().unwrap_or(i);
            let ctx = Matcher {
                mask: u32::MAX,
                ..*m
            };
            backward(buf, &ctx, i, nb, &|k, g| back[k].contains(g))?;
            forward(buf, &ctx, last, na, &|k, g| ahead[k].contains(g))?;
            let mut positions = vec![i];
            positions.extend(rest);
            Some(Match {
                positions,
                records: recs,
            })
        }
        _ => None,
    }
}

type ChainRule = (Vec<u16>, Vec<u16>, Vec<u16>, Vec<(u16, u16)>);

fn chain_rule(rule: &[u8]) -> Option<ChainRule> {
    let nb = usize::from(u16_at(rule, 0)?);
    let back = array(rule, 2, nb)?;
    let ni_at = 2 + nb * 2;
    let ni = usize::from(u16_at(rule, ni_at)?);
    let input = array(rule, ni_at + 2, ni.checked_sub(1)?)?;
    let na_at = ni_at + 2 + (ni - 1) * 2;
    let na = usize::from(u16_at(rule, na_at)?);
    let ahead = array(rule, na_at + 2, na)?;
    let nrec_at = na_at + 2 + na * 2;
    let recs = records(rule, nrec_at + 2, usize::from(u16_at(rule, nrec_at)?))?;
    Some((back, input, ahead, recs))
}

impl<'a> ClassDef<'a> {
    /// A missing ClassDef assigns every glyph to class 0.
    pub(super) fn new_opt(d: Option<&'a [u8]>) -> OptClassDef<'a> {
        OptClassDef(d.and_then(ClassDef::new))
    }
}

pub(super) struct OptClassDef<'a>(Option<ClassDef<'a>>);

impl OptClassDef<'_> {
    fn class(&self, gid: u16) -> u16 {
        self.0.map_or(0, |c| c.class(gid))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shaping::owned::buffer::Glyph;
    use crate::shaping::owned::otl::Gdef;

    fn glyph(gid: u16, mask: u32) -> Glyph {
        Glyph {
            gid,
            cluster: 0,
            mask,
            class: 0,
            lig_id: 0,
            lig_comp: 0,
            adv: 0,
            x_off: 0,
            y_off: 0,
            attach_type: 0,
            attach_chain: 0,
        }
    }

    /// Backtrack and lookahead ignore the feature mask; only input uses it.
    #[test]
    fn chain_context_ignores_feature_mask_outside_input() {
        // Format 3; one backtrack, input and lookahead coverage; no records.
        let head: [u16; 8] = [3, 1, 16, 1, 22, 1, 28, 0];
        let mut sub: Vec<u8> = head.iter().flat_map(|v| v.to_be_bytes()).collect();
        for gid in [5u16, 7, 9] {
            for v in [1u16, 1, gid] {
                sub.extend(v.to_be_bytes());
            }
        }
        let gdef = Gdef::default();
        let m = Matcher {
            flags: 0,
            mark_set: None,
            mask: 1,
            gdef: &gdef,
        };
        let buf = vec![glyph(5, 2), glyph(7, 1), glyph(9, 2)];
        let hit = match_chain(&sub, &buf, &m, 1).expect("context must match");
        assert_eq!(hit.positions, vec![1]);
    }
}
