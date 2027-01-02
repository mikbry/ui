//! A window of winit as the neutral [`HostWindow`].

use std::any::Any;
use std::sync::Arc;

use mikui_core::platform::window_event::{PhysicalPosition, PhysicalSize, Theme};
use mikui_core::platform::{CursorKind, HostWindow};
use winit::window::{CursorIcon, ImePurpose, Window};

use crate::winit_events;

/// The window, shared with the renderer that draws in it.
#[derive(Clone, Debug)]
pub struct WinitWindow(Arc<Window>);

impl WinitWindow {
    pub fn new(window: Arc<Window>) -> Self {
        Self(window)
    }

    /// winit's own window.
    pub fn window(&self) -> &Arc<Window> {
        &self.0
    }
}

impl HostWindow for WinitWindow {
    fn inner_size(&self) -> PhysicalSize<u32> {
        winit_events::physical_size(self.0.inner_size())
    }

    fn scale_factor(&self) -> f64 {
        self.0.scale_factor()
    }

    fn theme(&self) -> Option<Theme> {
        self.0.theme().map(winit_events::theme)
    }

    fn has_focus(&self) -> bool {
        self.0.has_focus()
    }

    fn request_redraw(&self) {
        self.0.request_redraw();
    }

    fn set_cursor(&self, cursor: CursorKind) {
        self.0.set_cursor(match cursor {
            CursorKind::Pointer => CursorIcon::Pointer,
            CursorKind::Text => CursorIcon::Text,
            _ => CursorIcon::Default,
        });
    }

    fn set_ime_allowed(&self, allowed: bool) {
        self.0.set_ime_allowed(allowed);
        #[cfg(target_os = "macos")]
        if !allowed {
            crate::macos_ime::discard_marked_text(&self.0);
        }
        #[cfg(target_os = "linux")]
        if !allowed {
            crate::wayland_ime::finish_session(&self.0);
        }
    }

    fn set_ime_cursor_area(&self, position: PhysicalPosition<f64>, size: PhysicalSize<f64>) {
        self.0.set_ime_cursor_area(
            winit::dpi::PhysicalPosition::new(position.x, position.y),
            winit::dpi::PhysicalSize::new(size.width, size.height),
        );
    }

    fn set_ime_password(&self, password: bool) {
        self.0.set_ime_purpose(if password {
            ImePurpose::Password
        } else {
            ImePurpose::Normal
        });
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
