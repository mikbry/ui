use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use mikui_runtime::rich_text::{InlineStyle, RichText};
use mikui_text::bidi::{bidi_class, reorder_visual, BaseDirection, BidiClass, BidiInfo};
use mikui_text::system_fonts::parts_depend_on_whole;
use mikui_text::wrap::{is_rich_wrap_whitespace, wrap_rich_width_based};
use mikui_text::{
    may_break_before, wrap_clusters, FontId, LayoutGlyph, LayoutRun, LayoutSpec, TextCluster,
    TextRenderClass, TextSystem,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::text_selection::pen_edges;
use crate::types::{FontWeight, TextAlign};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TextFaces {
    pub regular: Option<FontId>,
    pub bold: Option<FontId>,
    pub medium: Option<FontId>,
}

impl TextFaces {
    pub fn for_weight(self, weight: FontWeight) -> Option<FontId> {
        match weight {
            FontWeight::Regular => self.regular,
            FontWeight::Bold => self.bold.or(self.regular),
            FontWeight::Medium => self.medium.or(self.regular),
        }
    }

    fn for_inline(
        self,
        system: &dyn TextSystem,
        weight: FontWeight,
        inline: InlineStyle,
    ) -> FontId {
        #[cfg(feature = "slug")]
        {
            use mikui_text::FontQuery;

            let weight = match weight {
                FontWeight::Regular if inline.medium => FontWeight::Medium,
                weight => weight,
            };
            let base = self.for_weight(weight).unwrap_or(FontId::BITMAP);
            let upright = if inline.strong {
                self.bold.unwrap_or(base)
            } else {
                base
            };
            if inline.emphasis || (inline.strong && self.bold.is_none()) {
                let family = system
                    .sfnt_face(upright)
                    .and_then(|face| face.family_name());
                if let Some(family) = family {
                    let query = FontQuery {
                        family: Some(family.into()),
                        italic: inline.emphasis,
                        weight: if inline.strong {
                            700
                        } else {
                            match weight {
                                FontWeight::Regular => 400,
                                FontWeight::Medium => 500,
                                FontWeight::Bold => 700,
                            }
                        },
                        ..FontQuery::default()
                    };
                    let variant = system.resolve_font(&query).filter(|&id| {
                        system.sfnt_face(id).is_some_and(|face| {
                            face.family_name() == Some(family)
                                && face.is_italic() == inline.emphasis
                        })
                    });
                    if let Some(id) = variant {
                        return id;
                    }
                }
            }
            upright
        }
        #[cfg(not(feature = "slug"))]
        {
            let _ = (self, system, weight, inline);
            FontId::BITMAP
        }
    }
}

#[derive(Clone, Copy)]
struct LineExtents {
    above: f32,
    below: f32,
}

impl LineExtents {
    fn for_run(run: &LayoutRun, line_height: f32) -> Self {
        let baseline = run.line_y_baseline_px;
        let above = if run.render_class == TextRenderClass::Bitmap {
            baseline.max(run.line_ascent_px)
        } else {
            baseline
        };
        Self {
            above,
            below: line_height.max(baseline) - baseline,
        }
    }
}

/// Whether `ch` ends a paragraph of clustered text, as in [`BidiInfo`]: a
/// newline or U+2029. [`RichText`] drops the others, which are controls.
fn ends_paragraph(ch: char) -> bool {
    bidi_class(ch) == BidiClass::B
}

/// What the text system made of a piece of one style without a newline, not
/// yet taken.
struct Fragment<'a> {
    source: Cow<'a, str>,
    /// The character of the whole source that it starts at.
    offset: usize,
    spec: &'a LayoutSpec,
    runs: Vec<LayoutRun>,
    clusters: Option<Arc<[TextCluster]>>,
    /// Its first character is a placeholder.
    pad: bool,
}

