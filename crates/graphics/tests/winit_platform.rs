//! A core application on the winit platform, with real hidden windows. winit
//! makes one event loop in a process, and some systems want it on the main
//! thread, so each case runs in a child process of this binary.
//!
//! On Linux a window needs a display. Without one the cases with a window are
//! skipped, the test says so, and `MIKUI_REQUIRE_DISPLAY=1` makes that a
//! failure.

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn main() {
    cases::main();
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn main() {
    println!("winit_platform: unsupported platform; nothing was checked");
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
mod cases {
    use std::cell::{Cell, RefCell};
    use std::future::Future;
    use std::ops::ControlFlow;
    use std::pin::Pin;
    use std::process::Command;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use std::task::{Context, Poll, Waker};
    use std::thread;
    use std::time::{Duration, Instant};

    use mikui_core::application::{Application, Window};
    use mikui_core::error::MikuiError;
    use mikui_core::platform::{
        ApplicationState, CursorKind, Menu, Platform, PlatformError, PlatformEvent, PlatformHost,
        ShareRequest, TimerToken, WakeHandle, WindowId, WindowOptions,
    };
    use mikui_graphics::winit_platform::WinitPlatform;

    /// Names the case a child process runs.
    const CASE: &str = "MIKUI_WINIT_CASE";
    /// How long a case may take before it fails.
    const DEADLINE: Duration = Duration::from_secs(60);
    /// The case that opens no window, so it runs without a display too.
    const NO_WINDOW: &str = "a_starving_loop_fails_the_flood_check";

    const CASES: &[(&str, fn())] = &[
        ("a_wake_from_another_thread_reaches_a_sleeping_window", wake),
        ("many_wakes_before_a_turn_are_one", many_wakes),
        (
            "a_task_woken_by_another_executor_wakes_the_window",
            executor,
        ),
        ("a_flood_of_wakes_delays_nothing", flood),
        (NO_WINDOW, starving),
        ("refused_content_leaves_the_event_loop_unused", refused),
        (
            "the_clipboard_is_the_host_the_platform_was_given",
            clipboard,
        ),
        #[cfg(target_os = "macos")]
        (
            "the_window_shows_and_hits_the_running_windows_tree",
            mac::tree,
        ),
    ];

    pub fn main() {
        if let Ok(name) = std::env::var(CASE) {
            let (_, case) = CASES
                .iter()
                .find(|(known, _)| *known == name)
                .expect("a case of that name");
            case();
            return;
        }
        let display = !cfg!(target_os = "linux")
            || std::env::var_os("DISPLAY").is_some()
            || std::env::var_os("WAYLAND_DISPLAY").is_some();
        if !display {
            assert!(
                std::env::var("MIKUI_REQUIRE_DISPLAY").as_deref() != Ok("1"),
                "winit_platform: a display is required and none is set"
            );
            println!("winit_platform: skipped the cases with a window, no display");
        }
        let failed: Vec<_> = CASES
            .iter()
            .filter(|(name, _)| (display || *name == NO_WINDOW) && !passes(name))
            .map(|(name, _)| *name)
            .collect();
        assert!(failed.is_empty(), "winit_platform failed: {failed:?}");
    }

    fn passes(name: &str) -> bool {
        let mut child = Command::new(std::env::current_exe().expect("this binary"))
            .env(CASE, name)
            // `run_application` opens winit on macOS only when asked.
            .env("MIKUI_APPKIT", "winit")
            .spawn()
            .expect("a child process");
        let deadline = Instant::now() + DEADLINE;
        loop {
            if let Some(status) = child.try_wait().expect("the child's status") {
                let result = if status.success() { "ok" } else { "FAILED" };
                println!("test {name} ... {result}");
                return status.success();
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                println!("test {name} ... FAILED: not done after {DEADLINE:?}");
                return false;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn hidden() -> WinitPlatform {
        let mut platform = WinitPlatform::new();
        platform.__debug_hide_windows();
        platform
    }

    /// Keeps what was copied.
    #[derive(Default)]
    struct Kept(RefCell<String>);

    impl PlatformHost for Kept {
        fn copy_to_clipboard(&self, text: &str) -> Result<(), MikuiError> {
            *self.0.borrow_mut() = text.into();
            Ok(())
        }
        fn share(&self, _: ShareRequest) -> Result<(), MikuiError> {
            Ok(())
        }
        fn paste_from_clipboard(&self, done: Box<dyn FnOnce(Result<String, MikuiError>)>) {
            done(Ok(self.0.borrow().clone()));
        }
    }

    fn clipboard() {
        let mut platform = hidden();
        let refused = Rc::new(Cell::new(false));
        let seen = Rc::clone(&refused);
        platform.clipboard_write("nowhere", Box::new(move |result| seen.set(result.is_err())));
        assert!(refused.get(), "no host, no clipboard");
        let host = Rc::new(Kept::default());
        platform.set_platform_host(Rc::clone(&host) as Rc<dyn PlatformHost>);
        platform.clipboard_write("text", Box::new(|result| assert_eq!(result, Ok(()))));
        assert_eq!(*host.0.borrow(), "text");
        let read = Rc::new(RefCell::new(None));
        let kept = Rc::clone(&read);
        platform.clipboard_read(Box::new(move |result| *kept.borrow_mut() = Some(result)));
        assert_eq!(read.take(), Some(Ok("text".to_string())));
    }

    const PAUSE: Duration = Duration::from_millis(300);
    /// How soon a wake has to reach a loop that sleeps.
    const PROMPT: Duration = Duration::from_secs(2);

    /// Tells when the loop has gone to sleep: a new window keeps it turning
    /// for a while, and any of those turns would pick up a wake whose signal
    /// was lost.
    #[derive(Clone)]
    struct Sleep {
        last_event: Arc<Mutex<Instant>>,
        woken_at: Arc<Mutex<Option<Instant>>>,
    }

    impl Sleep {
        fn new() -> Self {
            Self {
                last_event: Arc::new(Mutex::new(Instant::now())),
                woken_at: Arc::default(),
            }
        }

        fn event(&self) {
            *self.last_event.lock().expect("not poisoned") = Instant::now();
        }

        /// From another thread: wait for a second without events, then `wake`.
        fn wake_when_asleep(&self, wake: impl FnOnce()) {
            while self.last_event.lock().expect("not poisoned").elapsed() < Duration::from_secs(1) {
                thread::sleep(Duration::from_millis(50));
            }
            *self.woken_at.lock().expect("not poisoned") = Some(Instant::now());
            wake();
        }

        fn assert_woken_promptly(&self) {
            let woken_at = self.woken_at.lock().expect("not poisoned");
            let waited = woken_at.expect("nothing woke it yet").elapsed();
            assert!(waited < PROMPT, "the wake took {waited:?}");
        }
    }

    fn wake() {
        let mut platform = hidden();
        let handle = platform.wake_handle();
        assert!(
            platform.create_window(&WindowOptions::new()).is_err(),
            "no window without a running loop"
        );
        let sleep = Sleep::new();
        let woken = Rc::new(Cell::new(false));
        let (seen, loop_sleep) = (Rc::clone(&woken), sleep.clone());
        platform
            .run(ApplicationState::new(move |platform, event| {
                loop_sleep.event();
                match event {
                    PlatformEvent::Started => {
                        platform
                            .create_window(&WindowOptions::new())
                            .expect("a window");
                        assert!(
                            platform
                                .run(ApplicationState::new(|_, _| unreachable!()))
                                .is_err(),
                            "the loop runs once at a time"
                        );
                        let handle = platform.wake_handle();
                        let sleep = loop_sleep.clone();
                        thread::spawn(move || {
                            sleep.wake_when_asleep(|| handle.wake().expect("the loop is open"));
                        });
                    }
                    PlatformEvent::Wake => {
                        loop_sleep.assert_woken_promptly();
                        seen.set(true);
                        return ControlFlow::Break(());
                    }
                    _ => {}
                }
                ControlFlow::Continue(())
            }))
            .expect("run");
        assert!(woken.get());
        assert!(handle.wake().is_err(), "a wake after the loop ended");
        assert!(platform.wake_handle().wake().is_err());
    }

    fn many_wakes() {
        const END: TimerToken = TimerToken::new(1);
        let wakes = Rc::new(Cell::new(0));
        let counted = Rc::clone(&wakes);
        hidden()
            .run(ApplicationState::new(move |platform, event| {
                match event {
                    PlatformEvent::Started => {
                        let handle = platform.wake_handle();
                        thread::spawn(move || {
                            for _ in 0..1000 {
                                handle.wake().expect("the loop is open");
                            }
                        })
                        .join()
                        .expect("posted");
                        for _ in 0..1000 {
                            platform.wake_handle().wake().expect("the loop is open");
                        }
                        platform.set_timer(PAUSE, END);
                    }
                    PlatformEvent::Wake => counted.set(counted.get() + 1),
                    PlatformEvent::Timer(END) => return ControlFlow::Break(()),
                    _ => {}
                }
                ControlFlow::Continue(())
            }))
            .expect("run");
        assert_eq!(wakes.get(), 1);
    }

    /// Ready once another thread has said so, through the waker it was given.
    struct Elsewhere {
        ready: Arc<AtomicBool>,
        executor: mpsc::Sender<Waker>,
    }

    impl Future for Elsewhere {
        type Output = ();

        fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
            if self.ready.load(Ordering::SeqCst) {
                return Poll::Ready(());
            }
            let _ = self.executor.send(context.waker().clone());
            Poll::Pending
        }
    }

    fn executor() {
        let ready = Arc::new(AtomicBool::new(false));
        let (executor, wakers) = mpsc::channel::<Waker>();
        let sleep = Sleep::new();
        let (done, other_sleep) = (Arc::clone(&ready), sleep.clone());
        let other = thread::spawn(move || {
            let waker = wakers.recv().expect("polled");
            other_sleep.wake_when_asleep(|| {
                done.store(true, Ordering::SeqCst);
                waker.wake();
            });
        });
        let application = Application::new().window(Window::new());
        let task = application.spawn(Elsewhere { ready, executor });
        let finished = Rc::new(Cell::new(false));
        let (seen, end) = (Rc::clone(&finished), Rc::new(Cell::new(false)));
        let ending = Rc::clone(&end);
        let mut platform = Ending {
            inner: hidden(),
            end,
        };
        application
            .run_on(&mut platform, move |context| {
                sleep.event();
                if *context.event == PlatformEvent::Wake && task.is_finished() {
                    sleep.assert_woken_promptly();
                    seen.set(true);
                    ending.set(true);
                }
            })
            .expect("run");
        assert!(finished.get());
        other.join().expect("woke");
    }

    /// The winit platform, with a loop the application's handler can end.
    struct Ending {
        inner: WinitPlatform,
        end: Rc<Cell<bool>>,
    }

    impl Platform for Ending {
        fn run(&mut self, mut app: ApplicationState) -> Result<(), PlatformError> {
            let end = Rc::clone(&self.end);
            self.inner
                .run(ApplicationState::new(move |platform, event| {
                    let flow = app.deliver(platform, event);
                    if end.get() {
                        ControlFlow::Break(())
                    } else {
                        flow
                    }
                }))
        }
        fn create_window(&mut self, options: &WindowOptions) -> Result<WindowId, PlatformError> {
            self.inner.create_window(options)
        }
        fn close_window(&mut self, id: WindowId) {
            self.inner.close_window(id);
        }
        fn wake_handle(&self) -> WakeHandle {
            self.inner.wake_handle()
        }
        fn clipboard_read(&mut self, done: Box<dyn FnOnce(Result<String, PlatformError>)>) {
            self.inner.clipboard_read(done);
        }
        fn clipboard_write(
            &mut self,
            text: &str,
            done: Box<dyn FnOnce(Result<(), PlatformError>)>,
        ) {
            self.inner.clipboard_write(text, done);
        }
        fn set_ime_area(&mut self, id: WindowId, caret: mikui_core::geometry::Rect, on: bool) {
            self.inner.set_ime_area(id, caret, on);
        }
        fn set_cursor(&mut self, id: WindowId, cursor: CursorKind) {
            self.inner.set_cursor(id, cursor);
        }
        fn set_timer(&mut self, delay: Duration, token: TimerToken) {
            self.inner.set_timer(delay, token);
        }
        fn set_menu(&mut self, id: Option<WindowId>, menu: &Menu) {
            self.inner.set_menu(id, menu);
        }
        fn share(&mut self, request: &ShareRequest) -> Result<(), PlatformError> {
            self.inner.share(request)
        }
    }

    struct Unregistered;
    impl mikui_core::components::Component for Unregistered {}

    /// winit makes one event loop in a process, so a run that fails before it
    /// opens a window must leave it for the next one.
    fn refused() {
        assert!(mikui_graphics::run_application(Application::new()).is_err());
        let unknown = Application::new().window(Window::new().child(Unregistered));
        let error = mikui_graphics::run_application(unknown).expect_err("refused");
        assert!(!error.to_string().contains("event loop"), "{error}");
        let ran = Rc::new(Cell::new(false));
        let seen = Rc::clone(&ran);
        hidden()
            .run(ApplicationState::new(move |_, _| {
                seen.set(true);
                ControlFlow::Break(())
            }))
            .expect("the loop is still there");
        assert!(ran.get());
    }

    /// Wakes to see before anything is asked for, so that the flood is running.
    const ASK_AFTER: usize = 100;
    /// A timer due at once is served in the turn after the one that set it,
    /// which begins with one more wake.
    const TIMER_WAKES: usize = 1;
    /// Redraws, input and a close request go through the system's queue, whose
    /// timing the loop does not control, so the bound is generous.
    const SYSTEM_WAKES: usize = 100_000;

    #[derive(Clone, Copy)]
    enum Seen {
        Wake,
        Waiting,
        Timer,
        Redraw,
        Input,
        Closed,
    }

    /// What has to get through while wakes never stop. It counts events and
    /// never reads a clock, so the machine's speed changes nothing.
    #[derive(Default)]
    struct Flood {
        /// Whether a redraw, and input with a close request, must come too.
        draws: bool,
        clicks: bool,
        wakes: usize,
        /// The turn under way has had its wake.
        woken: bool,
        timer: bool,
        redraw: bool,
        input: bool,
        /// The wakes seen when the window could be asked to close.
        close_at: Option<usize>,
        closed: bool,
        /// A turn with its wake has ended since the last answer came.
        complete: bool,
    }

    impl Flood {
        fn new(draws: bool, clicks: bool) -> Self {
            Self {
                draws,
                clicks,
                ..Self::default()
            }
        }

        fn see(&mut self, seen: Seen) -> Result<(), String> {
            let asked = self.wakes >= ASK_AFTER;
            match seen {
                Seen::Wake => {
                    self.wakes += 1;
                    self.woken = true;
                }
                Seen::Waiting => {
                    let woken = std::mem::take(&mut self.woken);
                    if self.wakes > 0 && !woken {
                        return Err("the flood stopped: a turn had no wake".into());
                    }
                    // Only here is it known that the flood went on past the
                    // last answer.
                    self.complete |= woken && self.answered();
                }
                Seen::Timer => self.timer = true,
                // A new window draws by itself before it is asked to.
                Seen::Redraw => self.redraw |= asked,
                Seen::Input => self.input |= asked,
                Seen::Closed => self.closed = true,
            }
            let drawn = self.redraw || !self.draws;
            if self.clicks && self.input && drawn && self.close_at.is_none() {
                self.close_at = Some(self.wakes);
            }
            let after = self.wakes.saturating_sub(ASK_AFTER);
            if !self.timer && after > TIMER_WAKES {
                return Err(format!(
                    "the timer was not served within {TIMER_WAKES} wake"
                ));
            }
            if after > SYSTEM_WAKES {
                if !drawn {
                    return Err(format!("no redraw within {SYSTEM_WAKES} wakes"));
                }
                if self.clicks && !self.input {
                    return Err(format!("no input within {SYSTEM_WAKES} wakes"));
                }
            }
            match self.close_at {
                Some(at) if !self.closed && self.wakes - at > SYSTEM_WAKES => Err(format!(
                    "the close request was not served within {SYSTEM_WAKES} wakes"
                )),
                _ => Ok(()),
            }
        }

        fn done(&self) -> bool {
            self.complete
        }

        fn answered(&self) -> bool {
            self.timer
                && (self.redraw || !self.draws)
                && (!self.clicks || (self.input && self.closed))
        }
    }

    fn flood() {
        const START: TimerToken = TimerToken::new(1);
        // winit's Windows redraw is a paint message, which a hidden window
        // does not get.
        const DRAWS: bool = !cfg!(target_os = "windows");
        let mut platform = hidden();
        let handle = platform.wake_handle();
        let native = platform.__debug_native_event();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let flooding = thread::spawn(move || {
            // Before `run`, the loop only remembers that it was woken.
            while !stopped.load(Ordering::SeqCst) && handle.wake().is_ok() {
                thread::yield_now();
            }
        });
        let check = Rc::new(RefCell::new(Flood::new(DRAWS, cfg!(target_os = "macos"))));
        let failure = Rc::new(RefCell::new(None));
        let (checked, failed) = (Rc::clone(&check), Rc::clone(&failure));
        let window = Rc::new(Cell::new(None));
        platform
            .run(ApplicationState::new(move |platform, event| {
                let mut check = checked.borrow_mut();
                let seen = match event {
                    PlatformEvent::Started => {
                        window.set(Some(
                            platform
                                .create_window(&WindowOptions::new())
                                .expect("a window"),
                        ));
                        #[cfg(target_os = "macos")]
                        mac::order_in();
                        None
                    }
                    PlatformEvent::Wake => {
                        platform.wake_handle().wake().expect("the loop is open");
                        Some(Seen::Wake)
                    }
                    PlatformEvent::Waiting => Some(Seen::Waiting),
                    PlatformEvent::Timer(START) => Some(Seen::Timer),
                    PlatformEvent::Redraw(_) => Some(Seen::Redraw),
                    PlatformEvent::Native(_) => {
                        native().contains("MouseInput").then_some(Seen::Input)
                    }
                    PlatformEvent::CloseRequested(_) => Some(Seen::Closed),
                    _ => None,
                };
                let Some(seen) = seen else {
                    return ControlFlow::Continue(());
                };
                if let Err(error) = check.see(seen) {
                    *failed.borrow_mut() = Some(error);
                    return ControlFlow::Break(());
                }
                if matches!(seen, Seen::Wake) && check.wakes == ASK_AFTER {
                    platform.set_timer(Duration::ZERO, START);
                    platform.request_redraw(window.get().expect("a window"));
                    #[cfg(target_os = "macos")]
                    mac::click(20.0, 20.0);
                }
                #[cfg(target_os = "macos")]
                if check.close_at.is_some() {
                    mac::close_once();
                }
                if check.done() {
                    return ControlFlow::Break(());
                }
                ControlFlow::Continue(())
            }))
            .expect("run");
        stop.store(true, Ordering::SeqCst);
        flooding.join().expect("stopped");
        if let Some(error) = failure.take() {
            panic!("{error}");
        }
        assert!(check.borrow().done(), "the loop ended early");
    }

    /// The flood check itself, on the events of loops that starve: no window.
    fn starving() {
        use Seen::{Closed, Input, Redraw, Timer, Waiting, Wake};

        /// `first`, then turns of one wake each until well past every bound.
        fn run(first: &[Seen]) -> Result<(), String> {
            let mut check = Flood::new(true, true);
            let turns = [Wake, Waiting]
                .into_iter()
                .cycle()
                .take(2 * (ASK_AFTER + SYSTEM_WAKES + 10));
            for seen in first.iter().copied().chain(turns) {
                check.see(seen)?;
                if check.done() {
                    return Ok(());
                }
            }
            Err("never refused".into())
        }
        /// The turns up to the one that asks, then the one that serves the
        /// timer, then `served`.
        fn asked(served: &[Seen]) -> Vec<Seen> {
            let mut events = [Wake, Waiting].repeat(ASK_AFTER);
            events.extend([Wake, Timer, Waiting]);
            events.extend(served);
            events
        }
        let refused = |events: &[Seen], with: &str| {
            let error = run(events).expect_err(with);
            assert!(error.starts_with(with), "{error}, not {with}");
        };

        assert_eq!(run(&asked(&[Redraw, Input, Closed, Wake, Waiting])), Ok(()));
        // What Linux and Windows wait for.
        for (draws, events) in [(true, asked(&[Redraw, Wake, Waiting])), (false, asked(&[]))] {
            let mut check = Flood::new(draws, false);
            assert!(events.into_iter().all(|seen| check.see(seen).is_ok()) && check.done());
        }
        refused(&[], "the timer was not served");
        refused(&asked(&[]), "no redraw");
        refused(&asked(&[Input]), "no redraw");
        refused(&asked(&[Redraw]), "no input");
        refused(&asked(&[Redraw, Input]), "the close request");
        refused(&[Wake, Waiting, Waiting], "the flood stopped");
        // Wakes that stop as the last answer comes: that turn's end refuses.
        let mut timer_only = [Wake, Waiting].repeat(ASK_AFTER);
        timer_only.push(Timer);
        for (draws, events) in [(false, timer_only), (true, asked(&[Redraw]))] {
            let mut check = Flood::new(draws, false);
            assert!(events.into_iter().all(|seen| check.see(seen).is_ok()) && !check.done());
            let error = check.see(Waiting).expect_err("the flood stopped");
            assert!(error.starts_with("the flood stopped"), "{error}");
        }
    }

    #[cfg(target_os = "macos")]
    mod mac {
        use std::cell::Cell;
        use std::ffi::{c_char, c_void};
        use std::rc::Rc;
        use std::sync::atomic::{AtomicBool, Ordering};

        use mikui_core::application::{Application, Window};
        use mikui_core::components::{Button, Mikui, Text};
        use mikui_core::geometry::Size;
        use mikui_core::platform::PlatformEvent;

        type Id = *mut c_void;
        type Sel = *const c_void;

        #[repr(C)]
        #[derive(Clone, Copy)]
        struct Point {
            x: f64,
            y: f64,
        }

        #[link(name = "objc")]
        extern "C" {
            fn objc_getClass(name: *const c_char) -> Id;
            fn sel_registerName(name: *const c_char) -> Sel;
            fn objc_msgSend();
        }

        /// `objc_msgSend` as the function type of one message.
        macro_rules! send {
            ($to:expr, $selector:literal $(, $value:expr => $kind:ty)* => $out:ty) => {{
                let function: unsafe extern "C" fn(Id, Sel $(, $kind)*) -> $out =
                    std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
                function($to, sel_registerName($selector.as_ptr()) $(, $value)*)
            }};
        }

        /// The application and its only window.
        unsafe fn window() -> (Id, Id) {
            let class = objc_getClass(c"NSApplication".as_ptr());
            let app: Id = send!(class, c"sharedApplication" => Id);
            let windows: Id = send!(app, c"windows" => Id);
            let window: Id = send!(windows, c"firstObject" => Id);
            assert!(!window.is_null(), "no window");
            (app, window)
        }

        /// AppKit drops posted input for a window that was never ordered in,
        /// so order it in, fully transparent.
        pub fn order_in() {
            // SAFETY: on the main thread, with the types AppKit declares.
            unsafe {
                let (_, window) = window();
                send!(window, c"setAlphaValue:", 0.0 => f64 => ());
                send!(window, c"orderFrontRegardless" => ());
            }
        }

        /// Post a press and a release of the left button, `x` and `y` points
        /// from the content's top left corner.
        pub fn click(x: f64, y: f64) {
            // SAFETY: on the main thread, with the types AppKit declares.
            unsafe {
                let (app, window) = window();
                let number: isize = send!(window, c"windowNumber" => isize);
                let view: Id = send!(window, c"contentView" => Id);
                #[repr(C)]
                struct Frame {
                    origin: Point,
                    size: Point,
                }
                // Four doubles come back in registers on arm64 and through a
                // hidden pointer on x86_64.
                #[cfg(target_arch = "aarch64")]
                let height = send!(view, c"frame" => Frame).size.y;
                #[cfg(target_arch = "x86_64")]
                let height = {
                    extern "C" {
                        fn objc_msgSend_stret();
                    }
                    let function: unsafe extern "C" fn(*mut Frame, Id, Sel) =
                        std::mem::transmute(objc_msgSend_stret as unsafe extern "C" fn());
                    let mut frame = std::mem::zeroed::<Frame>();
                    function(&mut frame, view, sel_registerName(c"frame".as_ptr()));
                    frame.size.y
                };
                let location = Point { x, y: height - y };
                let class = objc_getClass(c"NSEvent".as_ptr());
                // NSEventTypeLeftMouseDown and NSEventTypeLeftMouseUp.
                for kind in [1_usize, 2] {
                    let event: Id = send!(
                        class,
                        c"mouseEventWithType:location:modifierFlags:timestamp:windowNumber:context:eventNumber:clickCount:pressure:",
                        kind => usize,
                        location => Point,
                        0 => usize,
                        0.0 => f64,
                        number => isize,
                        std::ptr::null_mut() => Id,
                        0 => isize,
                        1 => isize,
                        1.0 => f32
                        => Id
                    );
                    assert!(!event.is_null());
                    send!(app, c"postEvent:atStart:", event => Id, 0 => i8 => ());
                }
            }
        }

        /// Ask the window to close, as its close button does. Only once.
        pub fn close_once() {
            static ASKED: AtomicBool = AtomicBool::new(false);
            if ASKED.swap(true, Ordering::SeqCst) {
                return;
            }
            // SAFETY: on the main thread; `performClose:` takes any sender.
            unsafe {
                let (_, window) = window();
                send!(window, c"performClose:", std::ptr::null_mut() => Id => ());
            }
        }

        /// A button that counts its presses.
        fn button(pressed: &Rc<Cell<u32>>) -> Button {
            let pressed = Rc::clone(pressed);
            Button::new("press").on_press(move || pressed.set(pressed.get() + 1))
        }

        /// The whole path of `run_application`, which needs a GPU for the
        /// renderer: a tree replaced between two events is what the window then
        /// lays out and hits, and its input changes the window's own state.
        pub fn tree() {
            let instance = wgpu::Instance::default();
            if let Err(error) = pollster::block_on(instance.request_adapter(&Default::default())) {
                println!("winit_platform: no GPU adapter ({error}); the tree was not checked");
                return;
            }
            let (old, new) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
            let application = Application::new().window(
                Window::new()
                    .size(Size::new(320.0, 200.0))
                    .child(button(&old)),
            );
            let mut platform = super::hidden();
            let second = Rc::clone(&new);
            let mut stage = 0;
            mikui_graphics::__debug_run_application(application, &mut platform, move |context| {
                let id = context.shared.window_ids().first().copied();
                let Some(window) = id.and_then(|id| context.windows.get_mut(id)) else {
                    return;
                };
                let drawn = matches!(context.event, PlatformEvent::Redraw(_));
                match stage {
                    0 if drawn => {
                        order_in();
                        let mut other = Mikui::new()
                            .child(Text::new("above"))
                            .child(button(&second));
                        std::mem::swap(&mut window.tree, other.tree_mut());
                        context.platform.request_redraw(window.id());
                        stage = 1;
                    }
                    1 if drawn => {
                        // Below the text, where only the new tree has a button.
                        click(20.0, 40.0);
                        stage = 2;
                    }
                    2 if second.get() == 1 => {
                        assert!(window.interaction.hovered_node.is_some());
                        close_once();
                        stage = 3;
                    }
                    _ => {}
                }
            })
            .expect("run");
            assert_eq!((old.get(), new.get()), (0, 1));
        }
    }
}
