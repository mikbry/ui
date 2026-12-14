//! Opt-in mixed Latin/Arabic companion to [`crate::latin_text`]. Same isolated
//! root, identity transform, DPR=1 and no-clip contract; no widget integration.

use std::sync::Arc;

use mikui_text::shaping::opentype::bidi::ParagraphDirection;
use mikui_text::shaping::opentype::{BidiLayout, BidiLayoutError};
use mikui_text::{CompositeTextSystem, FontId, LayoutSpec};

use crate::latin_text::{root_scene, LatinTextError};
use crate::{Color, Point, Rect, Scene, Size};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BidiTextError {
    Layout(BidiLayoutError),
    Paint(LatinTextError),
}

impl std::fmt::Display for BidiTextError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "guarded bidi text rejected: {self:?}")
    }
}
impl std::error::Error for BidiTextError {}

/// Frozen registry and geometry shared by retained measurement and paint.
/// Invisible source controls and verified U+0020 ink are omitted from paint;
/// original ranges and all advances remain in `layout().measured()`.
#[derive(Clone)]
pub struct GuardedBidiText {
    system: Arc<CompositeTextSystem>,
    layout: Arc<BidiLayout>,
    paint_runs: Arc<[mikui_text::LayoutRun]>,
    ink: [f32; 4],
}

impl GuardedBidiText {
    pub(crate) fn paint_runs(&self) -> &[mikui_text::LayoutRun] {
        &self.paint_runs
    }

    #[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
    pub(crate) fn ink_fits(&self, origin: Point, viewport: Size) -> bool {
        crate::latin_text::ink_fits(self.ink, origin, viewport)
    }

    pub fn layout(&self) -> &BidiLayout {
        &self.layout
    }

    pub fn system(&self) -> &CompositeTextSystem {
        &self.system
    }

    /// Check actual ink including attached marks, using the Latin seam's
    /// two-pixel coverage/baseline-snap reserve. Never splice into other scopes.
    pub fn scene(
        &self,
        origin: Point,
        viewport: Size,
        color: Color,
    ) -> Result<Scene, BidiTextError> {
        root_scene(&self.paint_runs, self.ink, origin, viewport, color)
            .map_err(BidiTextError::Paint)
    }
}

/// Prepare one complete unwrapped paragraph. `candidates` explicitly selects
/// the face (overriding `spec.font_id`) using #812's whole-input fallback.
/// No implicit bitmap/scalar repair: on any refusal callers retain the original
/// source/spec and may explicitly degrade the entire request. Bitmap-only
/// builds deterministically refuse, leaving the legacy provider usable.
pub fn prepare_bidi_text(
    system: Arc<CompositeTextSystem>,
    source: &str,
    spec: &LayoutSpec,
    max_width_px: Option<f32>,
    clip: Option<Rect>,
    candidates: &[FontId],
    direction: ParagraphDirection,
) -> Result<GuardedBidiText, BidiTextError> {
    if clip.is_some() {
        return Err(BidiTextError::Paint(LatinTextError::Clipping));
    }
    #[cfg(not(feature = "slug"))]
    {
        let _ = (system, source, spec, max_width_px, candidates, direction);
        Err(BidiTextError::Paint(LatinTextError::Renderer))
    }
    #[cfg(feature = "slug")]
    {
        let layout = mikui_text::shaping::opentype::layout_bidi_line(
            &system,
            source,
            spec,
            max_width_px,
            candidates,
            direction,
        )
        .map_err(BidiTextError::Layout)?;
        let (paint_runs, ink) = crate::latin_text::preflight_runs(
            &system,
            layout.source(),
            layout.source_ranges(),
            layout.measured(),
        )
        .map_err(BidiTextError::Paint)?;
        Ok(GuardedBidiText {
            system,
            layout: Arc::new(layout),
            paint_runs: paint_runs.into(),
            ink,
        })
    }
}
