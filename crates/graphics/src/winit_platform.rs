//! [`Platform`] on winit (ADR 0022).
//!
//! [`WinitPlatform`] owns the event loop. Each winit callback borrows the
//! platform's state and the `ActiveEventLoop` for as long as it delivers its
//! events. A window event with no neutral form is delivered as
//! [`PlatformEvent::Native`]. The Graphics renderer reads every window event
//! from the cell the platform shares with it.
//!
//! The clipboard is the [`PlatformHost`] the platform is given; without one it
//! reports [`PlatformError::Unsupported`]. So does share, and menus do nothing.

mod turns;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use mikui_core::error::MikuiError;
use mikui_core::geometry::{Rect, Size};
use mikui_core::input::InputEvent;
use mikui_core::platform::{
    ApplicationState, CursorKind, Menu, Platform, PlatformError, PlatformEvent, PlatformHost,
    ShareRequest, TimerToken, WakeHandle, WakeSource, WindowId, WindowOptions,
};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{
    DeviceId, ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{CursorIcon, ImePurpose, Window, WindowId as NativeId, WindowLevel};

use self::turns::{Step, Turns};
use crate::frame_probe::{self, FrameOutcome};

/// The title and content size of a window whose options give none.
const TITLE: &str = "mikui";
const SIZE: (f32, f32) = (1280.0, 720.0);

/// What is behind the [`PlatformEvent`] being delivered, in winit's terms.
#[derive(Debug)]
pub(crate) enum Native {
    Window(NativeId, WindowEvent),
    Resumed,
    Suspended,
    /// Text of a key press that a test sent.
    Typed(String),
}

/// One event the loop delivered and how long the interface thread was busy
/// with it, for a run that records frame times.
#[doc(hidden)]
#[derive(Debug)]
pub struct Delivered {
    pub kind: &'static str,
    pub started: Instant,
    /// From the delivery to its return, view runs included.
    pub total: Duration,
    /// The part of `total` spent blocked until the system gave a drawable.
    pub drawable_wait: Duration,
    /// `None` when no frame was asked of the surface.
    pub frame: Option<FrameOutcome>,
}

/// Sees each delivered event; the input it returns is delivered next.
pub(crate) type Measure = Box<dyn FnMut(&Delivered) -> Option<DebugInput>>;

fn kind(event: &PlatformEvent) -> &'static str {
    match event {
        PlatformEvent::Started => "started",
        PlatformEvent::Wake => "wake",
        PlatformEvent::Waiting => "waiting",
        PlatformEvent::Timer(_) => "timer",
        PlatformEvent::Redraw(_) => "redraw",
        PlatformEvent::Resized { .. } => "resized",
        PlatformEvent::Input { .. } => "input",
        PlatformEvent::CloseRequested(_) => "close",
        PlatformEvent::Native(_) => "native",
        _ => "other",
    }
}

/// What a user does to the window, for tests: it takes the same way as what
/// winit reports.
#[doc(hidden)]
#[derive(Debug)]
pub enum DebugInput {
    /// Move the pointer to this point of the content, in logical pixels.
    Move {
        x: f32,
        y: f32,
    },
    Press,
    Release,
    /// Turn the wheel, towards the end of the content when positive.
    Wheel {
        lines: f32,
    },
    /// The text of a key press. winit's key events cannot be made outside it,
    /// so the host takes this where it takes their text.
    Type(String),
    /// For a system that does not paint a hidden window.
    Redraw,
    Close,
}

impl DebugInput {
    /// The window event a system reports for it; text has none.
    fn into_event(self, scale: f64) -> Result<WindowEvent, String> {
        let device_id = DeviceId::dummy();
        let button = |state| WindowEvent::MouseInput {
            device_id,
            state,
            button: MouseButton::Left,
        };
        Ok(match self {
            Self::Move { x, y } => WindowEvent::CursorMoved {
                device_id,
                position: LogicalPosition::new(x, y).to_physical(scale),
            },
            Self::Press => button(ElementState::Pressed),
            Self::Release => button(ElementState::Released),
            Self::Wheel { lines } => WindowEvent::MouseWheel {
                device_id,
                delta: MouseScrollDelta::LineDelta(0.0, -lines),
                phase: TouchPhase::Moved,
            },
            Self::Type(text) => return Err(text),
            Self::Redraw => WindowEvent::RedrawRequested,
            Self::Close => WindowEvent::CloseRequested,
        })
    }
}

