//! Adapter from Skrifa's CFF outlines to the quadratic glyph contract.

use skrifa::charmap::MappingIndex;
use skrifa::raw::ps::cff::dict::{self, Entry};
use skrifa::raw::ps::cff::fd_select::FdSelect;
use skrifa::raw::ps::cff::v1::Cff;
use skrifa::raw::ps::cff::CffFontRef;
use skrifa::raw::ps::cs::{CommandSink, NopFilterSink};
use skrifa::raw::ps::transform::Transform;
use skrifa::raw::types::{Fixed, GlyphId, Tag};
use skrifa::raw::FontRead;
use skrifa::FontRef;

use super::{bounds_of, SfntError};
use crate::outline::{GlyphOutline, OutlineCommand};

#[derive(Debug, Clone)]
pub(super) struct CffSource {
    index: u32,
    mapping: MappingIndex,
    fd_select: Result<(), SfntError>,
}

impl CffSource {
    pub(super) fn parse(data: &[u8], index: u32, units_per_em: u16) -> Result<Self, SfntError> {
        let font =
            FontRef::from_index(data, index).map_err(|_| SfntError::Malformed("CFF face"))?;
        let cff = Self::outlines(&font, units_per_em)?;
        // Keep FDSelect errors on the outline path, like charstring errors.
        let fd_select = if cff.is_cid() {
            validate_cid_fd_select(&cff)
        } else {
            Ok(())
        };
        let mapping = MappingIndex::new(&font);
        if !mapping.charmap(&font).has_map() {
            return Err(SfntError::UnsupportedCmap);
        }
        Ok(Self {
            index,
            mapping,
            fd_select,
        })
    }

    fn outlines<'a>(font: &FontRef<'a>, units_per_em: u16) -> Result<CffFontRef<'a>, SfntError> {
        let data = font
            .table_data(Tag::new(b"CFF "))
            .ok_or(SfntError::Malformed("CFF table"))?;
        CffFontRef::new_cff(data.as_bytes(), 0, Some(i32::from(units_per_em)))
            .map_err(|_| SfntError::Malformed("CFF table"))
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
        let font =
            FontRef::from_index(data, self.index).map_err(|_| SfntError::Malformed("CFF face"))?;
        let cff = Self::outlines(&font, units_per_em)?;
        let glyph_id = GlyphId::new(u32::from(glyph_id));
        if glyph_id.to_u32() >= cff.num_glyphs() {
            return Err(SfntError::Malformed("CFF glyph"));
        }
        self.fd_select.clone()?;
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

const MALFORMED_FD_SELECT: SfntError = SfntError::Malformed("CFF FDSelect");

fn validate_cid_fd_select(cff: &CffFontRef<'_>) -> Result<(), SfntError> {
    // Skrifa falls back to subfont 0 if its FDSelect parser rejects the table.
    // Read the offset from the same Top DICT to validate the table explicitly.
    let data = cff.data();
    let cff_table = Cff::read(data.into()).map_err(|_| MALFORMED_FD_SELECT)?;
    let top_dict = cff_table
        .top_dicts()
        .get(0)
        .map_err(|_| MALFORMED_FD_SELECT)?;
    let offset = dict::entries(top_dict, None)
        .filter_map(|entry| match entry {
            Ok(Entry::FdSelectOffset(offset)) => Some(offset),
            _ => None,
        })
        .last()
        .ok_or(MALFORMED_FD_SELECT)?;
    let fd_select = data.get(offset..).ok_or(MALFORMED_FD_SELECT)?;
    validate_fd_select(fd_select, cff.num_glyphs(), cff.num_subfonts())
}

fn validate_fd_select(data: &[u8], glyph_count: u32, subfont_count: u16) -> Result<(), SfntError> {
    let fd_select = FdSelect::read(data.into()).map_err(|_| MALFORMED_FD_SELECT)?;
    let valid = match fd_select {
        FdSelect::Format0(table) => table
            .fds()
            .get(..glyph_count as usize)
            .is_some_and(|fds| fds.iter().all(|&fd| u16::from(fd) < subfont_count)),
        FdSelect::Format3(table) => {
            let ranges = table.ranges();
            // Each range ends where the next begins, or at the sentinel.
            ranges.first().is_some_and(|range| range.first() == 0)
                && u32::from(table.sentinel()) == glyph_count
                && ranges
                    .windows(2)
                    .all(|pair| pair[0].first() < pair[1].first())
                && ranges.iter().all(|range| {
                    u32::from(range.first()) < glyph_count && u16::from(range.fd()) < subfont_count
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
    use super::{validate_fd_select, MALFORMED_FD_SELECT};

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
}