impl<'a> Fragment<'a> {
    fn shape(system: &dyn TextSystem, text: &'a str, offset: usize, spec: &'a LayoutSpec) -> Self {
        // The bitmap wrapper trims leading whitespace even at infinite width.
        // Keep spaces at a style boundary by shaping them after a placeholder.
        let pad = spec.font_id == FontId::BITMAP && text.starts_with(char::is_whitespace);
        let source: Cow<'a, str> = if pad {
            format!(".{text}").into()
        } else {
            text.into()
        };
        let (runs, clusters) = system.layout_with_clusters(&source, spec, None);
        Self {
            source,
            offset,
            spec,
            runs,
            clusters,
            pad,
        }
    }
}

/// The characters of a ligature, and one of them as a glyph of its own.
type Letter = (Range<usize>, [(usize, LayoutGlyph); 1]);

/// One stream of styled advances, with the provider's routed runs retained
/// so paint uses the same glyphs and metrics as measurement. The bitmap and
/// SFNT providers supply one glyph per displayed scalar; text laid out in
/// clusters (fonts of the system, shaped labels) can have any number.
pub(crate) struct PreparedRichText {
    chars: Vec<char>,
    /// The glyphs of each character, or of the cluster it starts, placed from
    /// the cluster's left edge.
    glyphs: Vec<Vec<(usize, LayoutGlyph)>>,
    /// `(first character, one past the last, level)` of the clusters that the
    /// text system reported, in source order. Empty for text it did not.
    grouped: Vec<(usize, usize, u8)>,
    /// For each character of a ligature, the ligature's characters and the
    /// glyph the character has when a line break cuts it.
    letters: HashMap<usize, Letter>,
    /// Characters before which the system lets a line break.
    breaks: HashSet<usize>,
    /// Of the whole source, when the text system reported clusters.
    bidi: Option<BidiInfo>,
    text: String,
    runs: Vec<(LayoutRun, LineExtents)>,
    base_line: LineExtents,
}

pub(crate) struct RichLayout {
    pub runs: Vec<LayoutRun>,
    pub width: f32,
    pub height: f32,
    pub lines: usize,
    /// `(baseline, top, bottom)` of each line.
    pub line_boxes: Vec<(f32, f32, f32)>,
    /// The clusters of the source, when it is not one glyph a character.
    pub clusters: Option<Arc<[TextCluster]>>,
}