/// What the platform and the Graphics renderer's handler share.
#[derive(Default)]
pub(crate) struct Shared {
    windows: Vec<(WindowId, Arc<Window>)>,
    /// Set while the event it belongs to is delivered.
    pub(crate) native: Option<Native>,
    /// The handler cannot return an error: it leaves it here, the loop ends,
    /// and whoever ran the application returns it.
    pub(crate) failure: Option<MikuiError>,
    /// Input a test has sent and the loop has not delivered.
    pub(crate) debug_input: VecDeque<DebugInput>,
}

impl Shared {
    pub(crate) fn window(&self, id: WindowId) -> Option<Arc<Window>> {
        self.windows
            .iter()
            .find(|(window, _)| *window == id)
            .map(|(_, window)| Arc::clone(window))
    }
}

/// What the platform holds whether or not the loop runs.
struct State {
    shared: Rc<RefCell<Shared>>,
    wake: WakeHandle,
    turns: Turns,
    last_window: u64,
    visible: bool,
    host: Option<Rc<dyn PlatformHost>>,
    /// Set only for a recorded run.
    measure: Option<Measure>,
    /// Windows whose input method is on.
    ime_on: Vec<WindowId>,
}

impl State {
    fn close_window(&mut self, id: WindowId) {
        let closed: Vec<_> = {
            let mut shared = self.shared.borrow_mut();
            let (closed, open) = std::mem::take(&mut shared.windows)
                .into_iter()
                .partition(|(window, _)| *window == id);
            shared.windows = open;
            closed
        };
        // Dropped outside the borrow: closing may call back into the system.
        drop(closed);
        self.ime_on.retain(|&window| window != id);
    }

    fn set_ime_password(&self, id: WindowId, password: bool) {
        let window = self.shared.borrow().window(id);
        let Some(window) = window else { return };
        window.set_ime_purpose(if password {
            ImePurpose::Password
        } else {
            ImePurpose::Normal
        });
    }

    fn set_ime_area(&mut self, id: WindowId, caret: Rect, enabled: bool) {
        let window = self.shared.borrow().window(id);
        let Some(window) = window else { return };
        if enabled != self.ime_on.contains(&id) {
            window.set_ime_allowed(enabled);
            if enabled {
                self.ime_on.push(id);
            } else {
                self.ime_on.retain(|&window| window != id);
                // The trait has no step for this: AppKit keeps marked text
                // after the input method is off.
                #[cfg(target_os = "macos")]
                crate::app::macos_ime::discard_marked_text(&window);
                #[cfg(target_os = "linux")]
                crate::app::wayland_ime::finish_session(&window);
            }
        }
        // A caret that is being left stays where it was.
        if enabled {
            window.set_ime_cursor_area(
                LogicalPosition::new(caret.origin.x, caret.origin.y),
                LogicalSize::new(caret.size.width, caret.size.height),
            );
        }
    }

    fn clipboard_read(&self, done: Box<dyn FnOnce(Result<String, PlatformError>)>) {
        read_from(self.host.as_deref(), done);
    }

    fn clipboard_write(&self, text: &str, done: Box<dyn FnOnce(Result<(), PlatformError>)>) {
        write_to(self.host.as_deref(), text, done);
    }

    fn set_cursor(&mut self, id: WindowId, cursor: CursorKind) {
        let window = self.shared.borrow().window(id);
        if let Some(window) = window {
            window.set_cursor(match cursor {
                CursorKind::Pointer => CursorIcon::Pointer,
                CursorKind::Text => CursorIcon::Text,
                _ => CursorIcon::Default,
            });
        }
    }

    fn set_timer(&mut self, delay: Duration, token: TimerToken) {
        self.turns.set_timer(Instant::now(), delay, token);
    }

    fn request_redraw(&mut self, id: WindowId) {
        let window = self.shared.borrow().window(id);
        if let Some(window) = window {
            window.request_redraw();
        }
    }
}

