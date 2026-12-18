use mikui_graphics::input_router::appkit::AppKitInputRouter;
use mikui_native::appkit::{AppKitInputSnapshot, AppKitWindow};
use std::cell::Cell;
use std::ffi::{c_char, c_void, CStr};
use std::ptr;

pub(super) type Id = *mut c_void;
pub(super) type Sel = *const c_void;
#[cfg(target_arch = "aarch64")]
pub(super) type Bool = bool;
#[cfg(target_arch = "x86_64")]
pub(super) type Bool = i8;

#[link(name = "objc")]
extern "C" {
    pub(super) fn objc_getClass(name: *const c_char) -> Id;
    pub(super) fn sel_registerName(name: *const c_char) -> Sel;
    pub(super) fn objc_msgSend();
    fn object_getClass(object: Id) -> Id;
    fn object_setClass(object: Id, class: Id) -> Id;
    fn objc_allocateClassPair(class: Id, name: *const c_char, extra_bytes: usize) -> Id;
    fn objc_registerClassPair(class: Id);
    fn objc_disposeClassPair(class: Id);
    fn class_addMethod(
        class: Id,
        selector: Sel,
        method: *const c_void,
        types: *const c_char,
    ) -> Bool;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventCreateScrollWheelEvent2(
        source: Id,
        units: u32,
        wheel_count: u32,
        vertical: i32,
        horizontal: i32,
        third: i32,
    ) -> Id;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(object: Id);
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point {
    x: f64,
    y: f64,
}

pub(super) fn number(window: &AppKitWindow) -> isize {
    unsafe { send0(window.as_raw().as_ptr(), c"windowNumber") }
}

// A sandboxed process can create an NSWindow with a real view but no
// WindowServer number. Supply distinct test identities in that case only.
pub(super) fn assign_numbers_if_unavailable<'a>(
    primary: &'a AppKitWindow,
    foreign: &'a AppKitWindow,
) -> [Option<TestWindowNumber<'a>>; 2] {
    [
        TestWindowNumber::if_unavailable(primary, c"MikuiTestPrimaryWindow", primary_number),
        TestWindowNumber::if_unavailable(foreign, c"MikuiTestForeignWindow", foreign_number),
    ]
}

pub(super) struct TestWindowNumber<'a> {
    _window: &'a AppKitWindow,
    _class: ScopedSubclass,
}

impl<'a> TestWindowNumber<'a> {
    fn if_unavailable(
        window: &'a AppKitWindow,
        class_name: &CStr,
        method: extern "C" fn(Id, Sel) -> isize,
    ) -> Option<Self> {
        (number(window) <= 0).then(|| {
            println!("appkit_input_probe: using fixture window number for a window without a WindowServer number");
            let class = unsafe {
                ScopedSubclass::new(
                    window.as_raw().as_ptr(),
                    class_name,
                    &[(c"windowNumber", method as *const c_void, c"q@:")],
                )
            };
            Self {
                _window: window,
                _class: class,
            }
        })
    }
}

extern "C" fn primary_number(_: Id, _: Sel) -> isize {
    100_001
}

extern "C" fn foreign_number(_: Id, _: Sel) -> isize {
    100_002
}

// Exercise captured 2x backing on hosts whose screens only provide 1x.
// Override the getter only while constructing the fixture snapshots.
pub(super) fn with_backing_scale_2x<T>(window: &AppKitWindow, capture: impl FnOnce() -> T) -> T {
    let _class = unsafe {
        ScopedSubclass::new(
            window.as_raw().as_ptr(),
            c"MikuiTestBackingScaleWindow",
            &[(
                c"backingScaleFactor",
                backing_scale_2x as *const c_void,
                c"d@:",
            )],
        )
    };
    capture()
}

extern "C" fn backing_scale_2x(_: Id, _: Sel) -> f64 {
    2.0
}

pub(super) fn scroll(
    bridge: &AppKitInputRouter<'_>,
    precise: bool,
    event_window: isize,
) -> AppKitInputSnapshot {
    let _pool = Pool::new();
    unsafe {
        // CoreGraphics generates genuine line/precise scroll payloads. A
        // screen event has no target until dispatch, so attach a target for
        // this fixture without posting the event or moving the cursor.
        let cg_event =
            CGEventCreateScrollWheelEvent2(ptr::null_mut(), u32::from(!precise), 2, -3, 5, 0);
        assert!(!cg_event.is_null());
        let make: unsafe extern "C" fn(Id, Sel, Id) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        let event = make(
            objc_getClass(c"NSEvent".as_ptr()),
            sel_registerName(c"eventWithCGEvent:".as_ptr()),
            cg_event,
        );
        CFRelease(cg_event);
        assert!(!event.is_null());
        SCROLL_WINDOW.set(event_window);
        let _class = ScopedSubclass::new(
            event,
            c"MikuiTestScrollEvent",
            &[
                (c"windowNumber", scroll_window as *const c_void, c"q@:"),
                (
                    c"locationInWindow",
                    scroll_position as *const c_void,
                    c"{CGPoint=dd}@:",
                ),
            ],
        );
        bridge.session().snapshot(event).unwrap()
    }
}

