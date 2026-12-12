//! Private main-thread AppKit run/stop proof. SDK: CFRunLoop.h,
//! NSApplication.h and NSEvent.h. Nothing here is a host attachment API.

use std::ffi::{c_char, c_void, CStr};
use std::marker::PhantomData;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

type Id = *mut c_void;
type Cf = *const c_void;
type Sel = *const c_void;
#[cfg(target_arch = "aarch64")]
type Bool = bool;
#[cfg(target_arch = "x86_64")]
type Bool = i8;

#[cfg(target_arch = "aarch64")]
fn objc_bool(value: bool) -> Bool {
    value
}
#[cfg(target_arch = "x86_64")]
fn objc_bool(value: bool) -> Bool {
    i8::from(value)
}

#[repr(C)]
#[derive(Default)]
struct Point {
    x: f64,
    y: f64,
}

// CoreFoundation Boolean is UInt8 on BOTH architectures, unlike ObjC BOOL.
#[repr(C)]
struct SourceContext {
    version: isize,
    info: *mut c_void,
    retain: Option<unsafe extern "C" fn(Cf) -> Cf>,
    release: Option<unsafe extern "C" fn(Cf)>,
    description: Option<unsafe extern "C" fn(Cf) -> Cf>,
    equal: Option<unsafe extern "C" fn(Cf, Cf) -> u8>,
    hash: Option<unsafe extern "C" fn(Cf) -> usize>,
    schedule: Option<unsafe extern "C" fn(*mut c_void, Cf, Cf)>,
    cancel: Option<unsafe extern "C" fn(*mut c_void, Cf, Cf)>,
    perform: Option<unsafe extern "C" fn(*mut c_void)>,
}
#[repr(C)]
struct ObserverContext {
    version: isize,
    info: *mut c_void,
    retain: Option<unsafe extern "C" fn(Cf) -> Cf>,
    release: Option<unsafe extern "C" fn(Cf)>,
    description: Option<unsafe extern "C" fn(Cf) -> Cf>,
}

#[link(name = "AppKit", kind = "framework")]
extern "C" {}
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopDefaultMode: Cf;
    fn CFRetain(object: Cf) -> Cf;
    fn CFRelease(object: Cf);
    fn CFRunLoopGetMain() -> Cf;
    fn CFRunLoopSourceCreate(allocator: Cf, order: isize, context: *mut SourceContext) -> Cf;
    fn CFRunLoopSourceSignal(source: Cf);
    fn CFRunLoopSourceInvalidate(source: Cf);
    fn CFRunLoopAddSource(run_loop: Cf, source: Cf, mode: Cf);
    fn CFRunLoopRemoveSource(run_loop: Cf, source: Cf, mode: Cf);
    fn CFRunLoopObserverCreate(
        allocator: Cf,
        activities: usize,
        repeats: u8,
        order: isize,
        callback: unsafe extern "C" fn(Cf, usize, *mut c_void),
        context: *mut ObserverContext,
    ) -> Cf;
    fn CFRunLoopAddObserver(run_loop: Cf, observer: Cf, mode: Cf);
    fn CFRunLoopRemoveObserver(run_loop: Cf, observer: Cf, mode: Cf);
    fn CFRunLoopObserverInvalidate(observer: Cf);
    fn CFRunLoopWakeUp(run_loop: Cf);
    fn CFRunLoopIsWaiting(run_loop: Cf) -> u8;
    fn CFRunLoopRunInMode(mode: Cf, seconds: f64, return_after_source: u8) -> i32;
}
#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> Id;
    fn objc_autoreleasePoolPop(pool: Id);
}
extern "C" {
    fn pthread_main_np() -> i32;
}

unsafe fn send0<R>(object: Id, name: &CStr) -> R {
    let call: unsafe extern "C" fn(Id, Sel) -> R = std::mem::transmute(objc_msgSend as *const ());
    call(object, sel_registerName(name.as_ptr()))
}
unsafe fn send1<A>(object: Id, name: &CStr, arg: A) {
    let call: unsafe extern "C" fn(Id, Sel, A) = std::mem::transmute(objc_msgSend as *const ());
    call(object, sel_registerName(name.as_ptr()), arg);
}
unsafe fn application() -> Id {
    let class = objc_getClass(c"NSApplication".as_ptr());
    assert!(!class.is_null());
    let app: Id = send0(class, c"sharedApplication");
    assert!(!app.is_null());
    app
}