fn no_clipboard() -> PlatformError {
    PlatformError::Unsupported("clipboard")
}

fn failed(error: MikuiError) -> PlatformError {
    PlatformError::Failed(error.to_string())
}

fn read_from(
    host: Option<&dyn PlatformHost>,
    done: Box<dyn FnOnce(Result<String, PlatformError>)>,
) {
    match host {
        Some(host) => {
            host.paste_from_clipboard(Box::new(move |result| done(result.map_err(failed))));
        }
        None => done(Err(no_clipboard())),
    }
}

fn write_to(
    host: Option<&dyn PlatformHost>,
    text: &str,
    done: Box<dyn FnOnce(Result<(), PlatformError>)>,
) {
    match host {
        Some(host) => {
            host.copy_to_clipboard_then(text, Box::new(move |result| done(result.map_err(failed))))
        }
        None => done(Err(no_clipboard())),
    }
}

/// Windows and the event loop of winit.
///
/// The loop runs once. [`Platform::create_window`] works only while it runs,
/// through the platform the application's handler is given.
pub struct WinitPlatform {
    /// Set by `run`. winit's proxy is not `Sync` on every system.
    proxy: Arc<OnceLock<Mutex<EventLoopProxy<()>>>>,
    /// `None` once it has run. Dropped when `run` returns, which closes every
    /// wake handle.
    source: Option<WakeSource>,
    state: State,
}

impl WinitPlatform {
    /// Nothing of winit is created yet: a process gets only one event loop, and
    /// an application whose content is refused must not use it up.
    pub fn new() -> Self {
        let proxy = Arc::<OnceLock<Mutex<EventLoopProxy<()>>>>::default();
        let signalled = Arc::clone(&proxy);
        let source = WakeSource::new(move || {
            // Without a loop the source remembers the wake for its first turn.
            if let Some(proxy) = signalled.get() {
                // Fails only once the loop is gone, when nothing is left to wake.
                let _ = proxy
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .send_event(());
            }
        });
        Self {
            proxy,
            state: State {
                shared: Rc::default(),
                wake: source.handle(),
                turns: Turns::default(),
                last_window: 0,
                visible: true,
                host: None,
                measure: None,
                ime_on: Vec::new(),
            },
            source: Some(source),
        }
    }

    pub(crate) fn shared(&self) -> Rc<RefCell<Shared>> {
        Rc::clone(&self.state.shared)
    }

    /// Use `host`'s clipboard as the platform's.
    pub fn set_platform_host(&mut self, host: Rc<dyn PlatformHost>) {
        self.state.host = Some(host);
    }

    /// Time every delivered event and tell `measure`.
    pub(crate) fn measure(&mut self, measure: Measure) {
        self.state.measure = Some(measure);
    }

    /// Create windows that are never shown, for tests.
    #[doc(hidden)]
    pub fn __debug_hide_windows(&mut self) {
        self.state.visible = false;
    }

    /// Describes what winit reported for the event being delivered, for tests.
    #[doc(hidden)]
    pub fn __debug_native_event(&self) -> impl Fn() -> String {
        let shared = self.shared();
        move || format!("{:?}", shared.borrow().native)
    }
}

impl Default for WinitPlatform {
    fn default() -> Self {
        Self::new()
    }
}

/// `event` as the core knows it.
fn neutral(id: WindowId, event: &WindowEvent, scale: f64) -> PlatformEvent {
    let input = |event| PlatformEvent::Input { window: id, event };
    match event {
        WindowEvent::CloseRequested => PlatformEvent::CloseRequested(id),
        WindowEvent::RedrawRequested => PlatformEvent::Redraw(id),
        WindowEvent::Resized(size) => {
            let size = size.to_logical::<f32>(scale);
            PlatformEvent::Resized {
                window: id,
                size: Size::new(size.width, size.height),
            }
        }
        WindowEvent::Focused(true) => input(InputEvent::Focus),
        WindowEvent::Focused(false) => input(InputEvent::Blur),
        _ => PlatformEvent::Native(id),
    }
}

impl Platform for WinitPlatform {
    fn create_window(&mut self, _: &WindowOptions) -> Result<WindowId, PlatformError> {
        Err(PlatformError::Failed(
            "a winit window can be created only while the loop runs".into(),
        ))
    }

