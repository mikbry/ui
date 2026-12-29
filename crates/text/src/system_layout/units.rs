//! The clusters of a text and their glyphs, before any line is broken.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use super::chars::is_ignorable;
use super::state::Attached;
use crate::bidi::{bidi_class, l4_mirror, BidiClass};
use crate::bitmap::{bitmap_glyph, bitmap_scale, GLYPH_ADVANCE_PX, GLYPH_CELL_HEIGHT_PX};
use crate::bitmap::{is_fallback_glyph, normalize_bitmap_char};
use crate::system_fonts::{SystemFaceKey, SystemGlyph, SystemRequest};
use crate::TextSystem;
use crate::{CompositeTextSystem, FontId, GlyphFormat, LayoutSpec, TextRenderClass};

/// A glyph, placed within its cluster.
#[derive(Debug, Clone, Copy)]
pub(super) struct Glyph {
    pub(super) font_id: FontId,
    pub(super) class: TextRenderClass,
    pub(super) system: bool,
    pub(super) glyph_id: u32,
    pub(super) advance: f32,
    pub(super) x_offset: f32,
    pub(super) y_offset: f32,
    pub(super) format: GlyphFormat,
    pub(super) fallback_char: Option<char>,
}

/// One grapheme cluster, or several that one glyph stands for. Lines are never
/// cut inside it.
pub(super) struct Unit {
    pub(super) bytes: Range<usize>,
    /// Scalar index of its first character.
    pub(super) scalar: u32,
    pub(super) level: u8,
    pub(super) glyphs: Vec<Glyph>,
    /// A line break of the source.
    pub(super) hard: bool,
}

impl Unit {
    pub(super) fn advance(&self) -> f32 {
        self.glyphs.iter().map(|glyph| glyph.advance).sum()
    }
}

/// Whether the bitmap face draws `c` itself, not its placeholder box.
pub(super) fn in_bitmap(c: char) -> bool {
    !is_fallback_glyph(&bitmap_glyph(normalize_bitmap_char(c)))
}

/// The application's fonts, as one layout asks them.
pub(super) struct Fonts<'a> {
    pub(super) system: &'a CompositeTextSystem,
    pub(super) spec: &'a LayoutSpec,
}

