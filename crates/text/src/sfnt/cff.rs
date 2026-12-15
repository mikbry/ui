//! Static CFF outlines converted to the quadratic glyph contract.
//!
//! The container (Adobe Technical Note 5176) and Type 2 charstrings (Technical
//! Note 5177) are decoded here without a font library. The supported subset is
//! static CFF 1 with `CharstringType` 2: name-keyed and CID-keyed fonts, local
//! and global subroutines, FDArray/FDSelect, `FontMatrix`, and `endchar`
//! accented characters over a custom or ISOAdobe charset. CFF2 is rejected
//! before this module is reached.
//!
//! Structure is validated once, when the face is parsed. A malformed FDSelect
//! is recorded rather than raised, so the face still loads and only a glyph
//! that needs the selector fails.

mod charstring;
mod table;

use std::ops::Range;

use self::charstring::{Context, Sink};
use self::table::{
    operand_offset, visit_dict, Index, OP_CHARSET, OP_CHARSTRINGS, OP_CHARSTRING_TYPE, OP_FD_ARRAY,
    OP_FD_SELECT, OP_FONT_MATRIX, OP_PRIVATE, OP_ROS, OP_SUBRS,
};
use super::cmap::UnicodeCmap;
use super::{bounds_of, SfntError, TableRecord};
use crate::outline::{GlyphOutline, OutlineCommand};

const MALFORMED_CFF_TABLE: SfntError = SfntError::Malformed("CFF table");
const MALFORMED_FD_SELECT: SfntError = SfntError::Malformed("CFF FDSelect");
const MALFORMED_CHARSTRING: SfntError = SfntError::Malformed("CFF charstring");

/// `[xx, yx, xy, yy, dx, dy]`, as a DICT `FontMatrix` stores it.
type Matrix = [f64; 6];

#[derive(Debug, Clone)]
pub(super) struct CffSource {
    table: TableRecord,
    cmap: UnicodeCmap,
    layout: Layout,
}

impl CffSource {
    pub(super) fn parse(
        data: &[u8],
        table: TableRecord,
        cmap: TableRecord,
    ) -> Result<Self, SfntError> {
        let bytes = table.slice(data, "CFF table")?;
        let layout = Layout::parse(bytes)?;
        let cmap = UnicodeCmap::select(data, cmap)?;
        Ok(Self {
            table,
            cmap,
            layout,
        })
    }

    pub(super) fn glyph_index(&self, data: &[u8], ch: char) -> Option<u16> {
        u16::try_from(self.cmap.lookup(data, ch)?).ok()
    }

    pub(super) fn glyph_outline(
        &self,
        data: &[u8],
        units_per_em: u16,
        glyph_id: u16,
    ) -> Result<GlyphOutline, SfntError> {
        let layout = &self.layout;
        if u32::from(glyph_id) >= layout.glyph_count {
            return Err(SfntError::Malformed("CFF glyph"));
        }
        // The selector was validated against the table when the face was
        // parsed; report that diagnosis before reading any glyph bytes.
        let subfonts = layout.subfonts.as_ref().map_err(Clone::clone)?;
        let table = self.table.slice(data, "CFF table")?;
        let charstrings = layout.charstrings(table)?;
        let charstring = charstrings
            .get(usize::from(glyph_id))
            .ok_or(MALFORMED_CHARSTRING)?;
        let subfont = subfonts
            .font_for(table, glyph_id)
            .ok_or(MALFORMED_FD_SELECT)?;
        let local_subrs = subfont
            .local_subrs
            .map(|offset| read_index(table, offset).ok_or(MALFORMED_CHARSTRING))
            .transpose()?;
        let seac_component = |code: u8| {
            let gid = layout.glyph_for_standard_code(table, code)?;
            charstrings.get(gid)
        };
        let context = Context {
            global_subrs: read_index(table, layout.global_subrs).ok_or(MALFORMED_CFF_TABLE)?,
            local_subrs,
            seac_component: &seac_component,
        };
        let matrix = effective_matrix(layout.matrix, subfont.matrix, units_per_em);
        if matrix.is_some_and(|m| m.iter().any(|e| !e.is_finite())) {
            return Err(MALFORMED_CFF_TABLE);
        }
        let mut pen = QuadraticPen {
            commands: Vec::new(),
            current: [0.0, 0.0],
            matrix,
            tolerance: f64::from(units_per_em) * 0.0001,
            failed: false,
        };
        charstring::evaluate(&context, charstring, &mut pen).map_err(|_| MALFORMED_CHARSTRING)?;
        // A limit was hit, or a font matrix pushed values out of range.
        if pen.failed || !pen.commands.iter().all(command_is_finite) {
            return Err(MALFORMED_CHARSTRING);
        }
        Ok(GlyphOutline {
            units_per_em,
            ink_bounds: bounds_of(&pen.commands),
            commands: pen.commands,
        })
    }
}

fn command_is_finite(command: &OutlineCommand) -> bool {
    match *command {
        OutlineCommand::MoveTo { x, y } | OutlineCommand::LineTo { x, y } => {
            x.is_finite() && y.is_finite()
        }
        OutlineCommand::QuadTo { cx, cy, x, y } => [cx, cy, x, y].iter().all(|c| c.is_finite()),
        _ => true,
    }
}

fn read_index(table: &[u8], offset: usize) -> Option<Index<'_>> {
    Index::parse(table.get(offset..)?)
}

/// The structure of a CFF table, as offsets into it.
#[derive(Debug, Clone)]
struct Layout {
    glyph_count: u32,
    charstrings: usize,
    global_subrs: usize,
    charset: Charset,
    /// The Top DICT `FontMatrix`.
    matrix: Option<Matrix>,
    /// The subfonts and glyph-to-subfont map, or why they cannot be used.
    subfonts: Result<Subfonts, SfntError>,
}

#[derive(Debug, Clone)]
struct Subfonts {
    select: FdSelect,
    fonts: Vec<Subfont>,
}

#[derive(Debug, Clone)]
struct Subfont {
    /// Offset of the local subroutine INDEX.
    local_subrs: Option<usize>,
    matrix: Option<Matrix>,
}