    fn close_window(&mut self, id: WindowId) {
        self.state.close_window(id);
    }

    fn run(&mut self, app: ApplicationState) -> Result<(), PlatformError> {
        let Some(source) = self.source.take() else {
            return Err(PlatformError::Failed("the loop has already run".into()));
        };
        let event_loop = EventLoop::new()
            .map_err(|error| PlatformError::Failed(format!("event loop init failed: {error}")))?;
        let _ = self.proxy.set(Mutex::new(event_loop.create_proxy()));
        let mut driver = Driver {
            state: &mut self.state,
            app,
            source,
            started: false,
            done: false,
        };
        let result = event_loop.run_app(&mut driver);
        // The handler, with its renderer, goes before the windows do.
        drop(driver);
        let windows = std::mem::take(&mut self.state.shared.borrow_mut().windows);
        drop(windows);
        result.map_err(|error| PlatformError::Failed(format!("event loop run failed: {error}")))
    }

    fn wake_handle(&self) -> WakeHandle {
        self.state.wake.clone()
    }

    fn clipboard_read(&mut self, done: Box<dyn FnOnce(Result<String, PlatformError>)>) {
        self.state.clipboard_read(done);
    }

    fn clipboard_write(&mut self, text: &str, done: Box<dyn FnOnce(Result<(), PlatformError>)>) {
        self.state.clipboard_write(text, done);
    }

    fn set_ime_area(&mut self, id: WindowId, caret: Rect, enabled: bool) {
        self.state.set_ime_area(id, caret, enabled);
    }

    fn set_ime_password(&mut self, id: WindowId, password: bool) {
        self.state.set_ime_password(id, password);
    }

    fn set_cursor(&mut self, id: WindowId, cursor: CursorKind) {
        self.state.set_cursor(id, cursor);
    }

    fn set_timer(&mut self, delay: Duration, token: TimerToken) {
        self.state.set_timer(delay, token);
    }

    fn set_menu(&mut self, _: Option<WindowId>, _: &Menu) {}

    fn share(&mut self, _: &ShareRequest) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported("share"))
    }

    fn request_redraw(&mut self, id: WindowId) {
        self.state.request_redraw(id);
    }
}

impl std::fmt::Debug for WinitPlatform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WinitPlatform").finish_non_exhaustive()
    }
}

/// The platform as the handler sees it while the loop runs.
struct Running<'a> {
    state: &'a mut State,
    event_loop: &'a ActiveEventLoop,
}

impl Platform for Running<'_> {
    fn create_window(&mut self, options: &WindowOptions) -> Result<WindowId, PlatformError> {
        let title = match options.title.as_str() {
            "" => TITLE,
            title => title,
        };
        let size = options.size.map_or(SIZE, |size| (size.width, size.height));
        let attributes = Window::default_attributes()
            .with_title(title)
            .with_inner_size(LogicalSize::new(f64::from(size.0), f64::from(size.1)))
            .with_visible(self.state.visible)
            // A covered window draws nothing, so a recorded one stays on top.
            .with_window_level(if self.state.measure.is_some() {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            });
        let window = self
            .event_loop
            .create_window(attributes)
            .map_err(|error| PlatformError::Failed(format!("failed to create window: {error}")))?;
        self.state.last_window += 1;
        let id = WindowId::new(self.state.last_window);
        self.state
            .shared
            .borrow_mut()
            .windows
            .push((id, Arc::new(window)));
        Ok(id)
    }

    fn close_window(&mut self, id: WindowId) {
        self.state.close_window(id);
    }

    fn run(&mut self, _: ApplicationState) -> Result<(), PlatformError> {
        Err(PlatformError::Failed("the loop is already running".into()))
    }

    fn wake_handle(&self) -> WakeHandle {
        self.state.wake.clone()
    }

    fn clipboard_read(&mut self, done: Box<dyn FnOnce(Result<String, PlatformError>)>) {
        self.state.clipboard_read(done);
    }

    fn clipboard_write(&mut self, text: &str, done: Box<dyn FnOnce(Result<(), PlatformError>)>) {
        self.state.clipboard_write(text, done);
    }

    fn set_ime_area(&mut self, id: WindowId, caret: Rect, enabled: bool) {
        self.state.set_ime_area(id, caret, enabled);
    }

    fn set_ime_password(&mut self, id: WindowId, password: bool) {
        self.state.set_ime_password(id, password);
    }

    fn set_cursor(&mut self, id: WindowId, cursor: CursorKind) {
        self.state.set_cursor(id, cursor);
    }

    fn set_timer(&mut self, delay: Duration, token: TimerToken) {
        self.state.set_timer(delay, token);
    }

    fn set_menu(&mut self, _: Option<WindowId>, _: &Menu) {}

    fn share(&mut self, _: &ShareRequest) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported("share"))
    }

    fn request_redraw(&mut self, id: WindowId) {
        self.state.request_redraw(id);
    }
}

