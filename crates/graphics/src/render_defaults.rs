//! The entry points of the renderer and of the capture that start from the
//! default page colour. They resolve that colour here, from the theme, and
//! hand it to `render/` as a value: the drawing code knows no theme.

#[cfg(not(target_arch = "wasm32"))]
use crate::types::Color;

/// [`Renderer`]'s own `clear_color` field's (and
/// [`super::capture::capture_scene_rgba_with_slug_weights`]'s own `None`
/// fallback's) un-overridden default, sRGB and forced opaque: the library
/// default theme's own `tokens.surface` — *not* `clear_color`/
/// `native_clear_color`'s unrelated, theme-independent literal. A
/// `Renderer`/offscreen-capture consumer who renders default-themed content
/// and never overrides this must still get a backdrop that matches what
/// that content actually paints against.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn default_page_colour() -> Color {
    Color {
        a: 1.0,
        ..crate::theme::WgpuTheme::default().tokens.surface
    }
}

#[cfg(all(winit_shell, not(target_arch = "wasm32")))]
impl crate::render::Renderer {
    /// Async constructor — requests an adapter, creates the device + queue,
    /// configures the surface, builds the UI pipeline.
    ///
    /// `transparent` (#558 vibrancy review Finding 2): when `true`, the
    /// surface is configured with a real alpha-compositing mode when the
    /// adapter/surface combination advertises one —
    /// `wgpu::CompositeAlphaMode::PostMultiplied` on Metal,
    /// `PreMultiplied` on every other backend (#558 vibrancy review round
    /// 15, Finding 1: `PostMultiplied` is only this renderer's already-
    /// premultiplied shader output's own real match on Metal's own
    /// non-standard handling of it — see `pick_alpha_mode`'s own doc for
    /// why) — falling back to opaque, with a warning, if it advertises
    /// neither, and
    /// [`Self::set_clear_color`] stops forcing the clear alpha to `1.0` —
    /// so a frame's own alpha actually reaches the window compositor
    /// instead of being discarded. Pass `false` for the ordinary opaque
    /// window every caller got before this parameter existed. **Breaking
    /// (pre-1.0):** this constructor gained a parameter; every caller must
    /// pass a value (`false` reproduces the old behavior exactly).
    ///
    /// The window is an application of its own; see [`Self::new_in`].
    pub async fn new(
        window: std::sync::Arc<winit::window::Window>,
        transparent: bool,
    ) -> Result<Self, mikui_core::error::MikuiError> {
        Self::new_in(
            &crate::render::ApplicationRenderer::default(),
            window,
            transparent,
        )
        .await
    }

    /// [`Self::new`] for a window of `application`, reusing the device and
    /// caches its earlier windows built.
    #[doc(hidden)]
    pub async fn new_in(
        application: &crate::render::ApplicationRenderer,
        window: std::sync::Arc<winit::window::Window>,
        transparent: bool,
    ) -> Result<Self, mikui_core::error::MikuiError> {
        Self::new_in_with_clear(application, window, transparent, default_page_colour()).await
    }
}

#[cfg(target_os = "macos")]
impl<'window> crate::render::AppKitRenderer<'window> {
    /// Attach to the retained content view at its current backing extent.
    /// Call on process main with a visible, nonempty window.
    ///
    /// The window is an application of its own; see [`Self::for_appkit_in`].
    pub fn for_appkit(
        window: &'window mikui_native::appkit::AppKitWindow,
    ) -> Result<Self, mikui_core::error::MikuiError> {
        Self::for_appkit_in(&crate::render::ApplicationRenderer::default(), window)
    }

    /// [`Self::for_appkit`] for a window of `application`, reusing the device
    /// and caches its earlier windows built.
    #[doc(hidden)]
    pub fn for_appkit_in(
        application: &crate::render::ApplicationRenderer,
        window: &'window mikui_native::appkit::AppKitWindow,
    ) -> Result<Self, mikui_core::error::MikuiError> {
        Self::for_appkit_in_with_clear(application, window, default_page_colour())
    }
}

#[cfg(native_shell)]
impl crate::render::DebugFrame {
    /// The format, sample count and default faces that an opaque window of
    /// `width` by `height` physical pixels takes on Metal.
    pub fn new(width: u32, height: u32) -> Result<Self, mikui_core::error::MikuiError> {
        Self::new_with_clear(width, height, default_page_colour())
    }
}

#[cfg(all(not(target_arch = "wasm32"), feature = "offscreen"))]
mod capture {
    use super::default_page_colour;
    use crate::render::capture::capture_scene_resolved;
    use crate::render::offscreen::{OffscreenError, OffscreenRenderer};
    use crate::Scene;
    use mikui_text::TextSystem;

