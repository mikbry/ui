//! The keys of a Mac keyboard by their virtual key codes, as AppKit
//! reports them, in the neutral words of
//! [`mikui_core::platform::window_event`].

use mikui_core::platform::window_event::PhysicalKey;
#[cfg(not(feature = "winit"))]
use mikui_core::platform::window_event::{KeyCode, NativeKeyCode};

/// The physical key for a macOS virtual key code, as AppKit reports it.
#[cfg(feature = "winit")]
pub fn physical_key(code: u16) -> PhysicalKey {
    use winit::platform::scancode::PhysicalKeyExtScancode;
    crate::winit_events::physical_key(winit::keyboard::PhysicalKey::from_scancode(code.into()))
}

/// The physical key for a macOS virtual key code, from the table of the
/// keys the shell reads: this build has no winit.
#[cfg(not(feature = "winit"))]
pub fn physical_key(code: u16) -> PhysicalKey {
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
