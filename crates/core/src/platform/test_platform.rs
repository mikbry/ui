//! A platform that needs no window system and does no OS work.
//!
//! Public so that other crates can test on it. Events, clipboard results and
//! completion timing are scripted; time is virtual.
//!
//! Each turn of [`Platform::run`] takes one of: a queued event, a pending wake,
//! a deferred clipboard completion, the earliest timer, a requested redraw.
//! After a wake, a waiting completion, timer or redraw goes before the next
//! wake. [`PlatformEvent::Waiting`] is not delivered. Without
//! `block_for_wake` (not on `wasm32`), the loop ends when none is left.
//! `Break` leaves undelivered events, timers and completions for the next run.
//!
//! A test that wants what a window system reports queues a [`WindowReport`]
//! with [`TestPlatform::push_report`]; the handler takes it with
//! [`Platform::take_window_report`]. After [`TestPlatform::with_windows`],
//! [`Platform::host_window`] gives a [`TestHostWindow`], which records what is
//! asked of it; without it the platform has no window to give, as before.

use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use super::window_event::{PhysicalPosition, PhysicalSize, Theme, WindowEvent};
use super::{
    ApplicationState, CursorKind, HostWindow, Menu, Platform, PlatformError, PlatformEvent,
    ShareRequest, TimerToken, WakeHandle, WakeSource, WindowId, WindowOptions, WindowReport,
};
use crate::geometry::Rect;

/// What the test platform holds for an open window.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct TestWindow {
    /// The options it was created with.
    pub options: WindowOptions,
    /// The last cursor set.
    pub cursor: CursorKind,
    /// The last IME caret area and whether the input method is on.
    pub ime_area: Option<(Rect, bool)>,
    /// How often a redraw was asked for.
    pub redraw_requests: usize,
}

/// The size of a window whose options name none, in logical pixels.
const SIZE: (u32, u32) = (1280, 720);

/// The window of the test platform as whoever draws in it sees it: one
/// screen pixel for a logical one, no theme of a system, always focused.
#[derive(Debug)]
pub struct TestHostWindow {
    size: PhysicalSize<u32>,
    redraws: Cell<usize>,
    /// Redraws asked of the window that the loop has not queued yet.
    asked: Cell<bool>,
    cursor: Cell<CursorKind>,
    ime_allowed: Cell<bool>,
    ime_password: Cell<bool>,
    ime_area: Cell<Option<(PhysicalPosition<f64>, PhysicalSize<f64>)>>,
}

impl TestHostWindow {
    fn new(options: &WindowOptions) -> Self {
        let size = options
            .size
            .map_or(PhysicalSize::new(SIZE.0, SIZE.1), |size| {
                PhysicalSize::new(size.width.round() as u32, size.height.round() as u32)
            });
        Self {
            size,
            redraws: Cell::new(0),
            asked: Cell::new(false),
            cursor: Cell::new(CursorKind::Default),
            ime_allowed: Cell::new(false),
            ime_password: Cell::new(false),
            ime_area: Cell::new(None),
        }
    }

    /// How often a redraw was asked of the window itself.
    pub fn redraw_requests(&self) -> usize {
        self.redraws.get()
    }

    /// The last cursor set on the window itself.
    pub fn cursor(&self) -> CursorKind {
        self.cursor.get()
    }

    /// Whether the input method is on.
    pub fn ime_allowed(&self) -> bool {
        self.ime_allowed.get()
    }

    /// Whether the input method was told of a password field.
    pub fn ime_password(&self) -> bool {
        self.ime_password.get()
    }

    /// Where the input method was last told the caret is.
    pub fn ime_cursor_area(&self) -> Option<(PhysicalPosition<f64>, PhysicalSize<f64>)> {
        self.ime_area.get()
    }
}

impl HostWindow for TestHostWindow {
    fn inner_size(&self) -> PhysicalSize<u32> {
        self.size
    }

    fn scale_factor(&self) -> f64 {
        1.0
    }

