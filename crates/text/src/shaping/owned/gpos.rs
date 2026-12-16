//! Glyph positioning: single, pair, cursive, mark-to-base, mark-to-mark and
//! (chained) contextual lookups (types 1, 2, 3, 4, 6, 7, 8). Mark-to-ligature
//! (type 5) is reported as unsupported rather than approximated.

use std::cell::{Cell, OnceCell};

use super::buffer::{Buffer, Matcher, ATTACH_CURSIVE, ATTACH_MARK};
use super::context::{match_chain, match_context, Match};
use super::otl::{
    i16_at, offset16, u16_at, ClassDef, Coverage, Gdef, LayoutTable, Lookup, CLASS_MARK,
};
use super::Fail;

const MAX_NESTING: usize = 6;

pub(super) struct Gpos<'a> {
    table: LayoutTable<'a>,
    gdef: &'a Gdef<'a>,
    lookups: Vec<OnceCell<Option<Lookup<'a>>>>,
    budget: Cell<usize>,
    /// Right-to-left run: advances accumulate in logical order, and cursive
    /// and mark offsets resolve against the visual (reversed) layout.
    rtl: bool,
}

#[derive(Clone, Copy)]
struct Value {
    format: u16,
    vals: [i16; 4],
}

fn value_len(format: u16) -> usize {
    (format & 0x00FF).count_ones() as usize * 2
}

fn read_value(d: &[u8], at: usize, format: u16) -> Option<Value> {
    let mut vals = [0i16; 4];
    let mut o = at;
    for (bit, slot) in vals.iter_mut().enumerate() {
        if format & (1 << bit) != 0 {
            *slot = i16_at(d, o)?;
            o += 2;
        }
    }
    // Remaining device/variation offsets are validated by length only; no
    // variation store is supported, so they contribute nothing.
    d.get(at..at + value_len(format))?;
    Some(Value { format, vals })
}

fn anchor(d: &[u8], at: usize) -> Option<(i32, i32)> {
    let off = usize::from(u16_at(d, at)?);
    if off == 0 {
        return None;
    }
    let a = d.get(off..)?;
    match u16_at(a, 0)? {
        1..=3 => Some((i32::from(i16_at(a, 2)?), i32::from(i16_at(a, 4)?))),
        _ => None,
    }
}

impl<'a> Gpos<'a> {
    pub(super) fn new(
        table: LayoutTable<'a>,
        gdef: &'a Gdef<'a>,
        budget: usize,
        rtl: bool,
    ) -> Self {
        Self {
            lookups: (0..table.lookup_count()).map(|_| OnceCell::new()).collect(),
            table,
            gdef,
            budget: Cell::new(budget),
            rtl,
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

    pub(super) fn apply(&self, index: u16, mask: u32, buf: &mut Buffer) -> Result<(), Fail> {
        let lookup = self.lookup(index).ok_or(Fail::Malformed)?;
        check_kind(lookup.kind)?;
        let m = Matcher {
            flags: lookup.flags,
            mark_set: lookup.mark_set,
            mask,
            gdef: self.gdef,
        };
        let mut i = 0;
        while i < buf.len() {
            if buf[i].mask & mask == 0 || m.skips(&buf[i]) {
                i += 1;
                continue;
            }
            i = self.apply_at(lookup, &m, buf, i, 0)?.unwrap_or(i + 1);
        }
        Ok(())
    }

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
            let next = match lookup.kind {
                1 => self.single(sub, buf, i),
                2 => self.pair(sub, m, buf, i),
                3 => self.cursive(sub, m, lookup.flags, buf, i),
                4 => self.mark_base(sub, buf, i),
                6 => self.mark_mark(sub, m, buf, i),
                7 | 8 => {
                    let found = if lookup.kind == 7 {
                        match_context(sub, buf, m, i)
                    } else {
                        match_chain(sub, buf, m, i)
                    };
                    match found {
                        Some(f) => Some(self.nested(f, buf, depth)?),
                        None => None,
                    }
                }
                _ => return Err(Fail::Unsupported),
            };
            if next.is_some() {
                return Ok(next);
            }
        }
        Ok(None)
    }

    fn nested(&self, found: Match, buf: &mut Buffer, depth: usize) -> Result<usize, Fail> {
        for &(seq, li) in &found.records {
            let Some(&idx) = found.positions.get(usize::from(seq)) else {
                continue;
            };
            if depth + 1 > MAX_NESTING {
                return Err(Fail::Budget);
            }
            let lookup = self.lookup(li).ok_or(Fail::Malformed)?;
            check_kind(lookup.kind)?;
            let m = Matcher {
                flags: lookup.flags,
                mark_set: lookup.mark_set,
                mask: u32::MAX,
                gdef: self.gdef,
            };
            if idx < buf.len() {
                self.apply_at(lookup, &m, buf, idx, depth + 1)?;
            }
        }
        Ok(found.positions.last().copied().unwrap_or(0) + 1)
    }

