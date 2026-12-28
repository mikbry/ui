//! Layout of text with characters that the application's fonts lack, when the
//! fonts of the system are attached. Other text never comes here.
//!
//! The unit is the grapheme cluster. Line height and baseline are those of the
//! primary face, so that nothing moves when such a character is typed.

mod chars;
mod lines;
mod state;
#[cfg(test)]
mod tests;
mod units;

use std::ops::Range;
use std::sync::Arc;

use unicode_segmentation::UnicodeSegmentation;

pub(crate) use chars::is_ignorable;
pub use lines::{may_break_before, wrap_clusters};
pub(crate) use state::SystemState;

use crate::bidi::{reorder_visual, BaseDirection, BidiInfo};
use crate::TextSystem;
use crate::{
    CompositeTextSystem, HintingMode, LayoutGlyph, LayoutRun, LayoutSpec, TextAlign, TextCluster,
    TextRenderClass, VariationSettings,
};
use units::{Fonts, Glyph, Unit};

/// Lay out `text` with the system's help, or `None` to keep what the regular
/// path made of it. `lacking`: that path met a character without a face.
pub(crate) fn layout(
    system: &CompositeTextSystem,
    text: &str,
    spec: &LayoutSpec,
    max_width_px: Option<f32>,
    lacking: bool,
) -> Option<(Vec<LayoutRun>, Arc<[TextCluster]>)> {
    // The bitmap face asks no one, so its text is always looked at. U+FE0F
    // may ask for the emoji form of a character that has a face.
    if !lacking && system.sfnt_face(spec.font_id).is_some() && !text.contains('\u{fe0f}') {
        return None;
    }
    let fonts = Fonts { system, spec };
    let Some(attached) = system.system.attached() else {
        // Drawn as before; a development build still names what has no font.
        if cfg!(debug_assertions) {
            for c in text.chars() {
                if !units::in_bitmap(c) && fonts.lacks(c) {
                    system.system.report_missing(c);
                }
            }
        }
        return None;
    };
    // Faces other than SFNT and the bitmap one have their own layout.
    if system.sfnt_face(spec.font_id).is_none() && !system.is_bitmap(spec.font_id) {
        return None;
    }
    let lacking = text.chars().any(|c| fonts.lacks(c))
        || (text.contains('\u{fe0f}') && text.graphemes(true).any(|g| fonts.needs_system(g)));
    if !lacking {
        return None;
    }
    let language = chars::language_of(text)
        .map(str::to_owned)
        .or_else(|| system.system.language());
    let language = language.as_deref();
    let bidi = BidiInfo::new(text, BaseDirection::Auto);
    let units = units::units(&fonts, attached, text, &bidi, language);

    let max_lines = spec.max_lines.unwrap_or(usize::MAX);
    let mut lines: Vec<Range<usize>> = Vec::new();
    let mut start = 0;
    loop {
        let end = units[start..]
            .iter()
            .position(|unit| unit.hard)
            .map_or(units.len(), |at| start + at);
        let given = paragraph_breaks(system, attached, text, &units[start..end], language);
        lines.extend(lines::wrap_paragraph(
            text,
            &units,
            start..end,
            &given,
            max_width_px,
        ));
        if end == units.len() || lines.len() > max_lines {
            break;
        }
        start = end + 1;
    }
    let truncated = lines.len() > max_lines;
    lines.truncate(max_lines);

    let runs = place(&fonts, text, &bidi, &units, &lines, truncated, max_width_px);
    let clusters = units
        .iter()
        .map(|unit| TextCluster {
            bytes: unit.bytes.clone(),
            level: unit.level,
        })
        .collect();
    Some((runs, clusters))
}

