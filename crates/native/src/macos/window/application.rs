//! Standalone, single-window AppKit loop. Host-owned windows never install it.
use super::{
    assert_main_thread, class, from_objc_bool, objc_msgSend, sel, send0, send0_rect, send1,
    shared_application, to_objc_bool, window_events, AppKitWindow, AutoreleasePool, Id, ObjcBool,
    Sel,
};
use crate::appkit::{AppKitInputSession, AppKitInputSnapshot};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::ptr;
use std::sync::{Arc, Mutex};
use std::time::Instant;

type Cf = *const c_void;

#[repr(C)]
struct ObserverContext {
    version: isize,
    info: Id,
    retain: Option<unsafe extern "C" fn(Cf) -> Cf>,
    release: Option<unsafe extern "C" fn(Cf)>,
    description: Option<unsafe extern "C" fn(Cf) -> Cf>,
}

// Version-zero source context from the run-loop probe. The source has no
// borrowed context. It keeps a wake pending even if signalled during a turn.
#[repr(C)]
struct SourceContext {
    version: isize,
    info: Id,
    retain: Option<unsafe extern "C" fn(Cf) -> Cf>,
    release: Option<unsafe extern "C" fn(Cf)>,
    description: Option<unsafe extern "C" fn(Cf) -> Cf>,
    equal: Option<unsafe extern "C" fn(Cf, Cf) -> u8>,
    hash: Option<unsafe extern "C" fn(Cf) -> usize>,
    schedule: Option<unsafe extern "C" fn(Id, Cf, Cf)>,
    cancel: Option<unsafe extern "C" fn(Id, Cf, Cf)>,
    perform: unsafe extern "C" fn(Id),
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopCommonModes: Cf;
    fn CFRunLoopGetMain() -> Cf;
    fn CFRunLoopSourceCreate(allocator: Cf, order: isize, context: *mut SourceContext) -> Cf;
    fn CFRunLoopAddSource(run_loop: Cf, source: Cf, mode: Cf);
    fn CFRunLoopSourceSignal(source: Cf);
    fn CFRunLoopSourceInvalidate(source: Cf);
    fn CFRunLoopWakeUp(run_loop: Cf);
    fn CFRunLoopIsWaiting(run_loop: Cf) -> u8;
    fn CFRunLoopObserverCreate(
        allocator: Cf,
        activities: usize,
        repeats: u8,
        order: isize,
        callback: unsafe extern "C" fn(Cf, usize, Id),
        context: *mut ObserverContext,
    ) -> Cf;
    fn CFRunLoopAddObserver(run_loop: Cf, observer: Cf, mode: Cf);
    fn CFRunLoopObserverInvalidate(observer: Cf);
    fn CFAbsoluteTimeGetCurrent() -> f64;
    fn CFRunLoopTimerCreate(
        allocator: Cf,
        fire_date: f64,
        interval: f64,
        flags: usize,
        order: isize,
        callback: unsafe extern "C" fn(Cf, Id),
        context: *mut c_void,
    ) -> Cf;
    fn CFRunLoopAddTimer(run_loop: Cf, timer: Cf, mode: Cf);
    fn CFRunLoopTimerSetNextFireDate(timer: Cf, fire_date: f64);
    fn CFRunLoopTimerInvalidate(timer: Cf);
    fn CFRelease(object: Cf);
}

/// Seconds no timer lives to see. A timer that does not repeat is gone once it
/// fires, so the run's timer repeats this far apart and is moved instead.
const NEVER: f64 = 1.0e10;

/// Borrow of one NSEvent, valid only before AppKit dispatch.
pub struct AppKitEventRef<'event>(&'event Id);

