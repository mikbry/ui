//! Horizontal PairPos kerning for the SFNT provider's adjacent-glyph path.

use super::{read_i16, read_u16, read_u32};

/// Validated PairPos offsets, relative to the GPOS table, grouped by lookup.
/// Pair sets and class matrices stay in the font bytes.
#[derive(Debug, Clone)]
pub(super) struct GposKerning(Vec<Vec<usize>>);

impl GposKerning {
    pub(super) fn parse(data: &[u8]) -> Option<Self> {
        let header_len = match read_u32(data, 0).ok()? {
            0x0001_0000 => 10,
            0x0001_0001 => 14,
            _ => return None,
        };
        let scripts = child(data, 4, header_len)?;
        let features = child(data, 6, header_len)?;
        let lookup_list_offset = word(data, 8)?;
        let lookup_list = child(data, 8, header_len)?;

        // The pair API has no script/language input. Use the default language
        // of the provider's Latin script, or the default script if unavailable.
        let lang =
            default_language(scripts, b"latn").or_else(|| default_language(scripts, b"DFLT"))?;
        let feature_records = records(features, 0, 6)?;
        let feature_indices = records(lang, 4, 2)?;
        let kern = std::iter::once(word(lang, 2)?)
            .chain(feature_indices.chunks(2).filter_map(|r| word(r, 0)))
            .find_map(|index| {
                let record = feature_records.get(index * 6..)?.get(..6)?;
                if record.get(..4)? != b"kern" {
                    return None;
                }
                child(features, index * 6 + 6, 2 + feature_records.len())
            })?;

        let lookup_records = records(lookup_list, 0, 2)?;
        let mut selected = vec![false; lookup_records.len() / 2];
        for index in records(kern, 2, 2)?.chunks(2) {
            if let Some(selected) = selected.get_mut(word(index, 0)?) {
                *selected = true;
            }
        }

        // Invalid offsets can alias arrays across many lookups/subtables.
        // Limit the total offset records traversed to the size of the table.
        let mut remaining = data.len() / 2;
        let mut lookups = Vec::new();
        for (index, _) in selected
            .into_iter()
            .enumerate()
            .filter(|&(_, use_it)| use_it)
        {
            let Some(lookup) = child(lookup_list, 2 + index * 2, 2 + lookup_records.len()) else {
                continue;
            };
            let lookup_offset = lookup_list_offset + word(lookup_list, 2 + index * 2)?;
            let Some(kind @ (2 | 9)) = word(lookup, 0) else {
                continue;
            };
            let Some(offsets) = records(lookup, 4, 2) else {
                continue;
            };
            let flags = word(lookup, 2)?;
            let header_len = 6 + offsets.len() + if flags & 0x0010 != 0 { 2 } else { 0 };
            remaining = remaining.checked_sub(offsets.len() / 2)?;
            let mut subtables = Vec::new();
            for record in offsets.chunks(2) {
                let Some(offset) = pair_pos_offset(lookup, word(record, 0)?, header_len, kind)
                else {
                    continue;
                };
                let Some(pair_pos) = lookup.get(offset..).and_then(PairPos::parse) else {
                    continue;
                };
                if let Pairs::Explicit(sets) = pair_pos.pairs {
                    remaining = remaining.checked_sub(sets.len() / 2)?;
                    if !(0..sets.len() / 2).all(|i| pair_pos.pair_set(sets, i).is_some()) {
                        continue;
                    }
                }
                subtables.push(lookup_offset + offset);
            }
            if !subtables.is_empty() {
                lookups.push(subtables);
            }
        }
        (!lookups.is_empty()).then_some(Self(lookups))
    }

    pub(super) fn adjustment(&self, data: &[u8], left: u16, right: u16) -> i16 {
        let total: i32 = self
            .0
            .iter()
            .filter_map(|lookup| {
                // A zero adjustment still matches and ends the lookup.
                lookup.iter().find_map(|&offset| {
                    PairPos::parse(data.get(offset..)?)?.adjustment(left, right)
                })
            })
            .map(i32::from)
            .sum();
        total.clamp(i16::MIN as i32, i16::MAX as i32) as i16
    }
}

