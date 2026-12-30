//! The standalone loop's one timer and its wake without a redraw, on the real
//! run loop. harness=false keeps AppKit on the process main thread, and one
//! process has one run, so the checks are its stages.
#[cfg(target_os = "macos")]
mod appkit {
    use mikui_native::appkit::{AppKitApplication, AppKitEvent, AppKitWake, AppKitWindow};
    use std::cell::{Cell, RefCell};
    use std::ffi::c_void;
    use std::ptr;
    use std::rc::Rc;
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};

    type Cf = *const c_void;

    #[repr(C)]
    struct Context {
        version: isize,
        info: *mut c_void,
        retain: *const c_void,
        release: *const c_void,
        description: *const c_void,
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFRunLoopDefaultMode: Cf;
        static kCFRunLoopCommonModes: Cf;
        fn CFRunLoopGetMain() -> Cf;
        fn CFRunLoopRunInMode(mode: Cf, seconds: f64, return_after_source: u8) -> i32;
        fn CFAbsoluteTimeGetCurrent() -> f64;
        fn CFRunLoopTimerCreate(
            allocator: Cf,
            fire_date: f64,
            interval: f64,
            flags: usize,
            order: isize,
            callback: unsafe extern "C" fn(Cf, *mut c_void),
            context: *mut Context,
        ) -> Cf;
        fn CFRunLoopAddTimer(run_loop: Cf, timer: Cf, mode: Cf);
        fn CFRunLoopObserverCreate(
            allocator: Cf,
            activities: usize,
            repeats: u8,
            order: isize,
            callback: unsafe extern "C" fn(Cf, usize, *mut c_void),
            context: *mut Context,
        ) -> Cf;
        fn CFRunLoopAddObserver(run_loop: Cf, observer: Cf, mode: Cf);
        fn CFRunLoopObserverInvalidate(observer: Cf);
        fn CFRunLoopTimerInvalidate(timer: Cf);
        fn CFRunLoopGetNextTimerFireDate(run_loop: Cf, mode: Cf) -> f64;
        fn CFRelease(object: Cf);
    }
    #[link(name = "AppKit", kind = "framework")]
    extern "C" {
        static NSEventTrackingRunLoopMode: Cf;
    }

    fn context(info: *mut c_void) -> Context {
        Context {
            version: 0,
            info,
            retain: ptr::null(),
            release: ptr::null(),
            description: ptr::null(),
        }
    }

    const fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    const QUIET: Duration = ms(500);
    /// A newly shown window keeps the loop turning for some seconds: how long
    /// it must be left alone before a stage counts turns.
    const SETTLED: Duration = ms(1500);

    /// Every time the tracking loop came out of its sleep.
    unsafe extern "C" fn woke(_: Cf, _: usize, info: *mut c_void) {
        let woken = &*info.cast::<RefCell<Vec<Instant>>>();
        woken.borrow_mut().push(Instant::now());
    }

    /// Run the loop as a menu or a resize does, with the timer due after
    /// `delay`, and say whether the loop woke then. It also wakes at once,
    /// for what is already pending.
    fn track(window: &AppKitWindow, delay: Duration) -> bool {
        let woken = RefCell::new(Vec::<Instant>::new());
        let mut context = context(ptr::from_ref(&woken).cast_mut().cast());
        unsafe {
            // kCFRunLoopAfterWaiting, in the tracking mode only.
            let observer = CFRunLoopObserverCreate(ptr::null(), 1 << 6, 1, 0, woke, &mut context);
            CFRunLoopAddObserver(CFRunLoopGetMain(), observer, NSEventTrackingRunLoopMode);
            let started = Instant::now();
            window.wake_at(Some(started + delay));
            // Ends before its own timeout would count as a wake.
            CFRunLoopRunInMode(NSEventTrackingRunLoopMode, 1.0, 0);
            CFRunLoopObserverInvalidate(observer);
            CFRelease(observer);
            let due = delay - ms(10)..ms(900);
            let woken = woken.borrow();
            woken.iter().any(|at| due.contains(&(*at - started)))
        }
    }

    /// Runs outside the loop's own callback, where a nested loop would be
    /// delivered no turn.
    unsafe extern "C" fn check_tracking(_: Cf, info: *mut c_void) {
        let check = &*info.cast::<Tracking>();
        check.started.set(Some(Instant::now()));
        check.woke.set(Some(track(check.window, ms(300))));
    }

    struct Tracking<'a> {
        window: &'a AppKitWindow,
        started: Cell<Option<Instant>>,
        woke: Cell<Option<bool>>,
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Stage {
        Settle,
        Fires,
        Once,
        Replaced,
        Tracking,
        Woken,
        Done,
    }

    /// Wakes the loop late, so that a stage whose turn never comes fails
    /// instead of hanging. One time is pending.
    struct Rescue(mpsc::Sender<Duration>);

    impl Rescue {
        fn new(wake: AppKitWake) -> Self {
            let (sender, times) = mpsc::channel::<Duration>();
            thread::spawn(move || {
                let mut next = times.recv();
                while let Ok(after) = next {
                    next = match times.recv_timeout(after) {
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            wake.wake();
                            times.recv()
                        }
                        other => other.map_err(|_| mpsc::RecvError),
                    };
                }
            });
            Self(sender)
        }

        fn after(&self, after: Duration) {
            self.0.send(after).unwrap();
        }
    }

    pub fn run() {
        let application = AppKitApplication::launch().unwrap();
        let window = AppKitWindow::new("Wake", [120.0, 120.0], [320.0, 200.0]);
        let wake = application.wake_handle();
        // Outside the run there is no timer.
        window.wake_at(Some(Instant::now()));

        let tracking = Tracking {
            window: &window,
            started: Cell::new(None),
            woke: Cell::new(None),
        };
        let mut tracking_turns = Vec::new();
        // The earliest and latest date of the timer left armed when the run ends.
        let armed = Rc::new(Cell::new((0.0, 0.0)));
        let left = Rc::clone(&armed);
        let mut info = context(ptr::from_ref(&tracking).cast_mut().cast());
        // Due at once, but added only when its stage comes.
        let probe =
            unsafe { CFRunLoopTimerCreate(ptr::null(), 0.0, 0.0, 0, 0, check_tracking, &mut info) };
        let finished = Rc::new(Cell::new(false));
        let rescue = Rescue::new(wake.clone());
        rescue.after(Duration::from_secs(40));

        let mut stage = Stage::Settle;
        let mut since = Instant::now();
        let mut last = Instant::now();
        let done = Rc::clone(&finished);
        application.run(&window, |event| {
            if !matches!(event, AppKitEvent::BeforeWaiting) {
                return;
            }
            let now = Instant::now();
            let waited = now - since;
            let quiet = now - last;
            last = now;
            match stage {
                // Each turn moves the timer on, so it fires once all is quiet.
                Stage::Settle => {
                    if quiet >= SETTLED - ms(20) {
                        window.take_redraw_request();
                        window.wake_at(Some(now + ms(300)));
                        rescue.after(Duration::from_secs(3));
                        (stage, since) = (Stage::Fires, now);
                    } else {
                        assert!(waited < Duration::from_secs(30), "the loop never settled");
                        window.wake_at(Some(now + SETTLED));
                    }
                }
                Stage::Fires => {
                    if waited >= ms(290) {
                        assert!(waited < Duration::from_secs(2), "no turn: {waited:?}");
                        rescue.after(QUIET * 2);
                        (stage, since) = (Stage::Once, now);
                    }
                }
                // Nothing but the rescue wakes the loop again.
                Stage::Once => {
                    if waited >= QUIET * 2 - ms(20) {
                        window.wake_at(Some(now + ms(200)));
                        window.wake_at(Some(now + ms(800)));
                        rescue.after(Duration::from_secs(3));
                        (stage, since) = (Stage::Replaced, now);
                    } else {
                        assert!(waited < ms(100), "fired again: {waited:?}");
                    }
                }
                Stage::Replaced => {
                    assert!(
                        !(ms(150)..ms(600)).contains(&waited),
                        "the replaced time fired: {waited:?}"
                    );
                    if waited >= ms(790) {
                        assert!(waited < Duration::from_secs(2), "no turn: {waited:?}");
                        rescue.after(Duration::from_secs(5));
                        unsafe {
                            CFRunLoopAddTimer(CFRunLoopGetMain(), probe, kCFRunLoopCommonModes);
                        }
                        (stage, since) = (Stage::Tracking, now);
                    }
                }
                Stage::Tracking => {
                    tracking_turns.push(now);
                    if let Some(woke) = tracking.woke.get() {
                        assert!(woke, "the timer did not wake the tracking loop");
                        let started = tracking.started.get().expect("checked");
                        let due = ms(290)..ms(900);
                        assert!(
                            tracking_turns.iter().any(|&at| {
                                at.checked_duration_since(started)
                                    .is_some_and(|after| due.contains(&after))
                            }),
                            "no turn of the timer in the tracking mode"
                        );
                        window.wake_at(None);
                        window.take_redraw_request();
                        let from_thread = wake.clone();
                        thread::spawn(move || {
                            thread::sleep(QUIET);
                            assert!(from_thread.wake());
                        });
                        rescue.after(Duration::from_secs(3));
                        (stage, since) = (Stage::Woken, now);
                    }
                }
                Stage::Woken => {
                    if waited >= QUIET - ms(20) {
                        assert!(waited < Duration::from_secs(2), "no turn: {waited:?}");
                        assert!(!window.take_redraw_request(), "a wake asks no redraw");
                        // Left armed: the end of the run has to drop it.
                        let before = unsafe { CFAbsoluteTimeGetCurrent() };
                        window.wake_at(Some(Instant::now() + Duration::from_secs(1)));
                        let after = unsafe { CFAbsoluteTimeGetCurrent() };
                        left.set((before + 1.0, after + 1.0));
                        stage = Stage::Done;
                        done.set(true);
                        window.close();
                    }
                }
                Stage::Done => unreachable!("a turn after close"),
            }
        });
        assert!(finished.get(), "the run ended early");

        // Asked before the loop runs again, which would move a live timer on.
        let next = unsafe {
            CFRunLoopGetNextTimerFireDate(CFRunLoopGetMain(), NSEventTrackingRunLoopMode)
        };
        // AppKit has timers of its own, so only the date tells whose it is. A
        // millisecond covers the rounding of the dates.
        let (earliest, latest) = armed.get();
        assert!(
            !(earliest - 0.001..=latest + 0.001).contains(&next),
            "the run's timer outlived it"
        );
        assert!(!wake.wake(), "a wake after the run");
        window.wake_at(Some(Instant::now()));
        unsafe {
            // No turn follows, or the callback's `unreachable` would say so.
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 1.2, 0);
            CFRunLoopTimerInvalidate(probe);
            CFRelease(probe);
        }
        println!("macos_run_loop_wake: timer and wake checks passed");
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    appkit::run();
    #[cfg(not(target_os = "macos"))]
    println!("macos_run_loop_wake: unsupported platform; no AppKit checks ran");
}
