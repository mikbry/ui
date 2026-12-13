//! The demo owns NSApplication startup and a bounded main-thread event pump.
use std::ffi::{c_char, c_void, CStr};

pub(super) type Id = *mut c_void;
pub(super) type Sel = *const c_void;
#[cfg(target_arch = "aarch64")]
pub(super) type Bool = bool;
#[cfg(target_arch = "x86_64")]
pub(super) type Bool = i8;

#[link(name = "AppKit", kind = "framework")]
extern "C" {
    static NSDefaultRunLoopMode: Id;
}
#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn objc_msgSend();
    pub(super) fn sel_registerName(name: *const c_char) -> Sel;
}
extern "C" {
    fn pthread_main_np() -> i32;
}

unsafe fn class(name: &CStr) -> Id {
    objc_getClass(name.as_ptr())
}

// Fixed ABI shims shared by the host and its in-process AX smoke.
pub(super) unsafe fn send0<R>(object: Id, selector: &CStr) -> R {
    let send: unsafe extern "C" fn(Id, Sel) -> R = std::mem::transmute(objc_msgSend as *const ());
    send(object, sel_registerName(selector.as_ptr()))
}

pub(super) unsafe fn send1<A, R>(object: Id, selector: &CStr, value: A) -> R {
    let send: unsafe extern "C" fn(Id, Sel, A) -> R =
        std::mem::transmute(objc_msgSend as *const ());
    send(object, sel_registerName(selector.as_ptr()), value)
}

pub(super) struct Pool(Id);

impl Pool {
    pub(super) fn new() -> Self {
        assert_ne!(
            unsafe { pthread_main_np() },
            0,
            "AppKit requires process main"
        );
        Self(unsafe { send0(class(c"NSAutoreleasePool"), c"new") })
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        unsafe { send0::<()>(self.0, c"drain") };
    }
}

pub(super) struct Application(Id);

impl Application {
    pub(super) fn launch() -> Self {
        unsafe {
            let app = send0(class(c"NSApplication"), c"sharedApplication");
            assert!(send1::<_, Bool>(app, c"setActivationPolicy:", 0_isize) != Bool::from(false));
            send0::<()>(app, c"finishLaunching");
            Self(app)
        }
    }

    pub(super) fn activate(&self) {
        unsafe { send1::<_, ()>(self.0, c"activateIgnoringOtherApps:", Bool::from(true)) };
    }

    pub(super) fn pump_one(&self) {
        unsafe {
            let deadline = send1(
                class(c"NSDate"),
                c"dateWithTimeIntervalSinceNow:",
                0.016_f64,
            );
            let next: unsafe extern "C" fn(Id, Sel, usize, Id, Id, Bool) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            let event = next(
                self.0,
                sel_registerName(c"nextEventMatchingMask:untilDate:inMode:dequeue:".as_ptr()),
                usize::MAX,
                deadline,
                NSDefaultRunLoopMode,
                Bool::from(true),
            );
            if !event.is_null() {
                send1::<_, ()>(self.0, c"sendEvent:", event);
            }
            send0::<()>(self.0, c"updateWindows");
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub(super) unsafe fn frame(object: Id) -> Frame {
    #[cfg(target_arch = "aarch64")]
    {
        send0(object, c"accessibilityFrame")
    }
    #[cfg(target_arch = "x86_64")]
    {
        extern "C" {
            fn objc_msgSend_stret();
        }
        let send: unsafe extern "C" fn(*mut Frame, Id, Sel) =
            std::mem::transmute(objc_msgSend_stret as *const ());
        let mut frame = Frame::default();
        send(
            &mut frame,
            object,
            sel_registerName(c"accessibilityFrame".as_ptr()),
        );
        frame
    }
}