impl Fonts<'_> {
    /// Whether no font of the application has `c`. With the bitmap face as
    /// primary, that face is one of the application's fonts.
    pub(super) fn lacks(&self, c: char) -> bool {
        if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') || is_ignorable(c) {
            return false;
        }
        if self.system.sfnt_face(self.spec.font_id).is_none() {
            return !in_bitmap(c);
        }
        self.no_face_has(c)
    }

    /// Whether the system draws `cluster`, all of it.
    pub(super) fn needs_system(&self, cluster: &str) -> bool {
        // U+FE0F asks for the emoji form of a symbol or digit, which the
        // text's own face does not have.
        let emoji = cluster.contains('\u{fe0f}')
            && cluster.chars().next().is_some_and(|c| !c.is_alphabetic())
            && self.no_face_has('\u{fe0f}');
        emoji || cluster.chars().any(|c| self.lacks(c))
    }

    /// Whether no SFNT face, primary or fallback, maps `c`.
    fn no_face_has(&self, c: char) -> bool {
        let resolver = crate::fallback::Resolver::new(self.system);
        resolver.select(c, self.spec).target == FontId::BITMAP
    }

    pub(super) fn own(&self, c: char, level: u8) -> Glyph {
        self.own_glyph(c, true, level)
    }

    fn bitmap_glyph(&self, glyph_id: u32, fallback_char: Option<char>) -> Glyph {
        Glyph {
            font_id: FontId::BITMAP,
            class: TextRenderClass::Bitmap,
            system: false,
            glyph_id,
            advance: GLYPH_ADVANCE_PX * bitmap_scale(self.spec.font_size_px),
            x_offset: 0.0,
            y_offset: 0.0,
            format: GlyphFormat::Alpha,
            fallback_char,
        }
    }

    /// The box of a cluster that no one font has, named by `c`.
    fn missing(&self, c: char) -> Glyph {
        if !in_bitmap(c) {
            self.system.system.report_missing(c);
        }
        self.bitmap_glyph(normalize_bitmap_char(c) as u32, Some(c))
    }

    /// The character to name the box of a cluster by: one that no font of the
    /// application has. The bitmap face draws some of these; they come last, as
    /// their box would look like the character, without what is missing.
    fn lacked(&self, chars: impl Iterator<Item = char>) -> Option<char> {
        let mut drawn = None;
        for c in chars.filter(|&c| self.lacks(c)) {
            if !in_bitmap(c) {
                return Some(c);
            }
            drawn = drawn.or(Some(c));
        }
        drawn
    }

    /// The application's own glyphs for every visible character of `cluster`.
    fn own_cluster(&self, cluster: &str, level: u8) -> Vec<Glyph> {
        cluster
            .chars()
            .filter(|&c| !is_ignorable(c))
            .map(|c| self.own(c, level))
            .collect()
    }

    fn system_glyph(&self, font_id: FontId, color: bool, glyph: &SystemGlyph) -> Glyph {
        let size = self.spec.font_size_px;
        Glyph {
            font_id,
            class: TextRenderClass::Slug,
            system: true,
            glyph_id: glyph.glyph_id,
            advance: glyph.advance * size,
            x_offset: glyph.x_offset * size,
            y_offset: glyph.y_offset * size,
            format: if color {
                GlyphFormat::ColorBitmap
            } else {
                GlyphFormat::Alpha
            },
            fallback_char: None,
        }
    }

    fn request<'t>(
        &self,
        text: &'t str,
        language: Option<&'t str>,
        rtl: bool,
    ) -> SystemRequest<'t> {
        let style = self.system.font_style(self.spec.font_id);
        let (weight, italic) = style.unwrap_or((400, false));
        SystemRequest {
            text,
            weight,
            italic,
            language,
            rtl,
        }
    }

    /// The glyph of a character that the application's fonts have.
    fn own_glyph(&self, c: char, first: bool, level: u8) -> Glyph {
        let mirrored = l4_mirror(c, level);
        let drawn = mirrored.unwrap_or(c);
        // The bitmap face reads the source at the cluster, which is wrong for
        // a mirrored character and for any but the first.
        let literal = (mirrored.is_some() || !first).then_some(drawn);
        let resolver = crate::fallback::Resolver::new(self.system);
        let decision = resolver.select(drawn, self.spec);
        match resolver.face(decision.target) {
            Some(face) => Glyph {
                font_id: decision.target,
                class: TextRenderClass::Slug,
                system: false,
                glyph_id: decision.glyph_id,
                advance: face.advance_width(decision.glyph_id as u16) as f32
                    * (self.spec.font_size_px / face.units_per_em() as f32),
                x_offset: 0.0,
                y_offset: 0.0,
                format: GlyphFormat::Alpha,
                fallback_char: literal,
            },
            None => self.bitmap_glyph(decision.glyph_id, literal),
        }
    }

    /// Ascent and descent of the bitmap cell.
    pub(super) fn bitmap_height(&self) -> f32 {
        GLYPH_CELL_HEIGHT_PX * bitmap_scale(self.spec.font_size_px)
    }
}

/// The system's glyphs for one cluster.
#[derive(Clone, Default)]
struct Shaped {
    glyphs: Vec<Glyph>,
    /// A glyph stands for its first visible character, not only for marks.
    has_base: bool,
    /// Its characters that no font has, or all when no one font has them all.
    uncovered: Vec<char>,
    /// The face of each glyph, with the byte it stands for.
    faces: Vec<(u32, SystemFaceKey)>,
}