    fn theme(&self) -> Option<Theme> {
        None
    }

    fn has_focus(&self) -> bool {
        true
    }

    fn request_redraw(&self) {
        self.redraws.set(self.redraws.get() + 1);
        self.asked.set(true);
    }

    fn set_cursor(&self, cursor: CursorKind) {
        self.cursor.set(cursor);
    }

    fn set_ime_allowed(&self, allowed: bool) {
        self.ime_allowed.set(allowed);
    }

    fn set_ime_cursor_area(&self, position: PhysicalPosition<f64>, size: PhysicalSize<f64>) {
        self.ime_area.set(Some((position, size)));
    }

    fn set_ime_password(&self, password: bool) {
        self.ime_password.set(password);
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// When clipboard callbacks run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClipboardCompletion {
    /// Before the clipboard call returns.
    #[default]
    Immediate,
    /// On a later turn of the loop.
    Deferred,
}

type ReadDone = Box<dyn FnOnce(Result<String, PlatformError>)>;
type WriteDone = Box<dyn FnOnce(Result<(), PlatformError>)>;

enum Completion {
    Read {
        result: Option<Result<String, PlatformError>>,
        done: ReadDone,
    },
    Write {
        text: String,
        result: Result<(), PlatformError>,
        done: WriteDone,
    },
}

struct Timer {
    due: Duration,
    order: u64,
    token: TimerToken,
}

#[derive(Default)]
struct Signal {
    woken: Mutex<bool>,
    changed: Condvar,
    count: AtomicUsize,
}

/// See the [module documentation](self).
pub struct TestPlatform {
    windows: BTreeMap<WindowId, TestWindow>,
    /// Whether an open window can be had as a [`HostWindow`].
    gives_windows: bool,
    /// The open windows as whoever draws in them sees them.
    host_windows: BTreeMap<WindowId, Rc<TestHostWindow>>,
    last_window: u64,
    /// Each with what a window system would report behind it, if a test says.
    events: VecDeque<(PlatformEvent, Option<WindowReport>)>,
    /// The report behind the event being delivered, until a handler takes it.
    report: Option<WindowReport>,
    /// Windows with a redraw not yet delivered, each once, oldest first.
    redraws: VecDeque<WindowId>,
    now: Duration,
    /// `now`, for the readers [`Self::clock`] hands out.
    shared_now: Arc<Mutex<Duration>>,
    timers: Vec<Timer>,
    timer_order: u64,
    clipboard: String,
    completion: ClipboardCompletion,
    completions: VecDeque<Completion>,
    read_results: VecDeque<Result<String, PlatformError>>,
    write_results: VecDeque<Result<(), PlatformError>>,
    share_results: VecDeque<Result<(), PlatformError>>,
    menus: Vec<(Option<WindowId>, Menu)>,
    shares: Vec<ShareRequest>,
    source: WakeSource,
    /// The last turn of the loop that was not an event delivered a wake.
    after_wake: bool,
    /// A handler asked for the end of the loop.
    stopped: bool,
    /// A redraw was served since the last timer: timers go first.
    after_redraw: bool,
    signal: Arc<Signal>,
    #[cfg(not(target_arch = "wasm32"))]
    block: Option<Duration>,
    running: bool,
}

impl Default for TestPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl TestPlatform {
    pub fn new() -> Self {
        let signal = Arc::new(Signal::default());
        let waker = Arc::clone(&signal);
        Self {
            windows: BTreeMap::new(),
            gives_windows: false,
            host_windows: BTreeMap::new(),
            last_window: 0,
            events: VecDeque::new(),
            report: None,
            redraws: VecDeque::new(),
            now: Duration::ZERO,
            shared_now: Arc::default(),
            timers: Vec::new(),
            timer_order: 0,
            clipboard: String::new(),
            completion: ClipboardCompletion::default(),
            completions: VecDeque::new(),
            read_results: VecDeque::new(),
            write_results: VecDeque::new(),
            share_results: VecDeque::new(),
            menus: Vec::new(),
            shares: Vec::new(),
            source: WakeSource::new(move || {
                waker.count.fetch_add(1, Ordering::SeqCst);
                *waker.woken.lock().unwrap_or_else(PoisonError::into_inner) = true;
                waker.changed.notify_all();
            }),
            after_wake: false,
            stopped: false,
            after_redraw: false,
            signal,
            #[cfg(not(target_arch = "wasm32"))]
            block: None,
            running: false,
        }
    }

