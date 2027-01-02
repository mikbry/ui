//! What the retained app asks of the renderer of its window.
//!
//! No GPU type is named here: the app paces and draws a window through this
//! trait, whichever backend draws it.

use std::any::Any;
use std::fmt;
use std::time::Instant;

use mikui_core::error::MikuiError;
use mikui_text::{FontId, TextSystem};

use crate::render_outcome::RenderOutcome;
use crate::scene::Scene;
use crate::types::Color;

/// The renderer of one window, as the app that owns the window's content
/// sees it.
pub trait WindowRenderer {
    /// The size of the surface, in physical pixels.
    fn size(&self) -> (u32, u32);
    /// Give the surface a new size, in physical pixels.
    fn resize(&mut self, width: u32, height: u32);
    /// Whether the surface lets what is behind the window show.
    fn is_transparent(&self) -> bool;
    /// The colour each frame starts from.
    fn set_clear_color(&mut self, color: Color);
    /// The fonts for text drawn as vector outlines: regular, bold and medium.
    /// `None` keeps the bitmap text for that weight. A renderer without such
    /// text does nothing.
    fn set_vector_fonts(
        &mut self,
        regular: Option<FontId>,
        bold: Option<FontId>,
        medium: Option<FontId>,
    );
    /// Draw one frame.
    ///
    /// # Errors
    ///
    /// The scene cannot be drawn. A lost device is no error: see
    /// [`RenderOutcome::DeviceLost`].
    fn render(
        &mut self,
        scene: &Scene,
        text_system: &dyn TextSystem,
    ) -> Result<RenderOutcome, MikuiError>;
    /// Whether the renderer has a graphics device now.
    fn has_device(&self) -> bool;
    /// When the renderer wants to be drawn to get a device again; `None` when
    /// it has one or will not try.
    fn redraw_at(&self) -> Option<Instant>;
    /// Let go of a lost device. Says whether there was one.
    fn release_lost_device(&mut self) -> bool;
    /// Why no device can be had any more, once.
    fn take_device_failure(&mut self) -> Option<String>;
}

/// A window renderer an app can keep: one that can also be asked for the type
/// it was made as, by whoever made it.
pub trait OwnedWindowRenderer: WindowRenderer + Any + fmt::Debug {}

impl<R: WindowRenderer + Any + fmt::Debug> OwnedWindowRenderer for R {}

/// What makes the renderers of an app's windows and outlives each of them, so
/// a later window uses what an earlier one built.
#[cfg_attr(not(native_shell), allow(dead_code))]
pub(crate) trait WindowRenderers: Any + fmt::Debug {
    /// The renderer of `window`. `transparent` asks for a surface that lets
    /// what is behind the window show.
    ///
    /// # Errors
    ///
    /// No renderer can be made for the window.
    #[cfg(winit_shell)]
    fn renderer_of(
        &self,
        window: std::sync::Arc<winit::window::Window>,
        transparent: bool,
    ) -> Result<Box<dyn OwnedWindowRenderer>, MikuiError>;
}
