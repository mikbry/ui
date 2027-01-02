//! Windowing vocabulary shared by the retained shell (#605).
//!
//! What a window reports has the neutral types of
//! [`mikui_core::platform::window_event`], whatever the window system, and
//! the window itself is a [`mikui_core::platform::HostWindow`]. Only the code
//! that opens a window of winit names winit's type.

#[cfg(all(winit_shell, target_os = "macos"))]
pub use winit::window::Window;

/// The physical key for a macOS virtual key code, as AppKit reports it.
#[cfg(all(feature = "appkit-host", target_os = "macos"))]
pub use mikui_native::mac_keys::physical_key as physical_key_from_mac_code;

pub use mikui_core::platform::window_event::{
    DeviceEvent, DeviceId, ElementState, Ime, Key, KeyCode, ModifiersState, MouseButton,
    MouseScrollDelta, NamedKey, PhysicalKey, PhysicalPosition, PhysicalSize, Theme, Touch,
    TouchPhase, WindowEvent,
};
