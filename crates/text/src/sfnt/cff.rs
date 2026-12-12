//! Adapter from Skrifa's CFF outlines to the quadratic glyph contract.

use std::ops::Range;

use skrifa::charmap::MappingIndex;
use skrifa::raw::ps::cff::charset::CustomCharset;
use skrifa::raw::ps::cff::dict::{self, Entry};
use skrifa::raw::ps::cff::fd_select::FdSelect;
use skrifa::raw::ps::cff::index::Index;
use skrifa::raw::ps::cff::v1::Cff;
use skrifa::raw::ps::cff::CffFontRef;
use skrifa::raw::ps::cs::{CommandSink, NopFilterSink};
use skrifa::raw::ps::transform::Transform;
use skrifa::raw::types::{Fixed, GlyphId, Tag};
use skrifa::raw::{FontData, FontRead};
use skrifa::FontRef;

use super::{bounds_of, SfntError};
use crate::outline::{GlyphOutline, OutlineCommand};

#[derive(Debug, Clone)]
pub(super) struct CffSource {
    index: u32,
    mapping: MappingIndex,
    glyph_count: u32,
    fd_select: Result<(), SfntError>,
}

impl CffSource {
    pub(super) fn parse(data: &[u8], index: u32) -> Result<Self, SfntError> {
        let font =
            FontRef::from_index(data, index).map_err(|_| SfntError::Malformed("CFF face"))?;
        let cff = Cff::read(cff_data(&font)?).map_err(|_| MALFORMED_CFF_TABLE)?;
        let (glyph_count, fd_select) = inspect_cff(&cff)?;
        let mapping = MappingIndex::new(&font);
        if !mapping.charmap(&font).has_map() {
            return Err(SfntError::UnsupportedCmap);
        }
        Ok(Self {
            index,
            mapping,
            glyph_count,
            fd_select,
        })
    }

    pub(super) fn glyph_index(&self, data: &[u8], ch: char) -> Option<u16> {
        let font = FontRef::from_index(data, self.index).ok()?;
        u16::try_from(self.mapping.charmap(&font).map(ch)?.to_u32()).ok()
    }

    pub(super) fn glyph_outline(
        &self,
        data: &[u8],
        units_per_em: u16,
        glyph_id: u16,
    ) -> Result<GlyphOutline, SfntError> {
        if u32::from(glyph_id) >= self.glyph_count {
            return Err(SfntError::Malformed("CFF glyph"));
        }
        // The source and this lookup share the same immutable font bytes.
        // The constructor reads FDSelect from the CFF suffix, so only call it
        // after checking the result of the section-bounded validation.
        self.fd_select.clone()?;
        let font =
            FontRef::from_index(data, self.index).map_err(|_| SfntError::Malformed("CFF face"))?;
        let data = cff_data(&font)?.as_bytes();
        let cff = CffFontRef::new_cff(data, 0, Some(i32::from(units_per_em)))
            .map_err(|_| MALFORMED_CFF_TABLE)?;
        let glyph_id = GlyphId::new(u32::from(glyph_id));
        let subfont_index = cff.subfont_index(glyph_id).ok_or(MALFORMED_FD_SELECT)?;
        let subfont = cff
            .subfont(subfont_index, &[])
            .map_err(|_| SfntError::Malformed("CFF charstring"))?;
        let mut pen = QuadraticPen {
            commands: Vec::new(),
            current: [0.0, 0.0],
            transform: cff.transform(&subfont, None),
            tolerance: f64::from(units_per_em) * 0.0001,
        };
        // The draw API rounds Type 2 coordinates to integer font units even
        // when drawing unhinted at a scaled size. Evaluate into a fixed-point
        // sink so subdivision sees the full precision of the charstring.
        cff.evaluate_charstring(&subfont, glyph_id, &[], &mut NopFilterSink::new(&mut pen))
            .map_err(|_| SfntError::Malformed("CFF charstring"))?;
        Ok(GlyphOutline {
            units_per_em,
            ink_bounds: bounds_of(&pen.commands),
            commands: pen.commands,
        })
    }
}

