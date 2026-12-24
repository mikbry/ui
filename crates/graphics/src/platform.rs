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
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct PhysicalPosition<P> {
        pub x: P,
        pub y: P,
    }
    impl<P> PhysicalPosition<P> {
        pub const fn new(x: P, y: P) -> Self {
            Self { x, y }
        }
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct LogicalPosition<P> {
        pub x: P,
        pub y: P,
    }
    /// Pixel types the shell converts into, as in winit.
    pub trait Pixel: Copy {
        fn from_f64(value: f64) -> Self;
    }
    impl Pixel for f32 {
        fn from_f64(value: f64) -> Self {
            value as f32
        }
    }
    impl Pixel for f64 {
        fn from_f64(value: f64) -> Self {
            value
        }
    }
    impl PhysicalPosition<f64> {
        pub fn to_logical<X: Pixel>(self, scale_factor: f64) -> LogicalPosition<X> {
            LogicalPosition {
                x: X::from_f64(self.x / scale_factor),
                y: X::from_f64(self.y / scale_factor),
            }
        }
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PhysicalSize<P> {
        pub width: P,
        pub height: P,
    }
    impl<P> PhysicalSize<P> {
        pub const fn new(width: P, height: P) -> Self {
            Self { width, height }
        }
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct LogicalSize<P> {
        pub width: P,
        pub height: P,
    }
    impl<P> LogicalSize<P> {
        pub const fn new(width: P, height: P) -> Self {
            Self { width, height }
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ElementState {
        Pressed,
        Released,
    }
    impl ElementState {
        pub fn is_pressed(self) -> bool {
            self == Self::Pressed
        }
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum MouseButton {
        Left,
        Right,
        Middle,
        Back,
        Forward,
        Other(u16),
    }
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum MouseScrollDelta {
        LineDelta(f32, f32),
        PixelDelta(PhysicalPosition<f64>),
    }
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Ime {
        Enabled,
        Preedit(String, Option<(usize, usize)>),
        Commit(String),
        Disabled,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct DeviceId(u64);
    impl DeviceId {
        pub const fn dummy() -> Self {
            Self(0)
        }
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum TouchPhase {
        Started,
        Moved,
        Ended,
        Cancelled,
    }
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Touch {
        pub device_id: DeviceId,
        pub phase: TouchPhase,
        pub location: PhysicalPosition<f64>,
        pub id: u64,
    }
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
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Theme {
        Light,
        Dark,
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ModifiersState(u32);
    impl ModifiersState {
        pub const SHIFT: Self = Self(1);
        pub const ALT: Self = Self(2);
        pub const fn empty() -> Self {
            Self(0)
        }
        pub fn contains(self, other: Self) -> bool {
            self.0 & other.0 == other.0
        }
        pub fn is_empty(self) -> bool {
            self.0 == 0
        }
    }

    macro_rules! codes {
        ($($name:ident),* $(,)?) => {
            /// The physical keys the retained shell reads or its tests name.
            #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
            pub enum KeyCode { $($name),* }
        };
    }
    codes!(
        ArrowDown,
        ArrowLeft,
        ArrowRight,
        ArrowUp,
        Backspace,
        ContextMenu,
        Delete,
        Digit1,
        Digit2,
        End,
        Enter,
        Escape,
        F10,
        F6,
        Home,
        KeyA,
        KeyB,
        KeyC,
        KeyD,
        KeyE,
        KeyH,
        KeyQ,
        KeyS,
        KeyV,
        KeyW,
        KeyX,
        NumpadEnter,
        PageDown,
        PageUp,
        Space,
        Tab,
    );
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum NativeKeyCode {
        /// A macOS virtual key code the shell does not name.
        MacOS(u16),
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum PhysicalKey {
        Code(KeyCode),
        Unidentified(NativeKeyCode),
    }
    impl From<KeyCode> for PhysicalKey {
        fn from(code: KeyCode) -> Self {
            Self::Code(code)
        }
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum NamedKey {
        ArrowDown,
        ArrowLeft,
        ArrowRight,
        ArrowUp,
        End,
        Escape,
        Home,
    }
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Key {
        Named(NamedKey),
        Character(String),
        Unidentified,
    }
}
