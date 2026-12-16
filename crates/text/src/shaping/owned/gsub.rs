//! Glyph substitution: single, multiple, ligature, contextual and chained
//! contextual lookups (types 1, 2, 4, 5, 6; extension resolved on parse).

use std::cell::OnceCell;

use super::buffer::{merge_clusters, Buffer, Glyph, Matcher};
use super::context::{match_chain, match_context, Match};
use super::otl::{i16_at, offset16, u16_at, Coverage, Gdef, LayoutTable, Lookup, CLASS_LIGATURE};
use super::Fail;

/// Nested-lookup recursion limit (matches the usual shaper limit).
const MAX_NESTING: usize = 6;

pub(super) struct Gsub<'a> {
    table: LayoutTable<'a>,
    gdef: &'a Gdef<'a>,
    lookups: Vec<OnceCell<Option<Lookup<'a>>>>,
    next_lig_id: std::cell::Cell<u32>,
    budget: std::cell::Cell<usize>,
}

impl<'a> Gsub<'a> {
    pub(super) fn new(table: LayoutTable<'a>, gdef: &'a Gdef<'a>, budget: usize) -> Self {
        Self {
            lookups: (0..table.lookup_count()).map(|_| OnceCell::new()).collect(),
            table,
            gdef,
            next_lig_id: std::cell::Cell::new(1),
            budget: std::cell::Cell::new(budget),
        }
    }

