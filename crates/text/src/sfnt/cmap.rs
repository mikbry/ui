//! Unicode `cmap` lookup for the formats the SFNT provider reads: format 4
//! (BMP segments) and format 12 (full-repertoire groups).
//!
//! Lookups take the subtable's own bytes, so a corrupt count or offset can
//! never read into a neighbouring table.

use super::{read_u16, read_u32, SfntError, TableRecord};

/// A located, validated Unicode (or Windows symbol) subtable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct UnicodeCmap {
    format: Format,
    /// The subtable's own bytes, in the font.
    record: TableRecord,
    /// A Windows symbol map also answers U+0000..U+00FF from U+F000..U+F0FF.
    symbol: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    /// Segment mapping to delta values.
    Four,
    /// Segmented coverage.
    Twelve,
}

impl UnicodeCmap {
    /// Pick the best subtable of the `cmap` table at `cmap`.
    ///
    /// A Windows symbol subtable wins, then a full-repertoire one (Windows
    /// UCS-4 or Unicode 32-bit), then any Unicode or ISO BMP one; among equals
    /// the last record wins. Only formats 4 and 12 are read, and subtables
    /// whose declared extent does not fit the table are ignored.
    pub(super) fn select(data: &[u8], cmap: TableRecord) -> Result<Self, SfntError> {
        let table = cmap.slice(data, "cmap")?;
        let count = usize::from(read_u16(table, 2)?);
        let mut best: Option<(u8, Self)> = None;
        for i in (0..count).rev() {
            let record = 4 + i * 8;
            let (Ok(platform), Ok(encoding), Ok(offset)) = (
                read_u16(table, record),
                read_u16(table, record + 2),
                read_u32(table, record + 4),
            ) else {
                continue;
            };
            let kind = match (platform, encoding) {
                (3, 0) => 3,
                (3, 10) | (0, 4) => 2,
                (0 | 2, _) | (3, 1) => 1,
                _ => continue,
            };
            if best.is_some_and(|(best_kind, _)| kind <= best_kind) {
                continue;
            }
            let offset = offset as usize;
            let candidate = match read_u16(table, offset) {
                Ok(4) => Self::format4(table, offset, cmap.offset),
                Ok(12) => Self::format12(table, offset, cmap.offset),
                _ => None,
            };
            if let Some(subtable) = candidate {
                best = Some((
                    kind,
                    Self {
                        symbol: kind == 3,
                        ..subtable
                    },
                ));
            }
        }
        best.map(|(_, subtable)| subtable)
            .ok_or(SfntError::UnsupportedCmap)
    }

    fn format4(table: &[u8], offset: usize, base: usize) -> Option<Self> {
        let length = usize::from(read_u16(table, offset + 2).ok()?);
        table.get(offset..offset.checked_add(length)?)?;
        // Header, one segment's four arrays at minimum.
        (length >= 16).then_some(Self {
            format: Format::Four,
            record: TableRecord {
                offset: base + offset,
                length,
            },
            symbol: false,
        })
    }

    fn format12(table: &[u8], offset: usize, base: usize) -> Option<Self> {
        let length = read_u32(table, offset + 4).ok()? as usize;
        let groups = read_u32(table, offset + 12).ok()? as usize;
        let needed = groups.checked_mul(12)?.checked_add(16)?;
        if length < needed {
            return None;
        }
        table.get(offset..offset.checked_add(needed)?)?;
        Some(Self {
            format: Format::Twelve,
            record: TableRecord {
                offset: base + offset,
                length: needed,
            },
            symbol: false,
        })
    }

    #[cfg(test)]
    pub(super) fn dummy() -> Self {
        Self {
            format: Format::Four,
            record: TableRecord {
                offset: 0,
                length: 0,
            },
            symbol: false,
        }
    }

    /// The glyph id for `ch`, or `None` if it is unmapped or out of the
    /// subtable's range. Glyph 0 counts as unmapped.
    pub(super) fn lookup(self, data: &[u8], ch: char) -> Option<u32> {
        let cp = u32::from(ch);
        self.lookup_raw(data, cp)
            .or_else(|| {
                (self.symbol && cp <= 0xff)
                    .then(|| self.lookup_raw(data, cp + 0xf000))
                    .flatten()
            })
            .filter(|&glyph| glyph != 0)
    }

