//! The demo owns NSApplication startup and a bounded main-thread event pump.
use mikui_native::appkit::AppKitWindow;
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

pub(super) unsafe fn class(name: &CStr) -> Id {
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

#[repr(C)]
struct Range(usize, usize);

/// Replace the current selection with a one-character composition.
pub(super) unsafe fn mark_text(responder: Id) {
    let mark: unsafe extern "C" fn(Id, Sel, Id, Range, Range) =
        std::mem::transmute(objc_msgSend as *const ());
    let value = send1(class(c"NSString"), c"stringWithUTF8String:", c"仮".as_ptr());
    mark(
        responder,
        sel_registerName(c"setMarkedText:selectedRange:replacementRange:".as_ptr()),
        value,
        Range(1, 0),
        Range(isize::MAX as usize, 0),
    );
}

/// Deliver a normal NSTextInputClient commit to the current native responder.
pub(super) unsafe fn insert_text(responder: Id, text: &CStr) {
    let insert: unsafe extern "C" fn(Id, Sel, Id, Range) =
        std::mem::transmute(objc_msgSend as *const ());
    let value = send1(class(c"NSString"), c"stringWithUTF8String:", text.as_ptr());
    insert(
        responder,
        sel_registerName(c"insertText:replacementRange:".as_ptr()),
        value,
        Range(isize::MAX as usize, 0), // NSNotFound uses the current selection.
    );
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

const REGULAR: isize = 0; // NSApplicationActivationPolicyRegular

fn ensure_regular(initial: isize, set_policy: impl FnOnce(isize) -> (bool, isize)) {
    // LaunchServices can start a regular app and reject a redundant setter.
    if initial != REGULAR {
        let (accepted, current) = set_policy(REGULAR);
        assert!(
            accepted && current == REGULAR,
            "could not select regular activation policy: initial={initial} accepted={accepted} current={current}"
        );
    }
}

#[derive(Debug)]
pub(super) struct Foreground {
    policy: isize,
    active: bool,
    key: bool,
    visible: bool,
    occluded: bool,
}

impl Foreground {
    pub(super) fn ready(&self) -> bool {
        self.policy == REGULAR && self.active && self.key && self.visible && !self.occluded
    }
}

impl Application {
    pub(super) fn launch(smoke: bool) -> Self {
        unsafe {
            let app: Id = send0(class(c"NSApplication"), c"sharedApplication");
            assert!(!app.is_null(), "missing NSApplication");
            let initial = send0::<isize>(app, c"activationPolicy");
            ensure_regular(initial, |policy| {
                let accepted =
                    send1::<_, Bool>(app, c"setActivationPolicy:", policy) != Bool::from(false);
                (accepted, send0(app, c"activationPolicy"))
            });
            send0::<()>(app, c"finishLaunching");
            if smoke {
                eprintln!(
                    "AppKit activation policy: initial={initial} requested={} launched={}",
                    initial != REGULAR,
                    send0::<isize>(app, c"activationPolicy")
                );
            }
            Self(app)
        }
    }

    pub(super) fn activate(&self) {
        // Activation is a request. Let AppKit deliver it through the event pump.
        unsafe {
            let activate = sel_registerName(c"activate".as_ptr());
            if send1::<_, Bool>(self.0, c"respondsToSelector:", activate) != Bool::from(false) {
                send0::<()>(self.0, c"activate");
            } else {
                // Before macOS 14.
                send1::<_, ()>(self.0, c"activateIgnoringOtherApps:", Bool::from(true));
            }
        }
    }

    pub(super) fn foreground(&self, window: &AppKitWindow) -> Foreground {
        let raw = window.as_raw().as_ptr();
        unsafe {
            Foreground {
                policy: send0(self.0, c"activationPolicy"),
                active: send0::<Bool>(self.0, c"isActive") != Bool::from(false),
                key: send0::<Bool>(raw, c"isKeyWindow") != Bool::from(false),
                visible: send0::<Bool>(raw, c"isVisible") != Bool::from(false),
                occluded: window.is_occluded(),
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regular_bundle_skips_the_policy_setter() {
        ensure_regular(REGULAR, |_| panic!("redundant policy change"));
    }

    #[test]
    fn direct_launch_requests_regular_once() {
        for initial in [1, 2] {
            let mut requested = None;
            ensure_regular(initial, |policy| {
                requested = Some(policy);
                (true, policy)
            });
            assert_eq!(requested, Some(0));
        }
    }

    #[test]
    #[should_panic(expected = "accepted=false")]
    fn rejected_promotion_fails_launch() {
        ensure_regular(2, |_| (false, 2));
    }

    #[test]
    #[should_panic(expected = "current=2")]
    fn unchanged_policy_fails_launch_even_if_setter_succeeds() {
        ensure_regular(2, |_| (true, 2));
    }

    #[test]
    fn foreground_requires_active_key_and_unoccluded_window() {
        let ready = Foreground {
            policy: REGULAR,
            active: true,
            key: true,
            visible: true,
            occluded: false,
        };
        assert!(ready.ready());
        for state in [
            Foreground { policy: 2, ..ready },
            Foreground {
                active: false,
                ..ready
            },
            Foreground {
                key: false,
                ..ready
            },
            Foreground {
                visible: false,
                ..ready
            },
            Foreground {
                occluded: true,
                ..ready
            },
        ] {
            assert!(!state.ready(), "{state:?}");
        }
    }
}