/// Where each glyph's subfont is stored. Offsets are into the CFF table, to
/// the format byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FdSelect {
    /// A name-keyed font has one subfont.
    Single,
    Format0(usize),
    Format3(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Charset {
    /// 0 is ISOAdobe; 1 and 2 are the Expert sets.
    Predefined(u8),
    Custom(usize),
}

impl Subfonts {
    fn font_for(&self, table: &[u8], glyph: u16) -> Option<&Subfont> {
        let index = match self.select {
            FdSelect::Single => 0,
            FdSelect::Format0(start) => usize::from(*table.get(start + 1 + usize::from(glyph))?),
            FdSelect::Format3(start) => {
                let count = usize::from(super::read_u16(table, start + 1).ok()?);
                let mut found = None;
                for range in 0..count {
                    let at = start + 3 + range * 3;
                    if super::read_u16(table, at).ok()? > glyph {
                        break;
                    }
                    found = Some(usize::from(*table.get(at + 2)?));
                }
                found?
            }
        };
        self.fonts.get(index)
    }
}

impl Layout {
    fn charstrings<'a>(&self, table: &'a [u8]) -> Result<Index<'a>, SfntError> {
        read_index(table, self.charstrings).ok_or(MALFORMED_CFF_TABLE)
    }

    fn parse(data: &[u8]) -> Result<Self, SfntError> {
        // Header: major, minor, hdrSize, offSize.
        let header_size = usize::from(*data.get(2).ok_or(MALFORMED_CFF_TABLE)?);
        if data.first() != Some(&1) || header_size < 4 {
            return Err(MALFORMED_CFF_TABLE);
        }
        let name_end = header_size + index_size(data, header_size)?;
        let top_dicts_at = name_end;
        let top_dicts = read_index(data, top_dicts_at).ok_or(MALFORMED_CFF_TABLE)?;
        let strings_at = top_dicts_at + top_dicts.size();
        let global_subrs = strings_at + index_size(data, strings_at)?;
        read_index(data, global_subrs).ok_or(MALFORMED_CFF_TABLE)?;

        let top_dict = top_dicts.get(0).ok_or(MALFORMED_CFF_TABLE)?;
        let top = TopDict::parse(data, top_dict)?;
        let charstrings = top.charstrings.ok_or(MALFORMED_CFF_TABLE)?;
        let glyph_count = read_index(data, charstrings)
            .ok_or(MALFORMED_CFF_TABLE)?
            .count();
        let fd_array = top
            .fd_array
            .filter(|&offset| read_index(data, offset).is_some());
        if top.has_ros && fd_array.is_none() {
            return Err(MALFORMED_CFF_TABLE);
        }

        // The selector and its subfonts are validated here, but the failure
        // is kept for the glyphs that need them rather than raised.
        let subfonts = match (top.fd_select, fd_array) {
            (None, None) => Subfont::from_private(data, top.private.clone(), None)
                .map_err(|_| MALFORMED_CFF_TABLE)
                .map(|subfont| Subfonts {
                    select: FdSelect::Single,
                    fonts: vec![subfont],
                }),
            (Some(select), Some(fd_array)) if !top.conflicting_selectors => {
                Subfonts::parse_cid(data, select, charstrings, fd_array, &top, glyph_count)
            }
            _ => Err(MALFORMED_FD_SELECT),
        };
        Ok(Self {
            glyph_count,
            charstrings,
            global_subrs,
            charset: top.charset,
            matrix: top.matrix,
            subfonts,
        })
    }

    /// The glyph a Standard Encoding code names, through the font's charset.
    fn glyph_for_standard_code(&self, table: &[u8], code: u8) -> Option<usize> {
        let sid = standard_encoding_sid(code)?;
        let glyph = match self.charset {
            // ISOAdobe lists SIDs 0 to 228 in order.
            Charset::Predefined(0) => (sid <= 228).then_some(usize::from(sid))?,
            Charset::Predefined(_) => return None,
            Charset::Custom(at) => charset_glyph(table, at, self.glyph_count, sid)?,
        };
        (glyph < self.glyph_count as usize).then_some(glyph)
    }
}

/// The size of the INDEX at `offset`.
fn index_size(data: &[u8], offset: usize) -> Result<usize, SfntError> {
    read_index(data, offset)
        .map(|index| index.size())
        .ok_or(MALFORMED_CFF_TABLE)
}

/// The Top DICT entries the outline path needs.
#[derive(Default)]
struct TopDict {
    has_ros: bool,
    charstrings: Option<usize>,
    fd_array: Option<usize>,
    fd_select: Option<usize>,
    conflicting_selectors: bool,
    charset: Charset,
    private: Option<Range<usize>>,
    matrix: Option<Matrix>,
}

impl Default for Charset {
    fn default() -> Self {
        Self::Predefined(0)
    }
}

impl TopDict {
    fn parse(data: &[u8], dict: &[u8]) -> Result<Self, SfntError> {
        let mut top = Self::default();
        let mut bad = false;
        let offset = |args: &[f64]| args.last().and_then(|&v| operand_offset(v, data.len()));
        visit_dict(dict, |operator, args| match operator {
            OP_ROS => top.has_ros = true,
            OP_FD_SELECT => {
                if let Some(offset) = offset(args) {
                    top.conflicting_selectors |= top
                        .fd_select
                        .replace(offset)
                        .is_some_and(|old| old != offset);
                }
            }
            OP_CHARSTRINGS => {
                top.charstrings = offset(args).filter(|&o| read_index(data, o).is_some())
            }
            OP_FD_ARRAY => top.fd_array = offset(args),
            OP_CHARSET => {
                if let Some(offset) = offset(args) {
                    top.charset = match offset {
                        0..=2 => Charset::Predefined(offset as u8),
                        _ => Charset::Custom(offset),
                    };
                }
            }
            OP_PRIVATE => match private_range(data, args) {
                Some(range) => top.private = Some(range),
                None => bad = true,
            },
            OP_FONT_MATRIX => top.matrix = font_matrix(args),
            // Only Type 2 charstrings are supported.
            OP_CHARSTRING_TYPE => bad |= args.last() != Some(&2.0),
            _ => {}
        })
        .ok_or(MALFORMED_CFF_TABLE)?;
        if bad {
            return Err(MALFORMED_CFF_TABLE);
        }
        Ok(top)
    }
}

/// The Private DICT range of a `Private` operator's `[size offset]` operands.
fn private_range(data: &[u8], args: &[f64]) -> Option<Range<usize>> {
    let [size, offset] = *args.last_chunk::<2>()?;
    let start = operand_offset(offset, data.len())?;
    let end = start.checked_add(operand_offset(size, data.len())?)?;
    data.get(start..end)?;
    Some(start..end)
}

fn font_matrix(args: &[f64]) -> Option<Matrix> {
    args.last_chunk::<6>().copied()
}