fn default_language<'a>(scripts: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    let entries = records(scripts, 0, 6)?;
    let index = entries.chunks(6).position(|r| &r[..4] == tag)?;
    let script = child(scripts, 6 + index * 6, 2 + entries.len())?;
    let languages = records(script, 2, 6)?;
    let lang = child(script, 0, 4 + languages.len())?;
    records(lang, 4, 2)?;
    Some(lang)
}

fn pair_pos_offset(lookup: &[u8], offset: usize, min_offset: usize, kind: usize) -> Option<usize> {
    let data = tail(lookup, offset, min_offset)?;
    if kind == 2 {
        return Some(offset);
    }

    // ExtensionPos format 1 wrapping PairPos. Never follow nested extensions.
    if word(data, 0)? != 1 || word(data, 2)? != 2 {
        return None;
    }
    let extension = read_u32(data, 4).ok()? as usize;
    tail(data, extension, 8)?;
    offset.checked_add(extension)
}

struct PairPos<'a> {
    data: &'a [u8],
    coverage: GlyphMap<'a>,
    first_advance: Option<usize>,
    value_stride: usize,
    pairs: Pairs<'a>,
}

enum Pairs<'a> {
    Explicit(&'a [u8]),
    Classes {
        left: GlyphMap<'a>,
        right: GlyphMap<'a>,
        rows: usize,
        cols: usize,
        matrix: &'a [u8],
    },
}

impl<'a> PairPos<'a> {
    fn parse(data: &'a [u8]) -> Option<Self> {
        let first = word(data, 4)?;
        let second = word(data, 6)?;
        if (first | second) & !0xff != 0 {
            return None;
        }
        // Each set bit contributes a two-byte field, including device offsets.
        let value_stride = 2 * (first.count_ones() + second.count_ones()) as usize;
        let first_advance = (first & 4 != 0).then_some(2 * (first & 3).count_ones() as usize);
        let (pairs, inline_end) = match word(data, 0)? {
            1 => {
                let sets = records(data, 8, 2)?;
                (Pairs::Explicit(sets), 10 + sets.len())
            }
            2 => {
                let rows = word(data, 12)?;
                let cols = word(data, 14)?;
                if rows == 0 || cols == 0 {
                    return None;
                }
                let matrix = array(data, 16, rows * cols, value_stride)?;
                let inline_end = 16 + matrix.len();
                let left = GlyphMap::class_def(child(data, 8, inline_end)?)?;
                let right = GlyphMap::class_def(child(data, 10, inline_end)?)?;
                (
                    Pairs::Classes {
                        left,
                        right,
                        rows,
                        cols,
                        matrix,
                    },
                    inline_end,
                )
            }
            _ => return None,
        };
        let coverage = GlyphMap::coverage(child(data, 2, inline_end)?)?;
        Some(Self {
            data,
            coverage,
            first_advance,
            value_stride,
            pairs,
        })
    }

    fn pair_set(&self, sets: &[u8], index: usize) -> Option<&'a [u8]> {
        let offset = word(sets, index * 2)?;
        let set = tail(self.data, offset, 10 + sets.len())?;
        records(set, 0, 2 + self.value_stride)
    }

    fn adjustment(&self, left_gid: u16, right_gid: u16) -> Option<i16> {
        let coverage_index = self.coverage.get(left_gid as usize)?;
        match self.pairs {
            Pairs::Explicit(sets) => {
                let pairs = self.pair_set(sets, coverage_index)?;
                let stride = 2 + self.value_stride;
                let index = search(pairs, stride, |r| {
                    word(r, 0).unwrap().cmp(&(right_gid as usize))
                })?;
                self.advance(pairs, index * stride + 2)
            }
            Pairs::Classes {
                ref left,
                ref right,
                rows,
                cols,
                matrix,
            } => {
                let row = left.get(left_gid as usize).unwrap_or(0);
                let col = right.get(right_gid as usize).unwrap_or(0);
                if row >= rows || col >= cols {
                    return None;
                }
                self.advance(matrix, (row * cols + col) * self.value_stride)
            }
        }
    }

    fn advance(&self, data: &[u8], offset: usize) -> Option<i16> {
        match self.first_advance {
            Some(field) => read_i16(data, offset + field).ok(),
            None => Some(0),
        }
    }
}

