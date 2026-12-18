//! Real-AppKit structural + regression verification for #558's macOS
//! window vibrancy, macOS only.
//!
//! `harness = false` (see `Cargo.toml`) — same reasoning as
//! `tests/macos_embedded_titlebar.rs` (#557) and `mikui-native`'s own
//! `tests/macos_appkit.rs`: libtest runs each `#[test]` on a spawned
//! worker thread, never the process's real main thread, and a real
//! `NSWindow`/winit event loop is only safe to drive from there.
//!
//! This drives a real winit event loop long enough to create one real
//! `NSWindow` through `mikui_graphics`'s own production path (the
//! `#[doc(hidden)]` `__debug_apply_vibrancy` seam — the exact call a
//! `WgpuApp` with `vibrancy` armed makes from `resumed`, not a
//! reimplementation of it), then inspects the window with hand-written
//! Objective-C FFI (no external crates — same `objc_msgSend`/
//! `sel_registerName` approach `mikui-native` itself uses, duplicated
//! here in miniature rather than depended on, since that crate's own
//! FFI helpers are private — same reasoning
//! `tests/macos_embedded_titlebar.rs` documents for its own copy).
//!
//! Review round 2 (PR #657) found a real bug in the first version of
//! this feature: `install_vibrancy` used to call `[window
//! setContentView: effectView]`, replacing the window's own content
//! view. That is exactly what `winit` 0.30.13's own macOS backend does
//! NOT expect — `WindowDelegate::view()`
//! (`platform_impl::macos::window_delegate.rs:806`) does `unsafe {
//! Retained::cast(self.window().contentView().unwrap()) }`, documented
//! there as "SAFETY: The view inside WinitWindow is always `WinitView`".
//! That accessor backs `windowDidResignKey:`'s own focus-loss handling
//! (`:225`, `self.view().reset_modifiers()`), IME
//! (`set_ime_cursor_area`/`set_ime_allowed`, `:1561`/`:1566`), and the
//! `raw_window_handle` `ns_view` pointer itself (`:1632`/`:1641`/
//! `:1655`). Replacing `contentView` with the vibrancy view would make
//! every one of those treat an `NSVisualEffectView*` as a `WinitView*` —
//! memory corruption, not a clean failure. So this test checks, beyond
//! the structural "is the blur view really there" questions a bare-
//! AppKit test (`mikui-native/tests/macos_vibrancy.rs`) already covers:
//!
//! - `contentView` is the **exact same object** after `apply_vibrancy`
//!   as before it, and so is the `raw_window_handle` `ns_view` pointer —
//!   neither was ever replaced;
//! - the vibrancy view is a *sibling*, found in `contentView.superview`
//!   rather than nested inside a replacement;
//! - **the real regression exercise**: calling `windowDidResignKey:`
//!   directly on the window's own real winit `NSWindowDelegate` — the
//!   exact unchecked-cast call path quoted above — does not crash and
//!   leaves `contentView` untouched. This is deterministic (no real
//!   focus change needed) and would have reliably caught the old bug:
//!   under the old `setContentView:` recipe, `self.view()` there would
//!   have cast an `NSVisualEffectView*` as a `WinitView*`.
//! - ordinary winit-level window operations (`set_inner_size`) still
//!   work afterward without disturbing `contentView`'s identity.
//!
//! No `#[cfg(target_arch = "aarch64")]` restriction: unlike
//! `tests/macos_embedded_titlebar.rs`, nothing here reads an `NSRect`
//! *return value* (the one case needing architecture-aware
//! `objc_msgSend`/`objc_msgSend_stret` dispatch) — every AppKit call
//! below returns an `id`/`NSInteger`/`NSUInteger`/`void`.