impl Subfont {
    /// A subfont from its Private DICT: the local subroutine INDEX it names
    /// must exist.
    fn from_private(
        data: &[u8],
        private: Option<Range<usize>>,
        matrix: Option<Matrix>,
    ) -> Result<Self, SfntError> {
        let local_subrs = match private {
            Some(range) => {
                let mut relative = None;
                visit_dict(
                    data.get(range.clone()).ok_or(MALFORMED_CFF_TABLE)?,
                    |op, args| {
                        if op == OP_SUBRS {
                            relative = args.last().copied();
                        }
                    },
                )
                .ok_or(MALFORMED_CFF_TABLE)?;
                match relative {
                    Some(relative) => {
                        let at = range
                            .start
                            .checked_add(
                                operand_offset(relative, data.len()).ok_or(MALFORMED_CFF_TABLE)?,
                            )
                            .ok_or(MALFORMED_CFF_TABLE)?;
                        read_index(data, at).ok_or(MALFORMED_CFF_TABLE)?;
                        Some(at)
                    }
                    None => None,
                }
            }
            None => None,
        };
        Ok(Self {
            local_subrs,
            matrix,
        })
    }
}

impl Subfonts {
    /// Validate a CID-keyed font's FDArray and FDSelect.
    ///
    /// FDSelect is read from a byte range that ends where the next structure
    /// begins. A selector that is too short would otherwise read the bytes of
    /// whatever follows it and use them as subfont numbers.
    fn parse_cid(
        data: &[u8],
        start: usize,
        charstrings_at: usize,
        fd_array_at: usize,
        top: &TopDict,
        glyph_count: u32,
    ) -> Result<Self, SfntError> {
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

        let mut prefix_end = usize::from(data[2]);
        for _ in 0..4 {
            prefix_end = index_extent(data, prefix_end)?.end;
        }
        bound(0..prefix_end)?;
        bound(index_extent(data, charstrings_at)?)?;
        bound(index_extent(data, fd_array_at)?)?;
        if let Charset::Custom(offset) = top.charset {
            bound(charset_extent(data, offset, glyph_count)?)?;
        }

        let font_dicts = read_index(data, fd_array_at).ok_or(MALFORMED_FD_SELECT)?;
        let mut fonts = Vec::new();
        for id in 0..font_dicts.count() as usize {
            let font_dict = font_dicts.get(id).ok_or(MALFORMED_FD_SELECT)?;
            let (mut private, mut matrix) = (None, None);
            visit_dict(font_dict, |op, args| match op {
                OP_PRIVATE => private = Some(private_range(data, args)),
                OP_FONT_MATRIX => matrix = font_matrix(args),
                _ => {}
            })
            .ok_or(MALFORMED_FD_SELECT)?;
            let private = private
                .map(|range| range.ok_or(MALFORMED_FD_SELECT))
                .transpose()?;
            if let Some(range) = &private {
                bound(range.clone())?;
            }
            let subfont =
                Subfont::from_private(data, private, matrix).map_err(|_| MALFORMED_FD_SELECT)?;
            if let Some(at) = subfont.local_subrs {
                bound(index_extent(data, at)?)?;
            }
            fonts.push(subfont);
        }
        if let Some(range) = top.private.clone() {
            bound(range)?;
        }

        let selector = data.get(start..end).ok_or(MALFORMED_FD_SELECT)?;
        validate_fd_select(selector, glyph_count, font_dicts.count())?;
        let select = match selector[0] {
            0 => FdSelect::Format0(start),
            _ => FdSelect::Format3(start),
        };
        Ok(Self { select, fonts })
    }
}

/// The byte range of the INDEX at `start`, requiring its last object to be
/// readable.
fn index_extent(data: &[u8], start: usize) -> Result<Range<usize>, SfntError> {
    let index = read_index(data, start).ok_or(MALFORMED_FD_SELECT)?;
    if let Some(last) = (index.count() as usize).checked_sub(1) {
        index.get(last).ok_or(MALFORMED_FD_SELECT)?;
    }
    Ok(start..start + index.size())
}

/// The byte range of the custom charset at `start`.
fn charset_extent(data: &[u8], start: usize, glyph_count: u32) -> Result<Range<usize>, SfntError> {
    let suffix = data.get(start..).ok_or(MALFORMED_FD_SELECT)?;
    // The .notdef glyph is implicit in the charset.
    let glyphs = glyph_count.saturating_sub(1) as usize;
    let size = match *suffix.first().ok_or(MALFORMED_FD_SELECT)? {
        0 => 1 + 2 * glyphs,
        format @ (1 | 2) => {
            let range_size = 2 + usize::from(format);
            let (mut remaining, mut size) = (glyphs, 1);
            while remaining != 0 {
                let left = if format == 1 {
                    usize::from(*suffix.get(size + 2).ok_or(MALFORMED_FD_SELECT)?)
                } else {
                    usize::from(super::read_u16(suffix, size + 2).map_err(|_| MALFORMED_FD_SELECT)?)
                };
                remaining = remaining.checked_sub(left + 1).ok_or(MALFORMED_FD_SELECT)?;
                size += range_size;
            }
            size
        }
        _ => return Err(MALFORMED_FD_SELECT),
    };
    suffix.get(..size).ok_or(MALFORMED_FD_SELECT)?;
    Ok(start..start + size)
}

/// The glyph a custom charset assigns to string id `sid`.
fn charset_glyph(table: &[u8], start: usize, glyph_count: u32, sid: u16) -> Option<usize> {
    let charset = table.get(start..)?;
    let glyphs = glyph_count.saturating_sub(1) as usize;
    match *charset.first()? {
        0 => (0..glyphs)
            .find_map(|i| (super::read_u16(charset, 1 + 2 * i).ok()? == sid).then_some(i + 1)),
        format @ (1 | 2) => {
            let (mut glyph, mut at) = (1, 1);
            while glyph <= glyphs {
                let first = super::read_u16(charset, at).ok()?;
                let left = if format == 1 {
                    usize::from(*charset.get(at + 2)?)
                } else {
                    usize::from(super::read_u16(charset, at + 2).ok()?)
                };
                let (sid, first) = (usize::from(sid), usize::from(first));
                if (first..=first + left).contains(&sid) {
                    return Some(glyph + sid - first);
                }
                glyph += left + 1;
                at += 2 + usize::from(format);
            }
            None
        }
        _ => None,
    }
}