/// What the system gave for each cluster of a span.
fn shape_span(
    fonts: &Fonts<'_>,
    attached: &Attached,
    text: &str,
    starts: &[usize],
    language: Option<&str>,
    rtl: bool,
) -> Vec<Shaped> {
    let system = fonts.system;
    let request = fonts.request(text, language, rtl);
    let shaped = system.system.shape(attached.provider.as_ref(), &request);
    let mut clusters = vec![Shaped::default(); starts.len()];
    let bases: Vec<usize> = starts
        .iter()
        .map(|&start| {
            let visible = text[start..]
                .char_indices()
                .find(|&(_, c)| !is_ignorable(c));
            start + visible.map_or(0, |(at, _)| at)
        })
        .collect();
    let cluster_of = |byte: usize| {
        starts
            .partition_point(|&start| start <= byte)
            .saturating_sub(1)
    };
    for &byte in &shaped.uncovered {
        // Joiners and selectors draw nothing, with a glyph or without.
        let c = text
            .get(byte as usize..)
            .and_then(|rest| rest.chars().next());
        if let Some(c) = c.filter(|&c| !is_ignorable(c)) {
            clusters[cluster_of(byte as usize)].uncovered.push(c);
        }
    }
    for run in shaped.runs.iter() {
        let Some(font_id) = system.system.face_id(run.face, system.allocator()) else {
            continue;
        };
        for glyph in &run.glyphs {
            // A mark may name a byte inside its cluster.
            let byte = glyph.byte as usize;
            let at = cluster_of(byte);
            clusters[at].has_base |= byte <= bases[at];
            clusters[at].faces.push((glyph.byte, run.face));
            clusters[at]
                .glyphs
                .push(fonts.system_glyph(font_id, run.color, glyph));
        }
    }
    clusters
}

/// A cluster is never split between two fonts. Draw it with the first of
/// `faces` that has all of it, the base's first, or else as one box.
fn in_one_face(
    fonts: &Fonts<'_>,
    attached: &Attached,
    request: &SystemRequest<'_>,
    mut faces: Vec<(u32, SystemFaceKey)>,
    level: u8,
) -> Vec<Glyph> {
    let system = &fonts.system.system;
    // Glyphs come in visual order; the base is first in the source.
    faces.sort_by_key(|&(byte, _)| byte);
    let mut tried = Vec::new();
    for (_, face) in faces {
        if tried.contains(&face) {
            continue;
        }
        tried.push(face);
        let shaped = system.shape_in(attached.provider.as_ref(), request, face);
        let font_id = system.face_id(face, fonts.system.allocator());
        if let (Some(shaped), Some(font_id)) = (shaped, font_id) {
            return shaped
                .runs
                .iter()
                .flat_map(|run| run.glyphs.iter().map(move |glyph| (run.color, glyph)))
                .map(|(color, glyph)| fonts.system_glyph(font_id, color, glyph))
                .collect();
        }
    }
    match fonts.lacked(request.text.chars()) {
        Some(c) => vec![fonts.missing(c)],
        // Only the emoji form was asked of the system.
        None => fonts.own_cluster(request.text, level),
    }
}

