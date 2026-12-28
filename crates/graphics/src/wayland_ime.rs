//! The end of an input method session on Wayland, for a window of winit.
//!
//! winit tells `Ime::Disabled` and `Ime::Enabled` itself, ahead of what the
//! compositor sent before, and drops the serial that says which session a
//! commit belongs to. So the only safe order is to wait: once a round trip
//! that follows the disable has ended, winit's queue holds all that is left of
//! the old session, and its next turn delivers it.
#![allow(unsafe_code)]

use wayland_client::{backend::Backend, Connection};
use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use winit::window::Window;

pub(crate) fn is_wayland(window: &Window) -> bool {
    window
        .display_handle()
        .is_ok_and(|handle| matches!(handle.as_raw(), RawDisplayHandle::Wayland(_)))
}

/// Block until the compositor has answered every request made so far. Call it
/// right after the input method went off. Does nothing on X11.
pub(crate) fn finish_session(window: &Window) {
    let Ok(handle) = window.display_handle() else {
        return;
    };
    let RawDisplayHandle::Wayland(handle) = handle.as_raw() else {
        return;
    };
    // SAFETY: the display is winit's own libwayland connection, which the
    // borrowed window keeps open for the duration of this call. The backend
    // does not own it, and reads on an event queue of its own: what it reads
    // for winit stays in winit's queue.
    let backend = unsafe { Backend::from_foreign_display(handle.display.as_ptr().cast()) };
    // Fails only on a broken connection, which ends winit's loop as well.
    let _ = Connection::from_backend(backend).roundtrip();
}
