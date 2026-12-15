//! Bounds-checked OpenType Layout table readers shared by GSUB and GPOS.
//!
//! Every accessor returns `None` on out-of-range data; nothing here indexes a
//! slice directly or panics on malformed input.

pub(super) fn u16_at(d: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_be_bytes(d.get(o..o.checked_add(2)?)?.try_into().ok()?))
}

pub(super) fn i16_at(d: &[u8], o: usize) -> Option<i16> {
    u16_at(d, o).map(|v| v as i16)
}

pub(super) fn u32_at(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(o..o.checked_add(4)?)?.try_into().ok()?))
}

pub(super) fn tag_at(d: &[u8], o: usize) -> Option<[u8; 4]> {
    d.get(o..o.checked_add(4)?)?.try_into().ok()
}

/// Sub-slice starting at a 16-bit offset stored at `at` (relative to `d`).
/// A zero offset is "absent" and yields `None`.
pub(super) fn offset16(d: &[u8], at: usize) -> Option<&[u8]> {
    match u16_at(d, at)? {
        0 => None,
        o => d.get(usize::from(o)..),
    }
}

/// Coverage table (format 1 glyph array, format 2 ranges).
#[derive(Clone, Copy)]
pub(super) struct Coverage<'a>(&'a [u8]);

impl<'a> Coverage<'a> {
    pub(super) fn new(d: &'a [u8]) -> Option<Self> {
        match u16_at(d, 0)? {
            1 | 2 => Some(Self(d)),
            _ => None,
        }
    }

    pub(super) fn index(&self, gid: u16) -> Option<usize> {
        let d = self.0;
        let count = usize::from(u16_at(d, 2)?);
        if u16_at(d, 0)? == 1 {
            let (mut lo, mut hi) = (0, count);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let g = u16_at(d, 4 + mid * 2)?;
                if g == gid {
                    return Some(mid);
                }
                if g < gid {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            None
        } else {
            let (mut lo, mut hi) = (0, count);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let r = 4 + mid * 6;
                let (start, end) = (u16_at(d, r)?, u16_at(d, r + 2)?);
                if gid < start {
                    hi = mid;
                } else if gid > end {
                    lo = mid + 1;
                } else {
                    return Some(usize::from(u16_at(d, r + 4)?) + usize::from(gid - start));
                }
            }
            None
        }
    }

    pub(super) fn contains(&self, gid: u16) -> bool {
        self.index(gid).is_some()
    }
}

/// Class definition table (formats 1 and 2). Unlisted glyphs are class 0.
#[derive(Clone, Copy)]
pub(super) struct ClassDef<'a>(&'a [u8]);

impl<'a> ClassDef<'a> {
    pub(super) fn new(d: &'a [u8]) -> Option<Self> {
        match u16_at(d, 0)? {
            1 | 2 => Some(Self(d)),
            _ => None,
        }
    }

    pub(super) fn class(&self, gid: u16) -> u16 {
        self.class_checked(gid).unwrap_or(0)
    }

    fn class_checked(&self, gid: u16) -> Option<u16> {
        let d = self.0;
        if u16_at(d, 0)? == 1 {
            let first = u16_at(d, 2)?;
            let count = u16_at(d, 4)?;
            let rel = gid.checked_sub(first)?;
            if rel >= count {
                return None;
            }
            u16_at(d, 6 + usize::from(rel) * 2)
        } else {
            let count = usize::from(u16_at(d, 2)?);
            let (mut lo, mut hi) = (0, count);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let r = 4 + mid * 6;
                let (start, end) = (u16_at(d, r)?, u16_at(d, r + 2)?);
                if gid < start {
                    hi = mid;
                } else if gid > end {
                    lo = mid + 1;
                } else {
                    return u16_at(d, r + 4);
                }
            }
            None
        }
    }
}

/// GDEF glyph class values.
pub(super) const CLASS_BASE: u8 = 1;
pub(super) const CLASS_LIGATURE: u8 = 2;
pub(super) const CLASS_MARK: u8 = 3;

#[derive(Clone, Copy, Default)]
pub(super) struct Gdef<'a> {
    glyph_classes: Option<ClassDef<'a>>,
    mark_classes: Option<ClassDef<'a>>,
    mark_sets: Option<&'a [u8]>,
}

impl<'a> Gdef<'a> {
    pub(super) fn parse(d: &'a [u8]) -> Option<Self> {
        let version = u32_at(d, 0)?;
        if version < 0x0001_0000 {
            return None;
        }
        let mark_sets = if version >= 0x0001_0002 {
            offset16(d, 12)
        } else {
            None
        };
        Some(Self {
            glyph_classes: offset16(d, 4).and_then(ClassDef::new),
            mark_classes: offset16(d, 10).and_then(ClassDef::new),
            mark_sets,
        })
    }

    pub(super) fn has_glyph_classes(&self) -> bool {
        self.glyph_classes.is_some()
    }

    /// 0 when unclassified.
    pub(super) fn glyph_class(&self, gid: u16) -> u8 {
        self.glyph_classes
            .map_or(0, |c| u8::try_from(c.class(gid)).unwrap_or(0))
    }

    pub(super) fn mark_attach_class(&self, gid: u16) -> u16 {
        self.mark_classes.map_or(0, |c| c.class(gid))
    }

