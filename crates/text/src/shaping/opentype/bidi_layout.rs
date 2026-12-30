//! One bounded paragraph converted to the existing retained-run contract.

use std::collections::VecDeque;
use std::ops::Range;
use std::sync::{Arc, Mutex};

use super::bidi::{plan_bidi_label, plan_bidi_text, BidiPlan, ParagraphDirection};
use super::bidi_wrap::wrap_bidi_label;
use super::layout::{metrics_template, validate_spec};
use super::{LatinLayoutError, ShapeError, MAX_CANDIDATES, MAX_SOURCE_BYTES};
use crate::bidi::{BaseDirection, BidiInfo};
use crate::shaping::SourceCluster;
use crate::{
    CompositeTextSystem, FontId, GlyphFormat, LayoutGlyph, LayoutRun, LayoutSpec, PartLayout,
    TextAlign, TextCluster, TextLayout,
};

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
    let direction = match direction {
        ParagraphDirection::Auto => spec.base_direction.into(),
        given => given,
    };
    let plan = plan_bidi_text(system, source, spec.font_size_px, candidates, direction)?;
    // The selected face, not `spec.font_id`, sets the metrics.
    let selected = plan.clusters().first().map_or(spec.font_id, |c| c.font_id);
    layout_plan(system, source, spec, selected, plan)
}

const LABEL_CACHE_CAPACITY: usize = 32;
const MAX_CACHED_LABEL_BYTES: usize = 512;

/// The glyphs of a label and the source clusters they stand for.
#[derive(Clone)]
pub(crate) struct ShapedLabel {
    layout: Arc<TextLayout>,
    clusters: Arc<[TextCluster]>,
}

struct CachedLabel {
    source: Box<str>,
    base: BaseDirection,
    font: FontId,
    size: u32,
    line_height: u32,
    width: Option<u32>,
    /// Of a part of a longer source, which gives its direction.
    levels: Option<Box<[u8]>>,
    layout: Option<ShapedLabel>,
}

impl CachedLabel {
    fn matches(
        &self,
        source: &str,
        spec: &LayoutSpec,
        width: Option<u32>,
        levels: Option<&[u8]>,
    ) -> bool {
        self.source.as_ref() == source
            && self.base == spec.base_direction
            && self.levels.as_deref() == levels
            && self.font == spec.font_id
            && self.size == spec.font_size_px.to_bits()
            && self.line_height == spec.line_height_px.to_bits()
            && self.width == width
    }
}

/// The renderer measures labels without a width, then paints the same glyphs
/// into bounded boxes. Cache their intrinsic geometry so width, alignment and
/// repaint frequency do not re-run the shaper. Font registry changes clear it.
#[derive(Default)]
pub(crate) struct BidiLabelCache {
    entries: Mutex<VecDeque<CachedLabel>>,
}

impl BidiLabelCache {
    pub(crate) fn clear(&mut self) {
        self.entries
            .get_mut()
            .expect("bidi label cache poisoned")
            .clear();
    }

    pub(crate) fn layout(
        &self,
        system: &CompositeTextSystem,
        source: &str,
        spec: &LayoutSpec,
        width: Option<f32>,
    ) -> Option<(Vec<LayoutRun>, Arc<[TextCluster]>)> {
        if source.len() > MAX_SOURCE_BYTES
            || !source
                .chars()
                .any(|ch| matches!(ch, '\u{0590}'..='\u{06ff}'))
            || source.contains(['\n', '\r', '\u{2029}'])
        {
            return None;
        }
        let intrinsic = LayoutSpec {
            align: TextAlign::Start,
            max_lines: None,
            ..spec.clone()
        };
        validate_spec(&intrinsic, None).ok()?;
        let mut shaped = self.intrinsic(system, source, &intrinsic, None)?;
        let width = width.filter(|width| width.is_finite() && *width > 0.0);
        if let Some(width) = width.filter(|width| *width < shaped.layout.logical_width_px) {
            if spec.max_lines == Some(1) {
                return None;
            }
            shaped = self.cached(source, &intrinsic, Some(width.to_bits()), None, || {
                layout_wrapped(system, source, &intrinsic, width)
            })?;
        }
        let measured = &shaped.layout;
        if spec
            .max_lines
            .is_some_and(|limit| measured.lines.len() > limit)
        {
            return None;
        }
        let mut runs = measured.runs.clone();
        if let Some(width) = width {
            for run in &mut runs {
                // A line holds a run for each of its faces, on one baseline.
                let line = measured
                    .lines
                    .iter()
                    .find(|line| line.baseline_px == run.line_y_baseline_px)?;
                let spare = (width - line.width_px).max(0.0);
                run.origin_x_px += match spec.align {
                    TextAlign::Start => 0.0,
                    TextAlign::Center => spare * 0.5,
                    TextAlign::End => spare,
                };
            }
        }
        Some((runs, shaped.clusters))
    }

