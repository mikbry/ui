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

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use super::{
    ApplicationState, CursorKind, Menu, Platform, PlatformError, PlatformEvent, ShareRequest,
    TimerToken, WakeHandle, WakeSource, WindowId, WindowOptions,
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
    last_window: u64,
    events: VecDeque<PlatformEvent>,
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
            last_window: 0,
            events: VecDeque::new(),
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

    /// Queue an event. It is dropped at delivery if its window is not open.
    pub fn push_event(&mut self, event: PlatformEvent) {
        self.events.push_back(event);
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

    fn take_event(&mut self) -> Option<PlatformEvent> {
        while let Some(event) = self.events.pop_front() {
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
                return Some(event);
            }
        }
        None
    }

    // Redraws and timers take turns, so that neither can starve the other.
    fn take_redraw(&mut self) -> Option<WindowId> {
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
            let event = if let Some(event) = self.take_event() {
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
            if app.deliver(self, event).is_break() || self.take_stop() {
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