    fn lookup_raw(self, data: &[u8], cp: u32) -> Option<u32> {
        let table = self.record.slice(data, "cmap").ok()?;
        match self.format {
            Format::Four => format4_lookup(table, 0, u16::try_from(cp).ok()?).map(u32::from),
            Format::Twelve => format12_lookup(table, cp),
        }
    }
}

/// Format-4 segment search. Layout mirrors the Apple/Microsoft spec:
/// `segCountX2` (6), then `endCode[]`, a reserved pad, `startCode[]`,
/// `idDelta[]`, and `idRangeOffset[]`. `base` is the subtable's offset in
/// `data`.
pub(super) fn format4_lookup(data: &[u8], base: usize, cp: u16) -> Option<u16> {
    let seg_count = read_u16(data, base + 6).ok()? as usize / 2;
    let end_codes = base + 14;
    let start_codes = end_codes + seg_count * 2 + 2;
    let id_deltas = start_codes + seg_count * 2;
    let id_range_offsets = id_deltas + seg_count * 2;

    for seg in 0..seg_count {
        let end = read_u16(data, end_codes + seg * 2).ok()?;
        if cp > end {
            continue;
        }
        let start = read_u16(data, start_codes + seg * 2).ok()?;
        if cp < start {
            return None; // Segments are sorted; a gap means unmapped.
        }
        let delta = read_u16(data, id_deltas + seg * 2).ok()?;
        let range_offset_addr = id_range_offsets + seg * 2;
        let range_offset = read_u16(data, range_offset_addr).ok()?;
        if range_offset == 0 {
            return Some(((cp as u32 + delta as u32) & 0xFFFF) as u16);
        }
        // Indirect: index into the glyph-id array that trails the
        // idRangeOffset table.
        let glyph_addr = range_offset_addr + range_offset as usize + (cp - start) as usize * 2;
        let glyph = read_u16(data, glyph_addr).ok()?;
        if glyph == 0 {
            return Some(0);
        }
        return Some(((glyph as u32 + delta as u32) & 0xFFFF) as u16);
    }
    None
}

