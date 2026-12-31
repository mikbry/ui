//! A core application on the AppKit platform, with a real window. A process
//! launches the AppKit loop once, on its main thread, so each case runs in a
//! child process of this binary.
//!
//! A redraw needs a window that can be seen. While the screen is locked there
//! is none: that case is skipped, the test says so, and
//! `MIKUI_REQUIRE_DISPLAY=1` makes that a failure.

#[cfg(target_os = "macos")]
fn main() {
    cases::main();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("appkit_platform: unsupported platform; nothing was checked");
}

#[cfg(target_os = "macos")]
mod cases {
    use std::cell::{Cell, RefCell};
    use std::ffi::{c_char, c_void};
    use std::ops::ControlFlow;
    use std::process::Command;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    use mikui_core::geometry::Size;
    use mikui_core::platform::{
        ApplicationState, Platform, PlatformError, PlatformEvent, TimerToken, WindowId,
        WindowOptions,
    };
    use mikui_graphics::appkit_platform::AppKitPlatform;

    /// Names the case a child process runs.
    const CASE: &str = "MIKUI_APPKIT_CASE";
    /// How long a case may take before it fails.
    const DEADLINE: Duration = Duration::from_secs(90);
    /// The exit code of a case that could not run.
    const SKIPPED: i32 = 3;
    /// A newly shown window keeps the loop turning for some seconds: how long
    /// without a turn says it has gone to sleep.
    const ASLEEP: Duration = Duration::from_millis(1500);
    /// How soon a wake has to reach a loop that sleeps.
    const PROMPT: Duration = Duration::from_secs(2);

    const CASES: &[(&str, fn())] = &[
        ("the_loop_starts_with_one_hidden_window", start),
        ("the_window_and_its_menu_take_the_title_and_size", named),
        ("a_window_without_title_or_size_has_the_defaults", unnamed),
        ("a_wake_from_another_thread_reaches_a_sleeping_loop", wake),
        ("a_wake_that_asks_for_a_wake_starves_nothing", flood),
        ("a_timer_fires_once", timer),
        ("a_timer_set_again_is_replaced", replaced),
        ("a_close_by_the_user_is_asked_for_once", user_close),
        ("nothing_follows_a_close_by_the_handler", handler_close),
        ("a_late_wake_is_refused", late_wake),
        ("an_idle_loop_takes_no_turn", idle),
        ("a_redraw_asked_for_in_waiting_is_delivered", redraw),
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
        let failed: Vec<_> = CASES
            .iter()
            .filter(|(name, _)| !passes(name))
            .map(|(name, _)| *name)
            .collect();
        assert!(failed.is_empty(), "appkit_platform failed: {failed:?}");
    }

