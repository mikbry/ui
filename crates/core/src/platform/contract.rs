//! The [`Platform`] trait and its neutral types.

use std::ops::ControlFlow;
use std::time::Duration;

use super::window_event::WindowEvent;
use super::{HostWindow, ShareRequest, WakeHandle};
use crate::geometry::{Rect, Size};
use crate::input::InputEvent;

/// One environment an application runs in (ADR 0022, "Platform trait").
///
/// Completion callbacks run once, on the loop's thread, and may run before the
/// call that takes them returns. A platform that is dropped may drop a pending
/// callback without running it.
pub trait Platform {
    /// Create a window and its surface.
    fn create_window(&mut self, options: &WindowOptions) -> Result<WindowId, PlatformError>;
    /// Close a window and release its surface. Unknown ids are ignored.
    fn close_window(&mut self, id: WindowId);
    /// Run the event loop until the application exits. On a browser page it
    /// registers callbacks that own `app` and returns at once.
    fn run(&mut self, app: ApplicationState) -> Result<(), PlatformError>;
    /// A handle that wakes the event loop from any thread.
    fn wake_handle(&self) -> WakeHandle;
    /// Read the clipboard; `done` runs once with the result.
    fn clipboard_read(&mut self, done: Box<dyn FnOnce(Result<String, PlatformError>)>);
    /// Write the clipboard; `done` runs once with the result. Cut deletes the
    /// selection only when `done` reports success.
    fn clipboard_write(&mut self, text: &str, done: Box<dyn FnOnce(Result<(), PlatformError>)>);
    /// Tell the input method (IME) where the caret is and whether it is on.
    fn set_ime_area(&mut self, id: WindowId, caret: Rect, enabled: bool);
    /// Tell the input method whether it writes in a password, which it must
    /// not learn or suggest. Comes before the input method is turned on. A
    /// platform that cannot say so does nothing.
    fn set_ime_password(&mut self, id: WindowId, password: bool) {
        let _ = (id, password);
    }
    /// Set the pointer cursor shape.
    fn set_cursor(&mut self, id: WindowId, cursor: CursorKind);
    /// Ask for one [`PlatformEvent::Timer`] after `delay`. Setting a token
    /// that is still pending replaces that timer.
    fn set_timer(&mut self, delay: Duration, token: TimerToken);
    /// Install the application menu (`None`) or a window's menu.
    fn set_menu(&mut self, id: Option<WindowId>, menu: &Menu);
    /// Open the native share sheet; an error when the platform cannot start
    /// the request, so the caller can offer a fallback.
    fn share(&mut self, request: &ShareRequest) -> Result<(), PlatformError>;
    /// Ask for one [`PlatformEvent::Redraw`] of a window. Unknown ids are
    /// ignored. A platform whose windows draw on their own does nothing.
    fn request_redraw(&mut self, id: WindowId) {
        let _ = id;
    }
    /// End [`run`](Self::run) after the event at hand, for a handler that
    /// cannot go on. Nothing on a platform whose loop ends without it.
    fn stop(&mut self) {}
    /// Take the full report of the window system behind the event that is
    /// being delivered, which says more than the event does: where the
    /// pointer is, which key, what the input method composed. `None` when the
    /// event has none, or it was taken already.
    fn take_window_report(&mut self) -> Option<WindowReport> {
        None
    }
    /// The window itself, for whoever draws in it. `None` for an unknown id
    /// and on a platform that has no window to show.
    fn host_window(&self, id: WindowId) -> Option<std::rc::Rc<dyn HostWindow>> {
        let _ = id;
        None
    }
}

/// What a window system reported, behind a [`PlatformEvent`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum WindowReport {
    /// An event of the window.
    Event(WindowEvent),
    /// The application may draw: at its start, and again after
    /// [`Suspended`](Self::Suspended).
    Resumed,
    /// The system took the surfaces away, as for an application in the
    /// background on a phone.
    Suspended,
    /// Text of a key press without a key, as a test sends.
    Typed(String),
}

type Handler = dyn FnMut(&mut dyn Platform, PlatformEvent) -> ControlFlow<()>;

/// What [`Platform::run`] owns while the application runs.
pub struct ApplicationState {
    handler: Box<Handler>,
}