    /// Give each window as a [`HostWindow`] ([`Platform::host_window`]), for
    /// what draws in a window. Without this the platform gives none, as a
    /// platform without a window system.
    #[must_use]
    pub fn with_windows(mut self) -> Self {
        self.gives_windows = true;
        self
    }

    /// Queue an event. It is dropped at delivery if its window is not open.
    pub fn push_event(&mut self, event: PlatformEvent) {
        self.events.push_back((event, None));
    }

    /// Queue what a window system reports for `window`. It is delivered as
    /// the event a platform with a window system gives for it: a request to
    /// close as [`PlatformEvent::CloseRequested`], a request to draw as
    /// [`PlatformEvent::Redraw`], anything else as [`PlatformEvent::Native`].
    /// The handler takes the report with [`Platform::take_window_report`].
    pub fn push_report(&mut self, window: WindowId, report: WindowReport) {
        let event = match &report {
            WindowReport::Event(WindowEvent::CloseRequested) => {
                PlatformEvent::CloseRequested(window)
            }
            WindowReport::Event(WindowEvent::RedrawRequested) => PlatformEvent::Redraw(window),
            _ => PlatformEvent::Native(window),
        };
        self.events.push_back((event, Some(report)));
    }

    /// The window `id` as whoever draws in it sees it, after
    /// [`with_windows`](Self::with_windows).
    pub fn test_host_window(&self, id: WindowId) -> Option<&TestHostWindow> {
        self.host_windows.get(&id).map(Rc::as_ref)
    }

    /// Make `run` wait for wakes from other threads instead of ending when
    /// idle. It then ends only on `Break`, or with an error once `deadline` of
    /// real time has passed. Timers stay virtual and fire before it waits.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn block_for_wake(&mut self, deadline: Duration) {
        self.block = Some(deadline);
    }

    /// Virtual time: the due time of the last timer that fired.
    pub fn now(&self) -> Duration {
        self.now
    }

    /// Reads [`Self::now`] while `run` holds the platform.
    pub fn clock(&self) -> impl Fn() -> Duration + 'static {
        let now = Arc::clone(&self.shared_now);
        move || *now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How often the loop was signalled. Coalesced wakes signal it once.
    pub fn wake_signals(&self) -> usize {
        self.signal.count.load(Ordering::SeqCst)
    }

    /// An open window.
    pub fn window(&self, id: WindowId) -> Option<&TestWindow> {
        self.windows.get(&id)
    }

    /// The number of open windows.
    pub fn window_count(&self) -> usize {
        self.windows.len()
    }

    /// The clipboard's text.
    pub fn clipboard(&self) -> &str {
        &self.clipboard
    }

    /// Set the clipboard, as another application would.
    pub fn set_clipboard(&mut self, text: impl Into<String>) {
        self.clipboard = text.into();
    }

    /// Choose when later clipboard calls complete.
    pub fn set_clipboard_completion(&mut self, completion: ClipboardCompletion) {
        self.completion = completion;
    }

    /// The result of the next unscripted read, instead of the clipboard.
    pub fn script_clipboard_read(&mut self, result: Result<String, PlatformError>) {
        self.read_results.push_back(result);
    }

    /// The result of the next unscripted write. A failed write leaves the
    /// clipboard unchanged.
    pub fn script_clipboard_write(&mut self, result: Result<(), PlatformError>) {
        self.write_results.push_back(result);
    }

    /// The result of the next unscripted share request.
    pub fn script_share(&mut self, result: Result<(), PlatformError>) {
        self.share_results.push_back(result);
    }