impl PreparedRichText {
    pub fn new(
        text: &RichText,
        system: &dyn TextSystem,
        faces: TextFaces,
        weight: FontWeight,
        size: f32,
        line_height: f32,
    ) -> Self {
        // A single <small> step for the parser's boolean style.
        const SMALL_SCALE: f32 = 0.8;
        let line_height = line_height.max(1.0);
        let spec = LayoutSpec {
            font_id: faces.for_inline(system, weight, InlineStyle::default()),
            font_size_px: size,
            line_height_px: line_height,
            ..LayoutSpec::default()
        };
        let base_line = system.layout("", &spec, None).first().map_or(
            LineExtents {
                above: line_height,
                below: 0.0,
            },
            |run| LineExtents::for_run(run, line_height),
        );
        let chars: Vec<_> = text.as_str().chars().collect();
        let mut prepared = Self {
            glyphs: vec![Vec::new(); chars.len()],
            chars,
            grouped: Vec::new(),
            letters: HashMap::new(),
            breaks: HashSet::new(),
            bidi: None,
            text: text.as_str().to_owned(),
            runs: Vec::new(),
            base_line,
        };
        let mut spans: Vec<(String, FontId, f32)> = Vec::new();
        // A style that changes inside a grapheme cluster waits for its end.
        let source = text.as_str();
        let boundaries: Vec<usize> = source
            .grapheme_indices(true)
            .map(|(at, _)| at)
            .chain([source.len()])
            .collect();
        let (mut start, mut end) = (0, 0);
        for (span, inline) in text.runs() {
            end += span.len();
            let cut = boundaries[boundaries.partition_point(|&at| at < end)];
            if cut <= start {
                continue;
            }
            let span = &source[start..cut];
            start = cut;
            let font = faces.for_inline(system, weight, inline);
            let scale = if inline.small { SMALL_SCALE } else { 1.0 };
            // A missing face can collapse adjacent styles to one effective
            // style. Shape them together so kerning survives that boundary.
            if let Some((previous, _, _)) = spans
                .last_mut()
                .filter(|(_, prev_font, prev_scale)| *prev_font == font && *prev_scale == scale)
            {
                previous.push_str(span);
            } else {
                spans.push((span.to_owned(), font, scale));
            }
        }
        // The spans are the source, cut where the style changes.
        let mut at = 0;
        let parts: Vec<(Range<usize>, LayoutSpec)> = spans
            .iter()
            .map(|(span, font_id, scale)| {
                let range = at..at + span.len();
                at = range.end;
                let spec = LayoutSpec {
                    font_id: *font_id,
                    font_size_px: size * scale,
                    line_height_px: (line_height * scale).max(1.0),
                    ..LayoutSpec::default()
                };
                (range, spec)
            })
            .collect();
        // A style changes neither direction nor language. Where the
        // characters show that a part alone could differ from the whole, a
        // text system that lays out clusters is asked for all parts before any
        // of them. Otherwise the fragments come first, as plain text is laid
        // out, and it is asked once one of them comes back in clusters. It is
        // asked only once.
        let mut asked = parts_depend_on_whole(source);
        let mut shaped = if asked {
            system.layout_parts(source, &spec, &parts)
        } else {
            None
        };
        let mut fragments = Vec::new();
        if shaped.is_none() {
            let mut offset = 0;
            'spans: for ((span, ..), (_, part_spec)) in spans.iter().zip(&parts) {
                for (index, text) in span.split('\n').enumerate() {
                    offset += usize::from(index > 0);
                    if !text.is_empty() {
                        let fragment = Fragment::shape(system, text, offset, part_spec);
                        if fragment.clusters.is_some() && !asked {
                            asked = true;
                            shaped = system.layout_parts(source, &spec, &parts);
                            if shaped.is_some() {
                                break 'spans;
                            }
                        }
                        fragments.push(fragment);
                    }
                    offset += text.chars().count();
                }
            }
        }
        if let Some(shaped) = shaped {
            let mut offset = 0;
            for ((range, spec), (runs, clusters)) in parts.iter().zip(shaped) {
                let part = &source[range.clone()];
                prepared.add(part, offset, spec, runs, Some(clusters), false);
                offset += part.chars().count();
            }
        } else {
            for fragment in fragments {
                prepared.add(
                    &fragment.source,
                    fragment.offset,
                    fragment.spec,
                    fragment.runs,
                    fragment.clusters,
                    fragment.pad,
                );
            }
        }
        prepared.keep_letters(system);
        if !prepared.grouped.is_empty() {
            prepared.bidi = Some(BidiInfo::new(source, BaseDirection::Auto));
            // Asked of whole paragraphs: a style does not end a word.
            let mut before = 0;
            for paragraph in source.split(ends_paragraph) {
                for &byte in system.system_line_breaks(paragraph).iter() {
                    if let Some(head) = paragraph.get(..byte) {
                        prepared.breaks.insert(before + head.chars().count());
                    }
                }
                before += paragraph.chars().count() + 1;
            }
        }
        prepared
    }

    /// Take what was shaped of `source`, which starts at the character
    /// `offset`. `pad`: its first character is a placeholder.
    fn add(
        &mut self,
        source: &str,
        offset: usize,
        spec: &LayoutSpec,
        mut runs: Vec<LayoutRun>,
        clusters: Option<Arc<[TextCluster]>>,
        pad: bool,
    ) {
        let char_count = source.chars().count() - usize::from(pad);
        if let Some(clusters) = clusters {
            // Paragraphs in the fragment came as lines one below the other.
            // `layout` places the lines, so each run goes back to the first.
            let baseline = runs.first().map_or(0.0, |run| run.line_y_baseline_px);
            for run in &mut runs {
                run.origin_y_px += baseline - run.line_y_baseline_px;
                run.line_y_baseline_px = baseline;
            }
            let pad = usize::from(pad);
            // Characters counted so far: clusters come in source order.
            let (mut counted, mut before) = (0, 0);
            for cluster in clusters.iter() {
                before += source[counted..cluster.bytes.start].chars().count();
                counted = cluster.bytes.start;
                let count = source[cluster.bytes.clone()].chars().count();
                if let Some(first) = before.checked_sub(pad) {
                    let first = offset + first;
                    self.grouped.push((first, first + count, cluster.level));
                }
            }
        }
        for mut run in runs {
            let extents = LineExtents::for_run(&run, spec.line_height_px);
            let run_index = self.runs.len();
            for mut glyph in std::mem::take(&mut run.glyphs) {
                let Some(cluster) = (glyph.cluster as usize).checked_sub(usize::from(pad)) else {
                    continue;
                };
                if cluster >= char_count {
                    continue;
                }
                let index = offset + cluster;
                let ch = self.chars[index];
                // The fixed-advance bitmap face has no blank figure-space glyph.
                if run.render_class == TextRenderClass::Bitmap && ch == '\u{2007}' {
                    glyph.glyph_id = ' ' as u32;
                }
                // Preserve the literal character for outline-extraction fallback,
                // unless the layout named one.
                glyph.fallback_char.get_or_insert(ch);
                // A character index of the whole source, not of this fragment.
                glyph.cluster = index as u32;
                glyph.x_px += run.origin_x_px;
                self.glyphs[index].push((run_index, glyph));
            }
            self.runs.push((run, extents));
        }
        for glyphs in &mut self.glyphs[offset..offset + char_count] {
            // The pen where the cluster starts: a later glyph can be left of it.
            let edges = glyphs.iter().fold(None, |edges, (_, g)| {
                Some(pen_edges(edges, (g.x_px, g.x_px + g.x_advance_px)))
            });
            let left = edges.map_or(0.0, |edges| edges.0);
            for (_, glyph) in glyphs {
                glyph.x_px -= left;
            }
        }
    }

    /// A ligature reaches here as one drawn glyph followed by a blank one for
    /// each further character; keep what its letters are on their own.
    fn keep_letters(&mut self, system: &dyn TextSystem) {
        let mut start = 0;
        while start < self.chars.len() {
            let mut end = start + 1;
            let [(index, first)] = self.glyphs[start][..] else {
                start = end;
                continue;
            };
            let run = &self.runs[index].0;
            let Some(face) = system.sfnt_face(run.font_id) else {
                start = end;
                continue;
            };
            let blank = face.glyph_index(' ').map(u32::from);
            let is_blank = |glyph: &LayoutGlyph| Some(glyph.glyph_id) == blank;
            while !is_blank(&first)
                && end < self.chars.len()
                && !self.chars[end].is_whitespace()
                && matches!(self.glyphs[end][..], [(at, glyph)] if at == index && is_blank(&glyph))
            {
                end += 1;
            }
            if end - start > 1 {
                let scale = run.font_size_px / f32::from(face.units_per_em());
                for at in start..end {
                    let (_, mut glyph) = self.glyphs[at][0];
                    let Some(id) = face.glyph_index(self.chars[at]) else {
                        continue;
                    };
                    glyph.glyph_id = u32::from(id);
                    glyph.x_advance_px = f32::from(face.advance_width(id)) * scale;
                    self.letters.insert(at, (start..end, [(index, glyph)]));
                }
            }
            start = end;
        }
    }

    pub fn min_content_width(&self) -> f32 {
        if self.bidi.is_some() {
            return self.widest_unbroken();
        }
        self.chars
            .split(|&ch| is_rich_wrap_whitespace(ch))
            .fold((0, 0.0_f32), |(offset, widest), word| {
                let end = offset + word.len();
                let width = (offset..end).map(|i| self.advance(i)).sum::<f32>();
                (end + 1, widest.max(width))
            })
            .1
    }

    /// The widest part of clustered text that no line break can divide.
    fn widest_unbroken(&self) -> f32 {
        let (mut widest, mut part) = (0.0_f32, 0.0_f32);
        let mut previous = None;
        for (cluster, _) in self.clusters() {
            let first = self.chars[cluster.start];
            let given = self.breaks.contains(&cluster.start);
            if previous.is_some_and(|previous| may_break_before(previous, first, given)) {
                part = 0.0;
            }
            previous = Some(first);
            if !is_rich_wrap_whitespace(first) {
                part += cluster.map(|at| self.advance(at)).sum::<f32>();
                widest = widest.max(part);
            }
        }
        widest
    }

    fn advance(&self, index: usize) -> f32 {
        self.glyphs[index].iter().map(|g| g.1.x_advance_px).sum()
    }

    /// The source in clusters: those reported, and one for each other
    /// character.
    fn clusters(&self) -> Vec<(Range<usize>, u8)> {
        let mut clusters = Vec::with_capacity(self.chars.len());
        let mut reported = self.grouped.iter().peekable();
        let mut at = 0;
        while at < self.chars.len() {
            while reported.next_if(|cluster| cluster.0 < at).is_some() {}
            let (end, level) = reported
                .next_if(|cluster| cluster.0 == at)
                .map_or((at + 1, 0), |cluster| (cluster.1, cluster.2));
            clusters.push((at..end.max(at + 1), level));
            at = end.max(at + 1);
        }
        clusters
    }

    /// Each line's characters in the order they show in.
    fn lines(&self, width: Option<f32>) -> Vec<Vec<usize>> {
        let Some(bidi) = &self.bidi else {
            return wrap_rich_width_based(&self.chars, |i| self.advance(i), width)
                .into_iter()
                .map(|line| line.collect())
                .collect();
        };
        // Clusters are never cut, and lines break as they do in plain text.
        let clusters = self.clusters();
        let first = |at: usize| self.chars[clusters[at].0.start];
        let bytes: Vec<usize> = self
            .text
            .char_indices()
            .map(|(at, _)| at)
            .chain([self.text.len()])
            .collect();
        let mut lines = Vec::new();
        let mut start = 0;
        loop {
            let end = (start..clusters.len())
                .find(|&at| ends_paragraph(first(at)))
                .unwrap_or(clusters.len());
            for line in wrap_clusters(
                end - start,
                |at| first(start + at),
                |at| {
                    clusters[start + at]
                        .0
                        .clone()
                        .map(|i| self.advance(i))
                        .sum()
                },
                |at| self.breaks.contains(&clusters[start + at].0.start),
                width,
            ) {
                let line = &clusters[start + line.start..start + line.end];
                let (Some(from), Some(to)) = (line.first(), line.last()) else {
                    lines.push(Vec::new());
                    continue;
                };
                let range = bytes[from.0.start]..bytes[to.0.end];
                let levels = bidi.line_levels(range.clone());
                let levels: Vec<u8> = line
                    .iter()
                    .map(|cluster| levels[bytes[cluster.0.start] - range.start])
                    .collect();
                lines.push(
                    reorder_visual(&levels)
                        .into_iter()
                        .map(|at| line[at].0.start)
                        .collect(),
                );
            }
            if end == clusters.len() {
                break;
            }
            start = end + 1;
        }
        lines
    }

    /// The source's clusters, as selecting the text needs them.
    fn text_clusters(&self) -> Option<Arc<[TextCluster]>> {
        let bidi = self.bidi.as_ref()?;
        let bytes: Vec<usize> = self
            .text
            .char_indices()
            .map(|(at, _)| at)
            .chain([self.text.len()])
            .collect();
        Some(
            self.clusters()
                .into_iter()
                .map(|(chars, _)| TextCluster {
                    bytes: bytes[chars.start]..bytes[chars.end],
                    level: bidi.levels()[bytes[chars.start]],
                })
                .collect(),
        )
    }

    pub fn layout(&self, width: Option<f32>, align: TextAlign) -> RichLayout {
        let lines = self.lines(width);
        let mut layout = RichLayout {
            runs: Vec::new(),
            width: 0.0,
            height: 0.0,
            lines: lines.len(),
            line_boxes: Vec::with_capacity(lines.len()),
            clusters: self.text_clusters(),
        };
        for line in lines {
            let glyphs_of = |at: usize| match self.letters.get(&at) {
                Some((whole, letter))
                    if !(line.contains(&whole.start) && line.contains(&(whole.end - 1))) =>
                {
                    &letter[..]
                }
                _ => &self.glyphs[at][..],
            };
            let mut extents = self.base_line;
            let mut line_width = 0.0;
            for (index, glyph) in line.iter().flat_map(|&at| glyphs_of(at)) {
                let (_, run_extents) = &self.runs[*index];
                extents.above = extents.above.max(run_extents.above);
                extents.below = extents.below.max(run_extents.below);
                line_width += glyph.x_advance_px;
            }
            let slack = width.map_or(0.0, |w| (w - line_width).max(0.0));
            let mut pen = match align {
                TextAlign::Start => 0.0,
                TextAlign::Center => slack * 0.5,
                TextAlign::End => slack,
            };
            let baseline = layout.height + extents.above;
            let mut current = None;
            for &at in &line {
                // Where this cluster starts; its glyphs are placed from here.
                let left = pen;
                for &(index, mut glyph) in glyphs_of(at) {
                    if current != Some(index) {
                        let mut run = self.runs[index].0.clone();
                        run.origin_x_px = left + glyph.x_px;
                        run.origin_y_px += baseline - run.line_y_baseline_px;
                        run.line_y_baseline_px = baseline;
                        layout.runs.push(run);
                        current = Some(index);
                    }
                    let run = layout.runs.last_mut().expect("a run was just started");
                    glyph.x_px = left + glyph.x_px - run.origin_x_px;
                    pen += glyph.x_advance_px;
                    run.glyphs.push(glyph);
                }
            }
            layout.width = layout.width.max(line_width);
            let top = layout.height;
            layout.height += extents.above + extents.below;
            layout.line_boxes.push((baseline, top, layout.height));
        }
        layout
    }
}

