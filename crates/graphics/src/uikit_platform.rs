//! [`Platform`] on the UIKit loop (ADR 0022): one window, the application's.
//!
//! The system owns the loop and never gives the process back, so the platform
//! moves into it. [`PlatformEvent::Started`] comes with the first scene, when
//! there is a view to draw in. A turn, before the loop sleeps, then delivers in
//! this order: [`PlatformEvent::Native`] when fingers touched the view, a pending
//! wake, the due timers, [`PlatformEvent::Redraw`] while the application is in the
//! foreground, and [`PlatformEvent::Waiting`].
//!
//! Touches are the only input yet. The clipboard is that of the
//! [`PlatformHost`] the application gave, if any; share reports
//! [`PlatformError::Unsupported`], and menus, the cursor and the input method
//! calls do nothing.
//!
//! What it needs of the system's window is behind [`UiWindow`], so that its
//! tests run anywhere.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use mikui_core::error::MikuiError;
use mikui_core::geometry::Rect;
use mikui_core::platform::{
    ApplicationState, CursorKind, Menu, Platform, PlatformError, PlatformEvent, PlatformHost,
    ShareRequest, TimerToken, WakeHandle, WakeSource, WindowId, WindowOptions,
};

use crate::platform::{DeviceId, PhysicalPosition, Touch, TouchPhase};
use mikui_native::loop_parts::host_clipboard::{read_from, write_to};
use mikui_native::loop_parts::turns::{Step, Turns};

/// The window of the system. It lives as long as the process.
pub(crate) trait UiWindow: 'static {
    /// The size of the view in pixels, and the pixels of one point.
    fn surface(&self) -> ([u32; 2], f64);
    fn is_foreground(&self) -> bool;
    fn prefers_dark(&self) -> bool;
    fn take_redraw_request(&self) -> bool;
    /// What the fingers did since the last call.
    fn take_touches(&self) -> Vec<Touch>;
    fn wake_at(&self, at: Option<Instant>);

    /// Whether a frame can be drawn now. The system ends an application that
    /// uses the GPU in the background.
    fn shows(&self) -> bool {
        self.is_foreground() && self.surface().0.iter().all(|&side| side > 0)
    }
}

/// A touch at `position`, in points. The host's scale is 1, as a point is what
/// it lays out in.
pub(crate) fn touch(finger: u64, phase: TouchPhase, [x, y]: [f64; 2]) -> Touch {
    Touch {
        device_id: DeviceId::dummy(),
        phase,
        location: PhysicalPosition::new(x, y),
        #[cfg(winit_shell)]
        force: None,
        id: finger,
    }
}

#[cfg(uikit_shell)]
impl UiWindow for mikui_native::uikit::UIKitWindow {
    fn surface(&self) -> ([u32; 2], f64) {
        let metrics = self.metrics();
        let pixels = metrics
            .size
            .map(|side| (side * metrics.scale).round() as u32);
        (pixels, metrics.scale)
    }
    fn is_foreground(&self) -> bool {
        self.is_foreground()
    }
    fn prefers_dark(&self) -> bool {
        self.prefers_dark()
    }
    fn take_redraw_request(&self) -> bool {
        self.take_redraw_request()
    }
    fn take_touches(&self) -> Vec<Touch> {
        use mikui_native::uikit::UIKitTouchPhase as Phase;
        let touches = self.take_touches().into_iter();
        let read = touches.map(|of| {
            let phase = match of.phase {
                Phase::Began => TouchPhase::Started,
                Phase::Moved => TouchPhase::Moved,
                Phase::Ended => TouchPhase::Ended,
                Phase::Cancelled => TouchPhase::Cancelled,
            };
            touch(of.finger, phase, of.position)
        });
        read.collect()
    }
    fn wake_at(&self, at: Option<Instant>) {
        self.wake_at(at);
    }
}

/// What the platform and the host of its window share.
pub(crate) struct Shared<W: 'static> {
    /// Set by the first turn.
    pub(crate) window: Option<&'static W>,
    /// Nobody waits for the loop to end, so an error is left here.
    pub(crate) failure: Option<MikuiError>,
    /// What is behind the [`PlatformEvent::Native`] being delivered.
    pub(crate) touches: Vec<Touch>,
    /// A redraw is asked for and not delivered.
    redraw: bool,
}