    /// Every menu installed, oldest first.
    pub fn menus(&self) -> &[(Option<WindowId>, Menu)] {
        &self.menus
    }

    /// Every share request made, oldest first.
    pub fn shares(&self) -> &[ShareRequest] {
        &self.shares
    }

    fn submit(&mut self, completion: Completion) {
        match self.completion {
            ClipboardCompletion::Immediate => self.complete(completion),
            ClipboardCompletion::Deferred => self.completions.push_back(completion),
        }
    }

    // `done` is owned here, so no borrow of the platform is held when it runs.
    fn complete(&mut self, completion: Completion) {
        match completion {
            Completion::Read { result, done } => {
                let result = result.unwrap_or_else(|| Ok(self.clipboard.clone()));
                done(result);
            }
            Completion::Write { text, result, done } => {
                if result.is_ok() {
                    self.clipboard = text;
                }
                done(result);
            }
        }
    }

    fn take_event(&mut self) -> Option<(PlatformEvent, Option<WindowReport>)> {
        while let Some((event, report)) = self.events.pop_front() {
            let window = match &event {
                PlatformEvent::CloseRequested(window)
                | PlatformEvent::Redraw(window)
                | PlatformEvent::Native(window)
                | PlatformEvent::Resized { window, .. }
                | PlatformEvent::Input { window, .. }
                | PlatformEvent::Composition { window, .. } => Some(*window),
                _ => None,
            };
            if window.is_none_or(|id| self.windows.contains_key(&id)) {
                return Some((event, report));
            }
        }
        None
    }

    // Redraws and timers take turns, so that neither can starve the other.
    fn take_redraw(&mut self) -> Option<WindowId> {
        // What was asked of the windows themselves joins the queue.
        let asked: Vec<_> = self
            .host_windows
            .iter()
            .filter(|(_, window)| window.asked.take())
            .map(|(&id, _)| id)
            .collect();
        for id in asked {
            if !self.redraws.contains(&id) {
                self.redraws.push_back(id);
            }
        }
        if self.after_redraw && !self.timers.is_empty() {
            return None;
        }
        let window = self.redraws.pop_front()?;
        self.after_redraw = true;
        Some(window)
    }

    fn take_timer(&mut self) -> Option<TimerToken> {
        let next = (0..self.timers.len())
            .min_by_key(|&index| (self.timers[index].due, self.timers[index].order))?;
        let timer = self.timers.remove(next);
        self.after_redraw = false;
        self.now = timer.due;
        *self
            .shared_now
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = timer.due;
        Some(timer.token)
    }

    fn drive(&mut self, app: &mut ApplicationState) -> Result<(), PlatformError> {
        #[cfg(not(target_arch = "wasm32"))]
        let deadline = self.block.map(|limit| std::time::Instant::now() + limit);
        if app.deliver(self, PlatformEvent::Started).is_break() || self.take_stop() {
            return Ok(());
        }
        loop {
            #[cfg(not(target_arch = "wasm32"))]
            if deadline.is_some_and(|deadline| std::time::Instant::now() >= deadline) {
                return Err(PlatformError::Failed("test loop deadline passed".into()));
            }
            let event = if let Some((event, report)) = self.take_event() {
                self.report = report;
                event
            } else if !self.yields_to_other_work() && self.source.take() {
                self.after_wake = true;
                PlatformEvent::Wake
            } else if let Some(completion) = self.completions.pop_front() {
                self.complete(completion);
                continue;
            } else if let Some(window) = self.take_redraw() {
                PlatformEvent::Redraw(window)
            } else if let Some(token) = self.take_timer() {
                PlatformEvent::Timer(token)
            } else {
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(deadline) = deadline {
                    self.wait_for_wake(deadline);
                    continue;
                }
                return Ok(());
            };
            let flow = app.deliver(self, event);
            // A report that no handler took ends with its event.
            self.report = None;
            if flow.is_break() || self.take_stop() {
                return Ok(());
            }
        }
    }

