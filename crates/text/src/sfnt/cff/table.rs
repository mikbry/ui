//! Bounds-checked readers for the CFF 1 container: INDEX and DICT data.
//!
//! Every reader returns `None` instead of panicking, and every slice it hands
//! out is a sub-slice of its input, so a malformed offset can never read past
//! the table it came from.

/// A CFF 1 INDEX: a count, an offset array and the objects the offsets cut
/// out of the data that follows.
#[derive(Debug, Clone, Copy)]
pub(super) struct Index<'a> {
    count: u32,
    off_size: usize,
    offsets: &'a [u8],
    objects: &'a [u8],
    size: usize,
}

impl<'a> Index<'a> {
    /// Parse the INDEX that starts at the beginning of `data`.
    ///
    /// The last offset must fit the data. Individual objects are checked when
    /// they are read.
    pub(super) fn parse(data: &'a [u8]) -> Option<Self> {
        let count = u32::from(u16::from_be_bytes(data.get(..2)?.try_into().ok()?));
        if count == 0 {
            // An empty CFF 1 INDEX stores only its count.
            return Some(Self {
                count,
                off_size: 1,
                offsets: &[],
                objects: &[],
                size: 2,
            });
        }
        let off_size = usize::from(*data.get(2)?);
        if !(1..=4).contains(&off_size) {
            return None;
        }
        let offsets_len = (count as usize + 1).checked_mul(off_size)?;
        let objects_start = 3usize.checked_add(offsets_len)?;
        let offsets = data.get(3..objects_start)?;
        let last = read_offset(offsets, off_size, count as usize)?;
        let objects_len = last.checked_sub(1)?;
        let size = objects_start.checked_add(objects_len)?;
        let objects = data.get(objects_start..size)?;
        Some(Self {
            count,
            off_size,
            offsets,
            objects,
            size,
        })
    }

    pub(super) fn count(&self) -> u32 {
        self.count
    }

    /// The INDEX's total size in bytes, from its count to its last object.
    pub(super) fn size(&self) -> usize {
        self.size
    }

    /// Object `index`, or `None` if it is out of range or its offsets are
    /// reversed or past the object data.
    pub(super) fn get(&self, index: usize) -> Option<&'a [u8]> {
        if index >= self.count as usize {
            return None;
        }
        let start = read_offset(self.offsets, self.off_size, index)?;
        let end = read_offset(self.offsets, self.off_size, index + 1)?;
        // Offsets are one-based from the byte before the object data.
        self.objects.get(start.checked_sub(1)?..end.checked_sub(1)?)
    }
}

fn read_offset(offsets: &[u8], off_size: usize, index: usize) -> Option<usize> {
    let bytes = offsets.get(index * off_size..(index + 1) * off_size)?;
    Some(
        bytes
            .iter()
            .fold(0usize, |acc, &b| (acc << 8) | usize::from(b)),
    )
}

/// Most operands a DICT operator can take (Adobe Technical Note 5176).
const MAX_DICT_OPERANDS: usize = 48;

/// The two-byte DICT operators are stored as `0x0c00 | second byte`.
pub(super) const OP_CHARSET: u16 = 15;
pub(super) const OP_CHARSTRINGS: u16 = 17;
pub(super) const OP_PRIVATE: u16 = 18;
pub(super) const OP_SUBRS: u16 = 19;
pub(super) const OP_CHARSTRING_TYPE: u16 = 0x0c06;
pub(super) const OP_FONT_MATRIX: u16 = 0x0c07;
pub(super) const OP_ROS: u16 = 0x0c1e;
pub(super) const OP_FD_ARRAY: u16 = 0x0c24;
pub(super) const OP_FD_SELECT: u16 = 0x0c25;