impl ApplicationState {
    /// State around the application's event handler. `ControlFlow::Break` ends
    /// the loop.
    pub fn new(
        handler: impl FnMut(&mut dyn Platform, PlatformEvent) -> ControlFlow<()> + 'static,
    ) -> Self {
        Self {
            handler: Box::new(handler),
        }
    }

    /// Deliver one event. For platform implementations.
    pub fn deliver(
        &mut self,
        platform: &mut dyn Platform,
        event: PlatformEvent,
    ) -> ControlFlow<()> {
        (self.handler)(platform, event)
    }
}

impl std::fmt::Debug for ApplicationState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApplicationState").finish_non_exhaustive()
    }
}

/// What a platform tells the application.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum PlatformEvent {
    /// The loop runs. Always the first event.
    Started,
    /// The user asked to close a window. Nothing closes until the handler
    /// calls [`Platform::close_window`].
    CloseRequested(WindowId),
    /// A window has a new size in logical pixels.
    Resized { window: WindowId, size: Size },
    /// Input for a window.
    Input { window: WindowId, event: InputEvent },
    /// A scripted step of an input method, applied with
    /// [`apply_composition`](super::apply_composition). Only the
    /// [`TestPlatform`](super::TestPlatform) sends it today.
    Composition {
        window: WindowId,
        event: CompositionEvent,
    },
    /// A timer set with [`Platform::set_timer`] is due.
    Timer(TimerToken),
    /// A [`WakeHandle`] was used since the last `Wake`. A platform serves
    /// input, timers and completions between wakes, also when each wake asks
    /// for another.
    Wake,
    /// A menu item was chosen.
    Menu(MenuItemId),
    /// The window should draw.
    Redraw(WindowId),
    /// Something happened in the window that has no neutral form yet. The
    /// platform's renderer reads it from the platform's own crate.
    Native(WindowId),
    /// What was pending is served and the loop is about to sleep.
    Waiting,
}

/// What an input method does in the focused editor. `Debug` never shows the
/// text.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CompositionEvent {
    /// The composing text is now `text`, and `selection` is the input
    /// method's range within it, in bytes; its second offset places the
    /// caret. The first one opens the composition.
    Update {
        text: String,
        selection: Option<(usize, usize)>,
    },
    /// End the composition with this text in place of the composing one.
    Commit(String),
    /// End it and put the text of its start back.
    Cancel,
}

impl std::fmt::Debug for CompositionEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Self::Update { .. } => "Update",
            Self::Commit(_) => "Commit",
            Self::Cancel => "Cancel",
        };
        f.debug_struct(name).finish_non_exhaustive()
    }
}

macro_rules! id_type {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(u64);

        impl $name {
            pub const fn new(value: u64) -> Self {
                Self(value)
            }

            pub const fn get(self) -> u64 {
                self.0
            }
        }
    };
}

id_type!(
    /// Names a window of one platform.
    WindowId
);
id_type!(
    /// Names a timer; chosen by the application.
    TimerToken
);
id_type!(
    /// Names a menu item; chosen by the application.
    MenuItemId
);

/// How to create a window.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct WindowOptions {
    /// The window title.
    pub title: String,
    /// The content size in logical pixels; `None` leaves it to the platform.
    pub size: Option<Size>,
}

impl WindowOptions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    pub fn size(mut self, size: Size) -> Self {
        self.size = Some(size);
        self
    }
}

/// The pointer cursor shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum CursorKind {
    #[default]
    Default,
    Pointer,
    Text,
}

/// A menu, described without any native object.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Menu {
    /// The entries, top to bottom.
    pub items: Vec<MenuItem>,
}

impl Menu {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn item(mut self, item: MenuItem) -> Self {
        self.items.push(item);
        self
    }
}

/// One entry of a [`Menu`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MenuItem {
    /// An entry that reports [`PlatformEvent::Menu`] with its id.
    Action {
        id: MenuItemId,
        label: String,
        enabled: bool,
    },
    /// A dividing line.
    Separator,
    /// An entry that opens another menu.
    Submenu {
        label: String,
        enabled: bool,
        menu: Menu,
    },
}

/// Why a platform service failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum PlatformError {
    /// This platform does not offer the service.
    #[error("not supported: {0}")]
    Unsupported(&'static str),
    /// The service exists and the request failed.
    #[error("{0}")]
    Failed(String),
}
