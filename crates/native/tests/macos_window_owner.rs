//! Exercise the public window API on AppKit's main thread.
#[cfg(target_os = "macos")]
mod appkit {
    use mikui_native::appkit::AppKitWindow;
    use std::ffi::{c_char, c_void, CStr};

    type Id = *mut c_void;
    type Sel = *const c_void;

    extern "C" {
        fn objc_getClass(name: *const c_char) -> Id;
        fn sel_registerName(name: *const c_char) -> Sel;
        fn objc_msgSend();
        static NSWindowDidChangeBackingPropertiesNotification: Id;
        static NSWindowDidEndLiveResizeNotification: Id;
    }

    unsafe fn post(window: &AppKitWindow, name: Id) {
        let class = objc_getClass(c"NSNotificationCenter".as_ptr());
        let send: unsafe extern "C" fn(Id, Sel) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        let center = send(class, sel_registerName(c"defaultCenter".as_ptr()));
        let post: unsafe extern "C" fn(Id, Sel, Id, Id) =
            std::mem::transmute(objc_msgSend as *const ());
        post(
            center,
            sel_registerName(c"postNotificationName:object:".as_ptr()),
            name,
            window.as_raw().as_ptr(),
        );
    }

    unsafe fn send_void(window: &AppKitWindow, name: &CStr) {
        let send: unsafe extern "C" fn(Id, Sel) = std::mem::transmute(objc_msgSend as *const ());
        send(window.as_raw().as_ptr(), sel_registerName(name.as_ptr()));
    }

    pub fn run() {
        assert!(std::thread::spawn(|| {
            std::panic::catch_unwind(|| AppKitWindow::new("Worker", [0.0, 0.0], [400.0, 300.0]))
                .is_err()
        })
        .join()
        .unwrap());

        let window = AppKitWindow::new("Owned window", [100.0, 100.0], [513.0, 317.0]);
        let other = AppKitWindow::new("Independent window", [200.0, 200.0], [400.0, 300.0]);
        let view = window.content_view();
        let metrics = view.metrics();
        assert_eq!(metrics.logical_size, [513.0, 317.0]);
        assert!(!metrics.in_live_resize);
        assert!(metrics.scale_factor.is_finite() && metrics.scale_factor > 0.0);
        for (points, pixels) in metrics.logical_size.into_iter().zip(metrics.backing_size) {
            assert_eq!(points * metrics.scale_factor, pixels);
        }
        assert!(!window.take_redraw_request());

        window.request_redraw();
        window.request_redraw();
        assert!(window.take_redraw_request());
        assert!(!window.take_redraw_request());

        window.set_content_size([640.0, 400.0]);
        window.set_content_size([400.0, 240.0]);
        assert_eq!(view.as_raw(), window.content_view().as_raw());
        assert_eq!(view.metrics().logical_size, [400.0, 240.0]);
        assert!(window.take_redraw_request());
        assert!(!window.take_redraw_request());
        assert!(!other.take_redraw_request());

        window.show();
        assert!(window.take_redraw_request());
        assert!(!window.take_redraw_request());
        assert!(!other.take_redraw_request());

        // Exercise the real filtered AppKit notification registrations.
        // Physical display transitions and tracking are interactive checks.
        unsafe {
            post(&window, NSWindowDidChangeBackingPropertiesNotification);
            post(&window, NSWindowDidEndLiveResizeNotification);
        }
        assert!(window.take_redraw_request());
        assert!(!window.take_redraw_request());
        assert!(!other.take_redraw_request());

        unsafe { send_void(&window, c"close") };
        let closed_size = view.metrics().logical_size;
        assert!(window.is_closed());
        assert!(!other.is_closed());
        window.close();
        window.show();
        window.request_redraw();
        assert!(!window.take_redraw_request());
        window.set_content_size([300.0, 200.0]);
        assert_eq!(view.metrics().logical_size, closed_size);
        drop(window);

        other.close();
        other.close();
        assert!(other.is_closed());
        let replacement = AppKitWindow::new("Replacement", [100.0, 100.0], [400.0, 300.0]);
        replacement.request_redraw();
        assert!(replacement.take_redraw_request());
        println!("macos_window_owner: lifecycle, backing metrics and redraw checks passed");
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    appkit::run();
    #[cfg(not(target_os = "macos"))]
    println!("macos_window_owner: unsupported platform; no AppKit checks ran");
}
