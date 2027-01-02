//! What one call to draw a window did. The loop of a window reads it; the
//! renderer that draws gives it.

/// Outcome of a single `Renderer::render` call. Mirrors the upstream
/// reference's contract so the event-loop shell knows when to reconfigure
/// the surface vs. just drive another frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RenderOutcome {
    /// Frame was submitted and presented.
    Drawn,
    /// Frame was skipped because the surface was not ready
    /// (timeout / occluded / validation). The next redraw should retry.
    Skipped,
    /// The surface is outdated or lost; caller must call `resize` (or
    /// reconfigure) before the next render.
    NeedsReconfigure,
    /// The graphics device is lost and nothing was drawn. The renderer
    /// replaces it as it goes on being drawn:
    /// `SurfaceRenderer::redraw_at` says when to draw again.
    DeviceLost,
}
