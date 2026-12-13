//! Opt-in guarded integration seam, not a global `TextSystem` provider.
//!
//! Ordinary widgets can wrap, clip and repair individual glyphs; those paths
//! cannot safely consume merged clusters. This seam returns an isolated root
//! scene for identity transform / DPR=1 rendering with its associated frozen
//! registry. Never splice it into clipping/transform scopes or remeasure it
//! through the scalar `ShapedText` format. Defaults and font selection are unchanged.

use std::{num::NonZeroUsize, sync::Arc};

use mikui_text::shaping::opentype::{layout_latin_span, LatinLayout, LatinLayoutError};
use mikui_text::{CompositeTextSystem, LayoutSpec};

use crate::{Color, Point, Primitive, Rect, Scene, Size};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LatinTextError {
    Renderer,
    Clipping,
    Layout(LatinLayoutError),
    Extraction,
}

impl std::fmt::Display for LatinTextError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "guarded Latin text rejected: {self:?}")
    }
}
impl std::error::Error for LatinTextError {}

/// A preflighted span bound to the registry that shaped it. The runs used for
/// retained paint are the same runs measured by the existing core adapter.
pub struct GuardedLatinText {
    system: Arc<CompositeTextSystem>,
    layout: LatinLayout,
    paint_runs: Vec<mikui_text::LayoutRun>,
    ink: [f32; 4],
}

impl GuardedLatinText {
    pub fn layout(&self) -> &LatinLayout {
        &self.layout
    }

    pub fn system(&self) -> &CompositeTextSystem {
        &self.system
    }

    /// Build a root scene, checking actual ink against the surface rather
    /// than assuming logical width/line height encloses attached marks.
    /// Two logical pixels conservatively reserve coverage and baseline snap
    /// slack for the supported identity / DPR=1 scope.
    pub fn scene(
        &self,
        origin: Point,
        viewport: Size,
        color: Color,
    ) -> Result<Scene, LatinTextError> {
        root_scene(&self.paint_runs, self.ink, origin, viewport, color)
    }
}

/// No implicit fallback. Rejection leaves the original source/spec and
/// registry intact so a caller can explicitly degrade the *whole* request.
/// Passing any clip rejects, even one apparently wider than logical advances.
pub fn prepare_latin_text(
    system: Arc<CompositeTextSystem>,
    source: &str,
    spec: &LayoutSpec,
    max_width_px: Option<f32>,
    clip: Option<Rect>,
    max_clusters: NonZeroUsize,
) -> Result<GuardedLatinText, LatinTextError> {
    if clip.is_some() {
        return Err(LatinTextError::Clipping);
    }
    if !cfg!(feature = "slug") {
        return Err(LatinTextError::Renderer);
    }
    let layout = layout_latin_span(&system, source, spec, max_width_px, max_clusters)
        .map_err(LatinTextError::Layout)?;
    preflight(system, layout)
}

#[cfg(not(feature = "slug"))]
fn preflight(
    _system: Arc<CompositeTextSystem>,
    _layout: LatinLayout,
) -> Result<GuardedLatinText, LatinTextError> {
    Err(LatinTextError::Renderer)
}

#[cfg(feature = "slug")]
fn preflight(
    system: Arc<CompositeTextSystem>,
    layout: LatinLayout,
) -> Result<GuardedLatinText, LatinTextError> {
    let (paint_runs, ink) = preflight_runs(
        &system,
        layout.source(),
        layout.source_ranges(),
        layout.measured(),
    )?;
    Ok(GuardedLatinText {
        system,
        layout,
        paint_runs,
        ink,
    })
}

pub(crate) fn root_scene(
    paint_runs: &[mikui_text::LayoutRun],
    ink: [f32; 4],
    origin: Point,
    viewport: Size,
    color: Color,
) -> Result<Scene, LatinTextError> {
    if !ink_fits(ink, origin, viewport) {
        return Err(LatinTextError::Clipping);
    }
    let mut scene = Scene::new(viewport);
    for run in paint_runs {
        scene.push(Primitive::PositionedText {
            run: Arc::new(run.clone()),
            origin,
            color,
        });
    }
    Ok(scene)
}

pub(crate) fn ink_fits(ink: [f32; 4], origin: Point, viewport: Size) -> bool {
    [origin.x, origin.y, viewport.width, viewport.height]
        .iter()
        .all(|v| v.is_finite())
        && viewport.width > 0.0
        && viewport.height > 0.0
        && origin.x + ink[0] >= 2.0
        && origin.y + ink[1] >= 2.0
        && origin.x + ink[2] <= viewport.width - 2.0
        && origin.y + ink[3] <= viewport.height - 2.0
}

#[cfg(feature = "slug")]
pub(crate) fn preflight_runs(
    system: &CompositeTextSystem,
    source: &str,
    source_ranges: &[(std::ops::Range<usize>, std::ops::Range<usize>)],
    measured: &mikui_text::TextLayout,
) -> Result<(Vec<mikui_text::LayoutRun>, [f32; 4]), LatinTextError> {
    use mikui_text::{Affine2Fixed, TextSystem};
    use mikui_vector2d::{extract_slug_glyph, SlugBlobCache, SlugConfig, SlugGlyphKey};
    let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
    let mut paint_runs = measured.runs.clone();
    let mut ink = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for run in &mut paint_runs {
        let face = system
            .sfnt_face(run.font_id)
            .ok_or(LatinTextError::Extraction)?;
        let mut visible = Vec::new();
        for glyph in &run.glyphs {
            let outline = face
                .glyph_outline(glyph.glyph_id as u16)
                .map_err(|_| LatinTextError::Extraction)?;
            if outline.commands.is_empty() {
                let Some((bytes, scalars)) = source_ranges
                    .iter()
                    .find(|(_, scalars)| scalars.start == glyph.cluster as usize)
                else {
                    return Err(LatinTextError::Extraction);
                };
                // Only an actual single U+0020 may be inkless. Omit it from
                // paint entirely: per-scalar repair must never reconstruct a
                // shaped cluster. Its advance remains in measured runs.
                if &source[bytes.clone()] != " "
                    || scalars.len() != 1
                    || face.glyph_index(' ').map(u32::from) != Some(glyph.glyph_id)
                    || glyph.x_advance_px <= 0.0
                {
                    return Err(LatinTextError::Extraction);
                }
                continue;
            }
            let key = SlugGlyphKey::from_run(run, glyph.glyph_id, Affine2Fixed::IDENTITY, 1.0);
            extract_slug_glyph(&mut cache, key, face).map_err(|_| LatinTextError::Extraction)?;
            let scale = run.font_size_px / f32::from(outline.units_per_em);
            let x = run.origin_x_px + glyph.x_px + glyph.x_offset_px;
            let y = run.line_y_baseline_px - glyph.y_offset_px;
            let b = outline.ink_bounds;
            ink[0] = ink[0].min(x + b.min_x * scale);
            ink[1] = ink[1].min(y - b.max_y * scale);
            ink[2] = ink[2].max(x + b.max_x * scale);
            ink[3] = ink[3].max(y - b.min_y * scale);
            visible.push(*glyph);
        }
        run.glyphs = visible;
    }
    if !ink.iter().all(|v| v.is_finite()) {
        return Err(LatinTextError::Extraction);
    }
    Ok((paint_runs, ink))
}