const MALFORMED_CFF_TABLE: SfntError = SfntError::Malformed("CFF table");
const MALFORMED_FD_SELECT: SfntError = SfntError::Malformed("CFF FDSelect");

fn cff_data<'a>(font: &FontRef<'a>) -> Result<FontData<'a>, SfntError> {
    font.table_data(Tag::new(b"CFF "))
        .ok_or(MALFORMED_CFF_TABLE)
}

fn inspect_cff(cff: &Cff<'_>) -> Result<(u32, Result<(), SfntError>), SfntError> {
    let data = cff.offset_data();
    let top_dict = cff.top_dicts().get(0).map_err(|_| MALFORMED_CFF_TABLE)?;
    let (mut selector, mut charstrings, mut fd_array, mut charset, mut private) =
        (None, None, None, None, None);
    let mut has_ros = false;
    let mut conflicting_selectors = false;
    let read_index = |offset| Index::new(data.split_off(offset)?.as_bytes(), false).ok();
    // Match the outline reader's eager table checks without reading FDSelect.
    for entry in dict::entries(top_dict, None).flatten() {
        match entry {
            Entry::Ros { .. } => has_ros = true,
            Entry::FdSelectOffset(offset) => {
                conflicting_selectors |= selector.replace(offset).is_some_and(|old| old != offset);
            }
            Entry::CharstringsOffset(offset) => {
                charstrings = read_index(offset).map(|index| (offset, index));
            }
            Entry::FdArrayOffset(offset) => {
                fd_array = read_index(offset).map(|index| (offset, index));
            }
            Entry::Charset(offset) => charset = Some(offset),
            Entry::PrivateDictRange(range) => {
                data.as_bytes()
                    .get(range.clone())
                    .ok_or(MALFORMED_CFF_TABLE)?;
                private = Some(range);
            }
            _ => {}
        }
    }
    let charstrings = charstrings.ok_or(MALFORMED_CFF_TABLE)?;
    if has_ros && fd_array.is_none() {
        return Err(MALFORMED_CFF_TABLE);
    }

    // Keep FDSelect errors on the outline path. The dependency reads each
    // offset it encounters, even if a later entry replaces it or there is
    // no FDArray. Require an unambiguous selector for CID fonts only.
    let fd_select = match (selector, fd_array) {
        (None, None) => Ok(()),
        (Some(start), Some(fd_array)) if !conflicting_selectors => {
            validate_cid_fd_select(cff, start, &charstrings, &fd_array, charset, private)
        }
        _ => Err(MALFORMED_FD_SELECT),
    };
    Ok((charstrings.1.count(), fd_select))
}