/// Port of `validate_fd_select`: the selector must cover every glyph and name
/// only subfonts that exist.
fn validate_fd_select(data: &[u8], glyph_count: u32, subfont_count: u32) -> Result<(), SfntError> {
    let valid = match data.first() {
        Some(0) => data
            .get(1..1 + glyph_count as usize)
            .is_some_and(|fds| fds.iter().all(|&fd| u32::from(fd) < subfont_count)),
        Some(3) => 'format3: {
            let Ok(count) = super::read_u16(data, 1) else {
                break 'format3 false;
            };
            let count = usize::from(count);
            let Some(ranges) = data.get(3..3 + count * 3 + 2) else {
                break 'format3 false;
            };
            let (ranges, sentinel) = ranges.split_at(count * 3);
            let first = |i: usize| u16::from_be_bytes([ranges[i * 3], ranges[i * 3 + 1]]);
            // Each range ends where the next begins, or at the sentinel.
            count > 0
                && first(0) == 0
                && u32::from(u16::from_be_bytes([sentinel[0], sentinel[1]])) == glyph_count
                && (1..count).all(|i| first(i - 1) < first(i))
                && (0..count).all(|i| {
                    u32::from(first(i)) < glyph_count
                        && u32::from(ranges[i * 3 + 2]) < subfont_count
                })
        }
        // Format 4 is defined for CFF2.
        _ => false,
    };
    valid.then_some(()).ok_or(MALFORMED_FD_SELECT)
}

/// The string id Standard Encoding gives a character code (Technical Note
/// 5176, Appendix B).
fn standard_encoding_sid(code: u8) -> Option<u16> {
    // Codes 161 and above, in code order. Gaps are unencoded.
    const HIGH: [(u8, u16); 54] = [
        (161, 96),
        (162, 97),
        (163, 98),
        (164, 99),
        (165, 100),
        (166, 101),
        (167, 102),
        (168, 103),
        (169, 104),
        (170, 105),
        (171, 106),
        (172, 107),
        (173, 108),
        (174, 109),
        (175, 110),
        (177, 111),
        (178, 112),
        (179, 113),
        (180, 114),
        (182, 115),
        (183, 116),
        (184, 117),
        (185, 118),
        (186, 119),
        (187, 120),
        (188, 121),
        (189, 122),
        (191, 123),
        (193, 124),
        (194, 125),
        (195, 126),
        (196, 127),
        (197, 128),
        (198, 129),
        (199, 130),
        (200, 131),
        (202, 132),
        (203, 133),
        (205, 134),
        (206, 135),
        (207, 136),
        (208, 137),
        (225, 138),
        (227, 139),
        (232, 140),
        (233, 141),
        (234, 142),
        (235, 143),
        (241, 144),
        (245, 145),
        (248, 146),
        (249, 147),
        (250, 148),
        (251, 149),
    ];
    match code {
        32..=126 => Some(u16::from(code) - 31),
        _ => HIGH
            .binary_search_by_key(&code, |&(c, _)| c)
            .ok()
            .map(|i| HIGH[i].1),
    }
}

/// The matrix that takes charstring units to font units, or `None` when the
/// font declares no `FontMatrix` and its units are used as they are.
///
/// A `FontMatrix` maps to a unit em, so it is scaled by the face's
/// `unitsPerEm`. Both a Top DICT and a font DICT matrix compose.
fn effective_matrix(top: Option<Matrix>, sub: Option<Matrix>, units_per_em: u16) -> Option<Matrix> {
    let matrix = match (top, sub) {
        (Some(top), Some(sub)) => compose(top, sub),
        (Some(matrix), None) | (None, Some(matrix)) => matrix,
        (None, None) => return None,
    };
    let scale = f64::from(units_per_em);
    // 0.001 * 1000 and similar products should be exact.
    Some(matrix.map(|element| {
        let scaled = element * scale;
        let rounded = scaled.round();
        if (scaled - rounded).abs() < 1e-9 {
            rounded
        } else {
            scaled
        }
    }))
}

/// `outer` applied after `inner`.
fn compose(outer: Matrix, inner: Matrix) -> Matrix {
    let [oxx, oyx, oxy, oyy, odx, ody] = outer;
    let [ixx, iyx, ixy, iyy, idx, idy] = inner;
    [
        oxx * ixx + oxy * iyx,
        oyx * ixx + oyy * iyx,
        oxx * ixy + oxy * iyy,
        oyx * ixy + oyy * iyy,
        oxx * idx + oxy * idy + odx,
        oyx * idx + oyy * idy + ody,
    ]
}

type Point = [f64; 2];

/// Deepest cubic subdivision. Each level halves the parameter range and cuts
/// the error bound by 8, so real outlines settle within a handful of levels;
/// this only stops hostile ones. A curve emits at most `2^depth` quadratics.
const MAX_SUBDIVISION_DEPTH: u32 = 12;
/// Most commands one glyph may emit.
const MAX_COMMANDS: usize = 1 << 16;
/// Largest font-unit coordinate, so every `f32` cast stays finite.
const MAX_COORDINATE: f64 = 1.0e9;

struct QuadraticPen {
    commands: Vec<OutlineCommand>,
    current: Point,
    matrix: Option<Matrix>,
    tolerance: f64,
    /// Set when a limit was hit or a coordinate was out of range. Nothing is
    /// emitted afterwards, and the glyph is rejected.
    failed: bool,
}

impl QuadraticPen {
    fn font_point(&self, [x, y]: Point) -> Point {
        match self.matrix {
            None => [x, y],
            Some([xx, yx, xy, yy, dx, dy]) => [xx * x + xy * y + dx, yx * x + yy * y + dy],
        }
    }

    fn valid(point: Point) -> bool {
        point.iter().all(|c| c.abs() <= MAX_COORDINATE)
    }

    fn push(&mut self, command: OutlineCommand) {
        if self.commands.len() >= MAX_COMMANDS {
            self.failed = true;
        } else {
            self.commands.push(command);
        }
    }