impl AppKitEventRef<'_> {
    /// Capture the input identity and geometry while the native event is alive.
    pub fn snapshot(&self, session: &AppKitInputSession<'_>) -> Option<AppKitInputSnapshot> {
        // SAFETY: constructed only inside NSWindow.sendEvent: on main.
        unsafe { session.snapshot(*self.0) }
    }

    /// Keep the event beyond its dispatch.
    pub fn retain(&self) -> AppKitRetainedEvent {
        // SAFETY: the event is alive during dispatch; `drop` balances this.
        unsafe { AppKitRetainedEvent(send0(*self.0, sel("retain"))) }
    }
}

/// One NSEvent with its own reference. It stays on the main thread.
///
/// ```compile_fail
/// fn send<T: Send>() {}
/// send::<mikui_native::appkit::AppKitRetainedEvent>();
/// ```
pub struct AppKitRetainedEvent(Id);

impl AppKitRetainedEvent {
    /// As [`AppKitEventRef::snapshot`].
    pub fn snapshot(&self, session: &AppKitInputSession<'_>) -> Option<AppKitInputSnapshot> {
        // SAFETY: retained, and the type cannot leave the main thread.
        unsafe { session.snapshot(self.0) }
    }
}

impl Drop for AppKitRetainedEvent {
    fn drop(&mut self) {
        // SAFETY: the reference `retain` took.
        unsafe { send0::<()>(self.0, sel("release")) }
    }
}

impl std::fmt::Debug for AppKitRetainedEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppKitRetainedEvent")
            .finish_non_exhaustive()
    }
}

/// Turns of the standalone window loop. AppKit always dispatches the original
/// event once, including events consumed by a UI router.
pub enum AppKitEvent<'event> {
    BeforeDispatch(AppKitEventRef<'event>),
    /// An event was dispatched, or a
    /// [command](super::AppKitCommandAttachment) arrived that no event of the
    /// window carries.
    AfterDispatch,
    /// Render pending work here, including during native resize tracking.
    BeforeWaiting,
    /// The window resigned key, even if it already regained focus.
    ResignedKey,
}

struct WakeSource {
    source: Cf,
    pending: bool,
}

// SAFETY: the source has no AppKit context. Workers can only signal it
// under the same lock used to invalidate and release it on process main.
unsafe impl Send for WakeSource {}

/// Coalescing wake for one standalone run. No AppKit object crosses threads.
#[derive(Clone)]
pub struct AppKitWake(Arc<Mutex<Option<WakeSource>>>);

impl AppKitWake {
    fn new() -> Self {
        // Delivery runs at the common before-wait observer, alongside native
        // invalidations. A source turn only has to unblock the run loop.
        unsafe extern "C" fn perform(_: Id) {}
        let mut context = SourceContext {
            version: 0,
            info: ptr::null_mut(),
            retain: None,
            release: None,
            description: None,
            equal: None,
            hash: None,
            schedule: None,
            cancel: None,
            perform,
        };
        unsafe {
            let source = CFRunLoopSourceCreate(ptr::null(), 0, &mut context);
            assert!(!source.is_null());
            CFRunLoopAddSource(CFRunLoopGetMain(), source, kCFRunLoopCommonModes);
            Self(Arc::new(Mutex::new(Some(WakeSource {
                source,
                pending: false,
            }))))
        }
    }

    fn take_request(&self) -> bool {
        self.0
            .lock()
            .unwrap()
            .as_mut()
            .is_some_and(|wake| std::mem::take(&mut wake.pending))
    }

    /// Diagnostic sample of the main run loop's blocked state.
    #[doc(hidden)]
    pub fn __debug_is_waiting(&self) -> bool {
        unsafe { CFRunLoopIsWaiting(CFRunLoopGetMain()) != 0 }
    }

    /// Wake the main loop without asking for a redraw. Returns false after
    /// teardown.
    pub fn wake(&self) -> bool {
        self.signal(false)
    }

    /// Wake the main loop for one redraw. Returns false after teardown.
    pub fn request_redraw(&self) -> bool {
        self.signal(true)
    }

