//! Windowing vocabulary shared by the retained shell (#605).
//!
//! What a window reports has the neutral types of
//! [`mikui_core::platform::window_event`], whatever the window system, and
//! the window itself is a [`mikui_core::platform::HostWindow`]. Only the code
//! that opens a window of winit names winit's type.

#[cfg(all(winit_shell, target_os = "macos"))]
pub use winit::window::Window;

/// The physical key for a macOS virtual key code, as AppKit reports it.
#[cfg(all(winit_shell, feature = "appkit-host", target_os = "macos"))]
pub fn physical_key_from_mac_code(code: u16) -> PhysicalKey {
    use winit::platform::scancode::PhysicalKeyExtScancode;
    mikui_native::winit_events::physical_key(winit::keyboard::PhysicalKey::from_scancode(
        code.into(),
    ))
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
pub use mikui_core::platform::window_event::NativeKeyCode;
pub use mikui_core::platform::window_event::{
    DeviceEvent, DeviceId, ElementState, Ime, Key, KeyCode, ModifiersState, MouseButton,
    MouseScrollDelta, NamedKey, PhysicalKey, PhysicalPosition, PhysicalSize, Theme, Touch,
    TouchPhase, WindowEvent,
};
