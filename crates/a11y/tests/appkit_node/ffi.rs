//! Narrow handwritten calls. See audit.py for exact local SDK ABI verification.
use std::ffi::{c_char, c_void, CStr, CString};
use std::marker::PhantomData;
use std::rc::Rc;

pub type Id = *mut c_void;
pub type Sel = *const c_void;
#[cfg(target_arch = "aarch64")]
pub type Bool = bool;
#[cfg(target_arch = "x86_64")]
pub type Bool = i8;
#[cfg(target_arch = "aarch64")]
pub fn boolean(value: bool) -> Bool {
    value
}
#[cfg(target_arch = "x86_64")]
pub fn boolean(value: bool) -> Bool {
    i8::from(value)
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub origin: Point,
    pub size: Size,
}

#[link(name = "AppKit", kind = "framework")]
extern "C" {
    pub static NSAccessibilityButtonRole: Id;
    pub static NSAccessibilityGroupRole: Id;
    pub static NSAccessibilityLayoutChangedNotification: Id;
    pub static NSAccessibilityFocusedUIElementChangedNotification: Id;
    pub fn NSAccessibilityPostNotification(element: Id, notification: Id);
}
#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    pub fn sel_registerName(name: *const c_char) -> Sel;
    pub fn objc_allocateClassPair(parent: Id, name: *const c_char, extra: usize) -> Id;
    pub fn objc_registerClassPair(class: Id);
    pub fn class_addMethod(
        class: Id,
        selector: Sel,
        imp: *const c_void,
        types: *const c_char,
    ) -> Bool;
    fn objc_msgSend();
    fn objc_msgSendSuper();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();
}
extern "C" {
    pub fn pthread_main_np() -> i32;
}

// Monomorphic fixed signatures only; no variadic call or generic struct return.
pub unsafe fn send0<R>(object: Id, name: &CStr) -> R {
    let call: unsafe extern "C" fn(Id, Sel) -> R = std::mem::transmute(objc_msgSend as *const ());
    call(object, sel_registerName(name.as_ptr()))
}
pub unsafe fn send1<A, R>(object: Id, name: &CStr, value: A) -> R {
    let call: unsafe extern "C" fn(Id, Sel, A) -> R =
        std::mem::transmute(objc_msgSend as *const ());
    call(object, sel_registerName(name.as_ptr()), value)
}
pub unsafe fn class(name: &CStr) -> Id {
    let object = objc_getClass(name.as_ptr());
    assert!(!object.is_null(), "missing class {name:?}");
    object
}
#[repr(C)]
struct Super {
    receiver: Id,
    superclass: Id,
}
pub unsafe fn super_dealloc(object: Id) {
    let mut context = Super {
        receiver: object,
        superclass: objc_getClass(c"NSAccessibilityElement".as_ptr()),
    };
    let call: unsafe extern "C" fn(*mut Super, Sel) =
        std::mem::transmute(objc_msgSendSuper as *const ());
    call(&mut context, sel_registerName(c"dealloc".as_ptr()));
}
pub unsafe fn frame(object: Id) -> Rect {
    rect0(object, c"accessibilityFrame")
}
pub unsafe fn rect0(object: Id, selector: &CStr) -> Rect {
    #[cfg(target_arch = "aarch64")]
    {
        send0(object, selector)
    }
    #[cfg(target_arch = "x86_64")]
    {
        let mut result = Rect::default();
        let call: unsafe extern "C" fn(*mut Rect, Id, Sel) =
            std::mem::transmute(objc_msgSend_stret as *const ());
        call(&mut result, object, sel_registerName(selector.as_ptr()));
        result
    }
}
/// Fixed NSView `convertRect:toView:` signature, including Intel sret.
pub unsafe fn view_rect(view: Id, value: Rect) -> Rect {
    let selector = sel_registerName(c"convertRect:toView:".as_ptr());
    #[cfg(target_arch = "aarch64")]
    {
        let call: unsafe extern "C" fn(Id, Sel, Rect, Id) -> Rect =
            std::mem::transmute(objc_msgSend as *const ());
        call(view, selector, value, std::ptr::null_mut())
    }
    #[cfg(target_arch = "x86_64")]
    {
        let mut result = Rect::default();
        let call: unsafe extern "C" fn(*mut Rect, Id, Sel, Rect, Id) =
            std::mem::transmute(objc_msgSend_stret as *const ());
        call(&mut result, view, selector, value, std::ptr::null_mut());
        result
    }
}
pub unsafe fn screen_rect(window: Id, value: Rect) -> Rect {
    #[cfg(target_arch = "aarch64")]
    {
        send1(window, c"convertRectToScreen:", value)
    }
    #[cfg(target_arch = "x86_64")]
    {
        let mut result = Rect::default();
        let call: unsafe extern "C" fn(*mut Rect, Id, Sel, Rect) =
            std::mem::transmute(objc_msgSend_stret as *const ());
        call(
            &mut result,
            window,
            sel_registerName(c"convertRectToScreen:".as_ptr()),
            value,
        );
        result
    }
}
pub unsafe fn string(value: &str) -> Id {
    let value = CString::new(value).unwrap();
    let result: Id = send1(class(c"NSString"), c"stringWithUTF8String:", value.as_ptr());
    assert!(!result.is_null());
    result
}
pub unsafe fn text(object: Id, selector: &CStr) -> Option<String> {
    let value: Id = send0(object, selector);
    if value.is_null() {
        return None;
    }
    let bytes: *const c_char = send0(value, c"UTF8String");
    Some(CStr::from_ptr(bytes).to_str().unwrap().to_owned())
}
pub unsafe fn children(view: Id, child: Option<Id>) {
    let array: Id = match child {
        Some(object) => send1(class(c"NSArray"), c"arrayWithObject:", object),
        None => send0(class(c"NSArray"), c"array"),
    };
    send1::<_, ()>(view, c"setAccessibilityChildren:", array);
}

