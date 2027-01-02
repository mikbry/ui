//! What a window reports, in the words every window system shares.
//!
//! A platform turns what its window system tells it into a [`WindowEvent`],
//! and whoever draws the window reads that and nothing of the window system.
//! Sizes and positions are in the pixels of the screen ("physical"), as window
//! systems report them; the reader divides by the scale factor.
//!
//! The names are those that the window code of mikui has always read, so a
//! platform maps onto them and no reader changes.

mod keys;

pub use keys::{KeyCode, NamedKey};

/// A place in the pixels of the screen.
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

/// A place in logical pixels: physical ones divided by the scale factor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LogicalPosition<P> {
    pub x: P,
    pub y: P,
}

impl<P> LogicalPosition<P> {
    pub const fn new(x: P, y: P) -> Self {
        Self { x, y }
    }
}

/// A number type a position or size converts into.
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

/// A size in the pixels of the screen.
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

/// A size in logical pixels.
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

/// Whether a key or button went down or came up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ElementState {
    Pressed,
    Released,
}

impl ElementState {
    pub fn is_pressed(self) -> bool {
        self == Self::Pressed
    }
}

/// A button of a mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
    Other(u16),
}

/// How far a wheel or a touchpad scrolled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MouseScrollDelta {
    /// In lines or columns, as a wheel with notches reports.
    LineDelta(f32, f32),
    /// In pixels of the screen, as a touchpad reports.
    PixelDelta(PhysicalPosition<f64>),
}

/// A step of the system's input method.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ime {
    /// The input method is on for this window.
    Enabled,
    /// The composing text, and the input method's range within it in bytes.
    /// An empty text ends the composition without a commit.
    Preedit(String, Option<(usize, usize)>),
    /// The text the composition ends with.
    Commit(String),
    /// The input method is off for this window.
    Disabled,
}

/// Names the device an event came from. A platform that does not tell devices
/// apart gives [`DeviceId::dummy`] for all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeviceId(u64);

impl DeviceId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u64 {
        self.0
    }

    /// The device of a platform that names none, and of tests.
    pub const fn dummy() -> Self {
        Self(0)
    }
}

/// What a window system reports of a device itself, apart from any window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DeviceEvent {
    /// The device is there from now on.
    Added,
    /// The device is gone: what it held is let go.
    Removed,
    /// Raw input of the device, which no window was given. Not carried.
    Input,
}

/// Where a finger is in its contact with the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TouchPhase {
    Started,
    Moved,
    Ended,
    Cancelled,
}

/// How hard a finger presses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Force {
    /// On a device that measures it.
    Calibrated {
        /// The force of the touch, where 1.0 is that of an average touch.
        force: f64,
        /// The greatest force the device reports.
        max_possible_force: f64,
        /// The angle of a pen to the screen in radians, when known.
        altitude_angle: Option<f64>,
    },
    /// From 0.0 to 1.0, when the device gives no more.
    Normalized(f64),
}

/// One report of one finger on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    pub device_id: DeviceId,
    pub phase: TouchPhase,
    pub location: PhysicalPosition<f64>,
    /// How hard it presses, where the device tells.
    pub force: Option<Force>,
    /// The same for every report of one contact, and of no other contact on
    /// the device while it lasts.
    pub id: u64,
}

/// The system's light or dark setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Theme {
    Light,
    Dark,
}

/// Which modifier keys are held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ModifiersState(u32);

impl ModifiersState {
    pub const SHIFT: Self = Self(1);
    pub const ALT: Self = Self(2);
    pub const CONTROL: Self = Self(4);
    /// The Command key of a Mac, the Windows key elsewhere.
    pub const SUPER: Self = Self(8);

    pub const fn empty() -> Self {
        Self(0)
    }

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn shift_key(self) -> bool {
        self.contains(Self::SHIFT)
    }

    pub const fn control_key(self) -> bool {
        self.contains(Self::CONTROL)
    }

    pub const fn alt_key(self) -> bool {
        self.contains(Self::ALT)
    }