#[cfg(target_os = "macos")]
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

    fn class_name_of(object: Id) -> String {
        let class_obj: Id = unsafe { send0(object, sel("class")) };
        let class_name_nsstring: Id = unsafe { NSStringFromClass(class_obj) };
        let class_name_ptr: *const c_char =
            unsafe { send0(class_name_nsstring, sel("UTF8String")) };
        unsafe { CStr::from_ptr(class_name_ptr) }
            .to_string_lossy()
            .into_owned()
    }

    struct Handler {
        failures: Vec<String>,
        ran: bool,
        // Kept alive for the rest of the run (#558 vibrancy review
        // round 14, Finding 2): `__debug_apply_vibrancy` no longer owns
        // the installed view itself — dropping this immediately would
        // remove it right away, before the checks below ever run.
        vibrancy_handle: Option<mikui_native::VibrancyHandle>,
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

            let raw_ns_view = |window: &winit::window::Window| -> Id {
                use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
                let handle = window.window_handle().expect("window_handle");
                match handle.as_raw() {
                    RawWindowHandle::AppKit(h) => h.ns_view.as_ptr().cast(),
                    other => panic!("unexpected raw window handle on macOS: {other:?}"),
                }
            };

            let original_content_view = raw_ns_view(&window);
            let ns_window: Id = unsafe { send0(original_content_view, sel("window")) };
            self.check(
                !ns_window.is_null(),
                "the content view must be installed in a real NSWindow before vibrancy",
            );

            // --- the real production call under test ---------------
            self.vibrancy_handle = mikui_graphics::__debug_apply_vibrancy(&window);

            // --- Finding 1 regression: nothing winit owns was touched ---
            self.check(
                raw_ns_view(&window) == original_content_view,
                "window.window_handle()'s ns_view pointer must be unchanged after \
                 apply_vibrancy — winit's own raw handle must never end up pointing at \
                 the vibrancy view",
            );
            let content_view_after: Id = unsafe { send0(ns_window, sel("contentView")) };
            self.check(
                content_view_after == original_content_view,
                "install_vibrancy must NEVER replace window.contentView — winit's own \
                 WindowDelegate::view() casts it back to WinitView unchecked in several \
                 places (focus-loss handling, IME) and would corrupt memory if it became \
                 something else",
            );

            // --- the vibrancy view must exist as a sibling, behind it ---
            let superview: Id = unsafe { send0(original_content_view, sel("superview")) };
            self.check(
                !superview.is_null(),
                "the content view must have a superview to search for the installed \
                 vibrancy view",
            );
            let siblings: Id = unsafe { send0(superview, sel("subviews")) };
            let sibling_count: NSUInteger = unsafe { send0(siblings, sel("count")) };
            let mut effect_view: Id = std::ptr::null_mut();
            let mut effect_view_index: Option<usize> = None;
            let mut content_view_index: Option<usize> = None;
            for i in 0..sibling_count {
                let candidate: Id = unsafe { send1(siblings, sel("objectAtIndex:"), i) };
                if candidate == original_content_view {
                    content_view_index = Some(i);
                    continue;
                }
                if class_name_of(candidate) == "NSVisualEffectView" {
                    effect_view = candidate;
                    effect_view_index = Some(i);
                }
            }
            self.check(
                !effect_view.is_null(),
                "a new NSVisualEffectView sibling must be installed alongside the content \
                 view",
            );
            if let (Some(ev_idx), Some(cv_idx)) = (effect_view_index, content_view_index) {
                self.check(
                    ev_idx < cv_idx,
                    "the vibrancy view must be ordered BEHIND the content view (lower \
                     subview index) — real rendering must keep landing on top of the blur",
                );
            }

            if !effect_view.is_null() {
                // #558 vibrancy review round 14, Finding 3:
                // `UnderWindowBackground` is only genuinely available
                // from macOS 10.14 onward — on an older OS, production
                // substitutes `Titlebar` instead (round 12/13), so the
                // expectation here must track the real effective-
                // material fallback for the OS this test is actually
                // running on, via the real production pipeline
                // (`__debug_effective_material_raw_value`), not a
                // hardcoded raw value that silently assumed the
                // fallback never fires. `VibrancyState::default()` —
                // `FollowsWindowActiveState` (raw 0) — has no such
                // fallback, so it stays a plain literal.
                let expected_material_raw = mikui_native::__debug_effective_material_raw_value(
                    mikui_native::VibrancyMaterial::default(),
                ) as NSInteger;
                let material: NSInteger = unsafe { send0(effect_view, sel("material")) };
                self.check(
                    material == expected_material_raw,
                    "the production default VibrancyMaterial::UnderWindowBackground must \
                     round-trip onto the real NSVisualEffectView as whatever the real \
                     effective-material fallback resolves to on this OS",
                );
                let state: NSInteger = unsafe { send0(effect_view, sel("state")) };
                self.check(
                    state == 0,
                    "the production default VibrancyState::FollowsWindowActiveState (raw \
                     0) must round-trip onto the real NSVisualEffectView",
                );
            }

            // --- the real regression exercise -----------------------
            // `[[window delegate] windowDidResignKey:nil]` is exactly
            // winit's own focus-loss handler
            // (`window_delegate.rs:225`), which calls `self.view()`
            // (`:806`) — the unchecked `Retained::cast` this whole fix
            // exists to protect. `nil` is a valid argument: that
            // handler never dereferences its `NSNotification` parameter
            // (confirmed by reading the real source, not assumed).
            // Deterministic — no real focus change needed — and would
            // have caught the old `setContentView:`-replacing bug: under
            // that recipe, this call would have cast an
            // `NSVisualEffectView*` as a `WinitView*` and read ivars
            // that don't exist on it.
            let delegate: Id = unsafe { send0(ns_window, sel("delegate")) };
            self.check(
                !delegate.is_null(),
                "a winit-created NSWindow must have its own NSWindowDelegate installed",
            );
            if !delegate.is_null() {
                unsafe {
                    send1::<Id, ()>(delegate, sel("windowDidResignKey:"), std::ptr::null_mut());
                }
            }
            let content_view_after_resign_key: Id = unsafe { send0(ns_window, sel("contentView")) };
            self.check(
                content_view_after_resign_key == original_content_view,
                "contentView identity must survive windowDidResignKey: dispatch — the \
                 exact call path a corrupted contentView would have broken",
            );

            // --- ordinary winit-level operations must still work -----
            let _ = window.request_inner_size(winit::dpi::LogicalSize::new(640.0, 480.0));
            let content_view_after_resize: Id = unsafe { send0(ns_window, sel("contentView")) };
            self.check(
                content_view_after_resize == original_content_view,
                "resizing the window via winit's own API after vibrancy install must not \
                 disturb contentView identity",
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
        vibrancy_handle: None,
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

#[cfg(not(target_os = "macos"))]
fn main() {
    // #558 is macOS-only (see this file's module doc for why) — nothing
    // to exercise on this target, but the test binary still needs to
    // build and exit 0 so `cargo test --workspace` (run on Linux/Windows
    // CI legs too) stays green without special-casing this crate.
}