    /// The styled parts of `source`, each shaped with the levels it has there.
    /// `None` if a part cannot be shaped.
    pub(crate) fn layout_parts(
        &self,
        system: &CompositeTextSystem,
        source: &str,
        base: BaseDirection,
        parts: &[(Range<usize>, LayoutSpec)],
    ) -> Option<Vec<PartLayout>> {
        let bidi = BidiInfo::new(source, base);
        parts
            .iter()
            .map(|(range, spec)| {
                validate_spec(spec, None).ok()?;
                let levels = &bidi.levels()[range.clone()];
                let part = &source[range.clone()];
                let shaped = self.intrinsic(system, part, spec, Some(levels))?;
                Some((shaped.layout.runs.clone(), shaped.clusters))
            })
            .collect()
    }

    fn intrinsic(
        &self,
        system: &CompositeTextSystem,
        source: &str,
        spec: &LayoutSpec,
        levels: Option<&[u8]>,
    ) -> Option<ShapedLabel> {
        self.cached(source, spec, None, levels, || {
            let candidates = candidates(system, spec.font_id);
            let size = spec.font_size_px;
            let plan = plan_bidi_label(
                system,
                source,
                size,
                &candidates,
                spec.base_direction.into(),
                levels,
            )
            .ok()?;
            let layout = layout_plan(system, source, spec, spec.font_id, plan).ok()?;
            let clusters = line_clusters(&layout);
            Some(ShapedLabel {
                layout: Arc::new(layout.measured),
                clusters,
            })
        })
    }

    fn cached(
        &self,
        source: &str,
        spec: &LayoutSpec,
        width: Option<u32>,
        levels: Option<&[u8]>,
        shape: impl FnOnce() -> Option<ShapedLabel>,
    ) -> Option<ShapedLabel> {
        if source.len() > MAX_CACHED_LABEL_BYTES {
            return shape();
        }
        let mut entries = self.entries.lock().expect("bidi label cache poisoned");
        if let Some(entry) = entries
            .iter()
            .find(|entry| entry.matches(source, spec, width, levels))
        {
            return entry.layout.clone();
        }
        // `layout_plan` only asks the provider for space metrics. That call
        // has no RTL text, so it leaves this path before acquiring the lock.
        let layout = shape();
        if entries.len() == LABEL_CACHE_CAPACITY {
            entries.pop_front();
        }
        entries.push_back(CachedLabel {
            source: source.into(),
            base: spec.base_direction,
            font: spec.font_id,
            size: spec.font_size_px.to_bits(),
            line_height: spec.line_height_px.to_bits(),
            width,
            levels: levels.map(Into::into),
            layout: layout.clone(),
        });
        layout
    }
}

