//! Real-AppKit structural verification for #557's embedded-traffic-lights
//! window chrome, macOS only.
//!
//! `harness = false` (see `Cargo.toml`): libtest runs each `#[test]` on a
//! spawned worker thread, never the process's real main thread, and a
//! real `NSWindow`/winit event loop is only safe to drive from there —
//! same reasoning as `crates/native/tests/macos_appkit.rs`. This file is
//! its own `fn main()`, run directly as the test binary's entry point,
//! which libtest's harness guarantees stays the process main thread.
//!
//! This drives a real winit event loop long enough to create several
//! real `NSWindow`s and inspects each with hand-written Objective-C FFI
//! (no external crates — same `objc_msgSend`/`sel_registerName` approach
//! `mikui-native` (#555) uses, duplicated here in miniature rather than
//! depended on, since `mikui-native`'s own FFI helpers are private and
//! scoped to menu/tray):
//!
//! - **`embedded`**, through `mikui_graphics`'s own production window-creation
//!   path (the `#[doc(hidden)]` `__debug_embedded_titlebar_window_attributes`
//!   seam — the exact `WindowAttributes` a `WgpuApp` with `embedded_titlebar`
//!   armed would request, not a reimplementation of the flag combination):
//!   asserts the recipe actually lands and the buttons survive.
//! - **`titlebar_hidden`**, built directly with
//!   `WindowAttributesExtMacOS::with_titlebar_hidden(true)` instead of the
//!   production recipe: reproduces the issue's own documented reason this
//!   implementation avoids that flag — asserts `Titled` is gone and the
//!   close button is nil, i.e. the buttons are actually removed, not just
//!   repositioned.
//! - **`decorations_false`**, the production recipe with `.with_decorations
//!   (false)` appended: asserts `Titled` is gone here too, confirming
//!   winit's own `WindowAttributesExtMacOS` doc note ("properties dealing
//!   with the titlebar will be overwritten by `with_decorations`") in the
//!   one way that is actually load-bearing for this crate — `decorations`
//!   must stay `true` (winit's own default, never touched by this crate's
//!   `window_attributes`), independent of *when* `with_decorations` is
//!   called relative to the titlebar flags; winit 0.30.13's own
//!   `with_decorations` is a plain field setter; the real mechanism is
//!   `platform_impl::macos::window_delegate` reading `attrs.decorations`
//!   at window-creation time, not any later call clearing earlier ones.
//! - **`decorations_true`**, the production recipe with `.with_decorations
//!   (true)` appended (a no-op value, matching the default): asserts the
//!   recipe survives, demonstrating that call *order* genuinely does not
//!   matter here — only the final `decorations` value does.
//!
//! Every assertion checks real, observed `NSWindow` state — never just
//! "the call didn't crash" or "the flag field round-trips" (the gap a
//! prior version of this crate's own unit test
//! `window_attributes_builds_with_embedded_titlebar_on_macos` left open,
//! since `WindowAttributes`'s macOS `platform_specific` fields are
//! private to winit and have no public getter). It does not prove "no
//! visible titlebar bar" at the pixel level — titlebar chrome is layer-
//! and visual-effect-backed, so an offscreen bitmap capture of it would
//! not reliably reflect the real compositor output either — but it does
//! prove the three flags actually land on the real `embedded` window
//! (`styleMask` keeps `Titled`/`Closable` and gains
//! `FullSizeContentView`, `titlebarAppearsTransparent` is `YES`,
//! `titleVisibility` is `NSWindowTitleHidden`), that its traffic-light
//! buttons (close/miniaturize/zoom) all survive and stay visible, that
//! its content view really extends under the titlebar (`contentView`
//! taller than `contentLayoutRect`), and — via the two negative controls
//! above — that the specific failure modes this implementation was
//! designed to avoid are real and actually reproduce on this winit
//! version when deliberately triggered.
//!
//! Gated to `aarch64` specifically (not just `target_os = "macos"`): the
//! plain `objc_msgSend` message-send helpers below assume the receiver's
//! `BOOL` return is a real `bool` and that a 4-`f64` `NSRect` returns in
//! registers — both true on arm64, but a struct that size returned by
//! value on x86_64 needs the separate `objc_msgSend_stret` entry point
//! (see `mikui_native::macos`'s own `ObjcBool`/send-helper docs for the
//! x86_64 split this file deliberately does not carry). Every macOS
//! target mikui actually ships for today is arm64; the non-aarch64
//! fallback below keeps `cargo test --workspace` green on any x86_64 leg
//! without asserting anything there.

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn main() {
    use std::ffi::{c_char, c_void, CString};

    use winit::application::ApplicationHandler;
    use winit::event::WindowEvent;
    use winit::event_loop::{ActiveEventLoop, EventLoop};
    use winit::platform::macos::WindowAttributesExtMacOS;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use winit::window::{WindowAttributes, WindowId};

    // --- minimal hand-written objc FFI -----------------------------
    // Mirrors `mikui_native::macos`'s own `send0`/`send1`/`sel` helpers
    // in miniature — see this file's module doc for why this is its own
    // small copy rather than a dependency on that crate's private
    // internals.
    type Id = *mut c_void;
    type Sel = *const c_void;
    #[allow(non_camel_case_types)]
    type NSUInteger = usize;
    #[allow(non_camel_case_types)]
    type NSInteger = isize;
    // `BOOL` is a real C `bool` on arm64 — see this file's module doc.
    type ObjcBool = bool;

    extern "C" {
        fn sel_registerName(name: *const c_char) -> Sel;
        /// Declared with zero parameters deliberately — never called
        /// through this declaration directly (a variadic call would be
        /// wrong on arm64). Every real call transmutes its address to
        /// the exact `extern "C" fn(Id, Sel, ..) -> R` signature needed.
        fn objc_msgSend();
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

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NSRect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    }

    // `NSWindowStyleMask` bits (`AppKit/NSWindow.h`) — confirmed against
    // winit's own `platform_impl::macos::window_delegate`, which builds
    // its default (non-`titlebar_hidden`, `decorations == true`) mask
    // from exactly `Titled | Closable | Miniaturizable | Resizable` and
    // ORs in `FullSizeContentView` separately when that flag is set; the
    // `Borderless | Resizable | Miniaturizable` mask (no `Titled`, no
    // `Closable`) is used instead whenever `titlebar_hidden` is set, or
    // `decorations` is `false`.
    const NS_WINDOW_STYLE_MASK_TITLED: NSUInteger = 1 << 0;
    const NS_WINDOW_STYLE_MASK_CLOSABLE: NSUInteger = 1 << 1;
    const NS_WINDOW_STYLE_MASK_FULL_SIZE_CONTENT_VIEW: NSUInteger = 1 << 15;
    // `NSWindowTitleVisibility.NSWindowTitleHidden`.
    const NS_WINDOW_TITLE_HIDDEN: NSInteger = 1;
    // `NSWindowButton`: close/miniaturize/zoom, the three traffic lights.
    const NS_WINDOW_CLOSE_BUTTON: NSUInteger = 0;
    const NS_WINDOW_MINIATURIZE_BUTTON: NSUInteger = 1;
    const NS_WINDOW_ZOOM_BUTTON: NSUInteger = 2;
    const TRAFFIC_LIGHT_BUTTONS: [(&str, NSUInteger); 3] = [
        ("close", NS_WINDOW_CLOSE_BUTTON),
        ("miniaturize", NS_WINDOW_MINIATURIZE_BUTTON),
        ("zoom", NS_WINDOW_ZOOM_BUTTON),
    ];

    /// Real, observed state of one live `NSWindow`, read fresh via
    /// `objc_msgSend` — never cached across windows.
    struct WindowState {
        style_mask: NSUInteger,
        titlebar_transparent: bool,
        title_visibility: NSInteger,
        /// `(present, visible)` per [`TRAFFIC_LIGHT_BUTTONS`] entry.
        buttons: [(bool, bool); 3],
        content_extends_under_titlebar: bool,
    }

    unsafe fn inspect(ns_window: Id) -> WindowState {
        let style_mask: NSUInteger = send0(ns_window, sel("styleMask"));
        let titlebar_transparent: ObjcBool = send0(ns_window, sel("titlebarAppearsTransparent"));
        let title_visibility: NSInteger = send0(ns_window, sel("titleVisibility"));

        let mut buttons = [(false, false); 3];
        for (i, (_name, button)) in TRAFFIC_LIGHT_BUTTONS.iter().enumerate() {
            let handle: Id = send1(ns_window, sel("standardWindowButton:"), *button);
            let present = !handle.is_null();
            let visible = present && {
                let hidden: ObjcBool = send0(handle, sel("isHidden"));
                !hidden
            };
            buttons[i] = (present, visible);
        }

        let content_view: Id = send0(ns_window, sel("contentView"));
        let content_extends_under_titlebar = if content_view.is_null() {
            false
        } else {
            let content_frame: NSRect = send0(content_view, sel("frame"));
            let content_layout_rect: NSRect = send0(ns_window, sel("contentLayoutRect"));
            content_frame.height > content_layout_rect.height
        };

        WindowState {
            style_mask,
            titlebar_transparent,
            title_visibility,
            buttons,
            content_extends_under_titlebar,
        }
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

        fn create_and_inspect(
            &mut self,
            event_loop: &ActiveEventLoop,
            attrs: WindowAttributes,
        ) -> WindowState {
            let window = event_loop
                .create_window(attrs)
                .expect("event_loop.create_window must succeed on a real macOS run loop");
            let handle = window.window_handle().expect("window_handle");
            let ns_view: Id = match handle.as_raw() {
                RawWindowHandle::AppKit(h) => h.ns_view.as_ptr().cast(),
                other => panic!("unexpected raw window handle on macOS: {other:?}"),
            };
            let ns_window: Id = unsafe { send0(ns_view, sel("window")) };
            self.check(
                !ns_window.is_null(),
                "the content view must be installed in a real NSWindow",
            );
            unsafe { inspect(ns_window) }
        }
    }

    impl ApplicationHandler for Handler {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            if self.ran {
                return;
            }
            self.ran = true;

            // --- the real recipe ----------------------------------
            let embedded = self.create_and_inspect(
                event_loop,
                mikui_graphics::__debug_embedded_titlebar_window_attributes(),
            );
            self.check(
                embedded.style_mask & NS_WINDOW_STYLE_MASK_TITLED != 0,
                "embedded: styleMask must keep Titled — losing it would remove the \
                 traffic-light buttons entirely, the with_titlebar_hidden failure mode \
                 this implementation avoids (see the `titlebar_hidden` control below)",
            );
            self.check(
                embedded.style_mask & NS_WINDOW_STYLE_MASK_CLOSABLE != 0,
                "embedded: styleMask must keep Closable",
            );
            self.check(
                embedded.style_mask & NS_WINDOW_STYLE_MASK_FULL_SIZE_CONTENT_VIEW != 0,
                "embedded: styleMask must gain FullSizeContentView (with_fullsize_content_view)",
            );
            self.check(
                embedded.titlebar_transparent,
                "embedded: titlebarAppearsTransparent must be YES (with_titlebar_transparent)",
            );
            self.check(
                embedded.title_visibility == NS_WINDOW_TITLE_HIDDEN,
                "embedded: titleVisibility must be NSWindowTitleHidden (with_title_hidden)",
            );
            for (i, (name, _button)) in TRAFFIC_LIGHT_BUTTONS.iter().enumerate() {
                let (present, visible) = embedded.buttons[i];
                self.check(
                    present,
                    format!(
                        "embedded: the {name} button must still exist — titlebar_hidden \
                         would have removed it"
                    ),
                );
                self.check(
                    !present || visible,
                    format!(
                        "embedded: the {name} button must not be hidden — it should stay \
                         visible, just embedded"
                    ),
                );
            }
            self.check(
                embedded.content_extends_under_titlebar,
                "embedded: the content view must extend under the titlebar strip \
                 (fullsize_content_view) — contentView.frame taller than \
                 window.contentLayoutRect",
            );

            // --- control: with_titlebar_hidden(true) --------------
            // Reproduces the issue's own documented reason this crate
            // avoids this flag: it does not just hide the bar, it drops
            // `Titled`/`Closable` from the style mask entirely, taking
            // the traffic-light buttons down with it.
            let titlebar_hidden = self.create_and_inspect(
                event_loop,
                winit::window::Window::default_attributes().with_titlebar_hidden(true),
            );
            self.check(
                titlebar_hidden.style_mask & NS_WINDOW_STYLE_MASK_TITLED == 0,
                "titlebar_hidden control: styleMask must NOT keep Titled — if this \
                 fails, with_titlebar_hidden no longer behaves the way this \
                 implementation's choice to avoid it assumes, on this winit version",
            );
            let (close_present, _) = titlebar_hidden.buttons[0];
            self.check(
                !close_present,
                "titlebar_hidden control: the close button must be gone, confirming \
                 the failure mode this implementation avoids is real on this winit \
                 version",
            );

            // --- control: production recipe + with_decorations(false) --
            // winit's own `WindowAttributesExtMacOS` doc warns titlebar
            // properties are "overwritten by with_decorations" — the real
            // mechanism (confirmed by reading winit 0.30.13's source) is
            // that `platform_impl::macos::window_delegate` picks the
            // Borderless style mask whenever `decorations == false`,
            // independent of when `with_decorations` was called relative
            // to the titlebar flags. This control proves the *value*
            // (not the call order) is what matters.
            let decorations_false = self.create_and_inspect(
                event_loop,
                mikui_graphics::__debug_embedded_titlebar_window_attributes()
                    .with_decorations(false),
            );
            self.check(
                decorations_false.style_mask & NS_WINDOW_STYLE_MASK_TITLED == 0,
                "decorations_false control: styleMask must NOT keep Titled — \
                 decorations=false must defeat the recipe regardless of call order",
            );

            // --- control: production recipe + with_decorations(true) ---
            // `true` is winit's own default and the value this crate's
            // `window_attributes` always leaves it at — appending a
            // same-value call afterward must be a true no-op, confirming
            // call *order* was never the real hazard.
            let decorations_true = self.create_and_inspect(
                event_loop,
                mikui_graphics::__debug_embedded_titlebar_window_attributes()
                    .with_decorations(true),
            );
            self.check(
                decorations_true.style_mask & NS_WINDOW_STYLE_MASK_FULL_SIZE_CONTENT_VIEW != 0,
                "decorations_true control: appending with_decorations(true) (the \
                 default, unchanged) must not undo FullSizeContentView",
            );
            self.check(
                decorations_true.titlebar_transparent,
                "decorations_true control: appending with_decorations(true) must not \
                 undo titlebarAppearsTransparent",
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
        println!("macos_embedded_titlebar: all checks passed");
    } else {
        eprintln!(
            "macos_embedded_titlebar: {} check(s) failed:",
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
    // #557 is macOS/aarch64-only (see this file's module doc for why) —
    // nothing to exercise on any other target, but the test binary still
    // needs to build and exit 0 so `cargo test --workspace` (run on
    // Linux/Windows/x86_64 CI legs too) stays green without special-
    // casing this crate, matching `crates/native/tests/macos_appkit.rs`'s
    // own fallback.
}