    fn lookup(&self, index: u16) -> Option<&Lookup<'a>> {
        self.lookups
            .get(usize::from(index))?
            .get_or_init(|| self.table.lookup(index))
            .as_ref()
    }

    fn spend(&self) -> Result<(), Fail> {
        let left = self.budget.get().checked_sub(1).ok_or(Fail::Budget)?;
        self.budget.set(left);
        Ok(())
    }

    fn reclass(&self, g: &mut Glyph, has_classes: bool) {
        if has_classes {
            g.class = self.gdef.glyph_class(g.gid);
        }
    }

    /// Apply lookup `index` over the whole buffer to glyphs matching `mask`.
    pub(super) fn apply(&self, index: u16, mask: u32, buf: &mut Buffer) -> Result<(), Fail> {
        let Some(lookup) = self.lookup(index) else {
            return Err(Fail::Malformed);
        };
        check_kind(lookup.kind)?;
        let m = Matcher {
            flags: lookup.flags,
            mark_set: lookup.mark_set,
            mask,
            gdef: self.gdef,
        };
        let mut i = 0;
        while i < buf.len() {
            let g = &buf[i];
            if g.mask & mask == 0 || m.skips(g) {
                i += 1;
                continue;
            }
            i = self.apply_at(lookup, &m, buf, i, 0)?.unwrap_or(i + 1);
        }
        Ok(())
    }

    /// Try each subtable at `i`; `Some(next)` when one applied.
    fn apply_at(
        &self,
        lookup: &Lookup<'a>,
        m: &Matcher,
        buf: &mut Buffer,
        i: usize,
        depth: usize,
    ) -> Result<Option<usize>, Fail> {
        for &sub in &lookup.subtables {
            self.spend()?;
            let applied = match lookup.kind {
                1 => self.single(sub, buf, i)?,
                2 => self.multiple(sub, buf, i)?,
                4 => self.ligature(sub, m, buf, i),
                5 | 6 => {
                    let found = if lookup.kind == 5 {
                        match_context(sub, buf, m, i)
                    } else {
                        match_chain(sub, buf, m, i)
                    };
                    match found {
                        Some(found) => Some(self.nested(found, buf, depth)?),
                        None => None,
                    }
                }
                _ => return Err(Fail::Unsupported),
            };
            if applied.is_some() {
                return Ok(applied);
            }
        }
        Ok(None)
    }

    fn single(&self, sub: &[u8], buf: &mut Buffer, i: usize) -> Result<Option<usize>, Fail> {
        let gid = buf[i].gid;
        let Some(cov) = offset16(sub, 2).and_then(Coverage::new) else {
            return Ok(None);
        };
        let Some(idx) = cov.index(gid) else {
            return Ok(None);
        };
        let new = match u16_at(sub, 0) {
            Some(1) => i16_at(sub, 4).map(|d| (i32::from(gid) + i32::from(d)) as u16),
            Some(2) => u16_at(sub, 6 + idx * 2),
            _ => None,
        };
        let new = new.ok_or(Fail::Malformed)?;
        buf[i].gid = new;
        let has = self.gdef.has_glyph_classes();
        let mut g = buf[i].clone();
        self.reclass(&mut g, has);
        buf[i] = g;
        Ok(Some(i + 1))
    }

    fn multiple(&self, sub: &[u8], buf: &mut Buffer, i: usize) -> Result<Option<usize>, Fail> {
        if u16_at(sub, 0) != Some(1) {
            return Err(Fail::Malformed);
        }
        let Some(cov) = offset16(sub, 2).and_then(Coverage::new) else {
            return Ok(None);
        };
        let Some(idx) = cov.index(buf[i].gid) else {
            return Ok(None);
        };
        let seq = u16_at(sub, 6 + idx * 2)
            .and_then(|o| sub.get(usize::from(o)..))
            .ok_or(Fail::Malformed)?;
        let n = usize::from(u16_at(seq, 0).ok_or(Fail::Malformed)?);
        let ids: Vec<u16> = (0..n)
            .map(|k| u16_at(seq, 2 + k * 2))
            .collect::<Option<_>>()
            .ok_or(Fail::Malformed)?;
        if ids.is_empty() {
            buf.remove(i);
            return Ok(Some(i));
        }
        let has = self.gdef.has_glyph_classes();
        let template = buf[i].clone();
        let out: Vec<Glyph> = ids
            .iter()
            .map(|&gid| {
                let mut g = template.clone();
                g.gid = gid;
                self.reclass(&mut g, has);
                g
            })
            .collect();
        let next = i + out.len();
        buf.splice(i..=i, out);
        Ok(Some(next))
    }

    fn ligature(&self, sub: &[u8], m: &Matcher, buf: &mut Buffer, i: usize) -> Option<usize> {
        if u16_at(sub, 0)? != 1 {
            return None;
        }
        let cov = Coverage::new(offset16(sub, 2)?)?;
        let set = sub.get(usize::from(u16_at(sub, 6 + cov.index(buf[i].gid)? * 2)?)..)?;
        let n = usize::from(u16_at(set, 0)?);
        for r in 0..n {
            let lig = set.get(usize::from(u16_at(set, 2 + r * 2)?)..)?;
            let out_gid = u16_at(lig, 0)?;
            let comps = usize::from(u16_at(lig, 2)?).checked_sub(1)?;
            let mut positions = vec![i];
            let mut at = i;
            let mut ok = true;
            for k in 0..comps {
                let want = u16_at(lig, 4 + k * 2)?;
                match m.next(buf, at, |g| g.gid == want) {
                    Some(p) => {
                        positions.push(p);
                        at = p;
                    }
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                continue;
            }
            return Some(self.ligate(buf, &positions, out_gid));
        }
        None
    }

    fn ligate(&self, buf: &mut Buffer, positions: &[usize], out_gid: u16) -> usize {
        let first = positions[0];
        let last = positions[positions.len() - 1];
        merge_clusters(buf, first, last + 1);
        let multi = positions.len() > 1;
        let lig_id = if multi {
            let id = self.next_lig_id.get();
            self.next_lig_id.set(id + 1);
            id
        } else {
            0
        };
        // Skipped glyphs between components belong to the component before.
        for (comp, w) in positions.windows(2).enumerate() {
            for g in &mut buf[w[0] + 1..w[1]] {
                if lig_id != 0 {
                    g.lig_id = lig_id;
                    g.lig_comp = u8::try_from(comp + 1).unwrap_or(u8::MAX);
                }
            }
        }
        let has = self.gdef.has_glyph_classes();
        let g = &mut buf[first];
        g.gid = out_gid;
        g.lig_id = lig_id;
        g.lig_comp = 0;
        if has {
            g.class = self.gdef.glyph_class(out_gid);
        } else if multi {
            g.class = CLASS_LIGATURE;
        }
        for &p in positions[1..].iter().rev() {
            buf.remove(p);
        }
        first + 1
    }

    fn nested(&self, found: Match, buf: &mut Buffer, depth: usize) -> Result<usize, Fail> {
        let mut positions = found.positions;
        for (seq, li) in found.records {
            let seq = usize::from(seq);
            let Some(&idx) = positions.get(seq) else {
                continue;
            };
            if depth + 1 > MAX_NESTING {
                return Err(Fail::Budget);
            }
            let Some(lookup) = self.lookup(li) else {
                return Err(Fail::Malformed);
            };
            check_kind(lookup.kind)?;
            // Nested lookups honor their own flags but no feature mask.
            let m = Matcher {
                flags: lookup.flags,
                mark_set: lookup.mark_set,
                mask: u32::MAX,
                gdef: self.gdef,
            };
            let before = buf.len() as isize;
            if idx >= buf.len() {
                continue;
            }
            self.apply_at(lookup, &m, buf, idx, depth + 1)?;
            let delta = buf.len() as isize - before;
            if delta != 0 {
                for p in positions.iter_mut().skip(seq + 1) {
                    *p = (*p as isize + delta).max(idx as isize + 1) as usize;
                }
            }
        }
        let last = positions.last().copied().unwrap_or(0);
        Ok(last + 1)
    }
}

fn check_kind(kind: u16) -> Result<(), Fail> {
    matches!(kind, 1 | 2 | 4 | 5 | 6)
        .then_some(())
        .ok_or(Fail::Unsupported)
}