fn layout_wrapped(
    system: &CompositeTextSystem,
    source: &str,
    spec: &LayoutSpec,
    width: f32,
) -> Option<ShapedLabel> {
    let candidates = candidates(system, spec.font_id);
    let plan = wrap_bidi_label(
        system,
        source,
        spec.font_size_px,
        &candidates,
        spec.base_direction.into(),
        width,
    )
    .ok()?;
    let template = metrics_template(system, spec).ok()?;
    let mut runs = Vec::new();
    let mut clusters = Vec::new();
    // LayoutRun::cluster uses scalar indices, whereas the planner records UTF-8 bytes.
    let mut scalars = vec![0; source.len()];
    for (index, (byte, _)) in source.char_indices().enumerate() {
        scalars[byte] = index as u32;
    }
    for (index, line) in plan.lines().iter().enumerate() {
        let bytes = line.bytes();
        let visible_end = bytes.start + source[bytes.clone()].trim_end().len();
        let mut line_template = template.clone();
        // The line's top and its baseline, both.
        line_template.origin_y_px += index as f32 * spec.line_height_px;
        line_template.line_y_baseline_px += index as f32 * spec.line_height_px;
        let first_run = runs.len();
        let mut line_start = None;
        clusters.extend(
            line.cluster_levels()
                .iter()
                .enumerate()
                .map(|(cluster, &level)| TextCluster {
                    bytes: line.cluster_bytes(cluster),
                    level,
                }),
        );
        for placed in line.place() {
            let source = line.cluster_bytes(placed.logical_index);
            let cluster = &line.clusters()[placed.logical_index];
            // Hanging whitespace can precede the visible glyphs in RTL.
            if source.start >= visible_end || cluster.glyphs.is_empty() {
                continue;
            }
            let x = placed.left_px - *line_start.get_or_insert(placed.left_px);
            let scalar = scalars[source.start];
            push_cluster(
                system,
                &line_template,
                &mut runs,
                first_run,
                cluster,
                x,
                scalar,
            )?;
        }
        // A line of spaces alone still counts.
        if runs.len() == first_run {
            line_template.glyphs.clear();
            runs.push(line_template);
        }
    }
    Some(ShapedLabel {
        layout: Arc::new(TextLayout::from_runs(runs, spec)),
        clusters: clusters.into(),
    })
}

/// The clusters of a one-line layout, in source order.
fn line_clusters(layout: &BidiLayout) -> Arc<[TextCluster]> {
    let mut clusters: Vec<_> = layout
        .ranges
        .iter()
        .map(|(bytes, _)| TextCluster {
            bytes: bytes.clone(),
            level: 0,
        })
        .collect();
    for run in layout.plan.paragraphs().iter().flat_map(|p| &p.runs) {
        for cluster in &mut clusters[run.clusters.clone()] {
            cluster.level = run.level;
        }
    }
    clusters.into()
}

/// The primary face and its chain, as far as the planner takes them.
fn candidates(system: &CompositeTextSystem, primary: FontId) -> Vec<FontId> {
    std::iter::once(primary)
        .chain(system.fallback.chain(primary).iter().copied())
        .take(MAX_CANDIDATES)
        .collect()
}

/// Add `cluster`, at `x` from the line's left edge, to the line's last run, or
/// start a run if its face differs. Every run keeps the metrics of `template`.
/// `None` if the face cannot be painted with them.
fn push_cluster(
    system: &CompositeTextSystem,
    template: &LayoutRun,
    runs: &mut Vec<LayoutRun>,
    first_run: usize,
    cluster: &SourceCluster,
    x: f32,
    scalar: u32,
) -> Option<()> {
    if cluster.render_class != template.render_class {
        return None;
    }
    if runs.len() == first_run || runs.last()?.font_id != cluster.font_id {
        let mut run = template.clone();
        run.glyphs.clear();
        run.font_id = cluster.font_id;
        run.font_generation = system.font_generation(cluster.font_id)?;
        run.origin_x_px = x;
        runs.push(run);
    }
    let run = runs.last_mut()?;
    let mut pen = x - run.origin_x_px;
    for glyph in &cluster.glyphs {
        run.glyphs.push(layout_glyph(glyph, pen, scalar));
        pen += glyph.advance_px;
    }
    Some(())
}

