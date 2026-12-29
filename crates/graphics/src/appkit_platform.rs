//! [`Platform`] on the standalone AppKit loop (ADR 0022).
//!
//! [`AppKitPlatform`] has one window. A turn of the loop, before it sleeps,
//! delivers in this order: [`PlatformEvent::Native`] when the host has
//! something queued or a redraw is asked for, a pending wake, the due timers,
//! [`PlatformEvent::Redraw`] for a window that can show it, then
//! [`PlatformEvent::Waiting`]. Each native dispatch and a resignation of the
//! key window are delivered as `Native` when they happen. A window the user
//! closes, or Command-Q, ends the loop and then delivers
//! [`PlatformEvent::CloseRequested`].
//!
//! The clipboard is the general pasteboard unless the platform is given a
//! [`PlatformHost`]. Share reports [`PlatformError::Unsupported`], menus do
//! nothing, and so do the input method calls: the AppKit host has its own
//! text session.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use mikui_core::error::MikuiError;
use mikui_core::geometry::Rect;
use mikui_core::platform::{
    ApplicationState, CursorKind, Menu, Platform, PlatformError, PlatformEvent, PlatformHost,
    ShareRequest, TimerToken, WakeHandle, WakeSource, WindowId, WindowOptions,
};
use mikui_native::appkit::{
    set_cursor, AppKitApplication, AppKitCursor, AppKitEvent, AppKitRetainedEvent, AppKitWake,
    AppKitWindow,
};
use mikui_native::{install_menu_bar, poll_actions, KeyEquivalent, MenuBar, MenuItem, Modifiers};

use crate::appkit_host::{AppKitHostOptions, PasteboardHost};
use crate::turns::{Step, Turns};

const QUIT: u64 = 1;
/// The title and content size of a window whose options give none.
const TITLE: &str = "mikui";
const SIZE: (f32, f32) = (1280.0, 720.0);
/// Above this AppKit refuses the frame, title bar included.
const MAX_SIZE: f64 = 9_900.0;

/// What is behind the [`PlatformEvent::Native`] being delivered.
#[derive(Debug)]
// Read by the retained host, which does not run on this platform yet.
#[allow(dead_code)]
pub(crate) enum Native {
    BeforeDispatch(AppKitRetainedEvent),
    AfterDispatch,
    ResignedKey,
    /// A turn of the loop with something to do.
    Turn,
}

/// What the platform and the host of its window share.
#[derive(Default)]
pub(crate) struct Shared {
    windows: Vec<(WindowId, &'static AppKitWindow)>,
    /// Set while the event it belongs to is delivered.
    pub(crate) native: Option<Native>,
    /// The host cannot return an error: it leaves it here, the loop ends, and
    /// whoever ran the application returns it.
    pub(crate) failure: Option<MikuiError>,
    /// The host holds something that needs a turn.
    pub(crate) queued: bool,
    /// The host took an input that cannot wait for the loop to sleep.
    pub(crate) urgent: bool,
    /// A redraw is asked for and not delivered.
    redraw: bool,
}

impl Shared {
    pub(crate) fn window(&self, id: WindowId) -> Option<&'static AppKitWindow> {
        self.windows
            .iter()
            .find(|(window, _)| *window == id)
            .map(|&(_, window)| window)
    }

    /// Mark a redraw. True when the loop has to be told.
    fn ask_redraw(&mut self) -> bool {
        !std::mem::replace(&mut self.redraw, true)
    }