    fn signal(&self, redraw: bool) -> bool {
        let mut guard = self.0.lock().unwrap();
        let Some(wake) = guard.as_mut() else {
            return false;
        };
        if !wake.pending {
            wake.pending = redraw;
            unsafe {
                CFRunLoopSourceSignal(wake.source);
                CFRunLoopWakeUp(CFRunLoopGetMain());
            }
        }
        true
    }
}

/// Process-main standalone application. Launch once, before making windows.
/// A host with an existing application loop should use AppKitWindow directly.
pub struct AppKitApplication {
    app: Id,
    wake: AppKitWake,
}

impl AppKitApplication {
    pub fn launch() -> Result<Self, &'static str> {
        assert_main_thread();
        let _pool = AutoreleasePool::new();
        thread_local! {
            static LAUNCHED: Cell<bool> = const { Cell::new(false) };
        }
        let app = shared_application();
        if LAUNCHED.get() {
            return Err("standalone AppKit application already launched");
        }
        unsafe {
            if from_objc_bool(send0(app, sel("isRunning"))) {
                return Err("AppKit application already running");
            }
            // LaunchServices may already have launched a regular application.
            // AppKit can reject a redundant change to the current policy.
            const REGULAR: isize = 0;
            if send0::<isize>(app, sel("activationPolicy")) != REGULAR
                && !from_objc_bool(send1(app, sel("setActivationPolicy:"), REGULAR))
            {
                return Err("AppKit rejected regular activation policy");
            }
            LAUNCHED.set(true);
            send0::<()>(app, sel("finishLaunching"));
        }
        Ok(Self {
            app,
            wake: AppKitWake::new(),
        })
    }

    pub fn wake_handle(&self) -> AppKitWake {
        self.wake.clone()
    }

    /// Show the window and run until close. Nested AppKit tracking loops can
    /// draw between dispatches. A callback cannot recursively enter itself.
    pub fn run(self, window: &AppKitWindow, mut callback: impl FnMut(AppKitEvent<'_>)) {
        let _pool = AutoreleasePool::new();
        assert!(!window.is_closed());
        let driver = Driver {
            window,
            callback: RefCell::new(&mut callback),
            wake: &self.wake,
            timer: Cell::new(ptr::null()),
            stopped: Cell::new(false),
            panic: Cell::new(None),
        };
        {
            let _registration = Registration::new(&driver);
            window.show();
            unsafe {
                send1::<_, ()>(
                    window.as_raw().as_ptr(),
                    sel("setAcceptsMouseMovedEvents:"),
                    to_objc_bool(true),
                );
                send1::<_, ()>(
                    self.app,
                    sel("activateIgnoringOtherApps:"),
                    to_objc_bool(true),
                );
                send0::<()>(self.app, sel("run"));
            }
        }
        if let Some(payload) = driver.panic.take() {
            resume_unwind(payload);
        }
    }
}

impl Drop for AppKitApplication {
    fn drop(&mut self) {
        if let Some(wake) = self.wake.0.lock().unwrap().take() {
            unsafe {
                CFRunLoopSourceInvalidate(wake.source);
                CFRelease(wake.source);
            }
        }
    }
}