fn layout_glyph(glyph: &crate::shaping::ClusterGlyph, pen: f32, cluster: u32) -> LayoutGlyph {
    LayoutGlyph {
        glyph_id: glyph.glyph_id,
        x_px: pen,
        y_px: 0.0,
        x_advance_px: glyph.advance_px,
        x_offset_px: glyph.offset_x_px,
        y_offset_px: -glyph.offset_y_px,
        cluster,
        subpixel_variant: 0,
        format: GlyphFormat::Alpha,
        fallback_char: None,
    }
}

fn layout_plan(
    system: &CompositeTextSystem,
    source: &str,
    spec: &LayoutSpec,
    metrics_face: FontId,
    plan: BidiPlan,
) -> Result<BidiLayout, BidiLayoutError> {
    if plan.paragraphs().len() != 1 || source.contains(['\n', '\r', '\u{2029}']) {
        return Err(BidiLayoutError::Paragraph);
    }
    let metrics_spec = LayoutSpec {
        font_id: metrics_face,
        // Its probe is one space, which no direction moves.
        base_direction: BaseDirection::Auto,
        ..spec.clone()
    };
    let template = metrics_template(system, &metrics_spec)?;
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
    let mut runs = Vec::new();
    for placed in plan.place_paragraph(0).expect("one paragraph") {
        let cluster = &plan.clusters()[placed.logical_index];
        if cluster.glyphs.is_empty() {
            continue;
        }
        let scalar = ranges[placed.logical_index].1.start as u32;
        push_cluster(
            system,
            &template,
            &mut runs,
            0,
            cluster,
            placed.left_px,
            scalar,
        )
        .ok_or(LatinLayoutError::Geometry)?;
    }
    if runs.is_empty() {
        return Err(LatinLayoutError::Geometry.into());
    }
    let measured = TextLayout::from_runs(runs, &metrics_spec);
    Ok(BidiLayout {
        plan,
        ranges,
        measured,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextSystem;

    fn fonts() -> (CompositeTextSystem, LayoutSpec, FontId) {
        let mut system = CompositeTextSystem::new();
        let font_id = system
            .register_sfnt_face(
                Arc::from(&include_bytes!("../../../tests/fixtures/lato/Lato-Regular.ttf")[..]),
                0,
            )
            .unwrap();
        let arabic = system
            .register_sfnt_face(
                Arc::from(&include_bytes!("../../../tests/fixtures/amiri/Amiri-Regular.ttf")[..]),
                0,
            )
            .unwrap();
        let spec = LayoutSpec {
            font_id,
            font_size_px: 14.0,
            line_height_px: 20.0,
            ..LayoutSpec::default()
        };
        (system, spec, arabic)
    }

    /// The same part in paragraphs of two directions is two cache entries.
    #[test]
    fn a_part_is_cached_with_the_levels_of_its_source() {
        let (system, spec, _) = fonts();
        let cache = BidiLabelCache::default();
        let glyph = |source: &str| {
            let parts = [(0..1, spec.clone())];
            let shaped = cache
                .layout_parts(&system, source, BaseDirection::Auto, &parts)
                .unwrap();
            shaped[0].0[0].glyphs[0].glyph_id
        };
        let (left, right) = (glyph("(a"), glyph("(\u{5d0}"));
        assert_ne!(left, right);
        assert_eq!(glyph("(a"), left);
    }

    #[test]
    fn intrinsic_cache_reuses_glyphs_across_widths_and_alignment() {
        let (mut system, spec, arabic) = fonts();
        system.set_fallback_chain(spec.font_id, &[arabic]).unwrap();
        let cache = BidiLabelCache::default();
        let label = "العربية";
        let before = cache.intrinsic(&system, label, &spec, None).unwrap();
        // The second planned range records scalar indices, not UTF-8 bytes.
        let clusters: Vec<_> = before.layout.runs[0]
            .glyphs
            .iter()
            .map(|g| g.cluster)
            .collect();
        assert!(clusters
            .iter()
            .all(|&index| (index as usize) < label.chars().count()));
        assert!(clusters.iter().any(|&index| index % 2 == 1));
        let width = before.layout.logical_width_px + 20.0;
        let centered = cache
            .layout(
                &system,
                label,
                &LayoutSpec {
                    align: TextAlign::Center,
                    max_lines: Some(1),
                    ..spec.clone()
                },
                Some(width),
            )
            .unwrap()
            .0;
        assert_eq!(centered[0].glyphs, before.layout.runs[0].glyphs);
        assert_eq!(centered[0].origin_x_px, 10.0);
        assert!(cache
            .layout(
                &system,
                label,
                &LayoutSpec {
                    max_lines: Some(1),
                    ..spec.clone()
                },
                Some(1.0)
            )
            .is_none());
        let after = cache.intrinsic(&system, label, &spec, None).unwrap();
        assert!(Arc::ptr_eq(&before.layout, &after.layout));
        assert_eq!(cache.entries.lock().unwrap().len(), 1);
    }

    #[test]
    fn single_line_label_cache_evicts_its_oldest_entry_at_capacity() {
        let (system, spec, _) = fonts();
        let cache = BidiLabelCache::default();
        // Missing Hebrew glyphs are cached as refusals as well. If a face
        // is installed later, the text-system registry invalidation clears them.
        for index in 0..=LABEL_CACHE_CAPACITY {
            cache.layout(&system, &format!("כפתור {index}"), &spec, None);
        }
        let entries = cache.entries.lock().unwrap();
        assert_eq!(entries.len(), LABEL_CACHE_CAPACITY);
        assert!(!entries
            .iter()
            .any(|entry| entry.matches("כפתור 0", &spec, None, None)));
    }

    #[test]
    fn fallback_registry_changes_invalidate_cached_refusals_and_layouts() {
        let (mut system, spec, arabic) = fonts();
        let label = "إرسال";
        system.enable_bidi_labels();
        assert_ne!(system.layout(label, &spec, None)[0].font_id, arabic);
        system.set_fallback_chain(spec.font_id, &[arabic]).unwrap();
        assert_eq!(system.layout(label, &spec, None)[0].font_id, arabic);
        system.set_fallback_chain(spec.font_id, &[]).unwrap();
        assert_ne!(system.layout(label, &spec, None)[0].font_id, arabic);
    }

    #[test]
    fn clusters_come_with_the_runs_of_right_to_left_labels_only() {
        let (mut system, spec, arabic) = fonts();
        system.set_fallback_chain(spec.font_id, &[arabic]).unwrap();
        system.enable_bidi_labels();
        // A base and its mark are one cluster.
        let label = "سَلَام عالم";
        // On one line, wrapped, and too long to be cached.
        let long = "سَلَام عالم ".repeat(40);
        assert!(long.len() > MAX_CACHED_LABEL_BYTES);
        for (source, width) in [(label, None), (label, Some(30.0)), (&long, Some(90.0))] {
            let (runs, clusters) = system.layout_with_clusters(source, &spec, width);
            assert_eq!(runs, system.layout(source, &spec, width));
            let clusters = clusters.expect("shaped right to left");
            let mut at = 0;
            for cluster in clusters.iter() {
                assert_eq!(cluster.bytes.start, at);
                at = cluster.bytes.end;
            }
            assert_eq!(at, source.len());
            let starts: Vec<usize> = source.char_indices().map(|(at, _)| at).collect();
            for glyph in runs.iter().flat_map(|run| &run.glyphs) {
                let start = starts[glyph.cluster as usize];
                assert!(clusters.iter().any(|c| c.bytes.start == start));
            }
        }
        assert!(system
            .layout_with_clusters("latin", &spec, None)
            .1
            .is_none());
        // A refused label takes the ordinary path, without clusters.
        let one_line = LayoutSpec {
            max_lines: Some(1),
            ..spec
        };
        let (_, clusters) = system.layout_with_clusters(label, &one_line, Some(5.0));
        assert!(clusters.is_none());
    }
}

#[cfg(test)]
#[path = "bidi_layout_tests.rs"]
mod face_tests;
