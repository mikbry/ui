//! Windowing vocabulary shared by the retained shell (#605).
//!
//! With the `winit` feature these are winit's own types, so the compatibility
//! shell is unchanged. Without it (the owned macOS AppKit host) they are
//! small stand-ins with the same names and variants the shell reads, so
//! `WgpuApp` compiles without winit or its window-side objc2 crates.

#[cfg(winit_shell)]
pub use winit::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::{DeviceId, ElementState, Ime, MouseButton, MouseScrollDelta, Touch, TouchPhase},
    keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey},
    window::{CursorIcon, Theme, Window},
};

/// The physical key for a macOS virtual key code, as AppKit reports it.
#[cfg(all(winit_shell, feature = "appkit-host", target_os = "macos"))]
pub fn physical_key_from_mac_code(code: u16) -> PhysicalKey {
    use winit::platform::scancode::PhysicalKeyExtScancode;
    PhysicalKey::from_scancode(code.into())
}

#[cfg(all(not(winit_shell), feature = "appkit-host", target_os = "macos"))]
pub fn physical_key_from_mac_code(code: u16) -> PhysicalKey {
    // Carbon `kVK_*` values for the keys the shell reads.
    let key = match code {
        0 => KeyCode::KeyA,
        1 => KeyCode::KeyS,
        2 => KeyCode::KeyD,
        7 => KeyCode::KeyX,
        8 => KeyCode::KeyC,
        9 => KeyCode::KeyV,
        11 => KeyCode::KeyB,
        13 => KeyCode::KeyW,
        14 => KeyCode::KeyE,
        18 => KeyCode::Digit1,
        19 => KeyCode::Digit2,
        36 => KeyCode::Enter,
        48 => KeyCode::Tab,
        49 => KeyCode::Space,
        51 => KeyCode::Backspace,
        53 => KeyCode::Escape,
        76 => KeyCode::NumpadEnter,
        97 => KeyCode::F6,
        109 => KeyCode::F10,
        110 => KeyCode::ContextMenu,
        115 => KeyCode::Home,
        116 => KeyCode::PageUp,
        117 => KeyCode::Delete,
        119 => KeyCode::End,
        121 => KeyCode::PageDown,
        123 => KeyCode::ArrowLeft,
        124 => KeyCode::ArrowRight,
        125 => KeyCode::ArrowDown,
        126 => KeyCode::ArrowUp,
        // Keep the raw code so unmapped keys stay distinct from each other.
        other => return PhysicalKey::Unidentified(NativeKeyCode::MacOS(other)),
    };
    PhysicalKey::Code(key)
}

#[cfg(not(winit_shell))]
pub use stand_in::*;

#[cfg(not(winit_shell))]
mod stand_in {
    pub use mikui_core::platform::window_event::{
        DeviceId, ElementState, Ime, Key, KeyCode, LogicalPosition, LogicalSize, ModifiersState,
        MouseButton, MouseScrollDelta, NamedKey, NativeKeyCode, PhysicalKey, PhysicalPosition,
        PhysicalSize, Pixel, Theme, Touch, TouchPhase,
    };

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum CursorIcon {
        Default,
        Pointer,
        Text,
    }
    /// Placeholder for the winit window the owned host never creates.
    #[derive(Debug)]
    pub struct Window;
    #[allow(clippy::unused_self)]
    impl Window {
        pub fn request_redraw(&self) {}
        pub fn scale_factor(&self) -> f64 {
            1.0
        }
        pub fn inner_size(&self) -> PhysicalSize<u32> {
            PhysicalSize::new(0, 0)
        }
        pub fn theme(&self) -> Option<Theme> {
            None
        }
        pub fn has_focus(&self) -> bool {
            false
        }
        pub fn set_cursor(&self, _icon: CursorIcon) {}
        pub fn set_ime_allowed(&self, _allowed: bool) {}
        pub fn set_ime_cursor_area<P, S>(&self, _position: P, _size: S) {}
    }
}