impl AppKitWindow {
    /// Schedule another before-wait turn in the standalone loop without
    /// turning a renderer retry into a fresh redraw request.
    pub fn wake_for_retry(&self) {
        if let Some(driver) = self.events.driver.get() {
            // SAFETY: Registration installs the driver on main and clears
            // it synchronously before the enclosing run call returns.
            let driver = unsafe { &*driver.0.cast::<Driver<'_>>() };
            driver.wake.signal(false);
        }
    }

    /// Request one redraw turn after `delay` from the standalone loop, so a
    /// retained animation or expiry can advance while no event arrives. Call
    /// on the main thread inside the run; a no-op outside it. Each call is
    /// independent: a host arms the earliest deadline it still needs.
    pub fn wake_after(&self, delay: std::time::Duration) {
        if let Some(driver) = self.events.driver.get() {
            // SAFETY: as in `wake_for_retry`.
            let driver = unsafe { &*driver.0.cast::<Driver<'_>>() };
            let wake = driver.wake.clone();
            std::thread::spawn(move || {
                std::thread::sleep(delay);
                wake.request_redraw();
            });
        }
    }

    /// Have the standalone loop take a turn at `at`, with no redraw request,
    /// also while a menu is open or the window is resized. One time is
    /// pending: this replaces it, and `None` clears it. Call on the main
    /// thread inside the run; a no-op outside it.
    pub fn wake_at(&self, at: Option<Instant>) {
        if let Some(driver) = self.events.driver.get() {
            // SAFETY: as in `wake_for_retry`.
            let driver = unsafe { &*driver.0.cast::<Driver<'_>>() };
            let delay = at.map_or(NEVER, |at| {
                at.saturating_duration_since(Instant::now())
                    .as_secs_f64()
                    .min(NEVER)
            });
            unsafe {
                CFRunLoopTimerSetNextFireDate(
                    driver.timer.get(),
                    CFAbsoluteTimeGetCurrent() + delay,
                );
            }
        }
    }

    /// Whether this window is accepting keyboard input.
    pub fn is_key(&self) -> bool {
        !self.is_closed()
            && (self.events.assume_shown.get()
                || unsafe { from_objc_bool(send0(self.as_raw().as_ptr(), sel("isKeyWindow"))) })
    }
}

struct Driver<'a> {
    window: &'a AppKitWindow,
    callback: RefCell<&'a mut dyn FnMut(AppKitEvent<'_>)>,
    wake: &'a AppKitWake,
    /// The run's one timer, while it is registered.
    timer: Cell<Cf>,
    stopped: Cell<bool>,
    panic: Cell<Option<Box<dyn std::any::Any + Send>>>,
}

#[derive(Clone, Copy)]
pub(super) struct DriverRef(Id);

impl DriverRef {
    // SAFETY: registration is scoped to the outer run invocation. Both
    // callbacks are synchronous on main, and removal precedes stack teardown.
    unsafe fn deliver(self, event: AppKitEvent<'_>) {
        let driver = &*self.0.cast::<Driver<'_>>();
        if driver.stopped.get() {
            return;
        }
        let Ok(mut callback) = driver.callback.try_borrow_mut() else {
            return;
        };
        let window = driver.window;
        let _pool = AutoreleasePool::new();
        let result = catch_unwind(AssertUnwindSafe(|| {
            if window.events.resigned.replace(false) {
                callback(AppKitEvent::ResignedKey);
            }
            if matches!(event, AppKitEvent::BeforeWaiting) && driver.wake.take_request() {
                window.events.redraw.set(true);
            }
            if !window.is_closed() {
                callback(event);
            }
        }));
        let failed = result.is_err();
        driver.panic.set(result.err());
        if window.is_closed() || failed {
            driver.stopped.set(true);
            stop_application();
        }
    }
}

pub(super) unsafe fn dispatch(window: Id, event: Option<&Id>) {
    if let Some(driver) = window_events(window).and_then(|events| events.driver.get()) {
        driver.deliver(match event {
            Some(event) => AppKitEvent::BeforeDispatch(AppKitEventRef(event)),
            None => AppKitEvent::AfterDispatch,
        });
    }
}

unsafe extern "C" fn before_waiting(_: Cf, _: usize, info: Id) {
    DriverRef(info).deliver(AppKitEvent::BeforeWaiting);
}

// The wake itself is the effect: the observer runs before the loop sleeps again.
unsafe extern "C" fn timer_fired(_: Cf, _: Id) {}

struct Registration<'a> {
    window: &'a AppKitWindow,
    observer: Cf,
    timer: Cf,
}

