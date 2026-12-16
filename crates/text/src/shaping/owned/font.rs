//! Table-directory access to the layout tables of one SFNT face.

use super::otl::{tag_at, u16_at, u32_at, Gdef, LayoutTable};

/// Borrowed GSUB/GPOS/GDEF views of one face. Absent tables are `None`.
pub(super) struct LayoutFont<'a> {
    pub(super) gsub: Option<LayoutTable<'a>>,
    pub(super) gpos: Option<LayoutTable<'a>>,
    pub(super) gdef: Gdef<'a>,
    /// `fvar` present: variable fonts need a shared location contract.
    pub(super) variable: bool,
    /// Legacy `kern` table present (applied by HarfRust only when GPOS lacks
    /// a `kern` feature; the owned shaper refuses that combination).
    pub(super) has_kern_table: bool,
}

fn table<'a>(data: &'a [u8], dir: usize, tag: &[u8; 4]) -> Option<&'a [u8]> {
    let n = usize::from(u16_at(data, dir + 4)?);
    (0..n).find_map(|i| {
        let rec = dir + 12 + i * 16;
        if tag_at(data, rec)? != *tag {
            return None;
        }
        let off = u32_at(data, rec + 8)? as usize;
        let len = u32_at(data, rec + 12)? as usize;
        data.get(off..off.checked_add(len)?)
    })
}

impl<'a> LayoutFont<'a> {
    pub(super) fn parse(data: &'a [u8], collection_index: u32) -> Option<Self> {
        let dir = if tag_at(data, 0)? == *b"ttcf" {
            if collection_index >= u32_at(data, 8)? {
                return None;
            }
            u32_at(data, 12 + collection_index as usize * 4)? as usize
        } else if collection_index == 0 {
            0
        } else {
            return None;
        };
        Some(Self {
            gsub: table(data, dir, b"GSUB").and_then(|t| LayoutTable::parse(t, true)),
            gpos: table(data, dir, b"GPOS").and_then(|t| LayoutTable::parse(t, false)),
            gdef: table(data, dir, b"GDEF")
                .and_then(Gdef::parse)
                .unwrap_or_default(),
            variable: table(data, dir, b"fvar").is_some(),
            has_kern_table: table(data, dir, b"kern").is_some(),
        })
    }
}