struct MainThread(PhantomData<Rc<()>>);
impl MainThread {
    fn acquire() -> Self {
        assert_ne!(unsafe { pthread_main_np() }, 0, "AppKit needs main thread");
        Self(PhantomData)
    }
}
struct Pool<'a>(Id, PhantomData<&'a MainThread>);
impl<'a> Pool<'a> {
    fn new(_: &'a MainThread) -> Self {
        Self(unsafe { objc_autoreleasePoolPush() }, PhantomData)
    }
}
impl Drop for Pool<'_> {
    fn drop(&mut self) {
        unsafe { objc_autoreleasePoolPop(self.0) }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

#[derive(Debug, Default)]
struct Observed {
    source_calls: usize,
    delivered: Vec<u64>,
    waits: usize,
    stops: usize,
    returned: bool,
    failed: bool,
}
#[derive(Default)]
struct Evidence {
    observed: Mutex<Observed>,
    changed: Condvar,
    retains: AtomicUsize,
    releases: AtomicUsize,
    callback_drops: AtomicUsize,
}
impl Evidence {
    fn wait_for(&self, predicate: impl Fn(&Observed) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut observed = lock(&self.observed);
        while !predicate(&observed) {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() || observed.failed {
                eprintln!("run_loop_probe watchdog: {observed:?}");
                // Diagnostic process only. Prevent a broken wake/stop from
                // hanging the workspace runner, including during join.
                std::process::exit(2);
            }
            observed = self
                .changed
                .wait_timeout(observed, remaining)
                .unwrap_or_else(|poison| poison.into_inner())
                .0;
        }
    }
}

#[derive(Default)]
struct Queue {
    latest: Option<u64>,
    stop: bool,
    closed: bool,
    signals: usize,
}
struct State {
    queue: Mutex<Queue>,
    evidence: Arc<Evidence>,
    work: Box<dyn Fn(u64) + Send + Sync>,
}
struct CallbackLease(Arc<Evidence>);
impl Drop for CallbackLease {
    fn drop(&mut self) {
        self.0.callback_drops.fetch_add(1, Ordering::SeqCst);
    }
}

unsafe extern "C" fn retain_context(info: Cf) -> Cf {
    let state = &*info.cast::<State>();
    Arc::increment_strong_count(info.cast::<State>());
    state.evidence.retains.fetch_add(1, Ordering::SeqCst);
    info
}
unsafe extern "C" fn release_context(info: Cf) {
    let state = &*info.cast::<State>();
    state.evidence.releases.fetch_add(1, Ordering::SeqCst);
    Arc::decrement_strong_count(info.cast::<State>());
}

// All potentially panicking work is contained inside these FFI boundaries.
// The owned callback is private and its capture has a non-panicking Drop.
unsafe extern "C" fn perform(info: *mut c_void) {
    let state = &*info.cast::<State>();
    if catch_unwind(AssertUnwindSafe(|| {
        let main = MainThread::acquire();
        let _pool = Pool::new(&main);
        // Count entry even after closure: a late native invocation must
        // remain observable rather than being hidden by the closed check.
        lock(&state.evidence.observed).source_calls += 1;
        let (latest, stop) = {
            let mut queue = lock(&state.queue);
            if queue.closed {
                return;
            }
            (queue.latest.take(), std::mem::take(&mut queue.stop))
        };
        if let Some(generation) = latest {
            (state.work)(generation);
        }
        if stop {
            lock(&state.evidence.observed).stops += 1;
            stop_application();
        }
        state.evidence.changed.notify_all();
    }))
    .is_err()
    {
        lock(&state.evidence.observed).failed = true;
        state.evidence.changed.notify_all();
    }
}
unsafe extern "C" fn before_waiting(_: Cf, _: usize, info: *mut c_void) {
    let state = &*info.cast::<State>();
    if catch_unwind(AssertUnwindSafe(|| {
        let _main = MainThread::acquire();
        lock(&state.evidence.observed).waits += 1;
        state.evidence.changed.notify_all();
    }))
    .is_err()
    {
        lock(&state.evidence.observed).failed = true;
        state.evidence.changed.notify_all();
    }
}

unsafe fn stop_application() {
    let app = application();
    send1(app, c"stop:", ptr::null_mut::<c_void>());
    // stop: sets the run flag; a native event also releases AppKit's
    // blocking next-event fetch so run actually returns without user input.
    let event_class = objc_getClass(c"NSEvent".as_ptr());
    assert!(!event_class.is_null());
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
        event_class,
        sel_registerName(c"otherEventWithType:location:modifierFlags:timestamp:windowNumber:context:subtype:data1:data2:".as_ptr()),
        15, Point::default(), 0, 0.0, 0, ptr::null_mut(), 676, 0, 0,
    );
    assert!(!event.is_null());
    let post: unsafe extern "C" fn(Id, Sel, Id, Bool) =
        std::mem::transmute(objc_msgSend as *const ());
    post(
        app,
        sel_registerName(c"postEvent:atStart:".as_ptr()),
        event,
        objc_bool(false),
    );
}