impl<'a> Registration<'a> {
    fn new(driver: &'a Driver<'_>) -> Self {
        let window = driver.window;
        assert!(window.events.driver.get().is_none());
        // The run call keeps the driver in place. Invalidation removes
        // the observer from every mode synchronously on the same thread.
        let info = ptr::from_ref(driver).cast_mut().cast();
        let mut context = ObserverContext {
            version: 0,
            info,
            retain: None,
            release: None,
            description: None,
        };
        unsafe {
            // kCFRunLoopBeforeWaiting, including NSEventTrackingRunLoopMode.
            let observer =
                CFRunLoopObserverCreate(ptr::null(), 1 << 5, 1, 0, before_waiting, &mut context);
            assert!(!observer.is_null());
            CFRunLoopAddObserver(CFRunLoopGetMain(), observer, kCFRunLoopCommonModes);
            let timer = CFRunLoopTimerCreate(
                ptr::null(),
                CFAbsoluteTimeGetCurrent() + NEVER,
                NEVER,
                0,
                0,
                timer_fired,
                ptr::null_mut(),
            );
            assert!(!timer.is_null());
            CFRunLoopAddTimer(CFRunLoopGetMain(), timer, kCFRunLoopCommonModes);
            driver.timer.set(timer);
            window.events.driver.set(Some(DriverRef(info)));
            Self {
                window,
                observer,
                timer,
            }
        }
    }
}

impl Drop for Registration<'_> {
    fn drop(&mut self) {
        self.window.events.driver.set(None);
        unsafe {
            CFRunLoopObserverInvalidate(self.observer);
            CFRelease(self.observer);
            CFRunLoopTimerInvalidate(self.timer);
            CFRelease(self.timer);
        }
    }
}

#[repr(C)]
struct Point(f64, f64);

// As in run_loop_probe, stop: sets the flag and a posted application-defined
// event releases AppKit's blocking next-event fetch.
unsafe fn stop_application() {
    let app = shared_application();
    send1::<_, ()>(app, sel("stop:"), ptr::null_mut::<c_void>());
    let make: unsafe extern "C" fn(
        Id,
        Sel,
        usize,
        Point,
        usize,
        f64,
        isize,
        Id,
        i16,
        isize,
        isize,
    ) -> Id = std::mem::transmute(objc_msgSend as *const ());
    let event = make(
        class("NSEvent"),
        sel("otherEventWithType:location:modifierFlags:timestamp:windowNumber:context:subtype:data1:data2:"),
        15, Point(0.0, 0.0), 0, 0.0, 0, ptr::null_mut(), 676, 0, 0,
    );
    post_event(app, event);
}

unsafe fn post_event(app: Id, event: Id) {
    let post: unsafe extern "C" fn(Id, Sel, Id, ObjcBool) =
        std::mem::transmute(objc_msgSend as *const ());
    post(app, sel("postEvent:atStart:"), event, to_objc_bool(false));
}

// Process-local fixture events only. Send through the ordinary NSApplication
// queue so snapshots, super dispatch and text interpretation run unchanged.
impl AppKitWindow {
    #[doc(hidden)]
    pub fn __debug_post_click(&self, x: f64, y: f64) {
        self.__debug_post_mouse(1, x, y);
        self.__debug_post_mouse(2, x, y);
    }

    #[doc(hidden)]
    pub fn __debug_post_mouse(&self, kind: usize, x: f64, y: f64) {
        assert!(matches!(kind, 1..=6));
        let _pool = AutoreleasePool::new();
        let bottom = self.content_view().metrics().logical_size[1] - y;
        unsafe {
            let number: isize = send0(self.as_raw().as_ptr(), sel("windowNumber"));
            assert!(number > 0);
            let mouse: unsafe extern "C" fn(
                Id,
                Sel,
                usize,
                Point,
                usize,
                f64,
                isize,
                Id,
                isize,
                isize,
                f32,
            ) -> Id = std::mem::transmute(objc_msgSend as *const ());
            let event = mouse(class("NSEvent"),
                sel("mouseEventWithType:location:modifierFlags:timestamp:windowNumber:context:eventNumber:clickCount:pressure:"),
                kind, Point(x, bottom), 0, 0.0, number, ptr::null_mut(), 1, 1, 0.5);
            assert!(!event.is_null());
            post_event(shared_application(), event);
        }
    }