    fn add_value(buf: &mut Buffer, i: usize, v: &Value) -> bool {
        let g = &mut buf[i];
        let mut worked = false;
        if v.format & 1 != 0 {
            g.x_off = g.x_off.saturating_add(i32::from(v.vals[0]));
            worked |= v.vals[0] != 0;
        }
        if v.format & 2 != 0 {
            g.y_off = g.y_off.saturating_add(i32::from(v.vals[1]));
            worked |= v.vals[1] != 0;
        }
        if v.format & 4 != 0 {
            g.adv = g.adv.saturating_add(i32::from(v.vals[2]));
            worked |= v.vals[2] != 0;
        }
        // Vertical advances do not apply to horizontal text.
        worked
    }

    fn single(&self, sub: &[u8], buf: &mut Buffer, i: usize) -> Option<usize> {
        let cov = Coverage::new(offset16(sub, 2)?)?;
        let idx = cov.index(buf[i].gid)?;
        let format = u16_at(sub, 4)?;
        let v = match u16_at(sub, 0)? {
            1 => read_value(sub, 6, format)?,
            2 => {
                let n = usize::from(u16_at(sub, 6)?);
                if idx >= n {
                    return None;
                }
                read_value(sub, 8 + idx * value_len(format), format)?
            }
            _ => return None,
        };
        Self::add_value(buf, i, &v);
        Some(i + 1)
    }