/// One turn of the loop, given its window.
pub(crate) type Turn<W> = Box<dyn FnMut(&'static W)>;
/// Runs the loop. On the system it does not return.
pub(crate) type Launch<W> = Box<dyn FnOnce(Turn<W>)>;

/// The loop's side, and what the application's handler is given while it runs.
pub(crate) struct UIKitPlatform<W: UiWindow> {
    /// Taken by `run`.
    launch: Option<(Launch<W>, WakeSource)>,
    state: State<W>,
}

struct State<W: 'static> {
    shared: Rc<RefCell<Shared<W>>>,
    wake: WakeHandle,
    /// Has the loop take a turn.
    signal: Rc<dyn Fn()>,
    /// Ends the process with an error that no caller is left to take.
    fail: fn(MikuiError),
    turns: Turns,
    /// The application has its window.
    open: bool,
    created: bool,
    host: Option<Rc<dyn PlatformHost>>,
}

const WINDOW: WindowId = WindowId::new(1);

impl<W: UiWindow> UIKitPlatform<W> {
    pub(crate) fn new(
        signal: impl Fn() + Clone + Send + Sync + 'static,
        launch: Launch<W>,
        fail: fn(MikuiError),
    ) -> Self {
        let source = WakeSource::new(signal.clone());
        Self {
            state: State {
                shared: Rc::new(RefCell::new(Shared {
                    window: None,
                    failure: None,
                    touches: Vec::new(),
                    redraw: true,
                })),
                wake: source.handle(),
                signal: Rc::new(signal),
                fail,
                turns: Turns::default(),
                open: false,
                created: false,
                host: None,
            },
            launch: Some((launch, source)),
        }
    }

    pub(crate) fn shared(&self) -> Rc<RefCell<Shared<W>>> {
        Rc::clone(&self.state.shared)
    }

    pub(crate) fn set_platform_host(&mut self, host: Rc<dyn PlatformHost>) {
        self.state.host = Some(host);
    }
}

impl<W: UiWindow> Platform for UIKitPlatform<W> {
    fn create_window(&mut self, options: &WindowOptions) -> Result<WindowId, PlatformError> {
        self.state.create_window(options)
    }

    fn close_window(&mut self, id: WindowId) {
        self.state.close_window(id);
    }

    fn run(&mut self, app: ApplicationState) -> Result<(), PlatformError> {
        let Some((launch, source)) = self.launch.take() else {
            return Err(PlatformError::Failed("the loop has already run".into()));
        };
        let State {
            shared,
            wake,
            signal,
            fail,
            host,
            ..
        } = &self.state;
        let mut driver = Driver {
            state: State {
                shared: Rc::clone(shared),
                wake: wake.clone(),
                signal: Rc::clone(signal),
                fail: *fail,
                turns: Turns::default(),
                open: false,
                created: false,
                host: host.clone(),
            },
            app,
            source,
            started: false,
            done: false,
        };
        launch(Box::new(move |window| driver.turn(window)));
        Ok(())
    }

    fn wake_handle(&self) -> WakeHandle {
        self.state.wake_handle()
    }

    fn clipboard_read(&mut self, done: Box<dyn FnOnce(Result<String, PlatformError>)>) {
        self.state.clipboard_read(done);
    }

    fn clipboard_write(&mut self, text: &str, done: Box<dyn FnOnce(Result<(), PlatformError>)>) {
        self.state.clipboard_write(text, done);
    }

    fn set_ime_area(&mut self, _: WindowId, _: Rect, _: bool) {}

    fn set_cursor(&mut self, _: WindowId, _: CursorKind) {}

    fn set_timer(&mut self, delay: Duration, token: TimerToken) {
        self.state.set_timer(delay, token);
    }

    fn set_menu(&mut self, _: Option<WindowId>, _: &Menu) {}

    fn share(&mut self, request: &ShareRequest) -> Result<(), PlatformError> {
        self.state.share(request)
    }
}