pub struct Main(PhantomData<Rc<()>>);
impl Main {
    pub fn acquire() -> Self {
        assert_ne!(
            unsafe { pthread_main_np() },
            0,
            "AppKit requires main thread"
        );
        Self(PhantomData)
    }
}
pub struct Pool<'a>(Id, PhantomData<&'a Main>);
impl<'a> Pool<'a> {
    pub fn new(_: &'a Main) -> Self {
        Self(
            unsafe {
                let allocated: Id = send0(class(c"NSAutoreleasePool"), c"alloc");
                let pool: Id = send0(allocated, c"init");
                assert!(!pool.is_null());
                pool
            },
            PhantomData,
        )
    }
}
impl Drop for Pool<'_> {
    fn drop(&mut self) {
        unsafe { send0::<()>(self.0, c"drain") }
    }
}
/// Exactly one +1, main-thread-only, bounded by the thread token's lifetime.
pub struct Owned<'a>(pub Id, PhantomData<&'a Main>);
impl<'a> Owned<'a> {
    pub unsafe fn take(object: Id, _: &'a Main) -> Self {
        assert!(!object.is_null());
        Self(object, PhantomData)
    }
    pub fn retained(&self, main: &'a Main) -> Self {
        unsafe { Self::take(send0(self.0, c"retain"), main) }
    }
}
impl Drop for Owned<'_> {
    fn drop(&mut self) {
        unsafe { send0::<()>(self.0, c"release") }
    }
}
pub struct Host<'a> {
    pub window: Owned<'a>,
    pub view: Owned<'a>,
}
impl<'a> Host<'a> {
    pub fn new(main: &'a Main) -> Self {
        unsafe {
            let _: Id = send0(class(c"NSApplication"), c"sharedApplication");
            let allocated: Id = send0(class(c"NSWindow"), c"alloc");
            let init: unsafe extern "C" fn(Id, Sel, Rect, usize, usize, Bool) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            let window = Owned::take(
                init(
                    allocated,
                    sel_registerName(c"initWithContentRect:styleMask:backing:defer:".as_ptr()),
                    Rect {
                        origin: Point { x: 120.0, y: 120.0 },
                        size: Size {
                            width: 400.0,
                            height: 240.0,
                        },
                    },
                    1,
                    2,
                    boolean(false),
                ),
                main,
            );
            send1::<_, ()>(window.0, c"setReleasedWhenClosed:", boolean(false));
            let allocated: Id = send0(class(c"NSView"), c"alloc");
            let view = Owned::take(
                send1(
                    allocated,
                    c"initWithFrame:",
                    Rect {
                        origin: Point::default(),
                        size: Size {
                            width: 400.0,
                            height: 240.0,
                        },
                    },
                ),
                main,
            );
            send1::<_, ()>(window.0, c"setContentView:", view.0);
            send1::<_, ()>(view.0, c"setAccessibilityElement:", boolean(true));
            send1::<_, ()>(view.0, c"setAccessibilityRole:", NSAccessibilityGroupRole);
            Self { window, view }
        }
    }
}
impl Drop for Host<'_> {
    fn drop(&mut self) {
        unsafe {
            children(self.view.0, None);
            send0::<()>(self.window.0, c"close");
        }
    }
}