thread_local! {
    static SCROLL_WINDOW: Cell<isize> = const { Cell::new(0) };
}

extern "C" fn scroll_window(_: Id, _: Sel) -> isize {
    SCROLL_WINDOW.get()
}

extern "C" fn scroll_position(_: Id, _: Sel) -> Point {
    Point { x: 12.5, y: 285.75 }
}

pub(super) struct ScopedSubclass {
    object: Id,
    base: Id,
    subclass: Id,
}

pub(super) unsafe fn register_subclass(
    base: Id,
    name: &CStr,
    methods: &[(&CStr, *const c_void, &CStr)],
) -> Id {
    let subclass = objc_allocateClassPair(base, name.as_ptr(), 0);
    assert!(!subclass.is_null());
    for &(name, method, types) in methods {
        assert!(
            class_addMethod(
                subclass,
                sel_registerName(name.as_ptr()),
                method,
                types.as_ptr()
            ) != false as Bool
        );
    }
    objc_registerClassPair(subclass);
    subclass
}

impl ScopedSubclass {
    pub(super) unsafe fn new(
        object: Id,
        name: &CStr,
        methods: &[(&CStr, *const c_void, &CStr)],
    ) -> Self {
        let base = object_getClass(object);
        let subclass = register_subclass(base, name, methods);
        object_setClass(object, subclass);
        Self {
            object,
            base,
            subclass,
        }
    }
}

impl Drop for ScopedSubclass {
    fn drop(&mut self) {
        unsafe {
            object_setClass(self.object, self.base);
            objc_disposeClassPair(self.subclass);
        }
    }
}

pub(super) fn pointer(
    bridge: &AppKitInputRouter<'_>,
    [x, y]: [f64; 2],
    kind: usize,
    modifiers: usize,
    event_window: isize,
) -> Option<AppKitInputSnapshot> {
    let _pool = Pool::new();
    unsafe {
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
        let event = mouse(
            objc_getClass(c"NSEvent".as_ptr()),
            sel_registerName(c"mouseEventWithType:location:modifierFlags:timestamp:windowNumber:context:eventNumber:clickCount:pressure:".as_ptr()),
            kind, Point { x, y }, modifiers, 0.0, event_window, ptr::null_mut(),
            1, 1, 0.5,
        );
        assert!(!event.is_null());
        bridge.session().snapshot(event)
    }
}

pub(super) fn key(
    bridge: &AppKitInputRouter<'_>,
    code: u16,
    kind: usize,
    repeat: bool,
    modifiers: usize,
    event_window: isize,
) -> Option<AppKitInputSnapshot> {
    let _pool = Pool::new();
    unsafe {
        let string: Id = send0(objc_getClass(c"NSString".as_ptr()), c"new");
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
        let event = key(
            objc_getClass(c"NSEvent".as_ptr()),
            sel_registerName(c"keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:charactersIgnoringModifiers:isARepeat:keyCode:".as_ptr()),
            kind, Point::default(), modifiers, 0.0, event_window, ptr::null_mut(),
            string, string, repeat as Bool, code,
        );
        send0::<()>(string, c"release");
        assert!(!event.is_null());
        bridge.session().snapshot(event)
    }
}

pub(super) unsafe fn send0<R>(obj: Id, selector: &CStr) -> R {
    let send: unsafe extern "C" fn(Id, Sel) -> R = std::mem::transmute(objc_msgSend as *const ());
    send(obj, sel_registerName(selector.as_ptr()))
}

pub(super) struct Pool(Id);

impl Pool {
    pub(super) fn new() -> Self {
        Self(unsafe { send0(objc_getClass(c"NSAutoreleasePool".as_ptr()), c"new") })
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        unsafe { send0::<()>(self.0, c"drain") }
    }
}

pub(super) unsafe fn send1<A, R>(obj: Id, selector: &CStr, arg: A) -> R {
    let send: unsafe extern "C" fn(Id, Sel, A) -> R =
        std::mem::transmute(objc_msgSend as *const ());
    send(obj, sel_registerName(selector.as_ptr()), arg)
}