enum GlyphMap<'a> {
    Glyphs(&'a [u8]),
    ContiguousClasses { first: usize, classes: &'a [u8] },
    Ranges { records: &'a [u8], coverage: bool },
}

impl<'a> GlyphMap<'a> {
    fn coverage(data: &'a [u8]) -> Option<Self> {
        match word(data, 0)? {
            1 => Some(Self::Glyphs(records(data, 2, 2)?)),
            2 => Some(Self::Ranges {
                records: records(data, 2, 6)?,
                coverage: true,
            }),
            _ => None,
        }
    }

    fn class_def(data: &'a [u8]) -> Option<Self> {
        match word(data, 0)? {
            1 => Some(Self::ContiguousClasses {
                first: word(data, 2)?,
                classes: records(data, 4, 2)?,
            }),
            2 => Some(Self::Ranges {
                records: records(data, 2, 6)?,
                coverage: false,
            }),
            _ => None,
        }
    }

    fn get(&self, glyph: usize) -> Option<usize> {
        match *self {
            Self::Glyphs(glyphs) => search(glyphs, 2, |r| word(r, 0).unwrap().cmp(&glyph)),
            Self::ContiguousClasses { first, classes } => {
                word(classes, glyph.checked_sub(first)? * 2)
            }
            Self::Ranges { records, coverage } => {
                let index = search(records, 6, |r| {
                    use std::cmp::Ordering::*;
                    if glyph < word(r, 0).unwrap() {
                        Greater
                    } else if glyph > word(r, 2).unwrap() {
                        Less
                    } else {
                        Equal
                    }
                })?;
                let record = &records[index * 6..][..6];
                let value = word(record, 4)?;
                Some(if coverage {
                    value + glyph - word(record, 0)?
                } else {
                    value
                })
            }
        }
    }
}

fn search(data: &[u8], stride: usize, cmp: impl Fn(&[u8]) -> std::cmp::Ordering) -> Option<usize> {
    use std::cmp::Ordering::*;
    let mut lo = 0;
    let mut hi = data.len() / stride;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        match cmp(&data[mid * stride..][..stride]) {
            Less => lo = mid + 1,
            Greater => hi = mid,
            Equal => return Some(mid),
        }
    }
    None
}

fn word(data: &[u8], offset: usize) -> Option<usize> {
    read_u16(data, offset).ok().map(usize::from)
}

fn array(data: &[u8], start: usize, count: usize, stride: usize) -> Option<&[u8]> {
    data.get(start..start.checked_add(count.checked_mul(stride)?)?)
}

fn records(data: &[u8], count_offset: usize, stride: usize) -> Option<&[u8]> {
    array(data, count_offset + 2, word(data, count_offset)?, stride)
}

fn child(data: &[u8], offset_field: usize, min_offset: usize) -> Option<&[u8]> {
    tail(data, word(data, offset_field)?, min_offset)
}

fn tail(data: &[u8], offset: usize, min_offset: usize) -> Option<&[u8]> {
    if offset < min_offset {
        return None;
    }
    data.get(offset..)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sfnt::test_support::{kern_table_format0, synth_font_with_extra, triangle_glyf};
    use crate::SfntFace;

    fn words(words: &[u16]) -> Vec<u8> {
        words.iter().flat_map(|word| word.to_be_bytes()).collect()
    }

    fn gpos_table() -> Vec<u8> {
        let mut table = words(&[1, 0, 10, 30, 44]); // GPOS header
        table.extend(words(&[1]));
        table.extend_from_slice(b"DFLT");
        table.extend(words(&[8, 4, 0, 0, 0xffff, 1, 0])); // Script and default LangSys
        table.extend(words(&[1]));
        table.extend_from_slice(b"kern");
        table.extend(words(&[8, 0, 1, 0])); // feature offset and lookup index
        table.extend(words(&[1, 4, 2, 0, 1, 8])); // LookupList and PairPos lookup
                                                  // PairPos at byte 56. Both ValueRecords include fields, but only
                                                  // the first glyph's xAdvance contributes to the inter-glyph gap.
        table.extend(words(&[1, 12, 0x17, 0x04, 1, 18]));
        table.extend(words(&[1, 1, 1])); // coverage format 1, glyph 1
        table.extend(words(&[1, 1, 30, 40, -25i16 as u16, 0, 50]));
        table
    }

    fn face(gpos: Vec<u8>) -> SfntFace {
        let bytes = synth_font_with_extra(
            &triangle_glyf(),
            vec![
                (*b"GPOS", gpos),
                (*b"kern", kern_table_format0(&[(1, 1, -70)])),
            ],
        );
        SfntFace::parse(bytes, 0).unwrap()
    }

    #[test]
    fn direct_pair_pos_uses_first_x_advance() {
        assert_eq!(face(gpos_table()).kerning(1, 1), -25);
        let mut non_kern_feature = gpos_table();
        non_kern_feature[32..36].copy_from_slice(b"dist");
        assert_eq!(face(non_kern_feature).kerning(1, 1), -70);
    }

    #[test]
    fn truncated_gpos_and_invalid_nested_offsets_fall_back_to_kern() {
        let valid = gpos_table();
        for len in 0..valid.len() {
            assert_eq!(
                face(valid[..len].to_vec()).kerning(1, 1),
                -70,
                "length {len}"
            );
        }
        for field in [4, 6, 8, 16, 18, 36, 46, 54, 58, 66, 74] {
            let mut bad = valid.clone();
            bad[field..field + 2].copy_from_slice(&u16::MAX.to_be_bytes());
            assert_eq!(face(bad).kerning(1, 1), -70, "field at {field}");
        }
    }

    #[test]
    fn invalid_extension_and_class_matrix_are_rejected() {
        let mut extension = gpos_table();
        extension[48..50].copy_from_slice(&9u16.to_be_bytes());
        extension.splice(56..56, words(&[1, 2, 0, 8]));
        assert_eq!(face(extension.clone()).kerning(1, 1), -25);
        extension[60..64].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(face(extension).kerning(1, 1), -70);

        let mut class_pair = gpos_table();
        class_pair.truncate(56);
        // The declared matrix is too large for the table (and for 32-bit
        // byte arithmetic without checked multiplication).
        class_pair.extend(words(&[2, 16, 4, 0, 16, 16, 0xffff, 0xffff]));
        assert_eq!(face(class_pair).kerning(1, 1), -70);
    }

    #[test]
    fn zero_class_count_falls_back_to_kern() {
        for (rows, cols) in [(0, 1), (1, 0), (0, 0)] {
            let mut class_pair = gpos_table();
            class_pair.truncate(56);
            class_pair.extend(words(&[2, 16, 4, 0, 22, 30, rows, cols]));
            class_pair.extend(words(&[1, 1, 1])); // coverage for glyph 1
            class_pair.extend(words(&[1, 1, 1, 0])); // left class definition
            class_pair.extend(words(&[1, 1, 1, 0])); // right class definition
            assert_eq!(face(class_pair).kerning(1, 1), -70, "{rows} × {cols}");
        }
    }

    #[test]
    fn first_match_in_each_lookup_contributes_even_if_zero() {
        let valid = gpos_table();
        let sub = &valid[56..];
        let mut data = sub.repeat(3);
        let zero = 26;
        data[zero..zero + 2].fill(0);
        let kerning = GposKerning(vec![vec![0, sub.len()], vec![2 * sub.len()]]);
        assert_eq!(kerning.adjustment(&data, 1, 1), -25);
    }
}
