//! Lets a test window take input and draw where no window can be seen.

use std::cell::Cell;
use std::ffi::{c_char, c_void};

use mikui_native::appkit::AppKitWindow;

type Id = *mut c_void;

/// Objective-C's `BOOL`.
#[cfg(target_arch = "aarch64")]
pub type Bool = bool;
#[cfg(not(target_arch = "aarch64"))]
pub type Bool = i8;

#[link(name = "objc")]
extern "C" {
    fn object_getClass(object: Id) -> Id;
    fn object_setClass(object: Id, class: Id) -> Id;
    fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
    fn objc_registerClassPair(class: Id);
    fn class_addMethod(class: Id, name: Id, imp: *const c_void, types: *const c_char) -> Bool;
    fn sel_registerName(name: *const c_char) -> Id;
    fn objc_msgSend();
    fn objc_msgSendSuper();
}

thread_local! {
    /// Set to have the window say that it is covered.
    pub static COVERED: Cell<bool> = const { Cell::new(false) };
    /// Set to have [`placed`] say no, as before the system has answered.
    pub static UNPLACED: Cell<bool> = const { Cell::new(false) };
    static PLACED: Cell<bool> = const { Cell::new(false) };
    /// The class of the window before [`report_visible`].
    static CLASS: Cell<Id> = const { Cell::new(std::ptr::null_mut()) };
}

/// Whether AppKit has heard from the system where the window of
/// [`report_visible`] is. Until then it can take a mouse event that a test
/// posts for another place in the window: it works the place out again from
/// where the window is.
pub fn placed() -> bool {
    PLACED.get() && !UNPLACED.get()
}

/// `objc_super`.
#[repr(C)]
struct Super {
    receiver: Id,
    class: Id,
}

/// Pass every event on, and note the one that says where the window is.
unsafe extern "C" fn send_event(window: Id, selector: Id, event: Id) {
    /// `NSEventTypeAppKitDefined` and `NSEventSubtypeWindowMoved`.
    const MOVED: (usize, i16) = (13, 4);
    let kind: unsafe extern "C" fn(Id, Id) -> usize =
        std::mem::transmute(objc_msgSend as *const ());
    let subtype: unsafe extern "C" fn(Id, Id) -> i16 =
        std::mem::transmute(objc_msgSend as *const ());
    // Only some kinds of event have a subtype.
    let moved = kind(event, sel_registerName(c"type".as_ptr())) == MOVED.0
        && subtype(event, sel_registerName(c"subtype".as_ptr())) == MOVED.1;
    let mut target = Super {
        receiver: window,
        class: CLASS.get(),
    };
    let send: unsafe extern "C" fn(*mut Super, Id, Id) =
        std::mem::transmute(objc_msgSendSuper as *const ());
    send(&mut target, selector, event);
    // Not earlier: AppKit takes note of it in the call above.
    if moved {
        PLACED.set(true);
    }
}

/// NSWindowOcclusionStateVisible, unless the case covers the window.
unsafe extern "C" fn occlusion(_: Id, _: Id) -> usize {
    usize::from(!COVERED.get()) << 1
}

unsafe extern "C" fn key(_: Id, _: Id) -> Bool {
    Bool::from(true)
}

/// Have AppKit's own `occlusionState` of `window` say visible, and
/// `isKeyWindow` yes. The graphics backend asks the window itself, and gives
/// no drawable to one that is occluded. [`placed`] then follows this window.
pub fn report_visible(window: &AppKitWindow) {
    let window = window.as_raw().as_ptr();
    // SAFETY: a subclass of the window's class that adds no state, made
    // once in this process, on the main thread.
    unsafe {
        let name = c"MikuiVisibleTestWindow".as_ptr();
        CLASS.set(object_getClass(window));
        let class = objc_allocateClassPair(CLASS.get(), name, 0);
        assert!(!class.is_null());
        let selector = sel_registerName(c"occlusionState".as_ptr());
        class_addMethod(class, selector, occlusion as *const c_void, c"Q@:".as_ptr());
        let selector = sel_registerName(c"isKeyWindow".as_ptr());
        class_addMethod(class, selector, key as *const c_void, c"B@:".as_ptr());
        let selector = sel_registerName(c"sendEvent:".as_ptr());
        class_addMethod(
            class,
            selector,
            send_event as *const c_void,
            c"v@:@".as_ptr(),
        );
        objc_registerClassPair(class);
        object_setClass(window, class);
    }
}
