//! Lets a test window take input and draw where no window can be seen.

use std::cell::Cell;
use std::ffi::{c_char, c_void};

use mikui_native::appkit::AppKitWindow;

type Id = *mut c_void;

#[link(name = "objc")]
extern "C" {
    fn object_getClass(object: Id) -> Id;
    fn object_setClass(object: Id, class: Id) -> Id;
    fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
    fn objc_registerClassPair(class: Id);
    fn class_addMethod(class: Id, name: Id, imp: *const c_void, types: *const c_char) -> i8;
    fn sel_registerName(name: *const c_char) -> Id;
}

thread_local! {
    /// Set to have the window say that it is covered.
    pub static COVERED: Cell<bool> = const { Cell::new(false) };
}

/// NSWindowOcclusionStateVisible, unless the case covers the window.
unsafe extern "C" fn occlusion(_: Id, _: Id) -> usize {
    usize::from(!COVERED.get()) << 1
}

unsafe extern "C" fn key(_: Id, _: Id) -> i8 {
    1
}

/// Have AppKit's own `occlusionState` of `window` say visible, and
/// `isKeyWindow` yes. The graphics backend asks the window itself, and gives
/// no drawable to one that is occluded.
pub fn report_visible(window: &AppKitWindow) {
    let window = window.as_raw().as_ptr();
    // SAFETY: a subclass of the window's class that adds no state, made
    // once in this process, on the main thread.
    unsafe {
        let name = c"MikuiVisibleTestWindow".as_ptr();
        let class = objc_allocateClassPair(object_getClass(window), name, 0);
        assert!(!class.is_null());
        let selector = sel_registerName(c"occlusionState".as_ptr());
        class_addMethod(class, selector, occlusion as *const c_void, c"Q@:".as_ptr());
        let selector = sel_registerName(c"isKeyWindow".as_ptr());
        class_addMethod(class, selector, key as *const c_void, c"B@:".as_ptr());
        objc_registerClassPair(class);
        object_setClass(window, class);
    }
}