    /// Take the mark, which stays while the window can show nothing.
    fn take_redraw(&mut self, visible: bool) -> bool {
        let due = self.redraw && visible;
        self.redraw &= !due;
        due
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Delivery {
    Native,
    Wake,
    Timer(TimerToken),
    Redraw,
    Waiting,
}

/// What the order of a turn needs from the loop.
trait Turning {
    /// Whether the host has something queued or a redraw is asked for.
    fn has_work(&mut self) -> bool;
    /// The next step of [`Turns`].
    fn step(&mut self) -> Step;
    /// Take the redraw of a window that can show it.
    fn take_redraw(&mut self) -> bool;
    /// Take the host's urgent input, with the wake and redraw it needs.
    fn take_urgent(&mut self) -> bool;
    /// False once the application has ended: deliver nothing more.
    fn deliver(&mut self, delivery: Delivery) -> bool;
}

/// One turn before the loop sleeps. Returns when the next timer is due.
fn before_waiting(turn: &mut impl Turning) -> Option<Instant> {
    if turn.has_work() && !turn.deliver(Delivery::Native) {
        return None;
    }
    loop {
        let delivery = match turn.step() {
            Step::Wake => Delivery::Wake,
            Step::Timer(token) => Delivery::Timer(token),
            Step::Waiting => {
                if turn.take_redraw() && !turn.deliver(Delivery::Redraw) {
                    return None;
                }
                Delivery::Waiting
            }
            Step::Sleep(until) => return until,
        };
        if !turn.deliver(delivery) {
            return None;
        }
    }
}

/// After the `Native` of a dispatch: what an urgent input needs comes before
/// AppKit handles the next event.
fn after_dispatch(turn: &mut impl Turning) {
    if turn.take_urgent() && turn.deliver(Delivery::Wake) && turn.take_redraw() {
        turn.deliver(Delivery::Redraw);
    }
}

/// What the platform holds whether or not the loop runs.
struct State {
    shared: Rc<RefCell<Shared>>,
    wake: WakeHandle,
    /// Set by `run`.
    signal: Arc<OnceLock<AppKitWake>>,
    turns: Turns,
    /// A run has one window.
    created: bool,
    host: Rc<dyn PlatformHost>,
}

impl State {
    fn window(&self, id: WindowId) -> Option<&'static AppKitWindow> {
        self.shared.borrow().window(id)
    }

    fn close_window(&mut self, id: WindowId) {
        let window = self.window(id);
        if let Some(window) = window {
            self.shared
                .borrow_mut()
                .windows
                .retain(|&(open, _)| open != id);
            // Outside the borrow: closing may call back into the system.
            window.close();
        }
    }

    fn clipboard_read(&self, done: Box<dyn FnOnce(Result<String, PlatformError>)>) {
        self.host
            .paste_from_clipboard(Box::new(move |result| done(result.map_err(failed))));
    }

    fn clipboard_write(&self, text: &str, done: Box<dyn FnOnce(Result<(), PlatformError>)>) {
        self.host
            .copy_to_clipboard_then(text, Box::new(move |result| done(result.map_err(failed))));
    }

    fn set_cursor(&self, id: WindowId, cursor: CursorKind) {
        if self.window(id).is_some() {
            set_cursor(match cursor {
                CursorKind::Pointer => AppKitCursor::PointingHand,
                CursorKind::Text => AppKitCursor::IBeam,
                _ => AppKitCursor::Arrow,
            });
        }
    }

    fn set_timer(&mut self, delay: Duration, token: TimerToken) {
        self.turns.set_timer(Instant::now(), delay, token);
    }

    fn request_redraw(&mut self, id: WindowId) {
        let tell = self.window(id).is_some() && self.shared.borrow_mut().ask_redraw();
        if tell {
            if let Some(signal) = self.signal.get() {
                signal.wake();
            }
        }
    }
}

fn failed(error: MikuiError) -> PlatformError {
    PlatformError::Failed(error.to_string())
}

/// One window and the event loop of AppKit.
///
/// The loop runs once, on the process main thread. [`Platform::create_window`]
/// works only while it runs, through the platform the application's handler is
/// given, and the window shows when the loop starts.
pub struct AppKitPlatform {
    /// `None` once it has run. Dropped when `run` returns, which closes every
    /// wake handle.
    source: Option<WakeSource>,
    state: State,
}

impl AppKitPlatform {
    /// Nothing of AppKit is created yet.
    pub fn new() -> Self {
        let signal = Arc::<OnceLock<AppKitWake>>::default();
        let signalled = Arc::clone(&signal);
        let source = WakeSource::new(move || {
            // Without a loop the source remembers the wake for its first turn.
            if let Some(signal) = signalled.get() {
                // False only once the loop is gone, when nothing is left to wake.
                signal.wake();
            }
        });
        Self {
            state: State {
                shared: Rc::default(),
                wake: source.handle(),
                signal,
                turns: Turns::default(),
                created: false,
                host: Rc::new(PasteboardHost),
            },
            source: Some(source),
        }
    }