    fn pair(&self, sub: &[u8], m: &Matcher, buf: &mut Buffer, i: usize) -> Option<usize> {
        let cov = Coverage::new(offset16(sub, 2)?)?;
        let ci = cov.index(buf[i].gid)?;
        let (f1, f2) = (u16_at(sub, 4)?, u16_at(sub, 6)?);
        let j = m.next(buf, i, |_| true)?;
        let second = buf[j].gid;
        let (l1, l2) = (value_len(f1), value_len(f2));
        let (v1, v2) = match u16_at(sub, 0)? {
            1 => {
                let set = sub.get(usize::from(u16_at(sub, 10 + ci * 2)?)..)?;
                let n = usize::from(u16_at(set, 0)?);
                let rec = 2 + l1 + l2;
                let (mut lo, mut hi) = (0usize, n);
                let mut found = None;
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    let g = u16_at(set, 2 + mid * rec)?;
                    if g == second {
                        found = Some(mid);
                        break;
                    }
                    if g < second {
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
                let at = 2 + found? * rec + 2;
                (read_value(set, at, f1)?, read_value(set, at + l1, f2)?)
            }
            2 => {
                let cd1 = ClassDef::new(offset16(sub, 8)?)?;
                let cd2 = ClassDef::new(offset16(sub, 10)?)?;
                let (c1n, c2n) = (usize::from(u16_at(sub, 12)?), usize::from(u16_at(sub, 14)?));
                let (c1, c2) = (
                    usize::from(cd1.class(buf[i].gid)),
                    usize::from(cd2.class(second)),
                );
                if c1 >= c1n || c2 >= c2n {
                    return None;
                }
                let at = 16 + (c1 * c2n + c2) * (l1 + l2);
                (read_value(sub, at, f1)?, read_value(sub, at + l1, f2)?)
            }
            _ => return None,
        };
        Self::add_value(buf, i, &v1);
        Self::add_value(buf, j, &v2);
        Some(if l2 != 0 { j + 1 } else { j })
    }

    fn cursive(
        &self,
        sub: &[u8],
        m: &Matcher,
        flags: u16,
        buf: &mut Buffer,
        j: usize,
    ) -> Option<usize> {
        if u16_at(sub, 0)? != 1 {
            return None;
        }
        let cov = Coverage::new(offset16(sub, 2)?)?;
        let this = cov.index(buf[j].gid)?;
        let (entry_x, entry_y) = anchor(sub, 6 + this * 4)?;
        let i = m.prev(buf, j, |_| true)?;
        let prev = cov.index(buf[i].gid)?;
        let (exit_x, exit_y) = anchor(sub, 6 + prev * 4 + 2)?;
        if self.rtl {
            let d = exit_x + buf[i].x_off;
            buf[i].adv -= d;
            buf[i].x_off -= d;
            buf[j].adv = entry_x + buf[j].x_off;
        } else {
            buf[i].adv = exit_x + buf[i].x_off;
            let d = entry_x + buf[j].x_off;
            buf[j].adv -= d;
            buf[j].x_off -= d;
        }
        let mut y = entry_y - exit_y;
        let (mut child, mut parent) = (i, j);
        if flags & 0x0001 == 0 {
            std::mem::swap(&mut child, &mut parent);
            y = -y;
        }
        self.reverse_chain(buf, child, parent);
        let chain = parent as i32 - child as i32;
        let g = &mut buf[child];
        g.attach_type = ATTACH_CURSIVE;
        g.attach_chain = if i16::try_from(chain).is_ok() && chain != i32::from(i16::MIN) {
            chain
        } else {
            0
        };
        g.y_off = y;
        let child_chain = g.attach_chain;
        if buf[parent].attach_chain == -child_chain {
            buf[parent].attach_chain = 0;
            buf[parent].y_off = 0;
        }
        Some(j + 1)
    }

    /// Re-hang the cursive chain starting at `start` so it ends at `new_parent`.
    fn reverse_chain(&self, buf: &mut Buffer, start: usize, new_parent: usize) {
        let mut links = Vec::new();
        let mut i = start;
        for _ in 0..=MAX_NESTING {
            let g = &mut buf[i];
            let chain = g.attach_chain;
            if chain == 0 || g.attach_type & ATTACH_CURSIVE == 0 {
                break;
            }
            g.attach_chain = 0;
            let j = i as i64 + i64::from(chain);
            if j < 0 || j as usize >= buf.len() || j as usize == new_parent {
                break;
            }
            links.push((i, j as usize, chain, buf[i].attach_type));
            i = j as usize;
        }
        for (i, j, chain, kind) in links.into_iter().rev() {
            let off = buf[i].y_off;
            let next = &mut buf[j];
            next.y_off = off.saturating_neg();
            next.attach_chain = -chain;
            next.attach_type = kind;
        }
    }

    /// Sum of cross-direction offsets along the base's cursive chain.
    fn cross_offset(buf: &Buffer, mut index: usize) -> i32 {
        let mut offset = buf[index].y_off;
        for _ in 1..buf.len() {
            let g = &buf[index];
            if g.attach_type & ATTACH_CURSIVE == 0 || g.attach_chain == 0 {
                break;
            }
            let Some(p) = index.checked_add_signed(g.attach_chain as isize) else {
                break;
            };
            let Some(parent) = buf.get(p) else { break };
            index = p;
            offset = offset.saturating_add(parent.y_off);
        }
        offset
    }

    fn attach(buf: &mut Buffer, base: usize, mark: usize, b: (i32, i32), mk: (i32, i32)) {
        let base_off = Self::cross_offset(buf, base);
        let chain = base as i64 - mark as i64;
        let g = &mut buf[mark];
        if i16::try_from(chain).is_err() {
            g.attach_chain = 0;
            return;
        }
        g.x_off = b.0 - mk.0;
        g.y_off = (b.1 - mk.1).saturating_add(base_off);
        g.attach_type = ATTACH_MARK;
        g.attach_chain = chain as i32;
    }

    fn mark_base(&self, sub: &[u8], buf: &mut Buffer, i: usize) -> Option<usize> {
        if u16_at(sub, 0)? != 1 {
            return None;
        }
        let mark_cov = Coverage::new(offset16(sub, 2)?)?;
        let base_cov = Coverage::new(offset16(sub, 4)?)?;
        let mi = mark_cov.index(buf[i].gid)?;
        let classes = usize::from(u16_at(sub, 6)?);
        let marks = offset16(sub, 8)?;
        let bases = offset16(sub, 10)?;
        // The base is the nearest preceding non-mark glyph.
        let m = Matcher {
            flags: 0x0008,
            mark_set: None,
            mask: u32::MAX,
            gdef: self.gdef,
        };
        let b = m.prev(buf, i, |_| true)?;
        let bi = base_cov.index(buf[b].gid)?;
        let class = usize::from(u16_at(marks, 2 + mi * 4)?);
        let mark_anchor = anchor(marks, 2 + mi * 4 + 2)?;
        if class >= classes || bi >= usize::from(u16_at(bases, 0)?) {
            return None;
        }
        let base_anchor = anchor(bases, 2 + (bi * classes + class) * 2)?;
        Self::attach(buf, b, i, base_anchor, mark_anchor);
        Some(i + 1)
    }

    fn mark_mark(&self, sub: &[u8], m: &Matcher, buf: &mut Buffer, i: usize) -> Option<usize> {
        if u16_at(sub, 0)? != 1 {
            return None;
        }
        let mark1_cov = Coverage::new(offset16(sub, 2)?)?;
        let mark2_cov = Coverage::new(offset16(sub, 4)?)?;
        let m1 = mark1_cov.index(buf[i].gid)?;
        let classes = usize::from(u16_at(sub, 6)?);
        let marks1 = offset16(sub, 8)?;
        let marks2 = offset16(sub, 10)?;
        // Search back honoring mark filtering, but not the ignore flags.
        let inner = Matcher {
            flags: m.flags & !0x000E,
            ..*m
        };
        let p = inner.prev(buf, i, |_| true)?;
        if buf[p].class != CLASS_MARK {
            return None;
        }
        let (id1, c1) = (buf[i].lig_id, buf[i].lig_comp);
        let (id2, c2) = (buf[p].lig_id, buf[p].lig_comp);
        let same = if id1 == id2 {
            id1 == 0 || c1 == c2
        } else {
            (id1 > 0 && c1 == 0) || (id2 > 0 && c2 == 0)
        };
        if !same {
            return None;
        }
        let m2 = mark2_cov.index(buf[p].gid)?;
        let class = usize::from(u16_at(marks1, 2 + m1 * 4)?);
        let mark_anchor = anchor(marks1, 2 + m1 * 4 + 2)?;
        if class >= classes || m2 >= usize::from(u16_at(marks2, 0)?) {
            return None;
        }
        let base_anchor = anchor(marks2, 2 + (m2 * classes + class) * 2)?;
        Self::attach(buf, p, i, base_anchor, mark_anchor);
        Some(i + 1)
    }

    /// Fold attachment chains into final offsets (call once, after all lookups).
    pub(super) fn propagate(&self, buf: &mut Buffer) {
        let n = buf.len();
        let order: Vec<usize> = if self.rtl {
            (0..n).rev().collect()
        } else {
            (0..n).collect()
        };
        let sums: Vec<i64> = std::iter::once(0)
            .chain(buf.iter().scan(0i64, |s, g| {
                *s += i64::from(g.adv);
                Some(*s)
            }))
            .collect();
        for i in order {
            if buf[i].attach_chain != 0 {
                self.propagate_one(buf, &sums, i, MAX_NESTING);
            }
        }
    }

    fn propagate_one(&self, buf: &mut Buffer, sums: &[i64], i: usize, nesting: usize) {
        let chain = buf[i].attach_chain;
        let kind = buf[i].attach_type;
        buf[i].attach_chain = 0;
        let j = i as i64 + i64::from(chain);
        if j < 0 || j as usize >= buf.len() || nesting == 0 {
            return;
        }
        let j = j as usize;
        if buf[j].attach_chain != 0 {
            self.propagate_one(buf, sums, j, nesting - 1);
        }
        let parent = buf[j].clone();
        let this = &mut buf[i];
        match kind {
            ATTACH_MARK => {
                this.x_off = this.x_off.saturating_add(parent.x_off);
                // Undo the advances between mark and base.
                let (start, end, sign) = if j < i {
                    if self.rtl {
                        (j + 1, i + 1, 1)
                    } else {
                        (j, i, -1)
                    }
                } else if self.rtl {
                    (i + 1, j + 1, -1)
                } else {
                    (i, j, 1)
                };
                let d = sign * (sums[end] - sums[start]);
                this.x_off = (i64::from(this.x_off) + d)
                    .clamp(i64::from(i32::MIN), i64::from(i32::MAX))
                    as i32;
            }
            ATTACH_CURSIVE => {
                this.y_off = this.y_off.saturating_add(parent.y_off);
            }
            _ => {}
        }
    }
}

fn check_kind(kind: u16) -> Result<(), Fail> {
    matches!(kind, 1 | 2 | 3 | 4 | 6 | 7 | 8)
        .then_some(())
        .ok_or(Fail::Unsupported)
}

#[cfg(test)]
mod anchor_tests {
    use super::anchor;

    #[test]
    fn zero_offset_is_no_anchor() {
        // A format-1 anchor sits at offset 4; offset 0 must not parse the
        // enclosing header as one.
        let d = [0, 0, 0, 0, 0, 1, 0, 10, 0, 20];
        assert_eq!(anchor(&d, 0), None);
        let d2 = [0, 4, 0, 0, 0, 1, 0, 10, 0, 20];
        assert_eq!(anchor(&d2, 0), Some((10, 20)));
    }
}
