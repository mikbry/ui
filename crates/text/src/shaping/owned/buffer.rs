//! Glyph buffer and lookup-flag aware glyph skipping shared by GSUB and GPOS.

use super::otl::{Gdef, CLASS_BASE, CLASS_LIGATURE, CLASS_MARK};

pub(super) const ATTACH_NONE: u8 = 0;
pub(super) const ATTACH_MARK: u8 = 1;
pub(super) const ATTACH_CURSIVE: u8 = 2;

#[derive(Clone, Debug)]
pub(super) struct Glyph {
    pub(super) gid: u16,
    /// Original UTF-8 byte offset of the cluster start.
    pub(super) cluster: u32,
    /// Source scalar this glyph began as (for joining and mirroring).
    pub(super) cp: char,
    pub(super) mask: u32,
    /// GDEF class of the current glyph (0 when unclassified).
    pub(super) class: u8,
    pub(super) lig_id: u32,
    pub(super) lig_comp: u8,
    pub(super) adv: i32,
    pub(super) x_off: i32,
    pub(super) y_off: i32,
    pub(super) attach_type: u8,
    /// Signed distance, in buffer slots, to the glyph this one attaches to.
    pub(super) attach_chain: i32,
}

pub(super) type Buffer = Vec<Glyph>;

/// Merge the clusters of `[start, end)` to their minimum, extending over
/// neighbours that already share an endpoint's cluster (monotone graphemes).
pub(super) fn merge_clusters(buf: &mut Buffer, mut start: usize, mut end: usize) {
    if end < start + 2 || end > buf.len() {
        return;
    }
    let mut min = buf[start..end].iter().map(|g| g.cluster).min().unwrap_or(0);
    while end < buf.len() && buf[end - 1].cluster == buf[end].cluster {
        end += 1;
    }
    while start > 0 && buf[start - 1].cluster == buf[start].cluster {
        start -= 1;
    }
    min = min.min(buf[start].cluster);
    for g in &mut buf[start..end] {
        g.cluster = min;
    }
}

/// The lookup flags that control which glyphs a match may step over.
#[derive(Clone, Copy)]
pub(super) struct Matcher<'a> {
    pub(super) flags: u16,
    pub(super) mark_set: Option<u16>,
    pub(super) mask: u32,
    pub(super) gdef: &'a Gdef<'a>,
}

impl Matcher<'_> {
    pub(super) fn skips(&self, g: &Glyph) -> bool {
        let f = self.flags;
        match g.class {
            CLASS_BASE if f & 0x0002 != 0 => return true,
            CLASS_LIGATURE if f & 0x0004 != 0 => return true,
            CLASS_MARK => {
                if f & 0x0008 != 0 {
                    return true;
                }
                if f & 0x0010 != 0 {
                    return !self
                        .mark_set
                        .is_some_and(|s| self.gdef.in_mark_set(s, g.gid));
                }
                let class = f >> 8;
                if class != 0 && self.gdef.mark_attach_class(g.gid) != class {
                    return true;
                }
            }
            _ => {}
        }
        false
    }

    /// Next glyph after `i` that is neither skipped nor outside the lookup
    /// mask, or `None` when a non-skippable glyph fails `accept` or the buffer
    /// ends. The mask rejects (rather than skips) a glyph.
    pub(super) fn next(
        &self,
        buf: &Buffer,
        i: usize,
        mut accept: impl FnMut(&Glyph) -> bool,
    ) -> Option<usize> {
        let mut j = i + 1;
        while let Some(g) = buf.get(j) {
            if !self.skips(g) {
                return (g.mask & self.mask != 0 && accept(g)).then_some(j);
            }
            j += 1;
        }
        None
    }

    pub(super) fn prev(
        &self,
        buf: &Buffer,
        i: usize,
        mut accept: impl FnMut(&Glyph) -> bool,
    ) -> Option<usize> {
        let mut j = i;
        while j > 0 {
            j -= 1;
            let g = &buf[j];
            if !self.skips(g) {
                return (g.mask & self.mask != 0 && accept(g)).then_some(j);
            }
        }
        None
    }
}
