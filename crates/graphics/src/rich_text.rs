use mikui_runtime::rich_text::{InlineStyle, RichText};
use mikui_text::wrap::{is_rich_wrap_whitespace, wrap_rich_width_based};
use mikui_text::{FontId, LayoutGlyph, LayoutRun, LayoutSpec, TextRenderClass, TextSystem};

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

/// One stream of styled advances, with the provider's routed runs retained
/// so paint uses the same glyphs and metrics as measurement. The bitmap and
/// SFNT providers currently supply one glyph per displayed scalar.
pub(crate) struct PreparedRichText {
    chars: Vec<char>,
    glyphs: Vec<Option<(usize, LayoutGlyph)>>,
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
            glyphs: vec![None; chars.len()],
            chars,
            runs: Vec::new(),
            base_line,
        };
        let mut offset = 0;
        let mut spans: Vec<(String, FontId, f32)> = Vec::new();
        for (span, inline) in text.runs() {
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
        for (span, font_id, scale) in spans {
            let spec = LayoutSpec {
                font_id,
                font_size_px: size * scale,
                line_height_px: (line_height * scale).max(1.0),
                ..LayoutSpec::default()
            };
            for (index, fragment) in span.split('\n').enumerate() {
                offset += usize::from(index > 0);
                if !fragment.is_empty() {
                    prepared.shape_fragment(system, fragment, offset, &spec);
                }
                offset += fragment.chars().count();
            }
        }
        prepared
    }

    fn shape_fragment(
        &mut self,
        system: &dyn TextSystem,
        text: &str,
        offset: usize,
        spec: &LayoutSpec,
    ) {
        // The bitmap wrapper trims leading whitespace even at infinite width.
        // Keep spaces at a style boundary by shaping them after a placeholder.
        let pad = spec.font_id == FontId::BITMAP && text.starts_with(char::is_whitespace);
        let padded;
        let source = if pad {
            padded = format!(".{text}");
            &padded
        } else {
            text
        };
        let char_count = text.chars().count();
        for mut run in system.layout(source, spec, None) {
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
                // Preserve the literal character for outline-extraction fallback.
                glyph.fallback_char = Some(ch);
                // A character index of the whole source, not of this fragment.
                glyph.cluster = index as u32;
                self.glyphs[index] = Some((run_index, glyph));
            }
            self.runs.push((run, extents));
        }
    }

    pub fn min_content_width(&self) -> f32 {
        self.chars
            .split(|&ch| is_rich_wrap_whitespace(ch))
            .fold((0, 0.0_f32), |(offset, widest), word| {
                let end = offset + word.len();
                let width = (offset..end).map(|i| self.advance(i)).sum::<f32>();
                (end + 1, widest.max(width))
            })
            .1
    }

    fn advance(&self, index: usize) -> f32 {
        self.glyphs[index].map_or(0.0, |(_, glyph)| glyph.x_advance_px)
    }

    pub fn layout(&self, width: Option<f32>, align: TextAlign) -> RichLayout {
        let lines = wrap_rich_width_based(&self.chars, |i| self.advance(i), width);
        let mut layout = RichLayout {
            runs: Vec::new(),
            width: 0.0,
            height: 0.0,
            lines: lines.len(),
            line_boxes: Vec::with_capacity(lines.len()),
        };
        for line in lines {
            let mut extents = self.base_line;
            let mut line_width = 0.0;
            for (index, glyph) in self.glyphs[line.clone()].iter().flatten() {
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
            for &(index, mut glyph) in self.glyphs[line].iter().flatten() {
                if current != Some(index) {
                    let mut run = self.runs[index].0.clone();
                    run.origin_x_px = pen;
                    run.origin_y_px += baseline - run.line_y_baseline_px;
                    run.line_y_baseline_px = baseline;
                    layout.runs.push(run);
                    current = Some(index);
                }
                let run = layout.runs.last_mut().expect("a run was just started");
                glyph.x_px = pen - run.origin_x_px;
                pen += glyph.x_advance_px;
                run.glyphs.push(glyph);
            }
            layout.width = layout.width.max(line_width);
            let top = layout.height;
            layout.height += extents.above + extents.below;
            layout.line_boxes.push((baseline, top, layout.height));
        }
        layout
    }
}