    fn passes(name: &str) -> bool {
        let mut child = Command::new(std::env::current_exe().expect("this binary"))
            .env(CASE, name)
            .spawn()
            .expect("a child process");
        let deadline = Instant::now() + DEADLINE;
        loop {
            if let Some(status) = child.try_wait().expect("the child's status") {
                if status.code() == Some(SKIPPED) {
                    println!("test {name} ... skipped, the window cannot be seen");
                    return std::env::var("MIKUI_REQUIRE_DISPLAY").as_deref() != Ok("1");
                }
                if status.success() {
                    println!("test {name} ... ok");
                } else {
                    println!("test {name} ... FAILED: {status}");
                }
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

    type Id = *mut c_void;

    #[link(name = "objc")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> Id;
        fn sel_registerName(name: *const c_char) -> *const c_void;
        fn objc_msgSend();
    }

    unsafe fn send<R>(object: Id, name: &std::ffi::CStr) -> R {
        let send: unsafe extern "C" fn(Id, *const c_void) -> R =
            std::mem::transmute(objc_msgSend as *const ());
        send(object, sel_registerName(name.as_ptr()))
    }

    /// The application's titled windows.
    fn windows() -> Vec<Id> {
        unsafe {
            let app: Id = send(
                objc_getClass(c"NSApplication".as_ptr()),
                c"sharedApplication",
            );
            let all: Id = send(app, c"windows");
            let at: unsafe extern "C" fn(Id, *const c_void, usize) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            (0..send::<usize>(all, c"count"))
                .map(|index| at(all, sel_registerName(c"objectAtIndex:".as_ptr()), index))
                .filter(|&window| send::<usize>(window, c"styleMask") & 1 != 0)
                .collect()
        }
    }

    /// Press the window's close button, as its user does.
    fn close_as_the_user(window: Id) {
        unsafe {
            let press: unsafe extern "C" fn(Id, *const c_void, Id) =
                std::mem::transmute(objc_msgSend as *const ());
            press(
                window,
                sel_registerName(c"performClose:".as_ptr()),
                std::ptr::null_mut(),
            );
        }
    }

    /// What an `NSString` says.
    fn string(text: Id) -> String {
        unsafe {
            let bytes: *const c_char = send(text, c"UTF8String");
            std::ffi::CStr::from_ptr(bytes)
                .to_string_lossy()
                .into_owned()
        }
    }

    /// The window's title, the content view's frame and the first menu's title.
    fn shown_as(window: Id) -> [String; 3] {
        unsafe {
            let value: unsafe extern "C" fn(Id, *const c_void, Id) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            let item: unsafe extern "C" fn(Id, *const c_void, isize) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            let text: unsafe extern "C" fn(Id, *const c_void, *const c_char) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            let key = text(
                objc_getClass(c"NSString".as_ptr()),
                sel_registerName(c"stringWithUTF8String:".as_ptr()),
                c"frame".as_ptr(),
            );
            let content: Id = send(window, c"contentView");
            // A rectangle as an object, whose description says its numbers.
            let frame = value(content, sel_registerName(c"valueForKey:".as_ptr()), key);
            let app: Id = send(
                objc_getClass(c"NSApplication".as_ptr()),
                c"sharedApplication",
            );
            let bar: Id = send(app, c"mainMenu");
            let first = item(bar, sel_registerName(c"itemAtIndex:".as_ptr()), 0);
            let menu: Id = send(first, c"submenu");
            [
                string(send(window, c"title")),
                string(send(frame, c"description")),
                string(send(menu, c"title")),
            ]
        }
    }

    /// A window made with `options` is shown with `title` and `size`, and its
    /// menu has the same name.
    fn is_shown_as(options: WindowOptions, title: &'static str, size: &'static str) {
        let seen = Rc::new(Cell::new(false));
        let told = Rc::clone(&seen);
        AppKitPlatform::new()
            .run(ApplicationState::new(move |platform, event| {
                if event != PlatformEvent::Started {
                    return ControlFlow::Continue(());
                }
                let id = platform.create_window(&options).expect("a window");
                let [made] = windows()[..] else {
                    panic!("one window");
                };
                let [name, frame, menu] = shown_as(made);
                assert_eq!(name, title);
                assert!(frame.contains(size), "{frame}");
                assert_eq!(menu, title);
                told.set(true);
                platform.close_window(id);
                ControlFlow::Break(())
            }))
            .expect("run");
        assert!(seen.get());
    }

    fn named() {
        let mut options = WindowOptions::new();
        options.title = "Hello".into();
        options.size = Some(Size::new(320.0, 200.0));
        is_shown_as(options, "Hello", "{320, 200}");
    }

    fn unnamed() {
        is_shown_as(WindowOptions::new(), "mikui", "{1280, 720}");
    }

    fn can_be_seen(window: Id) -> bool {
        const VISIBLE: usize = 1 << 1; // NSWindowOcclusionStateVisible
        unsafe { send::<usize>(window, c"occlusionState") & VISIBLE != 0 }
    }

    /// Run the loop: `Started` makes the window, and `on` gets every event.
    fn run(
        platform: &mut AppKitPlatform,
        mut on: impl FnMut(&mut dyn Platform, WindowId, PlatformEvent) -> ControlFlow<()> + 'static,
    ) {
        let mut window = None;
        platform
            .run(ApplicationState::new(move |platform, event| {
                if event == PlatformEvent::Started {
                    window = Some(
                        platform
                            .create_window(&WindowOptions::new())
                            .expect("a window"),
                    );
                }
                on(platform, window.expect("Started comes first"), event)
            }))
            .expect("run");
    }

    /// Tells a thread when the loop has gone to sleep.
    #[derive(Clone)]
    struct Sleep(Arc<Mutex<Instant>>);

    impl Sleep {
        fn new() -> Self {
            Self(Arc::new(Mutex::new(Instant::now())))
        }

        fn event(&self) {
            *self.0.lock().expect("not poisoned") = Instant::now();
        }

        fn wait(&self) {
            while self.0.lock().expect("not poisoned").elapsed() < ASLEEP {
                thread::sleep(Duration::from_millis(50));
            }
        }
    }

    fn start() {
        let mut platform = AppKitPlatform::new();
        assert!(
            platform.create_window(&WindowOptions::new()).is_err(),
            "no window without a running loop"
        );
        assert!(windows().is_empty(), "nothing of AppKit before the run");
        let waited = Rc::new(Cell::new(false));
        let seen = Rc::clone(&waited);
        run(&mut platform, move |platform, window, event| match event {
            PlatformEvent::Started => {
                let [made] = windows()[..] else {
                    panic!("one window");
                };
                assert!(!unsafe { send::<bool>(made, c"isVisible") }, "hidden");
                assert!(platform.create_window(&WindowOptions::new()).is_err());
                assert!(platform
                    .run(ApplicationState::new(|_, _| unreachable!()))
                    .is_err());
                ControlFlow::Continue(())
            }
            PlatformEvent::Waiting => {
                let made = windows()[0];
                assert!(unsafe { send::<bool>(made, c"isVisible") }, "shown");
                seen.set(true);
                platform.close_window(window);
                ControlFlow::Break(())
            }
            _ => ControlFlow::Continue(()),
        });
        assert!(waited.get());
        assert!(
            platform
                .run(ApplicationState::new(|_, _| unreachable!()))
                .is_err(),
            "the loop runs once"
        );
    }

    fn wake() {
        let mut platform = AppKitPlatform::new();
        let sleep = Sleep::new();
        let woken_at = Arc::new(Mutex::new(None::<Instant>));
        let woken = Rc::new(Cell::new(false));
        let (seen, loop_sleep, at) = (Rc::clone(&woken), sleep.clone(), Arc::clone(&woken_at));
        run(&mut platform, move |platform, _, event| {
            loop_sleep.event();
            match event {
                PlatformEvent::Started => {
                    let handle = platform.wake_handle();
                    let (sleep, at) = (loop_sleep.clone(), Arc::clone(&at));
                    thread::spawn(move || {
                        sleep.wait();
                        *at.lock().expect("not poisoned") = Some(Instant::now());
                        handle.wake().expect("the loop is open");
                    });
                }
                PlatformEvent::Wake => {
                    let at = at.lock().expect("not poisoned").expect("nothing woke it");
                    assert!(at.elapsed() < PROMPT, "the wake took {:?}", at.elapsed());
                    seen.set(true);
                    return ControlFlow::Break(());
                }
                _ => {}
            }
            ControlFlow::Continue(())
        });
        assert!(woken.get());
    }

    /// Every wake asks for the next: a timer and a posted event still come.
    fn flood() {
        const END: TimerToken = TimerToken::new(1);
        let mut platform = AppKitPlatform::new();
        let wakes = Rc::new(Cell::new(0_usize));
        let ended = Rc::new(Cell::new(false));
        let (counted, done) = (Rc::clone(&wakes), Rc::clone(&ended));
        let mut timed = false;
        run(&mut platform, move |platform, _, event| {
            match event {
                PlatformEvent::Started => {
                    platform.wake_handle().wake().expect("the loop is open");
                }
                PlatformEvent::Wake => {
                    counted.set(counted.get() + 1);
                    assert!(counted.get() < 1_000_000, "the timer is starved");
                    // Not in `Started`: a slow start would make the timer due
                    // in the turn of the first wake, before the second.
                    if counted.get() == 2 {
                        platform.set_timer(Duration::from_millis(100), END);
                    }
                    platform.wake_handle().wake().expect("the loop is open");
                }
                PlatformEvent::Timer(END) => {
                    timed = true;
                    // The user's close reaches the loop as an event.
                    close_as_the_user(windows()[0]);
                }
                PlatformEvent::CloseRequested(_) => {
                    done.set(timed);
                    return ControlFlow::Break(());
                }
                _ => {}
            }
            ControlFlow::Continue(())
        });
        assert!(wakes.get() > 1, "a wake that asks for another gets it");
        assert!(ended.get());
    }

    fn timer() {
        const ONCE: TimerToken = TimerToken::new(1);
        const END: TimerToken = TimerToken::new(2);
        let mut platform = AppKitPlatform::new();
        let fired = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&fired);
        let mut set = Instant::now();
        run(&mut platform, move |platform, _, event| {
            match event {
                PlatformEvent::Started => {
                    set = Instant::now();
                    platform.set_timer(Duration::from_millis(200), ONCE);
                    platform.set_timer(Duration::from_secs(1), END);
                }
                PlatformEvent::Timer(token) => {
                    seen.borrow_mut().push(token);
                    let waited = set.elapsed();
                    if token == ONCE {
                        assert!(waited >= Duration::from_millis(200), "early: {waited:?}");
                        assert!(waited < PROMPT, "late: {waited:?}");
                    } else {
                        return ControlFlow::Break(());
                    }
                }
                _ => {}
            }
            ControlFlow::Continue(())
        });
        assert_eq!(*fired.borrow(), [ONCE, END]);
    }

    fn replaced() {
        const MOVED: TimerToken = TimerToken::new(1);
        let mut platform = AppKitPlatform::new();
        let fired = Rc::new(Cell::new(0));
        let seen = Rc::clone(&fired);
        let mut set = Instant::now();
        run(&mut platform, move |platform, _, event| {
            match event {
                PlatformEvent::Started => {
                    set = Instant::now();
                    platform.set_timer(Duration::from_millis(100), MOVED);
                    platform.set_timer(Duration::from_millis(600), MOVED);
                }
                PlatformEvent::Timer(MOVED) => {
                    let waited = set.elapsed();
                    assert!(waited >= Duration::from_millis(600), "early: {waited:?}");
                    assert!(waited < PROMPT, "late: {waited:?}");
                    seen.set(seen.get() + 1);
                    return ControlFlow::Break(());
                }
                _ => {}
            }
            ControlFlow::Continue(())
        });
        assert_eq!(fired.get(), 1);
    }

    fn user_close() {
        const CLOSE: TimerToken = TimerToken::new(1);
        let mut platform = AppKitPlatform::new();
        let events = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&events);
        run(&mut platform, move |platform, window, event| {
            seen.borrow_mut().push(event.clone());
            match event {
                PlatformEvent::Started => platform.set_timer(Duration::from_millis(200), CLOSE),
                PlatformEvent::Timer(CLOSE) => close_as_the_user(windows()[0]),
                // As the core does.
                PlatformEvent::CloseRequested(_) => {
                    platform.close_window(window);
                    return ControlFlow::Break(());
                }
                _ => {}
            }
            ControlFlow::Continue(())
        });
        let events = events.borrow();
        let asked = |event: &&PlatformEvent| matches!(event, PlatformEvent::CloseRequested(_));
        assert_eq!(events.iter().filter(asked).count(), 1);
        assert!(asked(&events.last().expect("events")), "and it is the last");
    }

