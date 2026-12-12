//! Private probe implementation; no production API or renderer coupling.
//! Selector signatures follow the public AppKit/Foundation SDK headers.

use std::ffi::{c_char, c_void, CStr};
use std::marker::PhantomData;
use std::ptr;
use std::rc::Rc;
use std::time::{Duration, Instant};

type Id = *mut c_void;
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
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Point {
    x: f64,
    y: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Size {
    width: f64,
    height: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Rect {
    origin: Point,
    size: Size,
}

#[link(name = "AppKit", kind = "framework")]
extern "C" {
    static NSDefaultRunLoopMode: Id;
}
#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();
    fn objc_autoreleasePoolPush() -> Id;
    fn objc_autoreleasePoolPop(pool: Id);
}
extern "C" {
    fn pthread_main_np() -> i32;
}

// Every message is monomorphic at its call site. Never use a variadic send.
unsafe fn send0<R>(object: Id, name: &CStr) -> R {
    let call: unsafe extern "C" fn(Id, Sel) -> R = std::mem::transmute(objc_msgSend as *const ());
    call(object, sel_registerName(name.as_ptr()))
}
unsafe fn send1<A, R>(object: Id, name: &CStr, arg: A) -> R {
    let call: unsafe extern "C" fn(Id, Sel, A) -> R =
        std::mem::transmute(objc_msgSend as *const ());
    call(object, sel_registerName(name.as_ptr()), arg)
}
unsafe fn class(name: &CStr) -> Id {
    let value = objc_getClass(name.as_ptr());
    assert!(!value.is_null(), "missing class {name:?}");
    value
}

// NSRect is 32 bytes: Intel needs an explicit indirect return entry point.
// NSPoint/NSSize (16 bytes) use ordinary objc_msgSend on both 64-bit ABIs.
unsafe fn rect(object: Id, name: &CStr) -> Rect {
    #[cfg(target_arch = "aarch64")]
    {
        send0(object, name)
    }
    #[cfg(target_arch = "x86_64")]
    {
        let mut result = Rect::default();
        let call: unsafe extern "C" fn(*mut Rect, Id, Sel) =
            std::mem::transmute(objc_msgSend_stret as *const ());
        call(&mut result, object, sel_registerName(name.as_ptr()));
        result
    }
}

unsafe fn backing_rect(view: Id, value: Rect) -> Rect {
    let selector = sel_registerName(c"convertRectToBacking:".as_ptr());
    #[cfg(target_arch = "aarch64")]
    {
        let call: unsafe extern "C" fn(Id, Sel, Rect) -> Rect =
            std::mem::transmute(objc_msgSend as *const ());
        call(view, selector, value)
    }
    #[cfg(target_arch = "x86_64")]
    {
        let mut result = Rect::default();
        let call: unsafe extern "C" fn(*mut Rect, Id, Sel, Rect) =
            std::mem::transmute(objc_msgSend_stret as *const ());
        call(&mut result, view, selector, value);
        result
    }
}

// All objects, pools and their destruction are confined to the main thread.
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
struct Window<'a> {
    object: Id,
    _main: PhantomData<&'a MainThread>,
}
impl<'a> Window<'a> {
    fn new(_: &'a MainThread) -> Self {
        unsafe {
            let allocated: Id = send0(class(c"NSWindow"), c"alloc");
            assert!(!allocated.is_null());
            let init: unsafe extern "C" fn(Id, Sel, Rect, usize, usize, Bool) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            let object = init(
                allocated,
                sel_registerName(c"initWithContentRect:styleMask:backing:defer:".as_ptr()),
                Rect {
                    origin: Point { x: 120.0, y: 120.0 },
                    size: Size {
                        width: 400.0,
                        height: 240.0,
                    },
                },
                1 | 2 | 4 | 8, // titled, closable, miniaturizable, resizable
                2,             // NSBackingStoreBuffered
                objc_bool(false),
            );
            assert!(!object.is_null(), "NSWindow initialization failed");
            // Keep our +1 until Drop; a user close must not release it too.
            send1::<_, ()>(object, c"setReleasedWhenClosed:", objc_bool(false));
            Self {
                object,
                _main: PhantomData,
            }
        }
    }
    fn resize(&self, size: Size) {
        assert!(size.width.is_finite() && size.width > 0.0);
        assert!(size.height.is_finite() && size.height > 0.0);
        unsafe { send1::<_, ()>(self.object, c"setContentSize:", size) }
    }
    fn metrics(&self) -> Metrics {
        unsafe {
            let view: Id = send0(self.object, c"contentView");
            assert!(!view.is_null());
            let bounds = rect(view, c"bounds");
            Metrics {
                bounds,
                backing: backing_rect(view, bounds),
                layout: rect(self.object, c"contentLayoutRect"),
                scale: send0(self.object, c"backingScaleFactor"),
            }
        }
    }
    fn number(&self) -> isize {
        unsafe { send0(self.object, c"windowNumber") }
    }
}
impl Drop for Window<'_> {
    fn drop(&mut self) {
        unsafe {
            send1::<_, ()>(self.object, c"orderOut:", ptr::null_mut::<c_void>());
            send0::<()>(self.object, c"close");
            send0::<()>(self.object, c"release");
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Metrics {
    bounds: Rect,
    backing: Rect,
    layout: Rect,
    scale: f64,
}

// Native key codes and window-base points only. No key-to-text conversion,
// IME/session ownership, routing, or stable portable input API is claimed.
#[derive(Debug, PartialEq)]
enum Input {
    Key {
        code: u16,
        down: bool,
        repeat: bool,
        modifiers: usize,
    },
    Pointer {
        position: Point,
        down: bool,
        modifiers: usize,
    },
}
unsafe fn snapshot(event: Id, window: isize) -> Option<Input> {
    if event.is_null() || send0::<isize>(event, c"windowNumber") != window {
        return None;
    }
    let kind: usize = send0(event, c"type");
    match kind {
        10 | 11 => Some(Input::Key {
            code: send0(event, c"keyCode"),
            down: kind == 10,
            repeat: send0::<Bool>(event, c"isARepeat") != objc_bool(false),
            modifiers: send0(event, c"modifierFlags"),
        }),
        1 | 2 => Some(Input::Pointer {
            position: send0(event, c"locationInWindow"),
            down: kind == 1,
            modifiers: send0(event, c"modifierFlags"),
        }),
        _ => None,
    }
}

// Deterministic native-object checks: exercise the exact ingress decoder,
// including repeat/up, modifiers, foreign-window rejection and point ABI.
unsafe fn check_input(window: &Window<'_>) {
    let string: Id = send1(class(c"NSString"), c"stringWithUTF8String:", c"a".as_ptr());
    assert!(!string.is_null());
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
        Bool,
        u16,
    ) -> Id = std::mem::transmute(objc_msgSend as *const ());
    for (kind, repeat) in [(10, false), (10, true), (11, false)] {
        let event = key(
            class(c"NSEvent"),
            sel_registerName(c"keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:charactersIgnoringModifiers:isARepeat:keyCode:".as_ptr()),
            kind, Point::default(), 1 << 20, 0.0, window.number(), ptr::null_mut(),
            string, string, objc_bool(repeat), 0,
        );
        assert!(!event.is_null());
        assert_eq!(
            snapshot(event, window.number()),
            Some(Input::Key {
                code: 0,
                down: kind == 10,
                repeat,
                modifiers: 1 << 20,
            })
        );
        assert_eq!(snapshot(event, window.number() + 1), None);
    }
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
    for kind in [1, 2] {
        let position = Point { x: 12.5, y: 31.25 };
        let event = mouse(
            class(c"NSEvent"),
            sel_registerName(c"mouseEventWithType:location:modifierFlags:timestamp:windowNumber:context:eventNumber:clickCount:pressure:".as_ptr()),
            kind, position, 1 << 17, 0.0, window.number(), ptr::null_mut(), 1, 1, 0.5,
        );
        assert!(!event.is_null());
        assert_eq!(
            snapshot(event, window.number()),
            Some(Input::Pointer {
                position,
                down: kind == 1,
                modifiers: 1 << 17,
            })
        );
    }
    assert_eq!(snapshot(ptr::null_mut(), window.number()), None);
}

pub(super) fn run(interactive: bool) {
    let main = MainThread::acquire();
    let _pool = Pool::new(&main);
    unsafe {
        let app: Id = send0(class(c"NSApplication"), c"sharedApplication");
        assert!(!app.is_null());
        // Standalone executable only: never replace delegate, menu or content view.
        if interactive {
            let policy: unsafe extern "C" fn(Id, Sel, isize) -> Bool =
                std::mem::transmute(objc_msgSend as *const ());
            assert!(
                policy(app, sel_registerName(c"setActivationPolicy:".as_ptr()), 0)
                    != objc_bool(false)
            );
            send0::<()>(app, c"finishLaunching");
        }
        for _ in 0..3 {
            let window = Window::new(&main);
            for size in [
                Size {
                    width: 400.0,
                    height: 240.0,
                },
                Size {
                    width: 513.0,
                    height: 317.0,
                },
            ] {
                window.resize(size);
                let metrics = window.metrics();
                assert_eq!(metrics.bounds.size, size);
                assert_eq!(metrics.bounds.origin, Point::default());
                assert!(metrics.scale.is_finite() && metrics.scale > 0.0);
                assert!((metrics.backing.size.width - size.width * metrics.scale).abs() < 0.01);
                assert!((metrics.backing.size.height - size.height * metrics.scale).abs() < 0.01);
                assert!(metrics.layout.origin.x.is_finite() && metrics.layout.origin.y.is_finite());
                assert!(metrics.layout.size.width > 0.0 && metrics.layout.size.height > 0.0);
                println!("window_probe metrics: {metrics:?}");
            }
            check_input(&window);
        }
        if interactive {
            let window = Window::new(&main);
            let title: Id = send1(
                class(c"NSString"),
                c"stringWithUTF8String:",
                c"Mikui native window/input probe".as_ptr(),
            );
            assert!(!title.is_null());
            send1::<_, ()>(window.object, c"setTitle:", title);
            send1::<_, ()>(
                window.object,
                c"makeKeyAndOrderFront:",
                ptr::null_mut::<c_void>(),
            );
            send1::<_, ()>(app, c"activateIgnoringOtherApps:", objc_bool(true));
            let deadline = Instant::now() + Duration::from_secs(15);
            let mut last_metrics = window.metrics();
            while Instant::now() < deadline
                && send0::<Bool>(window.object, c"isVisible") != objc_bool(false)
            {
                let _turn = Pool::new(&main);
                let date: Id = send1(class(c"NSDate"), c"dateWithTimeIntervalSinceNow:", 0.02_f64);
                let next: unsafe extern "C" fn(Id, Sel, usize, Id, Id, Bool) -> Id =
                    std::mem::transmute(objc_msgSend as *const ());
                let event = next(
                    app,
                    sel_registerName(c"nextEventMatchingMask:untilDate:inMode:dequeue:".as_ptr()),
                    usize::MAX,
                    date,
                    NSDefaultRunLoopMode,
                    objc_bool(true),
                );
                if !event.is_null() {
                    if let Some(input) = snapshot(event, window.number()) {
                        println!("window_probe input: {input:?}");
                    }
                    // Copy first, dispatch once, retain no NSEvent beyond this turn.
                    send1::<_, ()>(app, c"sendEvent:", event);
                }
                send0::<()>(app, c"updateWindows");
                let metrics = window.metrics();
                if metrics != last_metrics {
                    println!("window_probe metrics changed: {metrics:?}");
                    last_metrics = metrics;
                }
            }
        }
    }
    println!("window_probe: native metrics, input snapshots and repeated teardown passed");
}