    fn approximate_cubic(&mut self, points: [Point; 4], depth: u32) {
        let [start, first, second, end] = points;
        if self.failed {
            return;
        }
        // Rejects NaN and infinity too, which would defeat the tolerance test.
        if !points.into_iter().all(Self::valid) {
            self.failed = true;
            return;
        }
        // Match the endpoints and midpoint. Degree-elevating the quadratic
        // gives inner control deltas of ±(P0 - 3P1 + 3P2 - P3) / 6.
        // The convex hull of these deltas bounds the error at every t.
        let delta: Point =
            std::array::from_fn(|i| (start[i] - 3.0 * first[i] + 3.0 * second[i] - end[i]) / 6.0);
        if depth >= MAX_SUBDIVISION_DEPTH || delta[0].hypot(delta[1]) <= self.tolerance {
            let [cx, cy] = std::array::from_fn::<_, 2, _>(|i| {
                (3.0 * (first[i] + second[i]) - start[i] - end[i]) / 4.0
            });
            self.push(OutlineCommand::QuadTo {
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
        self.approximate_cubic([start, a, left, middle], depth + 1);
        self.approximate_cubic([middle, right, c, end], depth + 1);
    }
}

fn midpoint(a: Point, b: Point) -> Point {
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}

impl Sink for QuadraticPen {
    fn move_to(&mut self, x: f64, y: f64) {
        let point = self.font_point([x, y]);
        if !Self::valid(point) {
            self.failed = true;
        }
        if self.failed {
            return;
        }
        self.current = point;
        let [x, y] = point.map(|coordinate| coordinate as f32);
        self.push(OutlineCommand::MoveTo { x, y });
    }

    fn line_to(&mut self, x: f64, y: f64) {
        let point = self.font_point([x, y]);
        if !Self::valid(point) {
            self.failed = true;
        }
        if self.failed {
            return;
        }
        self.current = point;
        let [x, y] = point.map(|coordinate| coordinate as f32);
        self.push(OutlineCommand::LineTo { x, y });
    }

    fn curve_to(&mut self, c1: Point, c2: Point, end: Point) {
        let end = self.font_point(end);
        self.approximate_cubic(
            [self.current, self.font_point(c1), self.font_point(c2), end],
            0,
        );
        self.current = end;
    }

    fn close(&mut self) {
        if !self.failed {
            self.push(OutlineCommand::Close);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::OutlineBounds;

    // ---- A minimal CFF writer, so each structural case is a few lines. ----

    fn index(objects: &[Vec<u8>]) -> Vec<u8> {
        if objects.is_empty() {
            return vec![0, 0];
        }
        let mut bytes = (objects.len() as u16).to_be_bytes().to_vec();
        bytes.push(2);
        let mut offset = 1u16;
        bytes.extend(offset.to_be_bytes());
        for object in objects {
            offset += object.len() as u16;
            bytes.extend(offset.to_be_bytes());
        }
        bytes.extend(objects.concat());
        bytes
    }

    fn int(value: usize) -> Vec<u8> {
        let mut bytes = vec![29];
        bytes.extend((value as i32).to_be_bytes());
        bytes
    }

    fn real(text: &str) -> Vec<u8> {
        let mut nibbles: Vec<u8> = text
            .chars()
            .map(|c| match c {
                '0'..='9' => c as u8 - b'0',
                '.' => 0xa,
                'E' => 0xb,
                '-' => 0xe,
                _ => unreachable!(),
            })
            .collect();
        nibbles.push(0xf);
        if nibbles.len() % 2 == 1 {
            nibbles.push(0xf);
        }
        std::iter::once(30)
            .chain(nibbles.chunks(2).map(|pair| pair[0] << 4 | pair[1]))
            .collect()
    }

    /// Charstring operands are 3-byte integers.
    fn num(value: i32) -> Vec<u8> {
        let [high, low] = (value as i16).to_be_bytes();
        vec![28, high, low]
    }

    fn cs(args: &[i32], operator: &[u8]) -> Vec<u8> {
        args.iter()
            .flat_map(|&a| num(a))
            .chain(operator.iter().copied())
            .collect()
    }

    const ENDCHAR: u8 = 14;

    /// A closed unit square at `(x, y)` scaled by `size`.
    fn square(x: i32, y: i32, size: i32) -> Vec<u8> {
        [
            cs(&[x, y], &[21]),
            cs(&[size, 0, 0, size], &[5]),
            vec![ENDCHAR],
        ]
        .concat()
    }

    #[derive(Default)]
    struct Font {
        charstrings: Vec<Vec<u8>>,
        global_subrs: Vec<Vec<u8>>,
        local_subrs: Vec<Vec<u8>>,
        matrix: Option<[&'static str; 6]>,
        charset: Option<Vec<u8>>,
        charstring_type: Option<i32>,
    }

    impl Font {
        fn build(&self) -> Vec<u8> {
            let header = [1, 0, 4, 2];
            let names = index(&[b"T".to_vec()]);
            let strings = index(&[]);
            let global = index(&self.global_subrs);
            let charset = self.charset.clone().unwrap_or_default();
            let charstrings = index(&self.charstrings);
            let private = if self.local_subrs.is_empty() {
                Vec::new()
            } else {
                [int(6), vec![19]].concat()
            };
            let local = index(&self.local_subrs);
            let top = |charset_at: usize, charstrings_at: usize, private_at: usize| {
                let mut top = [int(charstrings_at), vec![17]].concat();
                top.extend([int(private.len()), int(private_at), vec![18]].concat());
                if self.charset.is_some() {
                    top.extend([int(charset_at), vec![15]].concat());
                }
                if let Some(matrix) = self.matrix {
                    top.extend(matrix.iter().flat_map(|e| real(e)));
                    top.extend([12, 7]);
                }
                if let Some(kind) = self.charstring_type {
                    top.extend([int(kind as usize), vec![12, 6]].concat());
                }
                index(&[top])
            };
            let top_len = top(0, 0, 0).len();
            let charset_at = header.len() + names.len() + top_len + strings.len() + global.len();
            let charstrings_at = charset_at + charset.len();
            let private_at = charstrings_at + charstrings.len();
            [
                header.to_vec(),
                names,
                top(charset_at, charstrings_at, private_at),
                strings,
                global,
                charset,
                charstrings,
                private,
                local,
            ]
            .concat()
        }
    }

    fn source(font: &[u8]) -> CffSource {
        CffSource {
            table: TableRecord {
                offset: 0,
                length: font.len(),
            },
            cmap: UnicodeCmap::dummy(),
            layout: Layout::parse(font).unwrap(),
        }
    }

    fn outline(font: &[u8], units_per_em: u16, gid: u16) -> Result<GlyphOutline, SfntError> {
        source(font).glyph_outline(font, units_per_em, gid)
    }

    fn points(outline: &GlyphOutline) -> Vec<[f32; 2]> {
        outline
            .commands
            .iter()
            .filter_map(|command| match *command {
                OutlineCommand::MoveTo { x, y } | OutlineCommand::LineTo { x, y } => Some([x, y]),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn local_and_global_subroutines_resolve_with_bias() {
        let font = Font {
            // glyph 1: square from the local subr; glyph 2: from the global.
            charstrings: vec![
                vec![ENDCHAR],
                [cs(&[-107], &[10]), vec![ENDCHAR]].concat(),
                [cs(&[-107], &[29]), vec![ENDCHAR]].concat(),
                [cs(&[-106], &[10]), vec![ENDCHAR]].concat(),
            ],
            global_subrs: vec![[
                square(5, 5, 7)[..square(5, 5, 7).len() - 1].to_vec(),
                vec![11],
            ]
            .concat()],
            local_subrs: vec![
                [
                    square(1, 2, 3)[..square(1, 2, 3).len() - 1].to_vec(),
                    vec![11],
                ]
                .concat(),
                // Subroutine 1 calls the global one.
                [cs(&[-107], &[29]), vec![11]].concat(),
            ],
            ..Font::default()
        }
        .build();
        let local = outline(&font, 1000, 1).unwrap();
        assert_eq!(points(&local), [[1.0, 2.0], [4.0, 2.0], [4.0, 5.0]]);
        let global = outline(&font, 1000, 2).unwrap();
        assert_eq!(points(&global), [[5.0, 5.0], [12.0, 5.0], [12.0, 12.0]]);
        // A local subroutine may call a global one.
        assert_eq!(outline(&font, 1000, 3).unwrap(), global);
        assert_eq!(
            global.ink_bounds,
            OutlineBounds {
                min_x: 5.0,
                min_y: 5.0,
                max_x: 12.0,
                max_y: 12.0
            }
        );
        assert_eq!(
            outline(&font, 1000, 4),
            Err(SfntError::Malformed("CFF glyph"))
        );
    }

    #[test]
    fn missing_subroutines_are_a_typed_error() {
        let font = Font {
            charstrings: vec![vec![ENDCHAR], [cs(&[-107], &[10]), vec![ENDCHAR]].concat()],
            ..Font::default()
        }
        .build();
        assert_eq!(outline(&font, 1000, 1), Err(MALFORMED_CHARSTRING));
    }

    #[test]
    fn font_matrix_is_scaled_to_the_faces_units_per_em() {
        let half = Font {
            charstrings: vec![vec![ENDCHAR], square(100, 200, 40)],
            matrix: Some(["0.0005", "0", "0", "0.0005", "0", "0"]),
            ..Font::default()
        }
        .build();
        // The matrix declares a 2000-unit em.
        assert_eq!(
            points(&outline(&half, 2000, 1).unwrap()),
            [[100.0, 200.0], [140.0, 200.0], [140.0, 240.0]]
        );
        assert_eq!(
            points(&outline(&half, 1000, 1).unwrap()),
            [[50.0, 100.0], [70.0, 100.0], [70.0, 120.0]]
        );
        // A font with no matrix is taken to be in font units already.
        let plain = Font {
            charstrings: vec![vec![ENDCHAR], square(100, 200, 40)],
            ..Font::default()
        }
        .build();
        for upem in [1000, 2048] {
            assert_eq!(
                points(&outline(&plain, upem, 1).unwrap()),
                [[100.0, 200.0], [140.0, 200.0], [140.0, 240.0]]
            );
        }
        // A shear and a translation apply too.
        let skew = Font {
            charstrings: vec![vec![ENDCHAR], square(0, 0, 100)],
            matrix: Some(["0.001", "0", "0.0005", "0.001", "0.01", "0"]),
            ..Font::default()
        }
        .build();
        // x' = x + y/2 + 10 per mille of an em.
        assert_eq!(
            points(&outline(&skew, 1000, 1).unwrap()),
            [[10.0, 0.0], [110.0, 0.0], [160.0, 100.0]]
        );
    }

    #[test]
    fn a_font_matrix_cannot_push_geometry_out_of_range() {
        let font = |matrix| {
            Font {
                charstrings: vec![vec![ENDCHAR], square(100, 200, 40)],
                matrix: Some(matrix),
                ..Font::default()
            }
            .build()
        };
        // Finite in f64 but infinite as f32.
        let huge = font(["1E300", "0", "0", "1E300", "0", "0"]);
        assert_eq!(outline(&huge, 1000, 1), Err(MALFORMED_CHARSTRING));
        // Overflows even in f64 once scaled by the em.
        let overflow = font(["1E308", "0", "0", "1E308", "0", "0"]);
        assert_eq!(outline(&overflow, 2000, 1), Err(MALFORMED_CFF_TABLE));
    }

    fn pen() -> QuadraticPen {
        QuadraticPen {
            commands: Vec::new(),
            current: [0.0, 0.0],
            matrix: None,
            tolerance: 0.1,
            failed: false,
        }
    }

    #[test]
    fn subdivision_depth_is_capped() {
        // A wide, sharp cubic needs far more than the cap to reach the
        // tolerance; it stops at 2^depth quadratics instead.
        let mut pen = pen();
        pen.tolerance = 1.0e-9;
        pen.move_to(0.0, 0.0);
        pen.curve_to([1.0e8, 1.0e8], [-1.0e8, 1.0e8], [1.0e8, 0.0]);
        assert!(!pen.failed);
        assert_eq!(pen.commands.len(), 1 + (1 << MAX_SUBDIVISION_DEPTH));
        // An ordinary curve still subdivides to the tolerance, not the cap.
        let mut pen = self::pen();
        pen.move_to(0.0, 0.0);
        pen.curve_to([0.0, 50.0], [100.0, 50.0], [100.0, 0.0]);
        assert!(!pen.failed);
        assert!(pen.commands.len() > 2 && pen.commands.len() < 64);
    }

    #[test]
    fn command_count_is_capped() {
        let mut pen = pen();
        pen.move_to(0.0, 0.0);
        for _ in 0..64 {
            pen.curve_to([1.0e8, 1.0e8], [-1.0e8, 1.0e8], [1.0e8, 0.0]);
        }
        assert!(pen.failed);
        assert!(pen.commands.len() <= MAX_COMMANDS);
        let before = pen.commands.len();
        pen.line_to(1.0, 1.0);
        pen.close();
        assert_eq!(pen.commands.len(), before);
    }

    #[test]
    fn out_of_range_and_non_finite_coordinates_fail_the_glyph() {
        for bad in [f64::NAN, f64::INFINITY, -f64::INFINITY, 2.0e9] {
            let mut pen = pen();
            pen.move_to(0.0, 0.0);
            // NaN would otherwise defeat the tolerance test and recurse
            // without end.
            pen.curve_to([bad, 0.0], [0.0, 0.0], [1.0, 1.0]);
            assert!(pen.failed, "{bad}");
            let mut pen = self::pen();
            pen.line_to(bad, 0.0);
            assert!(pen.failed, "{bad}");
            let mut pen = self::pen();
            pen.move_to(0.0, bad);
            assert!(pen.failed, "{bad}");
        }
        // inf - inf from a matrix on large coordinates must also stop.
        let mut pen = pen();
        pen.matrix = Some([f64::MAX, 0.0, 0.0, f64::MAX, 0.0, 0.0]);
        pen.move_to(0.0, 0.0);
        pen.curve_to([1.0e9, 0.0], [-1.0e9, 0.0], [1.0, 1.0]);
        assert!(pen.failed);
    }

    #[test]
    fn a_hostile_curve_glyph_is_a_typed_error_and_ordinary_curves_are_unchanged() {
        // The charstring moves the pen by the largest operands, then curves.
        let hostile = [
            cs(&[30000, 30000], &[21]),
            cs(&[30000, -30000, -30000, 30000, 30000, -30000], &[8]),
        ]
        .concat();
        let mut program = vec![vec![ENDCHAR]];
        program.push([hostile.clone(), vec![ENDCHAR]].concat());
        let font = Font {
            charstrings: program,
            matrix: Some(["1E5", "0", "0", "1E5", "0", "0"]),
            ..Font::default()
        }
        .build();
        // Scaled by 1e5 * upem the coordinates leave the supported range.
        assert_eq!(outline(&font, 1000, 1), Err(MALFORMED_CHARSTRING));
        // Without the matrix the same glyph is accepted and bounded.
        let font = Font {
            charstrings: vec![vec![ENDCHAR], [hostile, vec![ENDCHAR]].concat()],
            ..Font::default()
        }
        .build();
        let glyph = outline(&font, 1000, 1).unwrap();
        assert!(glyph.commands.len() <= MAX_COMMANDS);
        assert!(glyph.commands.iter().all(command_is_finite));
    }

    #[test]
    fn standard_encoding_covers_ascii_and_the_accents() {
        assert_eq!(standard_encoding_sid(32), Some(1));
        assert_eq!(standard_encoding_sid(65), Some(34));
        assert_eq!(standard_encoding_sid(126), Some(95));
        assert_eq!(standard_encoding_sid(161), Some(96));
        assert_eq!(standard_encoding_sid(193), Some(124)); // grave
        assert_eq!(standard_encoding_sid(194), Some(125)); // acute
        assert_eq!(standard_encoding_sid(195), Some(126));
        assert_eq!(standard_encoding_sid(192), None); // gaps are unencoded
        assert_eq!(standard_encoding_sid(251), Some(149));
        for unencoded in [0, 31, 127, 128, 160, 176, 252, 255] {
            assert_eq!(standard_encoding_sid(unencoded), None, "{unencoded}");
        }
        // The table is strictly increasing in both code and string id.
        let ids: Vec<u16> = (0..=255).filter_map(standard_encoding_sid).collect();
        assert_eq!(ids, (1..=149).collect::<Vec<_>>());
    }

    #[test]
    fn charsets_map_string_ids_to_glyphs() {
        let glyph = |charset: &[u8], glyph_count, sid| {
            let mut table = vec![0xaa];
            table.extend(charset);
            charset_glyph(&table, 1, glyph_count, sid)
        };
        // Format 0: one string id per glyph after .notdef.
        let format0 = [0, 0, 34, 0, 125, 0, 1];
        assert_eq!(glyph(&format0, 4, 34), Some(1));
        assert_eq!(glyph(&format0, 4, 1), Some(3));
        assert_eq!(glyph(&format0, 4, 2), None);
        // Format 1: ranges with an 8-bit count.
        let format1 = [1, 0, 34, 2, 0, 125, 0];
        assert_eq!(glyph(&format1, 5, 34), Some(1));
        assert_eq!(glyph(&format1, 5, 36), Some(3));
        assert_eq!(glyph(&format1, 5, 37), None);
        assert_eq!(glyph(&format1, 5, 125), Some(4));
        // Format 2: a 16-bit count.
        let format2 = [2, 0, 34, 0, 1, 0, 125, 0, 0];
        assert_eq!(glyph(&format2, 5, 35), Some(2));
        assert_eq!(glyph(&format2, 5, 125), Some(3));
        // A charset cut short or in an unknown format maps nothing.
        assert_eq!(glyph(&format1[..4], 5, 125), None);
        assert_eq!(glyph(&[3, 0, 34], 5, 34), None);
        assert_eq!(charset_glyph(&[], 4, 5, 34), None);
    }

    fn accent_font(charset: Option<Vec<u8>>, first_composite: usize) -> Vec<u8> {
        // Glyphs are indexed so that, with ISOAdobe, string id == glyph id.
        let mut charstrings = vec![vec![ENDCHAR]; first_composite + 1];
        charstrings[usize::from(standard_encoding_sid(b'A').unwrap())] = square(0, 0, 10);
        charstrings[usize::from(standard_encoding_sid(193).unwrap())] = square(0, 0, 4);
        charstrings[first_composite] = cs(&[20, 30, 65, 193], &[ENDCHAR]);
        Font {
            charstrings,
            charset,
            ..Font::default()
        }
        .build()
    }

    #[test]
    fn endchar_accents_resolve_through_isoadobe() {
        let font = accent_font(None, 126);
        let composite = outline(&font, 1000, 126).unwrap();
        // The accent is drawn offset first, then the base.
        assert_eq!(
            points(&composite),
            [
                [20.0, 30.0],
                [24.0, 30.0],
                [24.0, 34.0],
                [0.0, 0.0],
                [10.0, 0.0],
                [10.0, 10.0]
            ]
        );
        assert_eq!(
            composite.ink_bounds,
            OutlineBounds {
                min_x: 0.0,
                min_y: 0.0,
                max_x: 24.0,
                max_y: 34.0
            }
        );
    }

    #[test]
    fn endchar_accents_resolve_through_a_custom_charset() {
        // Glyph 1 is "A" (34), glyph 2 "grave" (124), glyph 3 the composite.
        let mut charstrings = vec![vec![ENDCHAR]; 4];
        charstrings[1] = square(0, 0, 10);
        charstrings[2] = square(0, 0, 4);
        charstrings[3] = cs(&[20, 30, 65, 193], &[ENDCHAR]);
        for charset in [
            vec![0, 0, 34, 0, 124, 0, 1],
            vec![1, 0, 34, 0, 0, 124, 0, 0, 1, 0],
            vec![2, 0, 34, 0, 0, 0, 124, 0, 0, 0, 1, 0, 0],
        ] {
            let font = Font {
                charstrings: charstrings.clone(),
                charset: Some(charset),
                ..Font::default()
            }
            .build();
            assert_eq!(points(&outline(&font, 1000, 3).unwrap()).len(), 6);
        }
        // A component the charset lacks is a typed error, not a panic.
        let font = Font {
            charstrings,
            charset: Some(vec![0, 0, 34, 0, 1, 0, 1]),
            ..Font::default()
        }
        .build();
        assert_eq!(outline(&font, 1000, 3), Err(MALFORMED_CHARSTRING));
        // The Expert charsets are not supported for accents.
        let font = accent_font(None, 126);
        let expert = source(&font);
        assert_eq!(expert.layout.glyph_for_standard_code(&font, 65), Some(34));
        let layout = Layout {
            charset: Charset::Predefined(1),
            ..expert.layout
        };
        assert_eq!(layout.glyph_for_standard_code(&font, 65), None);
    }

    #[test]
    fn unsupported_or_damaged_tables_are_malformed() {
        let good = Font {
            charstrings: vec![vec![ENDCHAR]],
            ..Font::default()
        }
        .build();
        assert!(Layout::parse(&good).is_ok());
        // Charstring type 1 and CFF2's header are outside the subset.
        let type1 = Font {
            charstring_type: Some(1),
            ..Font {
                charstrings: vec![vec![ENDCHAR]],
                ..Font::default()
            }
        }
        .build();
        assert_eq!(Layout::parse(&type1).map(|_| ()), Err(MALFORMED_CFF_TABLE));
        let type2 = Font {
            charstring_type: Some(2),
            charstrings: vec![vec![ENDCHAR]],
            ..Font::default()
        }
        .build();
        assert!(Layout::parse(&type2).is_ok());
        let mut cff2 = good.clone();
        cff2[0] = 2;
        assert_eq!(Layout::parse(&cff2).map(|_| ()), Err(MALFORMED_CFF_TABLE));
        let mut short_header = good.clone();
        short_header[2] = 3;
        assert_eq!(
            Layout::parse(&short_header).map(|_| ()),
            Err(MALFORMED_CFF_TABLE)
        );
        // Every truncation fails cleanly rather than panicking.
        for len in 0..good.len() {
            let _ = Layout::parse(&good[..len]);
        }
    }

    #[test]
    fn local_subroutine_index_must_exist() {
        let mut font = Font {
            charstrings: vec![vec![ENDCHAR], square(0, 0, 1)],
            local_subrs: vec![vec![11]],
            ..Font::default()
        }
        .build();
        assert!(outline(&font, 1000, 1).is_ok());
        // Cut the table before the local subroutines.
        font.truncate(font.len() - 6);
        let layout = Layout::parse(&font).unwrap();
        assert_eq!(layout.subfonts.map(|_| ()), Err(MALFORMED_CFF_TABLE));
        let source = CffSource {
            layout: Layout::parse(&font).unwrap(),
            table: TableRecord {
                offset: 0,
                length: font.len(),
            },
            cmap: UnicodeCmap::dummy(),
        };
        assert_eq!(
            source.glyph_outline(&font, 1000, 1),
            Err(MALFORMED_CFF_TABLE)
        );
    }

    #[test]
    fn fd_select_formats_pick_the_subfont() {
        let fonts = vec![
            Subfont {
                local_subrs: Some(1),
                matrix: None,
            },
            Subfont {
                local_subrs: Some(2),
                matrix: None,
            },
        ];
        let table = [3, 0, 2, 0, 0, 0, 0, 5, 1, 0, 10, 0, 1, 1, 0];
        let ranges = Subfonts {
            select: FdSelect::Format3(0),
            fonts: fonts.clone(),
        };
        let subrs = |glyph| ranges.font_for(&table, glyph).map(|f| f.local_subrs);
        assert_eq!(subrs(0), Some(Some(1)));
        assert_eq!(subrs(4), Some(Some(1)));
        assert_eq!(subrs(5), Some(Some(2)));
        assert_eq!(subrs(9), Some(Some(2)));
        let direct = Subfonts {
            select: FdSelect::Format0(0),
            fonts: fonts.clone(),
        };
        // Byte 0 is the format; the glyph's byte follows it.
        let table = [0, 1, 0, 1, 5];
        assert_eq!(
            direct.font_for(&table, 0).map(|f| f.local_subrs),
            Some(Some(2))
        );
        assert_eq!(
            direct.font_for(&table, 1).map(|f| f.local_subrs),
            Some(Some(1))
        );
        // A subfont number past the array, or a glyph past the data.
        assert!(direct.font_for(&table, 3).is_none());
        assert!(direct.font_for(&table, 4).is_none());
        // Names for glyphs before the first range cannot occur in a valid
        // selector, but must not select a font.
        let late = Subfonts {
            select: FdSelect::Format3(0),
            fonts,
        };
        assert!(late.font_for(&[3, 0, 1, 0, 3, 0, 0, 9], 1).is_none());
    }

    // ---- FDSelect bounds (CID-keyed fonts). ----

    fn inspect(data: &[u8]) -> Result<(u32, Result<(), SfntError>), SfntError> {
        let layout = Layout::parse(data)?;
        Ok((layout.glyph_count, layout.subfonts.map(|_| ())))
    }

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
    fn fd_select_ranges_must_start_at_glyph_zero() {
        let data = [3, 0, 1, 0, 1, 0, 0, 2];
        assert_eq!(validate_fd_select(&data, 2, 1), Err(MALFORMED_FD_SELECT));
    }

    #[test]
    fn fd_select_rejects_unsupported_format() {
        assert_eq!(
            validate_fd_select(&[1, 0, 0], 2, 1),
            Err(MALFORMED_FD_SELECT)
        );
        assert_eq!(validate_fd_select(&[], 2, 1), Err(MALFORMED_FD_SELECT));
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

    #[test]
    fn fd_select_names_only_existing_subfonts() {
        assert_eq!(validate_fd_select(&[0, 0, 1], 2, 2), Ok(()));
        assert_eq!(
            validate_fd_select(&[0, 0, 2], 2, 2),
            Err(MALFORMED_FD_SELECT)
        );
        assert_eq!(
            validate_fd_select(&[3, 0, 1, 0, 0, 2, 0, 2], 2, 2),
            Err(MALFORMED_FD_SELECT)
        );
        // Ranges must ascend and stay below the glyph count.
        assert_eq!(
            validate_fd_select(&[3, 0, 2, 0, 0, 0, 0, 0, 1, 0, 2], 2, 1),
            Err(MALFORMED_FD_SELECT)
        );
        assert_eq!(
            validate_fd_select(&[3, 0, 2, 0, 0, 0, 0, 2, 0, 0, 2], 2, 1),
            Err(MALFORMED_FD_SELECT)
        );
        assert_eq!(
            validate_fd_select(&[3, 0, 2, 0, 0, 0, 0, 1, 0, 0, 3], 2, 1),
            Err(MALFORMED_FD_SELECT)
        );
    }

    #[test]
    fn fd_select_error_precedes_outline_construction() {
        let mut data =
            include_bytes!("../../tests/fixtures/cff/MikuiCIDFixture-Regular.otf").to_vec();
        data[0x0d15] = 1; // Unsupported FDSelect format.
        let face = crate::sfnt::SfntFace::parse(std::sync::Arc::from(&data[..]), 0).unwrap();
        let gid = face.glyph_index('𠀋').unwrap();
        // The diagnosis is cached from parsing, and out-of-range ids still
        // report their own error first.
        assert_eq!(
            face.glyph_outline(gid),
            Err(SfntError::Malformed("CFF FDSelect"))
        );
        assert_eq!(
            face.glyph_outline(face.num_glyphs()),
            Err(SfntError::GlyphOutOfRange(face.num_glyphs()))
        );
    }
}