    /// The handler closes the window and goes on, with a second timer due.
    fn handler_close() {
        const CLOSE: TimerToken = TimerToken::new(1);
        const DUE: TimerToken = TimerToken::new(2);
        let mut platform = AppKitPlatform::new();
        let events = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&events);
        run(&mut platform, move |platform, window, event| {
            seen.borrow_mut().push(event.clone());
            match event {
                PlatformEvent::Started => {
                    // Both are due in the turn that closes the window.
                    platform.set_timer(Duration::ZERO, CLOSE);
                    platform.set_timer(Duration::ZERO, DUE);
                }
                PlatformEvent::Timer(CLOSE) => platform.close_window(window),
                _ => {}
            }
            ControlFlow::Continue(())
        });
        assert_eq!(events.borrow().last(), Some(&PlatformEvent::Timer(CLOSE)));
    }

    fn late_wake() {
        let mut platform = AppKitPlatform::new();
        let handle = platform.wake_handle();
        handle
            .wake()
            .expect("a wake before the loop is kept for it");
        let delivered = Rc::new(Cell::new(0));
        let counted = Rc::clone(&delivered);
        run(&mut platform, move |_, _, event| {
            counted.set(counted.get() + 1);
            if event == PlatformEvent::Wake {
                return ControlFlow::Break(());
            }
            ControlFlow::Continue(())
        });
        let count = delivered.get();
        assert!(handle.wake().is_err(), "a wake after the loop ended");
        assert!(platform.wake_handle().wake().is_err());
        let again: Result<(), PlatformError> =
            platform.run(ApplicationState::new(|_, _| unreachable!()));
        assert!(again.is_err());
        assert_eq!(delivered.get(), count);
    }

    fn idle() {
        let mut platform = AppKitPlatform::new();
        let sleep = Sleep::new();
        let turns = Arc::new(Mutex::new(0_usize));
        let during = Arc::new(Mutex::new(None));
        let (loop_sleep, counted, result) =
            (sleep.clone(), Arc::clone(&turns), Arc::clone(&during));
        run(&mut platform, move |platform, _, event| {
            loop_sleep.event();
            match event {
                PlatformEvent::Started => {
                    let handle = platform.wake_handle();
                    let (sleep, turns, result) = (
                        loop_sleep.clone(),
                        Arc::clone(&counted),
                        Arc::clone(&result),
                    );
                    thread::spawn(move || {
                        sleep.wait();
                        let before = *turns.lock().expect("not poisoned");
                        thread::sleep(Duration::from_secs(1));
                        let after = *turns.lock().expect("not poisoned");
                        *result.lock().expect("not poisoned") = Some(after - before);
                        handle.wake().expect("the loop is open");
                    });
                }
                PlatformEvent::Waiting => *counted.lock().expect("not poisoned") += 1,
                PlatformEvent::Wake => return ControlFlow::Break(()),
                _ => {}
            }
            ControlFlow::Continue(())
        });
        assert_eq!(*during.lock().expect("not poisoned"), Some(0));
    }

    fn redraw() {
        const LOOK: TimerToken = TimerToken::new(1);
        let mut platform = AppKitPlatform::new();
        let drawn = Rc::new(Cell::new(false));
        let skipped = Rc::new(Cell::new(false));
        let (seen, hidden) = (Rc::clone(&drawn), Rc::clone(&skipped));
        let mut asked = false;
        run(&mut platform, move |platform, window, event| {
            match event {
                PlatformEvent::Started => platform.set_timer(Duration::from_secs(1), LOOK),
                PlatformEvent::Timer(LOOK) if !can_be_seen(windows()[0]) => {
                    hidden.set(true);
                    return ControlFlow::Break(());
                }
                PlatformEvent::Timer(LOOK) => asked = true,
                PlatformEvent::Waiting if asked => platform.request_redraw(window),
                PlatformEvent::Redraw(id) if asked => {
                    assert_eq!(id, window);
                    seen.set(true);
                    return ControlFlow::Break(());
                }
                _ => {}
            }
            ControlFlow::Continue(())
        });
        if skipped.get() {
            std::process::exit(SKIPPED);
        }
        assert!(drawn.get());
    }
}