    pub(crate) fn shared(&self) -> Rc<RefCell<Shared>> {
        Rc::clone(&self.state.shared)
    }

    /// Use `host`'s clipboard as the platform's, in place of the pasteboard.
    pub fn set_platform_host(&mut self, host: Rc<dyn PlatformHost>) {
        self.state.host = host;
    }

    /// Describes what is behind the event being delivered, for tests.
    #[doc(hidden)]
    pub fn __debug_native_event(&self) -> impl Fn() -> String {
        let shared = self.shared();
        move || format!("{:?}", shared.borrow().native)
    }
}

impl Default for AppKitPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl Platform for AppKitPlatform {
    fn create_window(&mut self, _: &WindowOptions) -> Result<WindowId, PlatformError> {
        Err(PlatformError::Failed(
            "an AppKit window can be created only while the loop runs".into(),
        ))
    }

    fn close_window(&mut self, id: WindowId) {
        self.state.close_window(id);
    }

    fn run(&mut self, app: ApplicationState) -> Result<(), PlatformError> {
        let Some(source) = self.source.take() else {
            return Err(PlatformError::Failed("the loop has already run".into()));
        };
        let application = AppKitApplication::launch()
            .map_err(|error| PlatformError::Failed(error.to_string()))?;
        let _ = self.state.signal.set(application.wake_handle());
        let quit = MenuItem::new(QUIT, "Quit")
            .key_equivalent(KeyEquivalent::with_modifiers('q', Modifiers::command()));
        install_menu_bar(&MenuBar::new().menu(mikui_native::Menu::new(TITLE).item(quit)));
        let mut driver = Driver {
            state: &mut self.state,
            app,
            source,
            done: false,
        };
        driver.deliver(PlatformEvent::Started);
        let first = driver.state.shared.borrow().windows.first().copied();
        if let Some((id, window)) = first.filter(|_| !driver.done) {
            if !window.is_closed() {
                application.run(window, |event| {
                    if poll_actions().contains(&QUIT) {
                        window.close();
                    } else {
                        driver.handle(id, window, event);
                    }
                    if driver.done {
                        window.close();
                    }
                });
                // Still listed: the application did not close it itself, and
                // its owner of the window has to be closed.
                if window.is_closed() && driver.state.window(id).is_some() {
                    driver.deliver(PlatformEvent::CloseRequested(id));
                }
            }
        }
        let without_window = !driver.done && !driver.state.created;
        // The handler goes before the window does.
        drop(driver);
        let windows = std::mem::take(&mut self.state.shared.borrow_mut().windows);
        for (_, window) in windows {
            window.close();
        }
        if without_window {
            return Err(PlatformError::Failed(
                "the AppKit loop needs a window".into(),
            ));
        }
        Ok(())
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

    fn set_ime_area(&mut self, _: WindowId, _: Rect, _: bool) {}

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

impl std::fmt::Debug for AppKitPlatform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppKitPlatform").finish_non_exhaustive()
    }
}

/// The platform as the handler sees it while the loop runs.
struct Running<'a> {
    state: &'a mut State,
}

impl Platform for Running<'_> {
    fn create_window(&mut self, options: &WindowOptions) -> Result<WindowId, PlatformError> {
        if self.state.created {
            return Err(PlatformError::Failed(
                "the AppKit loop has one window".into(),
            ));
        }
        let title = match options.title.as_str() {
            "" => TITLE,
            title => title,
        };
        let (width, height) = options.size.map_or(SIZE, |size| (size.width, size.height));
        let size = [f64::from(width), f64::from(height)];
        if !size.iter().all(|&side| side > 0.0 && side <= MAX_SIZE) {
            return Err(PlatformError::Failed(format!(
                "a window cannot be {width} by {height}"
            )));
        }
        let defaults = AppKitHostOptions::default();
        // The host of the window borrows it for as long as it lives. A process
        // launches this loop once, so one window is all that is ever leaked.
        let window: &'static AppKitWindow = Box::leak(Box::new(AppKitWindow::with_chrome(
            title,
            defaults.origin,
            size,
            defaults.chrome,
        )));
        self.state.created = true;
        let id = WindowId::new(1);
        self.state.shared.borrow_mut().windows.push((id, window));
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

    fn set_ime_area(&mut self, _: WindowId, _: Rect, _: bool) {}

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
    /// The application ended or failed: deliver nothing more.
    done: bool,
}