    pub(super) fn in_mark_set(&self, set: u16, gid: u16) -> bool {
        let Some(sets) = self.mark_sets else {
            return false;
        };
        let count = usize::from(u16_at(sets, 2).unwrap_or(0));
        let set = usize::from(set);
        if set >= count {
            return false;
        }
        let Some(off) = u32_at(sets, 4 + set * 4) else {
            return false;
        };
        sets.get(off as usize..)
            .and_then(Coverage::new)
            .is_some_and(|c| c.contains(gid))
    }
}

/// One lookup with extension subtables already resolved.
#[derive(Clone)]
pub(super) struct Lookup<'a> {
    pub(super) kind: u16,
    pub(super) flags: u16,
    pub(super) mark_set: Option<u16>,
    pub(super) subtables: Vec<&'a [u8]>,
}

/// A GSUB or GPOS table: script, feature and lookup lists.
#[derive(Clone, Copy)]
pub(super) struct LayoutTable<'a> {
    gsub: bool,
    scripts: &'a [u8],
    features: &'a [u8],
    lookups: &'a [u8],
}

/// Hard cap on subtables per lookup, so a hostile count cannot allocate.
const MAX_SUBTABLES: usize = 4096;

impl<'a> LayoutTable<'a> {
    pub(super) fn parse(data: &'a [u8], gsub: bool) -> Option<Self> {
        match u32_at(data, 0)? {
            0x0001_0000 | 0x0001_0001 => {}
            _ => return None,
        }
        Some(Self {
            gsub,
            scripts: offset16(data, 4)?,
            features: offset16(data, 6)?,
            lookups: offset16(data, 8)?,
        })
    }

    pub(super) fn lookup_count(&self) -> usize {
        u16_at(self.lookups, 0).map_or(0, usize::from)
    }

    /// Feature indices of the chosen language system, preferring the default
    /// language of `script`, then `DFLT`/`dflt`. Includes the required feature
    /// first when present. `None` when no listed script matches.
    pub(super) fn feature_indices(&self, scripts: &[[u8; 4]]) -> Option<Vec<u16>> {
        let list = self.scripts;
        let count = usize::from(u16_at(list, 0)?);
        let find = |tag: &[u8; 4]| -> Option<&'a [u8]> {
            (0..count).find_map(|i| {
                let rec = 2 + i * 6;
                (tag_at(list, rec)? == *tag).then(|| {
                    u16_at(list, rec + 4)
                        .and_then(|o| list.get(usize::from(o)..))
                })?
            })
        };
        let script = scripts
            .iter()
            .chain([b"DFLT", b"dflt", b"latn"].into_iter())
            .find_map(find)?;
        // Default LangSys (language "und" selects it).
        let lang = offset16(script, 0)?;
        let mut out = Vec::new();
        let required = u16_at(lang, 2)?;
        if required != 0xFFFF {
            out.push(required);
        }
        let n = usize::from(u16_at(lang, 4)?);
        for i in 0..n {
            out.push(u16_at(lang, 6 + i * 2)?);
        }
        Some(out)
    }

    pub(super) fn feature_tag(&self, index: u16) -> Option<[u8; 4]> {
        tag_at(self.features, 2 + usize::from(index) * 6)
    }

    /// Lookup indices referenced by feature `index`.
    pub(super) fn feature_lookups(&self, index: u16) -> Option<Vec<u16>> {
        let rec = 2 + usize::from(index) * 6;
        let feat = self.features.get(usize::from(u16_at(self.features, rec + 4)?)..)?;
        let n = usize::from(u16_at(feat, 2)?);
        (0..n).map(|i| u16_at(feat, 4 + i * 2)).collect()
    }

    pub(super) fn lookup(&self, index: u16) -> Option<Lookup<'a>> {
        let list = self.lookups;
        if usize::from(index) >= self.lookup_count() {
            return None;
        }
        let lk = list.get(usize::from(u16_at(list, 2 + usize::from(index) * 2)?)..)?;
        let kind = u16_at(lk, 0)?;
        let flags = u16_at(lk, 2)?;
        let n = usize::from(u16_at(lk, 4)?);
        if n > MAX_SUBTABLES {
            return None;
        }
        let mark_set = (flags & 0x0010 != 0)
            .then(|| u16_at(lk, 6 + n * 2))
            .flatten();
        let mut subtables = Vec::with_capacity(n);
        let mut real_kind = kind;
        for i in 0..n {
            let mut st = lk.get(usize::from(u16_at(lk, 6 + i * 2)?)..)?;
            if is_extension(self.gsub, kind) {
                // ExtensionSubst/Pos: format, extensionLookupType, offset32.
                if u16_at(st, 0)? != 1 {
                    return None;
                }
                let inner = u16_at(st, 2)?;
                if i > 0 && inner != real_kind {
                    return None;
                }
                real_kind = inner;
                st = st.get(u32_at(st, 4)? as usize..)?;
            }
            subtables.push(st);
        }
        Some(Lookup {
            kind: real_kind,
            flags,
            mark_set,
            subtables,
        })
    }
}

fn is_extension(gsub: bool, kind: u16) -> bool {
    kind == if gsub { 7 } else { 9 }
}