struct Driver<'a> {
    state: &'a mut State,
    app: ApplicationState,
    source: WakeSource,
    started: bool,
    /// The loop was told to exit, which winit does later: deliver nothing more.
    done: bool,
}

impl Driver<'_> {
    fn deliver(&mut self, event_loop: &ActiveEventLoop, event: PlatformEvent) {
        if self.done {
            return;
        }
        let timed = self.state.measure.is_some().then(|| {
            frame_probe::start();
            (kind(&event), Instant::now())
        });
        let mut platform = Running {
            state: &mut *self.state,
            event_loop,
        };
        let flow = self.app.deliver(&mut platform, event);
        if let Some((kind, started)) = timed {
            self.report(kind, started);
        }
        if flow.is_break() || self.state.shared.borrow().failure.is_some() {
            self.done = true;
            event_loop.exit();
        }
    }

    /// Tell the recorder about the event that just returned.
    fn report(&mut self, kind: &'static str, started: Instant) {
        let total = started.elapsed();
        let probe = frame_probe::finish();
        let Some(measure) = self.state.measure.as_mut() else {
            return;
        };
        let input = measure(&Delivered {
            kind,
            started,
            total,
            drawable_wait: probe.drawable_wait,
            frame: probe.frame,
        });
        if let Some(input) = input {
            self.state.shared.borrow_mut().debug_input.push_back(input);
        }
    }

    fn deliver_native(
        &mut self,
        event_loop: &ActiveEventLoop,
        native: Native,
        event: PlatformEvent,
    ) {
        self.state.shared.borrow_mut().native = Some(native);
        self.deliver(event_loop, event);
        self.state.shared.borrow_mut().native = None;
    }

    /// Deliver the oldest input of a test, to the first window.
    fn deliver_debug_input(&mut self, event_loop: &ActiveEventLoop) -> bool {
        let next = {
            let mut shared = self.state.shared.borrow_mut();
            let window = shared.windows.first();
            let window = window.map(|(_, window)| (window.id(), window.scale_factor()));
            window.zip(shared.debug_input.pop_front())
        };
        let Some(((id, scale), input)) = next else {
            return false;
        };
        match input.into_event(scale) {
            Ok(event) => self.window_event(event_loop, id, event),
            Err(text) => {
                let ids = self.window_ids();
                self.deliver_native(
                    event_loop,
                    Native::Typed(text),
                    PlatformEvent::Native(ids[0]),
                );
            }
        }
        true
    }

    fn window_ids(&self) -> Vec<WindowId> {
        let shared = self.state.shared.borrow();
        shared.windows.iter().map(|(id, _)| *id).collect()
    }
}

