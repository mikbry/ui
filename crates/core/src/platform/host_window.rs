//! The window of an application, as whoever draws in it sees it.
//!
//! A platform owns the window and gives this. The reader asks it what a
//! window system knows (size, scale, light or dark, keyboard focus) and what
//! only the window can do (another frame, the cursor, the input method), and
//! names no window system.

use std::any::Any;
use std::fmt;

use super::window_event::{PhysicalPosition, PhysicalSize, Theme};
use super::CursorKind;

/// One window of a platform.
pub trait HostWindow: Any + fmt::Debug {
    /// The size of its content in pixels of the screen.
    fn inner_size(&self) -> PhysicalSize<u32>;
    /// Pixels of the screen for one logical pixel.
    fn scale_factor(&self) -> f64;
    /// The system's light or dark setting as the window has it, if it tells.
    fn theme(&self) -> Option<Theme>;
    /// Whether the window has the keyboard.
    fn has_focus(&self) -> bool;
    /// Ask for one more frame.
    fn request_redraw(&self);
    fn set_cursor(&self, cursor: CursorKind);
    /// Switch the input method. Off also ends what it was composing, in the
    /// way the system needs.
    fn set_ime_allowed(&self, allowed: bool);
    /// Where the caret is, so that the input method opens beside it.
    fn set_ime_cursor_area(&self, position: PhysicalPosition<f64>, size: PhysicalSize<f64>);
    /// Whether the input method writes in a password, which it must not
    /// learn or suggest. A window that cannot say so does nothing.
    fn set_ime_password(&self, password: bool);
    /// The window system, where the behaviour of the input method depends on
    /// it: `"wayland"` or `"x11"` on Linux. `None` elsewhere.
    fn ime_system(&self) -> Option<&'static str> {
        None
    }
    /// For the platform that made the window, to find its own type again.
    fn as_any(&self) -> &dyn Any;
}
