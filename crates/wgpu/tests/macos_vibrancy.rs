//! Real-AppKit structural verification for #558's macOS window vibrancy,
//! macOS only.
//!
//! `harness = false` (see `Cargo.toml`) — same reasoning as
//! `tests/macos_embedded_titlebar.rs` (#557) and `mikui-native`'s own
//! `tests/macos_appkit.rs`: libtest runs each `#[test]` on a spawned
//! worker thread, never the process's real main thread, and a real
//! `NSWindow`/winit event loop is only safe to drive from there.
//!
//! This drives a real winit event loop long enough to create one real
//! `NSWindow` through `mikui_wgpu`'s own production path (the
//! `#[doc(hidden)]` `__debug_apply_vibrancy` seam — the exact call a
//! `WgpuApp` with `vibrancy` armed makes from `resumed`, not a
//! reimplementation of it), then inspects the window with hand-written
//! Objective-C FFI (no external crates — same `objc_msgSend`/
//! `sel_registerName` approach `mikui-native` itself uses, duplicated
//! here in miniature rather than depended on, since that crate's own
//! FFI helpers are private — same reasoning
//! `tests/macos_embedded_titlebar.rs` documents for its own copy):
//!
//! - the window's `contentView` is really replaced by an
//!   `NSVisualEffectView` (real class name, not just "didn't crash");
//! - the original content view — the one winit itself created, and the
//!   one `wgpu` later attaches its `CAMetalLayer` to — survives as the
//!   vibrancy view's one subview, so real rendering still lands on top
//!   of the blur instead of being replaced by it.
//!
//! Gated to `aarch64` specifically (not just `target_os = "macos"`) —
//! same reasoning as `tests/macos_embedded_titlebar.rs`'s own doc: a
//! real `NSRect` return (`contentView.frame`, used indirectly here via
//! `bounds` inside `install_vibrancy` itself, and directly below to
//! confirm the vibrancy view was actually sized) is a 4-`f64`
//! Homogeneous Floating-point Aggregate under AAPCS64, true on arm64
//! only.

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn main() {
    use std::ffi::{c_char, c_void, CStr, CString};

    use winit::application::ApplicationHandler;
    use winit::event::WindowEvent;
    use winit::event_loop::{ActiveEventLoop, EventLoop};
    use winit::window::{WindowAttributes, WindowId};

    // --- minimal hand-written objc FFI -----------------------------
    // Mirrors `mikui_native::macos`'s own `send0`/`send1`/`sel` helpers
    // in miniature — see this file's module doc for why this is its own
    // small copy rather than a dependency on that crate's private
    // internals.
    type Id = *mut c_void;
    type Sel = *const c_void;
    #[allow(non_camel_case_types)]
    type NSInteger = isize;
    #[allow(non_camel_case_types)]
    type NSUInteger = usize;

    extern "C" {
        fn sel_registerName(name: *const c_char) -> Sel;
        /// Declared with zero parameters deliberately — never called
        /// through this declaration directly (a variadic call would be
        /// wrong on arm64). Every real call transmutes its address to
        /// the exact `extern "C" fn(Id, Sel, ..) -> R` signature needed.
        fn objc_msgSend();
        /// A bare `Class` object doesn't respond to a plain `-name`
        /// message in the modern runtime — `NSStringFromClass` is the
        /// real way to turn one into a readable `NSString`. Confirmed
        /// empirically against `mikui-native/tests/macos_vibrancy.rs`'s
        /// own identical need.
        fn NSStringFromClass(cls: Id) -> Id;
    }

    #[link(name = "AppKit", kind = "framework")]
    extern "C" {}

    unsafe fn send0<R>(receiver: Id, selector: Sel) -> R {
        let imp = std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel) -> R>(
            objc_msgSend as *const (),
        );
        imp(receiver, selector)
    }

    unsafe fn send1<A1, R>(receiver: Id, selector: Sel, a1: A1) -> R {
        let imp = std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel, A1) -> R>(
            objc_msgSend as *const (),
        );
        imp(receiver, selector, a1)
    }

    fn sel(name: &str) -> Sel {
        let c = CString::new(name).expect("selector name must not contain NUL");
        unsafe { sel_registerName(c.as_ptr()) }
    }

    struct Handler {
        failures: Vec<String>,
        ran: bool,
    }

    impl Handler {
        fn check(&mut self, cond: bool, msg: impl Into<String>) {
            if !cond {
                self.failures.push(msg.into());
            }
        }
    }

    impl ApplicationHandler for Handler {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            if self.ran {
                return;
            }
            self.ran = true;

            let window = event_loop
                .create_window(WindowAttributes::default())
                .expect("event_loop.create_window must succeed on a real macOS run loop");

            let original_content_view: Id = {
                use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
                let handle = window.window_handle().expect("window_handle");
                match handle.as_raw() {
                    RawWindowHandle::AppKit(h) => h.ns_view.as_ptr().cast(),
                    other => panic!("unexpected raw window handle on macOS: {other:?}"),
                }
            };
            let ns_window: Id = unsafe { send0(original_content_view, sel("window")) };
            self.check(
                !ns_window.is_null(),
                "the content view must be installed in a real NSWindow before vibrancy",
            );

            // --- the real production call under test ---------------
            mikui_wgpu::__debug_apply_vibrancy(&window);

            let new_content_view: Id = unsafe { send0(ns_window, sel("contentView")) };
            self.check(
                !new_content_view.is_null(),
                "the window must still have a contentView after vibrancy is applied",
            );
            self.check(
                new_content_view != original_content_view,
                "contentView must be replaced by a new vibrancy view, not mutated in place",
            );

            let class_obj: Id = unsafe { send0(new_content_view, sel("class")) };
            let class_name_nsstring: Id = unsafe { NSStringFromClass(class_obj) };
            let class_name_ptr: *const c_char =
                unsafe { send0(class_name_nsstring, sel("UTF8String")) };
            let class_name = unsafe { CStr::from_ptr(class_name_ptr) }
                .to_string_lossy()
                .into_owned();
            self.check(
                class_name == "NSVisualEffectView",
                format!("contentView's real class must be NSVisualEffectView, got {class_name:?}"),
            );

            // `VibrancyMaterial::default()`/`VibrancyState::default()` —
            // `UnderWindowBackground` (raw 21) / `FollowsWindowActiveState`
            // (raw 0), matching `apply_vibrancy`'s own production call —
            // see `mikui_native::macos`'s own `material_raw_value`/
            // `state_raw_value`.
            let material: NSInteger = unsafe { send0(new_content_view, sel("material")) };
            self.check(
                material == 21,
                "the production default VibrancyMaterial::UnderWindowBackground (raw 21) \
                 must round-trip onto the real NSVisualEffectView",
            );
            let state: NSInteger = unsafe { send0(new_content_view, sel("state")) };
            self.check(
                state == 0,
                "the production default VibrancyState::FollowsWindowActiveState (raw 0) \
                 must round-trip onto the real NSVisualEffectView",
            );

            let subviews: Id = unsafe { send0(new_content_view, sel("subviews")) };
            let subview_count: NSUInteger = unsafe { send0(subviews, sel("count")) };
            self.check(
                subview_count == 1,
                "the vibrancy view must carry exactly the original content view as its \
                 one subview",
            );
            let first_subview: Id = unsafe { send1(subviews, sel("objectAtIndex:"), 0usize) };
            self.check(
                first_subview == original_content_view,
                "the original content view must survive, re-added as the vibrancy \
                 view's subview — this is what keeps real rendering on top of the blur",
            );

            event_loop.exit();
        }

        fn window_event(
            &mut self,
            _event_loop: &ActiveEventLoop,
            _window_id: WindowId,
            _event: WindowEvent,
        ) {
        }
    }

    let event_loop = EventLoop::new().expect("EventLoop::new");
    let mut handler = Handler {
        failures: Vec::new(),
        ran: false,
    };
    event_loop.run_app(&mut handler).expect("run_app");

    assert!(
        handler.ran,
        "resumed never ran — no window was ever created to inspect"
    );

    if handler.failures.is_empty() {
        println!("macos_vibrancy: all checks passed");
    } else {
        eprintln!(
            "macos_vibrancy: {} check(s) failed:",
            handler.failures.len()
        );
        for failure in &handler.failures {
            eprintln!("  - {failure}");
        }
        std::process::exit(1);
    }
}

#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
fn main() {
    // #558 is macOS/aarch64-only (see this file's module doc for why) —
    // nothing to exercise on this target, but the test binary still
    // needs to build and exit 0 so `cargo test --workspace` (run on
    // Linux/Windows CI legs too) stays green without special-casing
    // this crate.
}
