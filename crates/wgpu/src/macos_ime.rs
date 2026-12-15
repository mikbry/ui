//! AppKit text input for the view behind Winit's window handle.
#![allow(unsafe_code)]

use std::ffi::{c_char, c_void, CStr};

#[cfg(feature = "winit")]
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
#[cfg(feature = "winit")]
use winit::window::Window;

type Id = *mut c_void;
type Sel = *const c_void;

#[link(name = "objc")]
extern "C" {
    fn objc_msgSend();
    fn sel_registerName(name: *const c_char) -> Sel;
}

// Use the typed message-send ABI from mikui-native's AppKit bridge.
unsafe fn send0<R>(receiver: Id, selector: &CStr) -> R {
    let send = std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel) -> R>(
        objc_msgSend as *const (),
    );
    send(receiver, sel_registerName(selector.as_ptr()))
}

pub(super) fn discard_marked_text(window: &Window) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    // SAFETY: Winit only exposes the AppKit handle on the main thread.
    // The borrowed window owns the NSView. Its input context is used only
    // for the duration of this call. Both selectors take no arguments.
    unsafe {
        let context: Id = send0(handle.ns_view.as_ptr(), c"inputContext");
        if !context.is_null() {
            send0::<()>(context, c"discardMarkedText");
        }
    }
}