/// Format-12 binary search over sorted `(start, end, startGlyph)` groups.
fn format12_lookup(table: &[u8], cp: u32) -> Option<u32> {
    let groups = read_u32(table, 12).ok()? as usize;
    let (mut low, mut high) = (0, groups);
    while low < high {
        let mid = low + (high - low) / 2;
        let record = 16 + mid * 12;
        let start = read_u32(table, record).ok()?;
        let end = read_u32(table, record + 4).ok()?;
        if cp < start {
            high = mid;
        } else if cp > end {
            low = mid + 1;
        } else {
            return read_u32(table, record + 8).ok()?.checked_add(cp - start);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format12(groups: &[(u32, u32, u32)]) -> Vec<u8> {
        let mut table = vec![0, 12, 0, 0];
        table.extend((16 + 12 * groups.len() as u32).to_be_bytes());
        table.extend(0u32.to_be_bytes());
        table.extend((groups.len() as u32).to_be_bytes());
        for &(start, end, glyph) in groups {
            for value in [start, end, glyph] {
                table.extend(value.to_be_bytes());
            }
        }
        table
    }

    #[test]
    fn format12_maps_groups_and_rejects_gaps() {
        let table = format12(&[(0x20, 0x20, 3), (0x41, 0x5a, 10), (0x2000b, 0x2000b, 40)]);
        assert_eq!(format12_lookup(&table, 0x20), Some(3));
        assert_eq!(format12_lookup(&table, 0x41), Some(10));
        assert_eq!(format12_lookup(&table, 0x5a), Some(35));
        assert_eq!(format12_lookup(&table, 0x2000b), Some(40));
        for gap in [0x1f, 0x21, 0x40, 0x5b, 0x2000c, u32::MAX] {
            assert_eq!(format12_lookup(&table, gap), None, "{gap:#x}");
        }
        assert_eq!(format12_lookup(&format12(&[]), 0x41), None);
        // A glyph id that overflows u32 is unmapped, not wrapped.
        let table = format12(&[(0, 10, u32::MAX - 2)]);
        assert_eq!(format12_lookup(&table, 2), Some(u32::MAX));
        assert_eq!(format12_lookup(&table, 3), None);
    }

    #[test]
    fn format12_rejects_a_group_count_past_the_subtable() {
        let mut table = format12(&[(0, 0, 1)]);
        table[12..16].copy_from_slice(&2u32.to_be_bytes());
        assert_eq!(UnicodeCmap::format12(&table, 0, 0), None);
        // The lookup alone stays in bounds even when handed such a table.
        assert_eq!(format12_lookup(&table, 5), None);
        let mut table = format12(&[(0, 0, 1)]);
        table[12..16].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(UnicodeCmap::format12(&table, 0, 0), None);
        assert_eq!(format12_lookup(&table, 5), None);
    }

    #[test]
    fn format4_lookup_stays_inside_the_subtable() {
        // One segment, 'A'..'C' mapped by delta, plus the 0xffff terminator.
        let mut table = vec![0, 4, 0, 32, 0, 0, 0, 4, 0, 4, 0, 1, 0, 0];
        for value in [0x43u16, 0xffff, 0, 0x41, 0xffff, 0xffc0, 1, 0, 0] {
            table.extend(value.to_be_bytes());
        }
        let length = table.len() as u16;
        table[2..4].copy_from_slice(&length.to_be_bytes());
        assert_eq!(format4_lookup(&table, 0, 0x41), Some(1));
        assert_eq!(format4_lookup(&table, 0, 0x43), Some(3));
        assert_eq!(format4_lookup(&table, 0, 0x44), None);
        // Truncating the subtable makes the arrays unreadable, not wrapped.
        assert_eq!(format4_lookup(&table[..20], 0, 0x41), None);
    }

    /// A `cmap` table with the given `(platform, encoding, subtable)` records.
    fn cmap_table(subtables: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
        let mut table = vec![0, 0];
        table.extend((subtables.len() as u16).to_be_bytes());
        let mut offset = 4 + 8 * subtables.len();
        for (platform, encoding, subtable) in subtables {
            table.extend(platform.to_be_bytes());
            table.extend(encoding.to_be_bytes());
            table.extend((offset as u32).to_be_bytes());
            offset += subtable.len();
        }
        for (_, _, subtable) in subtables {
            table.extend(subtable);
        }
        table
    }

    fn map(table: &[u8], ch: char) -> Option<u32> {
        let record = TableRecord {
            offset: 0,
            length: table.len(),
        };
        UnicodeCmap::select(table, record).ok()?.lookup(table, ch)
    }

    #[test]
    fn selection_follows_symbol_then_full_then_bmp() {
        let one = |glyph| format12(&[(0x41, 0x41, glyph)]);
        // Last record wins among equals.
        let table = cmap_table(&[(3, 10, one(1)), (0, 4, one(2))]);
        assert_eq!(map(&table, 'A'), Some(2));
        // A full-repertoire map beats a BMP one; symbol beats both.
        let table = cmap_table(&[(3, 10, one(1)), (3, 1, one(2))]);
        assert_eq!(map(&table, 'A'), Some(1));
        let table = cmap_table(&[(3, 0, one(3)), (3, 10, one(1)), (3, 1, one(2))]);
        assert_eq!(map(&table, 'A'), Some(3));
        // Mac Roman and unreadable subtables are not Unicode maps.
        let table = cmap_table(&[(1, 0, one(1))]);
        assert_eq!(map(&table, 'A'), None);
        let record = TableRecord {
            offset: 0,
            length: table.len(),
        };
        assert_eq!(
            UnicodeCmap::select(&table, record),
            Err(SfntError::UnsupportedCmap)
        );
        let table = cmap_table(&[(3, 10, vec![0, 6, 0, 0])]);
        assert_eq!(map(&table, 'A'), None);
    }

    #[test]
    fn symbol_maps_answer_for_the_low_range() {
        let table = cmap_table(&[(3, 0, format12(&[(0x60, 0x60, 8), (0xf041, 0xf041, 7)]))]);
        assert_eq!(map(&table, 'A'), Some(7)); // via U+F041
        assert_eq!(map(&table, '`'), Some(8)); // direct hit first
        assert_eq!(map(&table, 'B'), None);
        assert_eq!(map(&table, '\u{100}'), None);
        // Glyph 0 is unmapped.
        let table = cmap_table(&[(3, 10, format12(&[(0x41, 0x41, 0)]))]);
        assert_eq!(map(&table, 'A'), None);
    }
}
