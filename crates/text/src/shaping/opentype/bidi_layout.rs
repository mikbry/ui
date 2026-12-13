//! One bounded paragraph converted to the existing retained-run contract.

use std::ops::Range;

use super::bidi::{plan_bidi_text, BidiPlan, ParagraphDirection};
use super::layout::{metrics_template, validate_spec};
use super::{LatinLayoutError, ShapeError};
use crate::{CompositeTextSystem, GlyphFormat, LayoutGlyph, LayoutSpec, TextLayout};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BidiLayoutError {
    #[error(transparent)]
    Layout(#[from] LatinLayoutError),
    #[error(transparent)]
    Shape(#[from] ShapeError),
    #[error("expected one nonempty paragraph without paragraph separators")]
    Paragraph,
}

/// The exact planner output plus retained geometry, with logical UTF-8/scalar
/// ranges and physical paint order. Neither mapping is an editing/wrapping map.
#[derive(Debug)]
pub struct BidiLayout {
    plan: BidiPlan,
    ranges: Vec<(Range<usize>, Range<usize>)>,
    measured: TextLayout,
}

impl BidiLayout {
    pub fn plan(&self) -> &BidiPlan {
        &self.plan
    }

    pub fn source(&self) -> &str {
        self.plan.source()
    }

    pub fn source_ranges(&self) -> &[(Range<usize>, Range<usize>)] {
        &self.ranges
    }

    pub fn measured(&self) -> &TextLayout {
        &self.measured
    }
}

/// Explicit opt-in; no `TextSystem` provider changes. Reuses the Latin bridge's
/// spec/width guards and selected face's baseline policy. `candidates`, rather
/// than `spec.font_id`, selects the whole-input face; all other spec fields
/// apply normally. No automatic fallback chain, wrapping or paragraph layout.
///
/// The planner shapes once. This conversion uses its visual cluster order,
/// preserves glyph order inside each cluster and converts y-down offsets once.
/// Invisible controls retain source ranges but emit no glyph. Paint consumers
/// must preflight outlines/ink and reject clipping separately.
pub fn layout_bidi_line(
    system: &CompositeTextSystem,
    source: &str,
    spec: &LayoutSpec,
    max_width_px: Option<f32>,
    candidates: &[crate::FontId],
    direction: ParagraphDirection,
) -> Result<BidiLayout, BidiLayoutError> {
    validate_spec(spec, max_width_px)?;
    let plan = plan_bidi_text(system, source, spec.font_size_px, candidates, direction)?;
    if plan.paragraphs().len() != 1 || source.contains(['\n', '\r', '\u{2029}']) {
        return Err(BidiLayoutError::Paragraph);
    }
    let selected = plan.clusters()[0].font_id;
    let selected_spec = LayoutSpec {
        font_id: selected,
        ..spec.clone()
    };
    let mut run = metrics_template(system, &selected_spec)?;
    run.glyphs.clear();
    let mut scalar = 0;
    let ranges: Vec<_> = plan
        .clusters()
        .iter()
        .map(|c| {
            let start = scalar;
            scalar += source[c.bytes.clone()].chars().count();
            (c.bytes.clone(), start..scalar)
        })
        .collect();
    for placed in plan.place_paragraph(0).expect("one paragraph") {
        let cluster = &plan.clusters()[placed.logical_index];
        if cluster.font_id != selected || cluster.render_class != run.render_class {
            return Err(LatinLayoutError::Geometry.into());
        }
        let mut pen = placed.left_px;
        for glyph in &cluster.glyphs {
            run.glyphs.push(LayoutGlyph {
                glyph_id: glyph.glyph_id,
                x_px: pen,
                y_px: 0.0,
                x_advance_px: glyph.advance_px,
                x_offset_px: glyph.offset_x_px,
                y_offset_px: -glyph.offset_y_px,
                cluster: ranges[placed.logical_index].1.start as u32,
                subpixel_variant: 0,
                format: GlyphFormat::Alpha,
                fallback_char: None,
            });
            pen += glyph.advance_px;
        }
    }
    if run.glyphs.is_empty() {
        return Err(LatinLayoutError::Geometry.into());
    }
    let measured = TextLayout::from_runs(vec![run], &selected_spec);
    Ok(BidiLayout {
        plan,
        ranges,
        measured,
    })
}
