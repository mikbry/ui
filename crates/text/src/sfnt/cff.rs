//! Adapter from Skrifa's CFF outlines to the quadratic glyph contract.

use skrifa::charmap::MappingIndex;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlineGlyphCollection, OutlineGlyphFormat, OutlinePen};
use skrifa::raw::types::GlyphId;
use skrifa::FontRef;

use super::{bounds_of, SfntError};
use crate::outline::{GlyphOutline, OutlineCommand};

#[derive(Debug, Clone)]
pub(super) struct CffSource {
    index: u32,
    mapping: MappingIndex,
}

impl CffSource {
    pub(super) fn parse(data: &[u8], index: u32) -> Result<Self, SfntError> {
        let font =
            FontRef::from_index(data, index).map_err(|_| SfntError::Malformed("CFF face"))?;
        Self::outlines(&font)?;
        let mapping = MappingIndex::new(&font);
        if !mapping.charmap(&font).has_map() {
            return Err(SfntError::UnsupportedCmap);
        }
        Ok(Self { index, mapping })
    }

    fn outlines<'a>(font: &FontRef<'a>) -> Result<OutlineGlyphCollection<'a>, SfntError> {
        OutlineGlyphCollection::with_format(font, OutlineGlyphFormat::Cff)
            .ok_or(SfntError::Malformed("CFF table"))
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
        let glyph = Self::outlines(&font)?
            .get(GlyphId::new(u32::from(glyph_id)))
            .ok_or(SfntError::Malformed("CFF glyph"))?;
        let mut pen = QuadraticPen {
            commands: Vec::new(),
            current: [0.0, 0.0],
            tolerance: f64::from(units_per_em) * 0.0001,
        };
        glyph
            .draw(
                DrawSettings::unhinted(Size::unscaled(), LocationRef::default()),
                &mut pen,
            )
            .map_err(|_| SfntError::Malformed("CFF charstring"))?;
        Ok(GlyphOutline {
            units_per_em,
            ink_bounds: bounds_of(&pen.commands),
            commands: pen.commands,
        })
    }
}

type Point = [f64; 2];

struct QuadraticPen {
    commands: Vec<OutlineCommand>,
    current: Point,
    tolerance: f64,
}

impl QuadraticPen {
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
            self.quad_to(cx as f32, cy as f32, end[0] as f32, end[1] as f32);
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

impl OutlinePen for QuadraticPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.commands.push(OutlineCommand::MoveTo { x, y });
        self.current = [f64::from(x), f64::from(y)];
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.commands.push(OutlineCommand::LineTo { x, y });
        self.current = [f64::from(x), f64::from(y)];
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.commands.push(OutlineCommand::QuadTo { cx, cy, x, y });
        self.current = [f64::from(x), f64::from(y)];
    }

    fn curve_to(&mut self, cx1: f32, cy1: f32, cx2: f32, cy2: f32, x: f32, y: f32) {
        self.approximate_cubic([
            self.current,
            [f64::from(cx1), f64::from(cy1)],
            [f64::from(cx2), f64::from(cy2)],
            [f64::from(x), f64::from(y)],
        ]);
    }

    fn close(&mut self) {
        self.commands.push(OutlineCommand::Close);
    }
}