    /// Turn the wheel by `lines` over the content point `x`, `y`, towards the
    /// end of the content when positive.
    #[doc(hidden)]
    pub fn __debug_post_wheel(&self, x: f64, y: f64, lines: i32) {
        #[link(name = "CoreGraphics", kind = "framework")]
        extern "C" {
            fn CGEventCreateScrollWheelEvent2(
                source: Id,
                units: u32,
                count: u32,
                wheel1: i32,
                wheel2: i32,
                wheel3: i32,
            ) -> Id;
            fn CGEventSetIntegerValueField(event: Id, field: u32, value: i64);
        }
        extern "C" {
            fn dlsym(handle: *mut c_void, name: *const std::ffi::c_char) -> *mut c_void;
        }
        /// kCGScrollEventUnitLine.
        const LINES: u32 = 1;
        /// The window number an NSEvent takes from a CGEvent.
        const WINDOW: u32 = 51;

        let _pool = AutoreleasePool::new();
        let content = self.content_view().metrics().logical_size[1];
        unsafe {
            let window = self.as_raw().as_ptr();
            let number: isize = send0(window, sel("windowNumber"));
            assert!(number > 0);
            // AppKit has no constructor for a scroll event, and a CGEvent gets
            // no place inside a window from public calls. Looked up by name, so
            // that nothing but a test depends on it.
            let found = dlsym(
                -2_isize as *mut c_void,
                c"CGEventSetWindowLocation".as_ptr(),
            );
            assert!(!found.is_null(), "no CGEventSetWindowLocation");
            let locate: unsafe extern "C" fn(Id, Point) = std::mem::transmute(found);
            let wheel = CGEventCreateScrollWheelEvent2(ptr::null_mut(), LINES, 1, -lines, 0, 0);
            assert!(!wheel.is_null());
            CGEventSetIntegerValueField(wheel, WINDOW, number as i64);
            // From the top left corner of the window's frame.
            let above = send0_rect(window, sel("frame")).height - content;
            locate(wheel, Point(x, above + y));
            let event: Id = send1(class("NSEvent"), sel("eventWithCGEvent:"), wheel);
            CFRelease(wheel.cast());
            assert!(!event.is_null());
            post_event(shared_application(), event);
        }
    }

    #[doc(hidden)]
    pub fn __debug_post_key(&self, code: u16, text: &str) {
        self.__debug_post_held_key(code, text, 0);
    }

    #[doc(hidden)]
    pub fn __debug_post_held_key(&self, code: u16, text: &str, repeats: usize) {
        let _pool = AutoreleasePool::new();
        unsafe {
            let number: isize = send0(self.as_raw().as_ptr(), sel("windowNumber"));
            assert!(number > 0);
            let text = super::ns_string(text);
            let key: unsafe extern "C" fn(
                Id,
                Sel,
                usize,
                Point,
                usize,
                f64,
                isize,
                Id,
                Id,
                Id,
                ObjcBool,
                u16,
            ) -> Id = std::mem::transmute(objc_msgSend as *const ());
            for index in 0..=repeats + 1 {
                let kind = if index > repeats { 11 } else { 10 };
                let repeat = kind == 10 && index != 0;
                let event = key(class("NSEvent"),
                    sel("keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:charactersIgnoringModifiers:isARepeat:keyCode:"),
                    kind, Point(0.0, 0.0), 0, 0.0, number, ptr::null_mut(), text, text, to_objc_bool(repeat), code);
                assert!(!event.is_null());
                post_event(shared_application(), event);
            }
        }
    }
}