    /// Render `scene` into `offscreen` and read back sRGB-encoded RGBA8 bytes
    /// (tightly packed, `width * height * 4`), ready for `png::Encoder` with no
    /// further color conversion.
    ///
    /// `text_system` must be the same one the caller walked the `AppTree`
    /// against (e.g. [`crate::WgpuApp::text_system`]) — the triangle lane's
    /// bitmap-text tessellation measures and rasterizes glyphs through it, the
    /// same contract [`super::Renderer::render`] has. `slug_font_id` must
    /// likewise be the same `FontId` the caller selected on that text system
    /// (e.g. via [`crate::WgpuApp::set_slug_font_id`]), or `None` to keep every
    /// component's text on the bitmap lane; ignored entirely when this crate's
    /// `slug` feature is off.
    ///
    /// Clears to the library default theme's own `surface` (#549 follow-up
    /// review: this crate's internal `default_theme_surface`, same default
    /// [`super::Renderer::new`] now uses) before either lane draws, so a
    /// capture's background matches what a real window shows underneath any
    /// themed content. Pass an explicit `clear_color` via
    /// [`capture_scene_rgba_with_slug_weights`] to match some other theme
    /// instead.
    pub fn capture_scene_rgba(
        offscreen: &OffscreenRenderer,
        scene: &Scene,
        text_system: &dyn TextSystem,
        slug_font_id: Option<mikui_text::FontId>,
    ) -> Result<Vec<u8>, OffscreenError> {
        capture_scene_rgba_with_slug_weights(
            offscreen,
            scene,
            text_system,
            slug_font_id,
            None,
            None,
            None,
        )
    }

    /// Bold/medium-aware sibling of [`capture_scene_rgba`] (#542) — otherwise
    /// identical, but also selects [`EmbeddedRenderer::set_slug_font_bold`]/
    /// [`EmbeddedRenderer::set_slug_font_medium`] before drawing, so a captured
    /// scene whose walk resolved some runs to [`crate::types::FontWeight::Bold`]/
    /// `Medium` (e.g. a Card title's `font-semibold`, or any themed Button's
    /// always-medium label) renders through those registered faces instead of
    /// falling back to `slug_font_id`'s own regular face for just those runs
    /// the way [`capture_scene_rgba`] (bold/medium always `None`) does —
    /// [`EmbeddedRenderer::set_slug_font_bold`]/[`EmbeddedRenderer::set_slug_font_medium`]'s
    /// own doc comments spell out that same regular-face fallback.
    /// `slug_font_id`'s own doc comment on the `text_system`/registration
    /// contract applies identically to `slug_font_id_bold`/`slug_font_id_medium`.
    ///
    /// `clear_color`: the sRGB color (linearized internally the same way
    /// `offscreen`'s own clear color is elsewhere) `offscreen` clears to before
    /// either lane draws, or `None` for [`capture_scene_rgba`]'s own default —
    /// the library default theme's own `tokens.surface` (#549 follow-up
    /// review: this used to fall back to this crate's unrelated, fixed,
    /// theme-independent `native_clear_color` dark literal, which — once
    /// `WgpuTheme::default()` became light — left a caller who captures
    /// default-themed content and never overrides this with near-invisible
    /// dark-on-dark text, the very bug the theme flip exists to fix). A
    /// caller capturing a scene themed with something *other* than the
    /// library default, that has no windowed/embedded "page" of its own
    /// behind it (#542 — `examples/wgpu-screenshot`'s `shadcn-parity-screenshot`
    /// binary) should still pass that active `WgpuTheme`'s own `tokens.surface`
    /// (forced opaque) here explicitly: that's the one color a real browser
    /// canvas pane's own page background and this capture can actually agree
    /// on, so idle/disabled chrome dims and composites against the same
    /// backdrop either path renders over, rather than some other theme's
    /// surface color.
    pub fn capture_scene_rgba_with_slug_weights(
        offscreen: &OffscreenRenderer,
        scene: &Scene,
        text_system: &dyn TextSystem,
        slug_font_id: Option<mikui_text::FontId>,
        slug_font_id_bold: Option<mikui_text::FontId>,
        slug_font_id_medium: Option<mikui_text::FontId>,
        clear_color: Option<crate::types::Color>,
    ) -> Result<Vec<u8>, OffscreenError> {
        capture_scene_resolved(
            offscreen,
            scene,
            text_system,
            slug_font_id,
            slug_font_id_bold,
            slug_font_id_medium,
            clear_color.unwrap_or_else(default_page_colour),
        )
    }
}
#[cfg(all(not(target_arch = "wasm32"), feature = "offscreen"))]
pub use capture::{capture_scene_rgba, capture_scene_rgba_with_slug_weights};

#[cfg(not(target_arch = "wasm32"))]
impl crate::window_renderer::WindowRenderers for crate::render::ApplicationRenderer {
    fn renderer_of(
        &self,
        window: &dyn mikui_core::platform::HostWindow,
        transparent: bool,
    ) -> Result<Box<dyn crate::window_renderer::OwnedWindowRenderer>, mikui_core::error::MikuiError>
    {
        // Until the renderer leaves this crate (phase 4) it draws in a
        // window of winit and no other.
        #[cfg(not(winit_shell))]
        {
            let _ = (window, transparent);
            Err(mikui_core::error::MikuiError::initialization(
                "this renderer draws in a window of winit",
            ))
        }
        #[cfg(winit_shell)]
        {
            let Some(window) = window
                .as_any()
                .downcast_ref::<mikui_native::winit_window::WinitWindow>()
            else {
                return Err(mikui_core::error::MikuiError::initialization(
                    "this renderer draws in a window of winit",
                ));
            };
            let window = std::sync::Arc::clone(window.window());
            // pollster: deliberate sync init. Adapter and device are resolved
            // once as a window is made, not for each frame, so blocking here is
            // cheaper than an async runtime through the event loop (ADR 0004).
            let renderer =
                pollster::block_on(crate::render::Renderer::new_in(self, window, transparent))?;
            Ok(Box::new(renderer))
        }
    }
}