    fn take_stop(&mut self) -> bool {
        std::mem::take(&mut self.stopped)
    }

    // A wake that asks for another one must not starve other work.
    fn yields_to_other_work(&mut self) -> bool {
        std::mem::take(&mut self.after_wake)
            && !(self.completions.is_empty() && self.timers.is_empty() && self.redraws.is_empty())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn wait_for_wake(&self, deadline: std::time::Instant) {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let woken = self
            .signal
            .woken
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (mut woken, _) = self
            .signal
            .changed
            .wait_timeout_while(woken, left, |woken| !*woken)
            .unwrap_or_else(PoisonError::into_inner);
        *woken = false;
    }
}

impl Platform for TestPlatform {
    fn create_window(&mut self, options: &WindowOptions) -> Result<WindowId, PlatformError> {
        self.last_window += 1;
        let id = WindowId::new(self.last_window);
        if self.gives_windows {
            self.host_windows
                .insert(id, Rc::new(TestHostWindow::new(options)));
        }
        self.windows.insert(
            id,
            TestWindow {
                options: options.clone(),
                cursor: CursorKind::Default,
                ime_area: None,
                redraw_requests: 0,
            },
        );
        Ok(id)
    }

    fn close_window(&mut self, id: WindowId) {
        self.windows.remove(&id);
        self.host_windows.remove(&id);
        self.redraws.retain(|&window| window != id);
    }

    fn run(&mut self, mut app: ApplicationState) -> Result<(), PlatformError> {
        if self.running {
            return Err(PlatformError::Failed("the loop is already running".into()));
        }
        self.running = true;
        let result = self.drive(&mut app);
        self.running = false;
        result
    }

    fn wake_handle(&self) -> WakeHandle {
        self.source.handle()
    }

    fn clipboard_read(&mut self, done: ReadDone) {
        let result = self.read_results.pop_front();
        self.submit(Completion::Read { result, done });
    }

    fn clipboard_write(&mut self, text: &str, done: WriteDone) {
        let result = self.write_results.pop_front().unwrap_or(Ok(()));
        self.submit(Completion::Write {
            text: text.to_string(),
            result,
            done,
        });
    }

    fn set_ime_area(&mut self, id: WindowId, caret: Rect, enabled: bool) {
        if let Some(window) = self.windows.get_mut(&id) {
            window.ime_area = Some((caret, enabled));
        }
    }

    fn set_cursor(&mut self, id: WindowId, cursor: CursorKind) {
        if let Some(window) = self.windows.get_mut(&id) {
            window.cursor = cursor;
        }
    }

    fn set_timer(&mut self, delay: Duration, token: TimerToken) {
        self.timers.retain(|timer| timer.token != token);
        self.timer_order += 1;
        self.timers.push(Timer {
            due: self.now.saturating_add(delay),
            order: self.timer_order,
            token,
        });
    }

    fn set_menu(&mut self, id: Option<WindowId>, menu: &Menu) {
        self.menus.push((id, menu.clone()));
    }

    fn share(&mut self, request: &ShareRequest) -> Result<(), PlatformError> {
        self.shares.push(request.clone());
        self.share_results.pop_front().unwrap_or(Ok(()))
    }

    fn stop(&mut self) {
        self.stopped = true;
    }

    fn take_window_report(&mut self) -> Option<WindowReport> {
        self.report.take()
    }

    fn host_window(&self, id: WindowId) -> Option<Rc<dyn HostWindow>> {
        let window = Rc::clone(self.host_windows.get(&id)?);
        Some(window)
    }

    fn request_redraw(&mut self, id: WindowId) {
        let Some(window) = self.windows.get_mut(&id) else {
            return;
        };
        window.redraw_requests += 1;
        if !self.redraws.contains(&id) {
            self.redraws.push_back(id);
        }
    }
}

impl std::fmt::Debug for TestPlatform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TestPlatform")
            .field("windows", &self.windows)
            .field("now", &self.now)
            .finish_non_exhaustive()
    }
}