#[cfg(all(test, feature = "slug"))]
mod medium_tests {
    use super::*;

    #[test]
    fn a_medium_span_alone_is_shaped_with_the_medium_face() {
        let fonts = crate::default_fonts();
        let faces = TextFaces {
            regular: Some(fonts.regular),
            bold: Some(fonts.bold),
            medium: Some(fonts.medium),
        };
        let rich = RichText::from_markup(r#"on <span class="font-medium">May</span>."#);
        let prepared = PreparedRichText::new(
            &rich,
            &fonts.text_system,
            faces,
            FontWeight::Regular,
            14.0,
            20.0,
        );
        let used: Vec<_> = prepared
            .layout(None, TextAlign::Start)
            .runs
            .iter()
            .map(|run| run.font_id)
            .collect();
        assert_eq!(used, [fonts.regular, fonts.medium, fonts.regular]);
    }
}

#[cfg(all(test, feature = "slug"))]
mod tests {
    use super::*;

    #[test]
    fn a_break_inside_a_ligature_goes_back_to_its_letters() {
        let fonts = crate::default_fonts();
        let faces = TextFaces {
            regular: Some(fonts.regular),
            bold: Some(fonts.bold),
            medium: Some(fonts.medium),
        };
        let face = fonts.text_system.sfnt_face(fonts.medium).unwrap();
        let glyph = |c| u32::from(face.glyph_index(c).unwrap());
        for markup in ["ft", "<b>a</b>ft"] {
            let text = RichText::from_markup(markup);
            let layout = PreparedRichText::new(
                &text,
                &fonts.text_system,
                faces,
                FontWeight::Medium,
                14.0,
                20.0,
            )
            .layout(Some(5.0), TextAlign::Start);
            let glyphs: Vec<_> = layout
                .runs
                .iter()
                .flat_map(|run| &run.glyphs)
                .map(|g| (g.glyph_id, g.x_advance_px))
                .collect();
            let letter = |c| {
                let id = glyph(c);
                let advance = f32::from(face.advance_width(id as u16));
                (id, advance * (14.0 / f32::from(face.units_per_em())))
            };
            assert_eq!(glyphs[glyphs.len() - 2..], [letter('f'), letter('t')]);
        }
    }
}