struct WakeHandle {
    source: Cf,
    run_loop: Cf,
    state: Arc<State>,
}
// Only retained CoreFoundation references cross threads. Access is limited
// to Signal/WakeUp/IsWaiting/retain/release; no AppKit object crosses threads.
// Invalidation is serialized with submissions by queue, on the main thread.
unsafe impl Send for WakeHandle {}
unsafe impl Sync for WakeHandle {}
impl Drop for WakeHandle {
    fn drop(&mut self) {
        unsafe {
            CFRelease(self.source);
            CFRelease(self.run_loop);
        }
    }
}
#[derive(Clone)]
struct WakeProxy(Arc<WakeHandle>);
impl WakeProxy {
    fn submit(&self, generations: impl IntoIterator<Item = u64>, stop: bool) -> bool {
        let mut queue = lock(&self.0.state.queue);
        if queue.closed {
            return false;
        }
        let pending = queue.latest.is_some() || queue.stop;
        for generation in generations {
            queue.latest = Some(generation);
        }
        queue.stop |= stop;
        if !pending && (queue.latest.is_some() || queue.stop) {
            queue.signals += 1;
            unsafe {
                CFRunLoopSourceSignal(self.0.source);
                CFRunLoopWakeUp(self.0.run_loop);
            }
        }
        true
    }