impl ApplicationHandler for Driver<'_> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if !std::mem::replace(&mut self.started, true) {
            self.deliver(event_loop, PlatformEvent::Started);
            return;
        }
        for id in self.window_ids() {
            self.deliver_native(event_loop, Native::Resumed, PlatformEvent::Native(id));
        }
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        for id in self.window_ids() {
            self.deliver_native(event_loop, Native::Suspended, PlatformEvent::Native(id));
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        native_id: NativeId,
        event: WindowEvent,
    ) {
        let found = self
            .state
            .shared
            .borrow()
            .windows
            .iter()
            .find(|(_, window)| window.id() == native_id)
            .map(|(id, window)| (*id, window.scale_factor()));
        // A window that was closed has nothing left to hear.
        let Some((id, scale)) = found else {
            return;
        };
        let neutral = neutral(id, &event, scale);
        self.deliver_native(event_loop, Native::Window(native_id, event), neutral);
    }

    fn user_event(&mut self, _: &ActiveEventLoop, (): ()) {
        // Nothing here: macOS drains user events until none is left, so a wake
        // that asks for another would never let the loop go on. The wake source
        // holds the flag, and `about_to_wait` reads it.
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        while self.started && !self.done {
            if self.deliver_debug_input(event_loop) {
                continue;
            }
            let source = &self.source;
            let event = match self.state.turns.next(Instant::now(), || source.take()) {
                Step::Wake => PlatformEvent::Wake,
                Step::Timer(token) => PlatformEvent::Timer(token),
                Step::Waiting => PlatformEvent::Waiting,
                Step::Sleep(until) => {
                    event_loop
                        .set_control_flow(until.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
                    return;
                }
            };
            self.deliver(event_loop, event);
        }
    }
}

#[cfg(test)]
mod neutral_tests {
    use winit::dpi::{PhysicalPosition, PhysicalSize};

    use super::*;

    #[test]
    fn window_events_take_the_cores_form_where_it_has_one() {
        let id = WindowId::new(7);
        let of = |event| neutral(id, &event, 2.0);
        assert_eq!(
            of(WindowEvent::Resized(PhysicalSize::new(640, 400))),
            PlatformEvent::Resized {
                window: id,
                size: Size::new(320.0, 200.0),
            },
            "in logical pixels"
        );
        for (focused, event) in [(true, InputEvent::Focus), (false, InputEvent::Blur)] {
            assert_eq!(
                of(WindowEvent::Focused(focused)),
                PlatformEvent::Input { window: id, event }
            );
        }
        assert_eq!(
            of(WindowEvent::CloseRequested),
            PlatformEvent::CloseRequested(id)
        );
        assert_eq!(of(WindowEvent::RedrawRequested), PlatformEvent::Redraw(id));
        assert_eq!(
            of(WindowEvent::Moved(PhysicalPosition::new(1, 2))),
            PlatformEvent::Native(id)
        );
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use mikui_core::platform::NoopPlatformHost;

    use super::*;

    type Seen<T> = Rc<RefCell<Option<Result<T, PlatformError>>>>;
    type Done<T> = Box<dyn FnOnce(Result<T, PlatformError>)>;

    fn seen<T: 'static>() -> (Seen<T>, Done<T>) {
        let seen = Seen::default();
        let kept = Rc::clone(&seen);
        (
            seen,
            Box::new(move |result| *kept.borrow_mut() = Some(result)),
        )
    }

    /// Holds one text and refuses to take another.
    struct Full;

    impl PlatformHost for Full {
        fn copy_to_clipboard(&self, _: &str) -> Result<(), MikuiError> {
            Err(MikuiError::generic("full"))
        }

        fn share(&self, _: ShareRequest) -> Result<(), MikuiError> {
            Ok(())
        }

        fn paste_from_clipboard(&self, done: Box<dyn FnOnce(Result<String, MikuiError>)>) {
            done(Ok("held".into()));
        }
    }

    #[test]
    fn without_a_host_the_clipboard_is_unsupported() {
        let (read, done) = seen();
        read_from(None, done);
        assert_eq!(read.take(), Some(Err(no_clipboard())));
        let (written, done) = seen();
        write_to(None, "text", done);
        assert_eq!(written.take(), Some(Err(no_clipboard())));
    }

    #[test]
    fn the_clipboard_is_the_hosts() {
        let (read, done) = seen();
        read_from(Some(&Full), done);
        assert_eq!(read.take(), Some(Ok("held".to_string())));
        let (written, done) = seen();
        write_to(Some(&Full), "text", done);
        assert!(matches!(
            written.take(),
            Some(Err(PlatformError::Failed(error))) if error.contains("full")
        ));
        let (written, done) = seen();
        write_to(Some(&NoopPlatformHost), "text", done);
        assert_eq!(written.take(), Some(Ok(())));
    }
}