    pub const fn super_key(self) -> bool {
        self.contains(Self::SUPER)
    }
}

impl std::ops::BitOr for ModifiersState {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl std::ops::BitOrAssign for ModifiersState {
    fn bitor_assign(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

/// The modifier keys as a window reports them when one changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    state: ModifiersState,
}

impl Modifiers {
    pub const fn state(self) -> ModifiersState {
        self.state
    }
}

impl From<ModifiersState> for Modifiers {
    fn from(state: ModifiersState) -> Self {
        Self { state }
    }
}

/// A key the platform could place but [`KeyCode`] does not name, by the
/// platform's own number. Enough to tell such keys apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum NativeKeyCode {
    Unidentified,
    Android(u32),
    MacOS(u16),
    Windows(u16),
    Xkb(u32),
}

/// Where a key is on the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PhysicalKey {
    Code(KeyCode),
    Unidentified(NativeKeyCode),
}

impl From<KeyCode> for PhysicalKey {
    fn from(code: KeyCode) -> Self {
        Self::Code(code)
    }
}

impl From<NativeKeyCode> for PhysicalKey {
    fn from(code: NativeKeyCode) -> Self {
        Self::Unidentified(code)
    }
}

/// A meaning of a key that [`NamedKey`] does not name, by the platform's own
/// value.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum NativeKey {
    Unidentified,
    Android(u32),
    MacOS(u16),
    Windows(u16),
    Xkb(u32),
    Web(String),
}

/// What a key means with the layout and the modifiers of the moment.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Key {
    Named(NamedKey),
    /// The character, or the few, that the key types.
    Character(String),
    Unidentified(NativeKey),
    /// A key that waits for the next to make an accented character, with its
    /// own character when known.
    Dead(Option<char>),
}

impl From<NamedKey> for Key {
    fn from(key: NamedKey) -> Self {
        Self::Named(key)
    }
}

/// Which of several keys with one meaning was used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyLocation {
    Standard,
    Left,
    Right,
    Numpad,
}

/// A key went down, repeats or came up.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeyEvent {
    pub physical_key: PhysicalKey,
    pub logical_key: Key,
    /// The text the press types, if any. `None` for a release.
    pub text: Option<String>,
    pub location: KeyLocation,
    pub state: ElementState,
    /// The key is held and the system repeats it.
    pub repeat: bool,
}

/// What a window reports.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum WindowEvent {
    /// The user asked to close the window.
    CloseRequested,
    /// The window is gone.
    Destroyed,
    /// The window is wholly hidden (`true`) or seen again.
    Occluded(bool),
    /// The system's light or dark setting changed.
    ThemeChanged(Theme),
    /// The content of the window has a new size.
    Resized(PhysicalSize<u32>),
    /// The window is on a screen with another scale, or the scale changed.
    ScaleFactorChanged {
        scale_factor: f64,
    },
    /// The pointer moved within the window; from its top left corner.
    CursorMoved {
        device_id: DeviceId,
        position: PhysicalPosition<f64>,
    },
    /// The pointer left the window.
    CursorLeft {
        device_id: DeviceId,
    },
    /// The window got (`true`) or lost the keyboard.
    Focused(bool),
    MouseWheel {
        device_id: DeviceId,
        delta: MouseScrollDelta,
        phase: TouchPhase,
    },
    Ime(Ime),
    ModifiersChanged(Modifiers),
    KeyboardInput {
        device_id: DeviceId,
        event: KeyEvent,
        /// The window system made the event up, as for the keys that are held
        /// when the window gets the keyboard.
        is_synthetic: bool,
    },
    MouseInput {
        device_id: DeviceId,
        state: ElementState,
        button: MouseButton,
    },
    /// The window should draw.
    RedrawRequested,
    Touch(Touch),
    /// Something else happened in the window, which has no neutral form yet,
    /// as a file dragged over it. A reader does what it does at every event
    /// and no more.
    Unnamed,
}