/// Cut `text` into units and give each its glyphs. `levels`: the bidi level of
/// each of its bytes, which a part of a source takes from the whole.
pub(super) fn units(
    fonts: &Fonts<'_>,
    attached: &Attached,
    text: &str,
    levels: &[u8],
    language: Option<&str>,
) -> Vec<Unit> {
    let graphemes: Vec<(usize, &str)> = text.grapheme_indices(true).collect();
    let is_hard = |s: &str| s.chars().any(|c| bidi_class(c) == BidiClass::B);
    let from_system: Vec<bool> = graphemes
        .iter()
        .map(|&(_, s)| !is_hard(s) && fonts.needs_system(s))
        .collect();

    let mut units: Vec<Unit> = Vec::with_capacity(graphemes.len());
    let mut scalar = 0u32;
    let mut index = 0;
    while index < graphemes.len() {
        let (start, cluster) = graphemes[index];
        let level = levels[start];
        if !from_system[index] {
            let hard = is_hard(cluster);
            let glyphs = cluster
                .chars()
                .enumerate()
                .filter(|&(_, c)| !hard && !is_ignorable(c))
                .map(|(at, c)| fonts.own_glyph(c, at == 0, level))
                .collect();
            units.push(Unit {
                bytes: start..start + cluster.len(),
                scalar,
                level,
                glyphs,
                hard,
            });
            scalar += cluster.chars().count() as u32;
            index += 1;
            continue;
        }

        // A span: the system's clusters of one direction, shaped whole.
        let mut end = index + 1;
        while end < graphemes.len() && from_system[end] && levels[graphemes[end].0] == level {
            end += 1;
        }
        let span_end = graphemes.get(end).map_or(text.len(), |&(at, _)| at);
        let starts: Vec<usize> = graphemes[index..end]
            .iter()
            .map(|&(at, _)| at - start)
            .collect();
        let rtl = level % 2 == 1;
        let shaped = shape_span(
            fonts,
            attached,
            &text[start..span_end],
            &starts,
            language,
            rtl,
        );
        let span_first = units.len();
        // The faces of each unit of the span.
        let mut faces: Vec<Vec<(u32, SystemFaceKey)>> = Vec::new();
        for (shaped, &(at, cluster)) in shaped.into_iter().zip(&graphemes[index..end]) {
            let Shaped {
                mut glyphs,
                has_base,
                uncovered,
                faces: seen,
            } = shaped;
            let bytes = at..at + cluster.len();
            let chars = cluster.chars().count() as u32;
            let glyphless = !has_base && !cluster.chars().all(is_ignorable);
            if uncovered.is_empty() && glyphless && units.len() > span_first {
                // A glyph of the cluster before stands for this one too.
                let previous = units.last_mut().expect("span has a unit");
                previous.bytes.end = bytes.end;
                // Its marks stay, in visual order.
                let place = if rtl { 0 } else { previous.glyphs.len() };
                previous.glyphs.splice(place..place, glyphs);
                faces.last_mut().expect("one for each unit").extend(seen);
                scalar += chars;
                continue;
            }
            // The text's own face may have what was only asked in emoji form.
            let boxed = glyphless || !uncovered.is_empty();
            let lacking = boxed.then(|| {
                let listed = fonts.lacked(uncovered.iter().copied());
                listed.or_else(|| fonts.lacked(cluster.chars()))
            });
            if let Some(c) = lacking.flatten() {
                // Parts of a cluster are no use: one box.
                glyphs = vec![fonts.missing(c)];
            } else if boxed {
                // Only the emoji form was missing.
                glyphs = fonts.own_cluster(cluster, level);
            }
            faces.push(seen);
            units.push(Unit {
                bytes,
                scalar,
                level,
                glyphs,
                hard: false,
            });
            scalar += chars;
        }
        // Only now is every cluster whole, with the marks that joined it.
        for (unit, faces) in units[span_first..].iter_mut().zip(faces) {
            let first = unit.glyphs.first().map(|glyph| glyph.font_id);
            let split = unit.glyphs.iter().any(|g| Some(g.font_id) != first);
            if split && unit.glyphs.iter().any(|glyph| glyph.system) {
                let cluster = &text[unit.bytes.clone()];
                let request = fonts.request(cluster, language, rtl);
                unit.glyphs = in_one_face(fonts, attached, &request, faces, level);
            }
        }
        index = end;
    }
    kern(fonts, &mut units);
    units
}

/// Kern neighbors of one face of the application, as its own layout does.
fn kern(fonts: &Fonts<'_>, units: &mut [Unit]) {
    let mut previous: Option<(usize, usize)> = None;
    for unit in 0..units.len() {
        if units[unit].hard {
            previous = None;
        }
        for at in 0..units[unit].glyphs.len() {
            let glyph = units[unit].glyphs[at];
            if let Some((before_unit, before_at)) = previous {
                let before = units[before_unit].glyphs[before_at];
                let same = before.font_id == glyph.font_id
                    && !glyph.system
                    && units[unit].level % 2 == 0
                    && units[before_unit].level == units[unit].level;
                if let Some(face) = fonts.system.sfnt_face(glyph.font_id).filter(|_| same) {
                    units[before_unit].glyphs[before_at].advance +=
                        face.kerning(before.glyph_id as u16, glyph.glyph_id as u16) as f32
                            * (fonts.spec.font_size_px / face.units_per_em() as f32);
                }
            }
            previous = Some((unit, at));
        }
    }
}