fn paragraph_breaks(
    system: &CompositeTextSystem,
    attached: &state::Attached,
    text: &str,
    units: &[Unit],
    language: Option<&str>,
) -> Arc<Vec<usize>> {
    let (Some(first), Some(last)) = (units.first(), units.last()) else {
        return Arc::default();
    };
    let paragraph = &text[first.bytes.start..last.bytes.end];
    if !paragraph.chars().any(chars::is_spaceless) {
        return Arc::default();
    }
    system
        .system
        .line_breaks(attached.provider.as_ref(), paragraph, language)
}

/// The system's breaks of a paragraph that a caller wraps by itself.
pub(crate) fn line_breaks(system: &CompositeTextSystem, paragraph: &str) -> Arc<Vec<usize>> {
    let Some(attached) = system.system.attached() else {
        return Arc::default();
    };
    if !paragraph.chars().any(chars::is_spaceless) {
        return Arc::default();
    }
    let language = chars::language_of(paragraph)
        .map(str::to_owned)
        .or_else(|| system.system.language());
    system
        .system
        .line_breaks(attached.provider.as_ref(), paragraph, language.as_deref())
}

/// The vertical metrics of the primary face, the same on every line.
struct Metrics {
    ascent: f32,
    descent: f32,
    /// From the top of the line box to the top of a run.
    top: f32,
    /// From the top of the line box to the baseline.
    baseline: f32,
}

fn metrics(fonts: &Fonts<'_>) -> Metrics {
    let line_height = fonts.spec.line_height_px.max(1.0);
    match fonts.system.sfnt_face(fonts.spec.font_id) {
        Some(face) => {
            let scale = fonts.spec.font_size_px / face.units_per_em() as f32;
            let ascent = face.metrics().ascender as f32 * scale;
            let descent = -(face.metrics().descender as f32) * scale;
            // Signed half-leading, as in the face's own layout.
            let baseline = (line_height - (ascent + descent)) / 2.0 + ascent;
            Metrics {
                ascent,
                descent,
                top: 0.0,
                baseline,
            }
        }
        None => {
            let height = fonts.bitmap_height();
            let top = ((line_height - height).max(0.0) * 0.5).max(0.0);
            Metrics {
                ascent: height,
                descent: 0.0,
                top,
                baseline: top + height,
            }
        }
    }
}

/// The ellipsis: the character if a face of the application has it, else dots.
fn ellipsis(fonts: &Fonts<'_>) -> Vec<Glyph> {
    let (c, count) = if fonts.lacks('…') {
        ('.', 3)
    } else {
        ('…', 1)
    };
    let mut glyph = fonts.own(c, 0);
    glyph.fallback_char = Some(c);
    vec![glyph; count]
}