/// The platform while the loop runs.
impl<W: UiWindow> Platform for State<W> {
    fn create_window(&mut self, _: &WindowOptions) -> Result<WindowId, PlatformError> {
        let error = if std::mem::replace(&mut self.created, true) {
            "an iOS application has one window"
        } else if self.shared.borrow().window.is_none() {
            "a window can be created only while the loop runs"
        } else {
            self.open = true;
            return Ok(WINDOW);
        };
        self.shared.borrow_mut().failure = Some(MikuiError::initialization(error));
        Err(PlatformError::Failed(error.into()))
    }

    /// The system's window stays, with its last picture.
    fn close_window(&mut self, id: WindowId) {
        self.open &= id != WINDOW;
    }

    fn run(&mut self, _: ApplicationState) -> Result<(), PlatformError> {
        Err(PlatformError::Failed("the loop is already running".into()))
    }

    fn wake_handle(&self) -> WakeHandle {
        self.wake.clone()
    }

    fn clipboard_read(&mut self, done: Box<dyn FnOnce(Result<String, PlatformError>)>) {
        read_from(self.host.as_deref(), done);
    }

    fn clipboard_write(&mut self, text: &str, done: Box<dyn FnOnce(Result<(), PlatformError>)>) {
        write_to(self.host.as_deref(), text, done);
    }

    fn set_ime_area(&mut self, _: WindowId, _: Rect, _: bool) {}

    fn set_cursor(&mut self, _: WindowId, _: CursorKind) {}

    fn set_timer(&mut self, delay: Duration, token: TimerToken) {
        self.turns.set_timer(Instant::now(), delay, token);
    }

    fn set_menu(&mut self, _: Option<WindowId>, _: &Menu) {}

    fn share(&mut self, _: &ShareRequest) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported("share"))
    }

    fn request_redraw(&mut self, id: WindowId) {
        // A mark that stays while nothing can be drawn wakes the loop once.
        if self.open
            && id == WINDOW
            && !std::mem::replace(&mut self.shared.borrow_mut().redraw, true)
        {
            (self.signal)();
        }
    }
}

struct Driver<W: 'static> {
    state: State<W>,
    app: ApplicationState,
    source: WakeSource,
    started: bool,
    /// The application ended or failed: deliver nothing more.
    done: bool,
}

impl<W: UiWindow> Driver<W> {
    /// False once the application has ended.
    fn deliver(&mut self, event: PlatformEvent) -> bool {
        if self.done {
            return false;
        }
        let flow = self.app.deliver(&mut self.state, event);
        let failure = self.state.shared.borrow_mut().failure.take();
        self.done = flow.is_break() || failure.is_some();
        if let Some(error) = failure {
            (self.state.fail)(error);
        }
        !self.done
    }

    /// Whether a frame is due. The mark stays while nothing can be drawn.
    fn take_redraw(&mut self, window: &W) -> bool {
        let asked = window.take_redraw_request();
        let mut shared = self.state.shared.borrow_mut();
        shared.redraw |= asked;
        let due = shared.redraw && self.state.open && window.shows();
        shared.redraw &= !due;
        due
    }

    /// One turn before the loop sleeps.
    fn turn(&mut self, window: &'static W) {
        if !std::mem::replace(&mut self.started, true) {
            self.state.shared.borrow_mut().window = Some(window);
            self.deliver(PlatformEvent::Started);
        }
        let touches = window.take_touches();
        if !touches.is_empty() && self.state.open {
            self.state.shared.borrow_mut().touches = touches;
            self.deliver(PlatformEvent::Native(WINDOW));
        }
        while !self.done {
            let source = &self.source;
            let event = match self.state.turns.next(Instant::now(), || source.take()) {
                Step::Wake => PlatformEvent::Wake,
                Step::Timer(token) => PlatformEvent::Timer(token),
                Step::Waiting => {
                    if self.take_redraw(window) && !self.deliver(PlatformEvent::Redraw(WINDOW)) {
                        break;
                    }
                    PlatformEvent::Waiting
                }
                Step::Sleep(until) => {
                    window.wake_at(until);
                    return;
                }
            };
            self.deliver(event);
        }
        window.wake_at(None);
    }
}
