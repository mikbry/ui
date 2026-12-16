//! Real-AppKit check of `AppKitWindowChrome` on a live `NSWindow`, macOS only.
//! `harness = false`: AppKit windows need the process main thread.

#[cfg(target_os = "macos")]
fn main() {
    use mikui_native::appkit::{AppKitWindow, AppKitWindowChrome};
    use std::ffi::{c_char, c_void};

    type Id = *mut c_void;
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    struct Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }
    #[link(name = "objc")]
    extern "C" {
        fn objc_msgSend();
        fn sel_registerName(name: *const c_char) -> *const c_void;
    }
    unsafe fn call<R>(object: Id, selector: &std::ffi::CStr) -> R {
        let f: unsafe extern "C" fn(Id, *const c_void) -> R =
            std::mem::transmute(objc_msgSend as *const ());
        f(object, sel_registerName(selector.as_ptr()))
    }
    unsafe fn call_usize(object: Id, selector: &std::ffi::CStr, arg: usize) -> Id {
        let f: unsafe extern "C" fn(Id, *const c_void, usize) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        f(object, sel_registerName(selector.as_ptr()), arg)
    }
    unsafe fn rect(object: Id, selector: &std::ffi::CStr) -> Rect {
        #[cfg(target_arch = "aarch64")]
        {
            call(object, selector)
        }
        #[cfg(target_arch = "x86_64")]
        {
            extern "C" {
                fn objc_msgSend_stret();
            }
            let f: unsafe extern "C" fn(*mut Rect, Id, *const c_void) =
                std::mem::transmute(objc_msgSend_stret as *const ());
            let mut out = std::mem::MaybeUninit::uninit();
            f(
                out.as_mut_ptr(),
                object,
                sel_registerName(selector.as_ptr()),
            );
            out.assume_init()
        }
    }

    let mut failures = Vec::new();
    let mut check = |ok: bool, what: &str| {
        if !ok {
            failures.push(what.to_string());
        }
    };
    unsafe {
        let standard = AppKitWindow::with_chrome(
            "standard",
            [100.0; 2],
            [400.0, 300.0],
            AppKitWindowChrome::Standard,
        );
        let compact = AppKitWindow::with_chrome(
            "compact",
            [140.0; 2],
            [400.0, 300.0],
            AppKitWindowChrome::Compact,
        );
        for (name, window) in [("standard", &standard), ("compact", &compact)] {
            let ns = window.as_raw().as_ptr();
            let mask: usize = call(ns, c"styleMask");
            let title_visibility: isize = call(ns, c"titleVisibility");
            let transparent: bool = call(ns, c"titlebarAppearsTransparent");
            let close = call_usize(ns, c"standardWindowButton:", 0);
            let miniaturize = call_usize(ns, c"standardWindowButton:", 1);
            let zoom = call_usize(ns, c"standardWindowButton:", 2);
            check(
                !close.is_null() && !miniaturize.is_null() && !zoom.is_null(),
                &format!("{name}: native traffic lights exist"),
            );
            let hidden: bool = call(close, c"isHidden");
            check(!hidden, &format!("{name}: close button visible"));
            check(
                mask & 0b1111 == 0b1111,
                &format!("{name}: titled, closable, miniaturizable, resizable"),
            );
            let full_size = mask & (1 << 15) != 0;
            let layout = rect(ns, c"contentLayoutRect");
            let frame_view = window.content_view().metrics().logical_size;
            if name == "compact" {
                check(full_size, "compact: full-size content view");
                check(title_visibility == 1, "compact: title hidden");
                check(transparent, "compact: transparent title bar");
                // The content view extends under the title bar, so the
                // layout rect is shorter than the content area.
                check(
                    layout.h < frame_view[1],
                    "compact: title bar overlaps the content view",
                );
            } else {
                check(!full_size, "standard: opaque title bar");
                check(title_visibility == 0, "standard: title visible");
                check(!transparent, "standard: not transparent");
            }
            println!("{name}: mask={mask:#x} titleVisibility={title_visibility} layout.h={} content.h={}", layout.h, frame_view[1]);
        }
    }
    if failures.is_empty() {
        println!("AppKit window chrome passed");
    } else {
        for failure in &failures {
            eprintln!("FAIL: {failure}");
        }
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {}