/// Place the units of each line in visual order.
fn place(
    fonts: &Fonts<'_>,
    text: &str,
    bidi: &BidiInfo,
    units: &[Unit],
    lines: &[Range<usize>],
    truncated: bool,
    max_width: Option<f32>,
) -> Vec<LayoutRun> {
    let spec = fonts.spec;
    let metrics = metrics(fonts);
    let primary_class = fonts
        .system
        .render_class(spec.font_id)
        .unwrap_or(TextRenderClass::Bitmap);
    let mut runs = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let mut line = line.clone();
        let line_top = index as f32 * spec.line_height_px.max(1.0);
        let baseline = line_top + metrics.baseline;
        let mut dots = None;
        if truncated && index + 1 == lines.len() {
            let glyphs = ellipsis(fonts);
            let dots_width: f32 = glyphs.iter().map(|glyph| glyph.advance).sum();
            line = lines::trim(text, units, line);
            if let Some(width) = max_width.filter(|w| w.is_finite() && *w > 0.0) {
                let mut kept: f32 = units[line.clone()].iter().map(Unit::advance).sum();
                while line.end > line.start && kept + dots_width > width {
                    line.end -= 1;
                    kept -= units[line.end].advance();
                }
            }
            dots = Some(glyphs);
        }

        // (glyphs, level, cluster) of the line, in source order.
        let mut items: Vec<(&[Glyph], u8, u32)> = Vec::new();
        let mut paragraph_level = 0;
        if !line.is_empty() {
            let bytes = units[line.start].bytes.start..units[line.end - 1].bytes.end;
            paragraph_level = bidi.paragraph_at(bytes.start).map_or(0, |p| p.level);
            let levels = bidi.line_levels(bytes.clone());
            items.extend(units[line.clone()].iter().map(|unit| {
                let level = levels[unit.bytes.start - bytes.start];
                (unit.glyphs.as_slice(), level, unit.scalar)
            }));
        }
        if let Some(glyphs) = &dots {
            // A cluster past the end of the source: the dots stand for none.
            let none = text.chars().count() as u32;
            items.push((glyphs, paragraph_level, none));
        }

        let width: f32 = items
            .iter()
            .flat_map(|item| item.0)
            .map(|glyph| glyph.advance)
            .sum();
        let spare = max_width.map_or(0.0, |w| (w - width).max(0.0));
        let mut pen = match spec.align {
            TextAlign::Start => 0.0,
            TextAlign::Center => spare * 0.5,
            TextAlign::End => spare,
        };

        let run = |glyph: Option<&Glyph>, x: f32| {
            let system = glyph.is_some_and(|glyph| glyph.system);
            let class = glyph.map_or(primary_class, |glyph| glyph.class);
            let font_id = glyph.map_or(spec.font_id, |glyph| glyph.font_id);
            let bitmap = class == TextRenderClass::Bitmap;
            let (ascent, descent) = match fonts.system.sfnt_face(font_id) {
                _ if system => (metrics.ascent, metrics.descent),
                Some(face) => {
                    let scale = spec.font_size_px / face.units_per_em() as f32;
                    (
                        face.metrics().ascender as f32 * scale,
                        -(face.metrics().descender as f32) * scale,
                    )
                }
                None => (fonts.bitmap_height(), 0.0),
            };
            LayoutRun {
                font_id,
                render_class: class,
                font_generation: fonts.system.font_generation(font_id).unwrap_or(0),
                font_size_px: spec.font_size_px,
                variations: if system {
                    VariationSettings::empty()
                } else {
                    spec.variations.clone()
                },
                synthesis_flags: if system { 0 } else { spec.synthesis_flags },
                // Unhinted outlines of the system are the same at every size.
                hinting: if system {
                    HintingMode::None
                } else {
                    spec.hinting
                },
                origin_x_px: x,
                origin_y_px: if bitmap {
                    baseline - ascent
                } else {
                    line_top + metrics.top
                },
                line_y_baseline_px: baseline,
                line_ascent_px: ascent,
                line_descent_px: descent,
                glyphs: Vec::new(),
            }
        };

        let first_run = runs.len();
        let levels: Vec<u8> = items.iter().map(|item| item.1).collect();
        for at in reorder_visual(&levels) {
            let (glyphs, _, cluster) = items[at];
            for glyph in glyphs {
                let fits = runs.len() > first_run
                    && runs.last().is_some_and(|r: &LayoutRun| {
                        r.font_id == glyph.font_id && r.render_class == glyph.class
                    });
                if !fits {
                    runs.push(run(Some(glyph), pen));
                }
                let current = runs.last_mut().expect("a run was just ensured");
                current.glyphs.push(LayoutGlyph {
                    glyph_id: glyph.glyph_id,
                    x_px: pen - current.origin_x_px,
                    y_px: 0.0,
                    x_advance_px: glyph.advance,
                    x_offset_px: glyph.x_offset,
                    y_offset_px: glyph.y_offset,
                    cluster,
                    subpixel_variant: 0,
                    format: glyph.format,
                    fallback_char: glyph.fallback_char,
                });
                pen += glyph.advance;
            }
        }
        // A blank line still counts.
        if runs.len() == first_run {
            runs.push(run(None, pen));
        }
    }
    runs
}