impl Driver<'_> {
    fn deliver(&mut self, event: PlatformEvent) {
        if self.done {
            return;
        }
        let mut platform = Running {
            state: &mut *self.state,
        };
        let flow = self.app.deliver(&mut platform, event);
        self.done = flow.is_break() || self.state.shared.borrow().failure.is_some();
    }

    fn deliver_native(&mut self, id: WindowId, native: Native) {
        self.state.shared.borrow_mut().native = Some(native);
        self.deliver(PlatformEvent::Native(id));
        let delivered = self.state.shared.borrow_mut().native.take();
        drop(delivered);
    }

    /// Serve one event of the native loop.
    fn handle(&mut self, id: WindowId, window: &'static AppKitWindow, event: AppKitEvent<'_>) {
        if self.done || window.is_closed() {
            return;
        }
        let native = match event {
            AppKitEvent::BeforeWaiting => {
                let next = before_waiting(&mut InLoop {
                    driver: self,
                    id,
                    window,
                });
                window.wake_at(next);
                return;
            }
            AppKitEvent::BeforeDispatch(event) => Native::BeforeDispatch(event.retain()),
            AppKitEvent::AfterDispatch => Native::AfterDispatch,
            AppKitEvent::ResignedKey => {
                self.deliver_native(id, Native::ResignedKey);
                return;
            }
        };
        self.deliver_native(id, native);
        after_dispatch(&mut InLoop {
            driver: self,
            id,
            window,
        });
    }
}

/// [`Turning`] on the running loop.
struct InLoop<'d, 'a> {
    driver: &'d mut Driver<'a>,
    id: WindowId,
    window: &'static AppKitWindow,
}

impl InLoop<'_, '_> {
    /// Move the window's own redraw request, such as after a resize, into the
    /// mark, and say whether one is asked for.
    fn redraw_asked(&self) -> bool {
        let native = self.window.take_redraw_request();
        let mut shared = self.driver.state.shared.borrow_mut();
        shared.redraw |= native;
        shared.redraw
    }
}

impl Turning for InLoop<'_, '_> {
    fn has_work(&mut self) -> bool {
        let redraw = self.redraw_asked();
        redraw || self.driver.state.shared.borrow().queued
    }

    fn step(&mut self) -> Step {
        let source = &self.driver.source;
        self.driver
            .state
            .turns
            .next(Instant::now(), || source.take())
    }

    fn take_redraw(&mut self) -> bool {
        if !self.redraw_asked() {
            return false;
        }
        let visible = !self.window.is_occluded()
            && self
                .window
                .content_view()
                .metrics()
                .backing_size
                .iter()
                .all(|&side| side >= 0.5);
        self.driver.state.shared.borrow_mut().take_redraw(visible)
    }

    fn take_urgent(&mut self) -> bool {
        let urgent = {
            let mut shared = self.driver.state.shared.borrow_mut();
            let urgent = std::mem::take(&mut shared.urgent);
            shared.redraw |= urgent;
            urgent
        };
        if urgent {
            // This wake serves a pending one too.
            self.driver.source.take();
        }
        urgent
    }