/// Call `visit` for every operator in a DICT, in order, with its operands.
///
/// Returns `None` if the DICT is truncated or uses a reserved byte. Operators
/// the caller does not know are still visited, so unknown entries are ignored
/// by the caller rather than skipped here.
pub(super) fn visit_dict(data: &[u8], mut visit: impl FnMut(u16, &[f64])) -> Option<()> {
    let mut operands = [0.0f64; MAX_DICT_OPERANDS];
    let mut count = 0;
    let mut pos = 0;
    while pos < data.len() {
        let b0 = data[pos];
        pos += 1;
        let value = match b0 {
            0..=21 => {
                let operator = if b0 == 12 {
                    let b1 = *data.get(pos)?;
                    pos += 1;
                    0x0c00 | u16::from(b1)
                } else {
                    u16::from(b0)
                };
                visit(operator, &operands[..count]);
                count = 0;
                continue;
            }
            28 => {
                let bytes = data.get(pos..pos + 2)?;
                pos += 2;
                f64::from(i16::from_be_bytes([bytes[0], bytes[1]]))
            }
            29 => {
                let bytes = data.get(pos..pos + 4)?;
                pos += 4;
                f64::from(i32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
            }
            30 => read_real(data, &mut pos)?,
            32..=246 => f64::from(b0) - 139.0,
            247..=250 => {
                let b1 = *data.get(pos)?;
                pos += 1;
                f64::from((u16::from(b0) - 247) * 256 + u16::from(b1) + 108)
            }
            251..=254 => {
                let b1 = *data.get(pos)?;
                pos += 1;
                -f64::from((u16::from(b0) - 251) * 256 + u16::from(b1) + 108)
            }
            _ => return None,
        };
        *operands.get_mut(count)? = value;
        count += 1;
    }
    // Operands with no operator are not a complete entry.
    (count == 0).then_some(())
}

/// A packed-nibble real number (DICT operand type 30).
fn read_real(data: &[u8], pos: &mut usize) -> Option<f64> {
    let mut text = String::new();
    loop {
        let byte = *data.get(*pos)?;
        *pos += 1;
        for nibble in [byte >> 4, byte & 0xf] {
            match nibble {
                0..=9 => text.push(char::from(b'0' + nibble)),
                0xa => text.push('.'),
                0xb => text.push('E'),
                0xc => text.push_str("E-"),
                0xe => text.push('-'),
                0xf => return text.parse::<f64>().ok().filter(|v| v.is_finite()),
                _ => return None,
            }
            // No legitimate operand needs this many digits.
            if text.len() > 64 {
                return None;
            }
        }
    }
}

/// An operand that must be a non-negative whole number no larger than
/// `limit`, such as a table offset.
pub(super) fn operand_offset(value: f64, limit: usize) -> Option<usize> {
    (value >= 0.0 && value.fract() == 0.0 && value <= limit as f64).then_some(value as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_reads_objects_and_reports_its_size() {
        let data = [0, 2, 1, 1, 3, 5, b'a', b'b', b'c', b'd', 0xff];
        let index = Index::parse(&data).unwrap();
        assert_eq!(index.count(), 2);
        assert_eq!(index.size(), 10);
        assert_eq!(index.get(0), Some(&b"ab"[..]));
        assert_eq!(index.get(1), Some(&b"cd"[..]));
        assert_eq!(index.get(2), None);
        assert_eq!(Index::parse(&[0, 0]).unwrap().size(), 2);
    }

    #[test]
    fn index_rejects_bad_offsets_and_truncation() {
        assert!(Index::parse(&[0]).is_none());
        assert!(Index::parse(&[0, 1, 0, 1, 2, b'a']).is_none()); // offSize 0
        assert!(Index::parse(&[0, 1, 5, 1, 2, b'a']).is_none()); // offSize 5
        assert!(Index::parse(&[0, 1, 1, 1, 3, b'a']).is_none()); // past the data
        assert!(Index::parse(&[0xff, 0xff, 4, 0, 0]).is_none()); // huge count
                                                                 // Reversed object offsets parse, but the object cannot be read.
        let index = Index::parse(&[0, 2, 1, 2, 1, 2, b'a']).unwrap();
        assert_eq!(index.get(0), None);
        assert_eq!(index.get(1), Some(&b"a"[..]));
        // A zero offset would underflow the one-based adjustment.
        assert!(Index::parse(&[0, 1, 1, 0, 1]).is_some_and(|i| i.get(0).is_none()));
    }

    fn entries(data: &[u8]) -> Option<Vec<(u16, Vec<f64>)>> {
        let mut out = Vec::new();
        visit_dict(data, |op, args| out.push((op, args.to_vec())))?;
        Some(out)
    }

    #[test]
    fn dict_operand_encodings() {
        // 28: i16, 29: i32, 247/251 two-byte integers, 30: real, then ops.
        let data = [
            28, 0x01, 0x00, 17, //
            29, 0, 1, 0, 0, 12, 36, //
            247, 0, 251, 0, 15, //
            30, 0x0a, 0x00, 0x1f, 12, 7,
        ];
        let got = entries(&data).unwrap();
        assert_eq!(got[0], (17, vec![256.0]));
        assert_eq!(got[1], (0x0c24, vec![65536.0]));
        assert_eq!(got[2], (15, vec![108.0, -108.0]));
        assert_eq!(got[3].0, 0x0c07);
        assert_eq!(got[3].1, vec![0.001]);
    }

    #[test]
    fn dict_rejects_malformed_input() {
        assert!(entries(&[28, 0]).is_none()); // truncated operand
        assert!(entries(&[12]).is_none()); // truncated escape
        assert!(entries(&[139]).is_none()); // operand with no operator
        assert!(entries(&[255, 0, 0, 0, 0, 17]).is_none()); // reserved byte
        assert!(entries(&[30, 0xdf, 17]).is_none()); // reserved nibble
        assert!(entries(&[30, 0x1a, 0xaf, 17]).is_none()); // "1.." not a number
        assert!(entries(&[30, 0x12]).is_none()); // unterminated real
        let too_many: Vec<u8> = std::iter::repeat_n(139, MAX_DICT_OPERANDS + 1)
            .chain([17])
            .collect();
        assert!(entries(&too_many).is_none());
    }

    #[test]
    fn offset_operands_must_be_whole_and_in_range() {
        assert_eq!(operand_offset(7.0, 10), Some(7));
        assert_eq!(operand_offset(11.0, 10), None);
        assert_eq!(operand_offset(-1.0, 10), None);
        assert_eq!(operand_offset(1.5, 10), None);
    }
}