    fn wait_until_blocked(&self) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while unsafe { CFRunLoopIsWaiting(self.0.run_loop) } == 0 {
            if Instant::now() >= deadline {
                eprintln!("run_loop_probe: main run loop never blocked");
                std::process::exit(2);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

struct Registration<'a> {
    proxy: WakeProxy,
    observer: Cf,
    _main: PhantomData<&'a MainThread>,
}
impl<'a> Registration<'a> {
    fn new(_: &'a MainThread, evidence: &Arc<Evidence>) -> Self {
        let lease = CallbackLease(evidence.clone());
        let state = Arc::new(State {
            queue: Mutex::new(Queue::default()),
            evidence: evidence.clone(),
            work: Box::new(move |generation| {
                lock(&lease.0.observed).delivered.push(generation);
                // Capture the owned lease itself, including its Drop.
                let _ = &lease;
            }),
        });
        let info = Arc::as_ptr(&state).cast_mut().cast();
        unsafe {
            let run_loop = CFRunLoopGetMain();
            let mut context = SourceContext {
                version: 0,
                info,
                retain: Some(retain_context),
                release: Some(release_context),
                description: None,
                equal: None,
                hash: None,
                schedule: None,
                cancel: None,
                perform: Some(perform),
            };
            let source = CFRunLoopSourceCreate(ptr::null(), 0, &mut context);
            assert!(!source.is_null());
            let mut observer_context = ObserverContext {
                version: 0,
                info,
                retain: Some(retain_context),
                release: Some(release_context),
                description: None,
            };
            let observer = CFRunLoopObserverCreate(
                ptr::null(),
                1 << 5,
                1,
                0,
                before_waiting,
                &mut observer_context,
            );
            if observer.is_null() {
                CFRelease(source);
                panic!("run loop observer creation failed");
            }
            CFRunLoopAddSource(run_loop, source, kCFRunLoopDefaultMode);
            CFRunLoopAddObserver(run_loop, observer, kCFRunLoopDefaultMode);
            Self {
                proxy: WakeProxy(Arc::new(WakeHandle {
                    source,
                    run_loop: CFRetain(run_loop),
                    state,
                })),
                observer,
                _main: PhantomData,
            }
        }
    }
}
impl Drop for Registration<'_> {
    fn drop(&mut self) {
        let handle = &self.proxy.0;
        let mut queue = lock(&handle.state.queue);
        queue.closed = true;
        queue.latest = None;
        queue.stop = false;
        unsafe {
            CFRunLoopRemoveObserver(handle.run_loop, self.observer, kCFRunLoopDefaultMode);
            CFRunLoopObserverInvalidate(self.observer);
            CFRelease(self.observer);
            CFRunLoopRemoveSource(handle.run_loop, handle.source, kCFRunLoopDefaultMode);
            CFRunLoopSourceInvalidate(handle.source);
        }
    }
}

pub(super) fn run() {
    let main = MainThread::acquire();
    let _pool = Pool::new(&main);
    let app = unsafe { application() };
    unsafe { send0::<()>(app, c"finishLaunching") };
    for round in 0..3 {
        let evidence = Arc::new(Evidence::default());
        let registration = Registration::new(&main, &evidence);
        let proxy = registration.proxy.clone();
        let weak = Arc::downgrade(&proxy.0.state);
        // Separate submissions before run deterministically coalesce. No
        // timing assumption about producer/consumer scheduling is needed.
        for generation in 1..=64 {
            assert!(proxy.submit([generation], false));
        }
        let worker_proxy = proxy.clone();
        let worker_evidence = evidence.clone();
        let worker = std::thread::spawn(move || {
            if catch_unwind(AssertUnwindSafe(|| {
                worker_evidence.wait_for(|o| o.delivered == [64] && o.waits > 0);
                worker_proxy.wait_until_blocked();
                std::thread::sleep(Duration::from_millis(100));
                {
                    let observed = lock(&worker_evidence.observed);
                    assert_eq!(observed.source_calls, 1, "unexpected idle callback");
                    assert_eq!(observed.delivered, [64], "unexpected idle work");
                }
                worker_proxy.wait_until_blocked();
                assert!(worker_proxy.submit([65], false));
                worker_evidence.wait_for(|o| o.delivered == [64, 65]);
                worker_proxy.wait_until_blocked();
                assert!(worker_proxy.submit([], true));
                worker_evidence.wait_for(|o| o.returned);
            }))
            .is_err()
            {
                eprintln!("run_loop_probe: producer/watchdog panicked");
                std::process::exit(2);
            }
        });
        // This is the actual AppKit loop, with no polling deadline or timer.
        // The worker is also the out-of-band bounded diagnostic watchdog.
        unsafe { send0::<()>(app, c"run") };
        {
            let mut observed = lock(&evidence.observed);
            assert_eq!(observed.stops, 1, "run must return because of our stop");
            assert!(!observed.failed);
            observed.returned = true;
            evidence.changed.notify_all();
        }
        worker.join().expect("wake producer failed");
        assert_eq!(lock(&proxy.0.state.queue).signals, 3);
        {
            let observed = lock(&evidence.observed);
            assert_eq!(observed.source_calls, 3);
            assert_eq!(observed.delivered, [64, 65]);
            assert!(observed.waits > 0);
        }
        assert_eq!(evidence.callback_drops.load(Ordering::SeqCst), 0);
        // Queue one more callback, then remove/invalidate before another turn.
        assert!(proxy.submit([66], false));
        let waits_before_teardown = lock(&evidence.observed).waits;
        drop(registration);
        assert!(!proxy.submit([67], false));
        assert!(!proxy.submit([], true));
        let late_turn = unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.03, 0) };
        assert_eq!(late_turn, 3, "post-teardown turn must reach its deadline");
        assert_eq!(lock(&evidence.observed).source_calls, 3);
        assert_eq!(lock(&evidence.observed).delivered, [64, 65]);
        assert_eq!(lock(&evidence.observed).waits, waits_before_teardown);
        assert!(!lock(&evidence.observed).failed);
        drop(proxy);
        assert!(weak.upgrade().is_none(), "native callback context leaked");
        assert_eq!(evidence.retains.load(Ordering::SeqCst), 2);
        assert_eq!(evidence.releases.load(Ordering::SeqCst), 2);
        assert_eq!(evidence.callback_drops.load(Ordering::SeqCst), 1);
        println!(
            "run_loop_probe round {round}: {:?}; blocked idle >=100ms; native contexts {}/{}; callback drops={}",
            lock(&evidence.observed),
            evidence.retains.load(Ordering::SeqCst),
            evidence.releases.load(Ordering::SeqCst),
            evidence.callback_drops.load(Ordering::SeqCst),
        );
    }
}
