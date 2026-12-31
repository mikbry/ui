//! Guarded conversion into the existing retained-run measurement contract.
//! No `ShapedText` conversion: that format cannot retain mark offsets.

use std::{num::NonZeroUsize, ops::Range};

use super::{shape_latin_span, ShapeError};
use crate::bidi::BaseDirection;
use crate::{
    CompositeTextSystem, GlyphFormat, HintingMode, LayoutGlyph, LayoutSpec, TextAlign, TextLayout,
    TextRenderClass, TextSystem,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LatinLayoutError {
    #[error("unsupported single-span layout configuration")]
    Spec,
    #[error("wrapping widths and line limits are not supported")]
    Wrapping,
    #[error(transparent)]
    Shape(#[from] ShapeError),
    #[error("expected one nonempty, ordered LTR outline face with valid metrics")]
    Geometry,
}

/// Immutable retained geometry. Byte and scalar ranges refer to the exact
/// original input, including internally normalized sequences and ligatures.
/// This is neither an editing map nor permission to break inside a cluster.
#[derive(Debug)]
pub struct LatinLayout {
    source: String,
    ranges: Vec<(Range<usize>, Range<usize>)>,
    measured: TextLayout,
}

impl LatinLayout {
    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn source_ranges(&self) -> &[(Range<usize>, Range<usize>)] {
        &self.ranges
    }

    pub fn measured(&self) -> &TextLayout {
        &self.measured
    }
}

/// Shape the selected face once, without fallback candidates or registry
/// mutation. Reject *every* width (even a fitting width), line limit, alignment,
/// hint, generation, variation or synthesis assumption outside this seam.
/// `max_clusters` only partitions already shaped clusters for retained storage.
/// Paint consumers must separately preflight their extraction lane and reject
/// clipping: logical advances do not bound mark/ligature ink.
pub fn layout_latin_span(
    system: &CompositeTextSystem,
    source: &str,
    spec: &LayoutSpec,
    max_width_px: Option<f32>,
    max_clusters: NonZeroUsize,
) -> Result<LatinLayout, LatinLayoutError> {
    // Text of this seam is placed as it is written.
    if spec.base_direction == BaseDirection::Rtl {
        return Err(LatinLayoutError::Spec);
    }
    validate_spec(spec, max_width_px)?;
    let line = shape_latin_span(system, source, spec.font_size_px, &[spec.font_id])?;
    if line.clusters().is_empty() {
        return Err(LatinLayoutError::Geometry);
    }
    // Reuse the selected provider's baseline/leading policy, never its source
    // geometry or fallback metrics. A single verified U+0020 supplies metrics.
    let template = metrics_template(system, spec)?;
    // One explicit original-UTF-8 -> legacy-scalar mapping per cluster.
    // Every glyph in a merged cluster carries its original scalar START;
    // ranges retain its full extent. Never use a glyph ordinal as a source ID.
    let ranges: Vec<_> = line
        .clusters()
        .iter()
        .enumerate()
        .map(|(i, c)| {
            (
                c.bytes.clone(),
                line.scalar_range(i).expect("validated cluster"),
            )
        })
        .collect();
    let placed = line.place();
    let mut runs = Vec::new();
    for planned in line.uniform_runs(max_clusters) {
        let mut run = template.clone();
        run.origin_x_px = placed[planned.cluster_range().start].left_px;
        run.glyphs.clear();
        for i in planned.cluster_range() {
            let cluster = &line.clusters()[i];
            if cluster.font_id != spec.font_id
                || cluster.render_class != template.render_class
                || cluster.direction != super::super::Direction::Ltr
                || placed[i].logical_index != i
                || cluster.glyphs.is_empty()
            {
                return Err(LatinLayoutError::Geometry);
            }
            let mut pen = placed[i].left_px;
            for glyph in &cluster.glyphs {
                run.glyphs.push(LayoutGlyph {
                    glyph_id: glyph.glyph_id,
                    x_px: pen - run.origin_x_px,
                    y_px: 0.0,
                    x_advance_px: glyph.advance_px,
                    x_offset_px: glyph.offset_x_px,
                    // Sole y-down -> legacy y-up offset conversion. Paint
                    // subtracts this once; offsets never enter measurement.
                    y_offset_px: -glyph.offset_y_px,
                    cluster: ranges[i].1.start as u32, // source <= 4096 bytes
                    subpixel_variant: 0,
                    format: GlyphFormat::Alpha,
                    fallback_char: None,
                });
                pen += glyph.advance_px;
            }
        }
        runs.push(run);
    }
    Ok(LatinLayout {
        source: source.to_owned(),
        ranges,
        measured: TextLayout::from_runs(runs, spec),
    })
}

// The bidi bridge deliberately shares the Latin seam's refusal and metric policy.
pub(super) fn validate_spec(
    spec: &LayoutSpec,
    max_width_px: Option<f32>,
) -> Result<(), LatinLayoutError> {
    if max_width_px.is_some() || spec.max_lines.is_some() {
        return Err(LatinLayoutError::Wrapping);
    }
    if spec.align != TextAlign::Start
        || spec.hinting != HintingMode::None
        || spec.font_generation != 0
        || !spec.variations.is_empty()
        || spec.synthesis_flags != 0
        || !spec.line_height_px.is_finite()
        || !(1.0..=16384.0).contains(&spec.line_height_px)
    {
        return Err(LatinLayoutError::Spec);
    }
    Ok(())
}

pub(super) fn metrics_template(
    system: &CompositeTextSystem,
    spec: &LayoutSpec,
) -> Result<crate::LayoutRun, LatinLayoutError> {
    let templates = system.layout(" ", spec, None);
    let [template] = templates.as_slice() else {
        return Err(LatinLayoutError::Geometry);
    };
    if template.font_id != spec.font_id
        || template.render_class != TextRenderClass::Slug
        || template.origin_x_px != 0.0
        || template.line_ascent_px < 0.0
        || template.line_descent_px < 0.0
        || template.line_ascent_px + template.line_descent_px <= 0.0
        || ![
            template.origin_y_px,
            template.line_y_baseline_px,
            template.line_ascent_px,
            template.line_descent_px,
        ]
        .iter()
        .all(|v| v.is_finite())
    {
        return Err(LatinLayoutError::Geometry);
    }
    Ok(template.clone())
}