    fn deliver(&mut self, delivery: Delivery) -> bool {
        match delivery {
            Delivery::Native => self.driver.deliver_native(self.id, Native::Turn),
            Delivery::Wake => self.driver.deliver(PlatformEvent::Wake),
            Delivery::Timer(token) => self.driver.deliver(PlatformEvent::Timer(token)),
            Delivery::Redraw => self.driver.deliver(PlatformEvent::Redraw(self.id)),
            Delivery::Waiting => self.driver.deliver(PlatformEvent::Waiting),
        }
        !self.driver.done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A loop without a window.
    #[derive(Default)]
    struct Loop {
        shared: Shared,
        turns: Turns,
        woken: bool,
        visible: bool,
        delivered: Vec<Delivery>,
        /// The application asks for a redraw in every `Waiting`.
        draws_when_waiting: bool,
        /// How often the loop was told to take another turn.
        signals: usize,
        ends_at: Option<Delivery>,
    }

    impl Loop {
        fn turn(&mut self) -> Vec<Delivery> {
            before_waiting(self);
            std::mem::take(&mut self.delivered)
        }
    }

    impl Turning for Loop {
        fn has_work(&mut self) -> bool {
            self.shared.queued || self.shared.redraw
        }

        fn step(&mut self) -> Step {
            let woken = &mut self.woken;
            self.turns.next(Instant::now(), || std::mem::take(woken))
        }

        fn take_redraw(&mut self) -> bool {
            self.shared.take_redraw(self.visible)
        }

        fn take_urgent(&mut self) -> bool {
            let urgent = std::mem::take(&mut self.shared.urgent);
            self.shared.redraw |= urgent;
            urgent
        }

        fn deliver(&mut self, delivery: Delivery) -> bool {
            if delivery == Delivery::Waiting && self.draws_when_waiting && self.shared.ask_redraw()
            {
                self.signals += 1;
            }
            let goes_on = self.ends_at.as_ref() != Some(&delivery);
            self.delivered.push(delivery);
            goes_on
        }
    }

    fn busy() -> Loop {
        let mut busy = Loop {
            woken: true,
            visible: true,
            ..Loop::default()
        };
        busy.shared.queued = true;
        busy.shared.ask_redraw();
        busy.turns
            .set_timer(Instant::now(), Duration::ZERO, TimerToken::new(1));
        busy
    }

    #[test]
    fn a_turn_is_input_wake_timer_redraw_then_waiting() {
        assert_eq!(
            busy().turn(),
            [
                Delivery::Native,
                Delivery::Wake,
                Delivery::Timer(TimerToken::new(1)),
                Delivery::Redraw,
                Delivery::Waiting,
            ]
        );
    }

    #[test]
    fn a_hidden_window_gets_no_redraw_until_it_shows() {
        let mut hidden = Loop::default();
        hidden.shared.ask_redraw();
        assert_eq!(hidden.turn(), [Delivery::Native, Delivery::Waiting]);
        hidden.visible = true;
        assert_eq!(
            hidden.turn(),
            [Delivery::Native, Delivery::Redraw, Delivery::Waiting]
        );
        assert_eq!(hidden.turn(), [Delivery::Waiting]);
    }

    #[test]
    fn a_redraw_asked_for_in_waiting_gives_another_turn() {
        let mut asking = Loop {
            visible: true,
            draws_when_waiting: true,
            ..Loop::default()
        };
        assert_eq!(asking.turn(), [Delivery::Waiting]);
        assert_eq!(asking.signals, 1);
        assert_eq!(
            asking.turn(),
            [Delivery::Native, Delivery::Redraw, Delivery::Waiting]
        );
        assert_eq!(asking.signals, 2);
    }

    #[test]
    fn a_hidden_window_that_keeps_asking_tells_the_loop_once() {
        let mut asking = Loop {
            draws_when_waiting: true,
            ..Loop::default()
        };
        for _ in 0..3 {
            asking.turn();
        }
        assert_eq!(asking.signals, 1);
    }

    #[test]
    fn an_urgent_input_brings_wake_and_redraw_at_once() {
        let mut typed = Loop {
            visible: true,
            ..Loop::default()
        };
        after_dispatch(&mut typed);
        assert!(typed.delivered.is_empty());
        typed.shared.urgent = true;
        after_dispatch(&mut typed);
        assert_eq!(typed.delivered, [Delivery::Wake, Delivery::Redraw]);
    }

    #[test]
    fn nothing_follows_the_delivery_that_ends_the_application() {
        for (last, count) in [
            (Delivery::Native, 1),
            (Delivery::Wake, 2),
            (Delivery::Redraw, 4),
        ] {
            let mut ending = busy();
            ending.ends_at = Some(last);
            assert_eq!(ending.turn().len(), count);
        }
    }
}