fn validate_cid_fd_select(
    cff: &Cff<'_>,
    start: usize,
    (charstrings_start, charstrings): &(usize, Index<'_>),
    (fd_array_start, font_dicts): &(usize, Index<'_>),
    charset: Option<usize>,
    private: Option<Range<usize>>,
) -> Result<(), SfntError> {
    let data = cff.offset_data().as_bytes();
    let mut end = data.len();
    // Structures can be stored in different orders. Reject a selector that
    // starts inside one, and stop at the nearest structure after it.
    let mut bound = |range: Range<usize>| {
        data.get(range.clone()).ok_or(MALFORMED_FD_SELECT)?;
        if range.contains(&start) {
            return Err(MALFORMED_FD_SELECT);
        }
        if !range.is_empty() && range.start > start {
            end = end.min(range.start);
        }
        Ok(())
    };

    let mut prefix_end = cff.header().trailing_data_byte_range().start;
    for index in [
        cff.names(),
        cff.top_dicts(),
        cff.strings(),
        cff.global_subrs(),
    ] {
        prefix_end = index_extent(data, prefix_end, &index.into())?.end;
    }
    bound(0..prefix_end)?;

    bound(index_extent(data, *charstrings_start, charstrings)?)?;
    bound(index_extent(data, *fd_array_start, font_dicts)?)?;
    let glyph_count = charstrings.count();
    if let Some(offset) = charset.filter(|&offset| offset > 2) {
        bound(charset_extent(data, offset, glyph_count)?)?;
    }
    for id in 0..font_dicts.count() {
        let font_dict = font_dicts
            .get(id as usize)
            .map_err(|_| MALFORMED_FD_SELECT)?;
        if let Some(range) = dict::entries(font_dict, None)
            .flatten()
            .filter_map(|entry| match entry {
                Entry::PrivateDictRange(range) => Some(range),
                _ => None,
            })
            .last()
        {
            let dict = data.get(range.clone()).ok_or(MALFORMED_FD_SELECT)?;
            bound(range.clone())?;
            if let Some(relative) = dict::entries(dict, None)
                .flatten()
                .filter_map(|entry| match entry {
                    Entry::SubrsOffset(offset) => Some(offset),
                    _ => None,
                })
                .last()
            {
                let offset = range
                    .start
                    .checked_add(relative)
                    .ok_or(MALFORMED_FD_SELECT)?;
                let suffix = data.get(offset..).ok_or(MALFORMED_FD_SELECT)?;
                let subrs = Index::new(suffix, false).map_err(|_| MALFORMED_FD_SELECT)?;
                bound(index_extent(data, offset, &subrs)?)?;
            }
        }
    }
    if let Some(range) = private {
        bound(range)?;
    }

    let selector = data.get(start..end).ok_or(MALFORMED_FD_SELECT)?;
    validate_fd_select(selector, glyph_count, font_dicts.count())
}

fn index_extent(data: &[u8], start: usize, index: &Index<'_>) -> Result<Range<usize>, SfntError> {
    let size = if let Some(last) = (index.count() as usize).checked_sub(1) {
        index.get(last).map_err(|_| MALFORMED_FD_SELECT)?;
        index.size_in_bytes().map_err(|_| MALFORMED_FD_SELECT)?
    } else {
        2 // An empty CFF1 INDEX stores only the count.
    };
    let end = start.checked_add(size).ok_or(MALFORMED_FD_SELECT)?;
    data.get(start..end).ok_or(MALFORMED_FD_SELECT)?;
    Ok(start..end)
}

fn charset_extent(data: &[u8], start: usize, glyph_count: u32) -> Result<Range<usize>, SfntError> {
    let suffix = data.get(start..).ok_or(MALFORMED_FD_SELECT)?;
    let charset = CustomCharset::read(suffix.into()).map_err(|_| MALFORMED_FD_SELECT)?;
    // The .notdef glyph is implicit in the charset.
    let glyphs = glyph_count.saturating_sub(1);
    let size = match charset {
        CustomCharset::Format0(_) => 1 + 2 * glyphs as usize,
        CustomCharset::Format1(table) => charset_range_size(
            table.ranges().iter().map(|range| u16::from(range.n_left())),
            glyphs,
            3,
        )?,
        CustomCharset::Format2(table) => {
            charset_range_size(table.ranges().iter().map(|range| range.n_left()), glyphs, 4)?
        }
    };
    suffix.get(..size).ok_or(MALFORMED_FD_SELECT)?;
    Ok(start..start + size)
}

fn charset_range_size(
    ranges: impl Iterator<Item = u16>,
    mut glyphs: u32,
    range_size: usize,
) -> Result<usize, SfntError> {
    let mut size = 1;
    let mut ranges = ranges;
    while glyphs != 0 {
        let count = u32::from(ranges.next().ok_or(MALFORMED_FD_SELECT)?) + 1;
        glyphs = glyphs.checked_sub(count).ok_or(MALFORMED_FD_SELECT)?;
        size += range_size;
    }
    Ok(size)
}

fn validate_fd_select(data: &[u8], glyph_count: u32, subfont_count: u32) -> Result<(), SfntError> {
    let fd_select = FdSelect::read(data.into()).map_err(|_| MALFORMED_FD_SELECT)?;
    let valid = match fd_select {
        FdSelect::Format0(table) => table
            .fds()
            .get(..glyph_count as usize)
            .is_some_and(|fds| fds.iter().all(|&fd| u32::from(fd) < subfont_count)),
        FdSelect::Format3(table) => {
            let ranges = table.ranges();
            // Each range ends where the next begins, or at the sentinel.
            ranges.first().is_some_and(|range| range.first() == 0)
                && u32::from(table.sentinel()) == glyph_count
                && ranges
                    .windows(2)
                    .all(|pair| pair[0].first() < pair[1].first())
                && ranges.iter().all(|range| {
                    u32::from(range.first()) < glyph_count && u32::from(range.fd()) < subfont_count
                })
        }
        FdSelect::Format4(_) => false, // Format 4 is defined for CFF2.
    };
    valid.then_some(()).ok_or(MALFORMED_FD_SELECT)
}

type Point = [f64; 2];

struct QuadraticPen {
    commands: Vec<OutlineCommand>,
    current: Point,
    transform: Transform,
    tolerance: f64,
}

impl QuadraticPen {
    fn font_point(&self, x: Fixed, y: Fixed) -> Point {
        let [xx, yx, xy, yy, dx, dy] = self.transform.matrix.elements();
        let (x, y) = (x.to_f64(), y.to_f64());
        // The effective transform stores translation as integer font units
        // and any UPM correction as a scale to 26.6 coordinates.
        let scale = self
            .transform
            .scale
            .map_or(1.0, |scale| scale.to_f64() / 64.0);
        [
            (xx.to_f64() * x + xy.to_f64() * y + f64::from(dx.to_bits())) * scale,
            (yx.to_f64() * x + yy.to_f64() * y + f64::from(dy.to_bits())) * scale,
        ]
    }

    fn approximate_cubic(&mut self, [start, first, second, end]: [Point; 4]) {
        // Match the endpoints and midpoint. Degree-elevating the quadratic
        // gives inner control deltas of ±(P0 - 3P1 + 3P2 - P3) / 6.
        // The convex hull of these deltas bounds the error at every t.
        let delta: Point =
            std::array::from_fn(|i| (start[i] - 3.0 * first[i] + 3.0 * second[i] - end[i]) / 6.0);
        if delta[0].hypot(delta[1]) <= self.tolerance {
            let [cx, cy] = std::array::from_fn::<_, 2, _>(|i| {
                (3.0 * (first[i] + second[i]) - start[i] - end[i]) / 4.0
            });
            self.commands.push(OutlineCommand::QuadTo {
                cx: cx as f32,
                cy: cy as f32,
                x: end[0] as f32,
                y: end[1] as f32,
            });
            return;
        }

        // De Casteljau subdivision reduces each half's error bound by 1/8.
        let a = midpoint(start, first);
        let b = midpoint(first, second);
        let c = midpoint(second, end);
        let left = midpoint(a, b);
        let right = midpoint(b, c);
        let middle = midpoint(left, right);
        self.approximate_cubic([start, a, left, middle]);
        self.approximate_cubic([middle, right, c, end]);
    }
}

fn midpoint(a: Point, b: Point) -> Point {
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}

impl CommandSink for QuadraticPen {
    fn move_to(&mut self, x: Fixed, y: Fixed) {
        self.current = self.font_point(x, y);
        let [x, y] = self.current.map(|coordinate| coordinate as f32);
        self.commands.push(OutlineCommand::MoveTo { x, y });
    }

    fn line_to(&mut self, x: Fixed, y: Fixed) {
        self.current = self.font_point(x, y);
        let [x, y] = self.current.map(|coordinate| coordinate as f32);
        self.commands.push(OutlineCommand::LineTo { x, y });
    }

    fn curve_to(&mut self, cx1: Fixed, cy1: Fixed, cx2: Fixed, cy2: Fixed, x: Fixed, y: Fixed) {
        let end = self.font_point(x, y);
        self.approximate_cubic([
            self.current,
            self.font_point(cx1, cy1),
            self.font_point(cx2, cy2),
            end,
        ]);
        self.current = end;
    }

    fn close(&mut self) {
        self.commands.push(OutlineCommand::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fd_select_is_bounded_before_it_is_read() {
        // A two-glyph CID font with one font dict and a three-byte selector.
        // All offsets fit the single-byte DICT operand encoding (offset + 139).
        let mut data = [
            1, 0, 4, 4, // Header
            0, 0, // Name INDEX
            0, 1, 1, 1, 9, // Top DICT INDEX header
            165, 17, // CharStrings at byte 26
            173, 12, 36, // FDArray at byte 34
            162, 12, 37, // FDSelect at byte 23
            0, 0, 0, 0, // String and Global Subr INDEXes
            0, 0, 0, // FDSelect
            0, 2, 1, 1, 2, 3, 14, 14, // CharStrings INDEX
            0, 1, 1, 1, 1, // FDArray INDEX
        ];
        let inspect = |data: &[u8]| inspect_cff(&Cff::read(data.into()).unwrap());
        assert_eq!(inspect(&data), Ok((2, Ok(()))));

        let mut duplicate = data.to_vec();
        duplicate.splice(16..16, [165, 12, 37]);
        for index in [10, 11, 13, 19] {
            duplicate[index] += 3;
        }
        assert_eq!(inspect(&duplicate), Ok((2, Ok(()))));
        duplicate[16] -= 1; // The earlier selector now points into Global Subrs.
        assert_eq!(inspect(&duplicate), Ok((2, Err(MALFORMED_FD_SELECT))));

        for offset in [22, 24, 26, 34, 39] {
            data[16] = offset + 139;
            // At 24 a suffix read could use the high byte of the CharStrings
            // count as the second selector. At 26 and 34 the format byte
            // itself would come from the next INDEX.
            assert_eq!(
                inspect(&data),
                Ok((2, Err(MALFORMED_FD_SELECT))),
                "offset {offset}"
            );
        }
        data[14] = 37; // A second FDSelect in place of FDArray.
        data[16] = 162;
        assert_eq!(inspect(&data), Ok((2, Err(MALFORMED_FD_SELECT))));
        data[11] = 39 + 139;
        assert_eq!(inspect(&data), Err(MALFORMED_CFF_TABLE));
    }

    #[test]
    fn fd_select_error_precedes_outline_construction() {
        let mut data =
            include_bytes!("../../tests/fixtures/cff/MikuiCIDFixture-Regular.otf").to_vec();
        data[0x0d15] = 1; // Unsupported FDSelect format.
        let source = CffSource::parse(&data, 0).unwrap();
        assert!(source.glyph_index(&data, '𠀋').is_some());

        // Give lookup bytes that cannot construct a face. Its cached CFF
        // diagnostics must come from the preflight, before any reconstruction.
        assert_eq!(source.glyph_outline(&[], 1000, 0), Err(MALFORMED_FD_SELECT));
        assert_eq!(
            source.glyph_outline(&[], 1000, u16::MAX),
            Err(SfntError::Malformed("CFF glyph"))
        );
    }

    #[test]
    fn fd_select_rejects_unsupported_format() {
        assert_eq!(
            validate_fd_select(&[1, 0, 0], 2, 1),
            Err(MALFORMED_FD_SELECT)
        );
    }

    #[test]
    fn fd_select_ranges_must_start_at_glyph_zero() {
        let data = [3, 0, 1, 0, 1, 0, 0, 2];
        assert_eq!(validate_fd_select(&data, 2, 1), Err(MALFORMED_FD_SELECT));
    }

    #[test]
    fn fd_select_coverage_must_fit_the_slice() {
        let format0: &[u8] = &[0, 0, 0];
        let format3: &[u8] = &[3, 0, 1, 0, 0, 0, 0, 2];
        for data in [format0, format3] {
            assert_eq!(validate_fd_select(data, 2, 1), Ok(()));
            assert_eq!(
                validate_fd_select(&data[..data.len() - 1], 2, 1),
                Err(MALFORMED_FD_SELECT)
            );
        }
    }
}
