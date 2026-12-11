//! Real-AppKit integration smoke for [`mikui_native::install_vibrancy`]
//! (#558), macOS only.
//!
//! `harness = false` (see `Cargo.toml`), same reasoning as
//! `tests/macos_appkit.rs`: libtest runs each `#[test]` on a spawned
//! worker thread, never the process's real main thread, and
//! `install_vibrancy` — like `install_menu_bar`/`install_status_item` —
//! asserts it is running on the real one.
//!
//! This builds a real `NSWindow` directly via hand-written Objective-C
//! FFI (no external crates, no winit — the same `objc_msgSend`/
//! `sel_registerName` approach `mikui-native` itself uses, duplicated
//! here in miniature rather than depended on, since the crate's own FFI
//! helpers are private — same reasoning
//! `crates/wgpu/tests/macos_embedded_titlebar.rs` documents for its own
//! copy), then calls the real public `mikui_native::install_vibrancy`
//! and inspects the window's resulting real AppKit state — never just
//! "the call didn't crash":
//!
//! - the window's `contentView` is actually replaced (a different
//!   object, not the original content view mutated in place);
//! - its class is really `NSVisualEffectView` (not just "some NSView");
//! - `material`/`state` round-trip the exact values passed in;
//! - the original content view survives as the vibrancy view's one
//!   subview — the step that keeps real UI rendering on top of the
//!   blur instead of being replaced by it.
//!
//! Gated to `aarch64` specifically (not just `target_os = "macos"`):
//! this file passes a real `NSRect` by value, which on arm64 is a
//! Homogeneous Floating-point Aggregate that passes/returns entirely in
//! `V0`-`V3` under AAPCS64 — true on arm64, not on x86_64 (which needs
//! the separate `objc_msgSend_stret` entry point for a struct return
//! that size). Every macOS target mikui actually ships for today is
//! arm64 — see `mikui_native::macos`'s own `ObjcBool`/send-helper docs
//! for the same split.

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn main() {
    use std::ffi::{c_char, c_void, CStr, CString};

    type Id = *mut c_void;
    type Sel = *const c_void;
    #[allow(non_camel_case_types)]
    type NSInteger = isize;
    #[allow(non_camel_case_types)]
    type NSUInteger = usize;
    #[allow(non_camel_case_types)]
    type CGFloat = f64;
    // `BOOL` is a real C `bool` on arm64 — see this file's module doc.
    type ObjcBool = bool;

    extern "C" {
        fn objc_getClass(name: *const c_char) -> Id;
        fn sel_registerName(name: *const c_char) -> Sel;
        /// Declared with zero parameters deliberately — never called
        /// through this declaration directly (a variadic call would be
        /// wrong on arm64). Every real call transmutes its address to
        /// the exact `extern "C" fn(Id, Sel, ..) -> R` signature needed.
        fn objc_msgSend();
        /// A bare `Class` object doesn't respond to a plain `-name`
        /// message in the modern runtime (that's a `doesNotRecognizeSelector:`
        /// crash, confirmed empirically) — `NSStringFromClass` is the
        /// real way to turn one into a readable `NSString`.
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

    unsafe fn send4<A1, A2, A3, A4, R>(
        receiver: Id,
        selector: Sel,
        a1: A1,
        a2: A2,
        a3: A3,
        a4: A4,
    ) -> R {
        let imp = std::mem::transmute::<
            *const (),
            unsafe extern "C" fn(Id, Sel, A1, A2, A3, A4) -> R,
        >(objc_msgSend as *const ());
        imp(receiver, selector, a1, a2, a3, a4)
    }

    fn sel(name: &str) -> Sel {
        let c = CString::new(name).expect("selector name must not contain NUL");
        unsafe { sel_registerName(c.as_ptr()) }
    }

    fn class(name: &str) -> Id {
        let c = CString::new(name).expect("class name must not contain NUL");
        let cls = unsafe { objc_getClass(c.as_ptr()) };
        assert!(!cls.is_null(), "AppKit class {name:?} not found");
        cls
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NSRect {
        x: CGFloat,
        y: CGFloat,
        width: CGFloat,
        height: CGFloat,
    }

    let mut failures: Vec<String> = Vec::new();
    macro_rules! check {
        ($cond:expr, $msg:expr) => {
            if !($cond) {
                failures.push(format!("{} ({})", $msg, stringify!($cond)));
            }
        };
    }

    // `NSWindow` creation needs the process's window-server connection
    // already established — a side effect of `NSApplication
    // .sharedApplication` (see `mikui_native::macos::install_status_item`'s
    // own comment on the identical requirement for `NSStatusBar`).
    let _app: Id = unsafe { send0(class("NSApplication"), sel("sharedApplication")) };

    const NS_WINDOW_STYLE_MASK_TITLED: NSUInteger = 1 << 0;
    const NS_BACKING_STORE_BUFFERED: NSUInteger = 2;

    let window: Id = unsafe { send0(class("NSWindow"), sel("alloc")) };
    let content_rect = NSRect {
        x: 0.0,
        y: 0.0,
        width: 300.0,
        height: 200.0,
    };
    let window: Id = unsafe {
        send4(
            window,
            sel("initWithContentRect:styleMask:backing:defer:"),
            content_rect,
            NS_WINDOW_STYLE_MASK_TITLED,
            NS_BACKING_STORE_BUFFERED,
            to_objc_bool(false),
        )
    };
    assert!(
        !window.is_null(),
        "NSWindow initWithContentRect:styleMask:backing:defer: must succeed"
    );

    let original_content_view: Id = unsafe { send0(window, sel("contentView")) };
    assert!(
        !original_content_view.is_null(),
        "a freshly initialized NSWindow must already have a contentView"
    );

    // --- the real call under test ------------------------------------
    unsafe {
        mikui_native::install_vibrancy(
            original_content_view,
            mikui_native::VibrancyMaterial::Sidebar,
            mikui_native::VibrancyState::Active,
        );
    }

    let new_content_view: Id = unsafe { send0(window, sel("contentView")) };
    check!(
        !new_content_view.is_null(),
        "the window must still have a contentView after install_vibrancy"
    );
    check!(
        new_content_view != original_content_view,
        "contentView must be replaced by a new vibrancy view, not mutated in place"
    );

    let class_obj: Id = unsafe { send0(new_content_view, sel("class")) };
    let class_name_nsstring: Id = unsafe { NSStringFromClass(class_obj) };
    let class_name_ptr: *const c_char = unsafe { send0(class_name_nsstring, sel("UTF8String")) };
    let class_name = unsafe { CStr::from_ptr(class_name_ptr) }
        .to_string_lossy()
        .into_owned();
    check!(
        class_name == "NSVisualEffectView",
        format!("contentView's real class must be NSVisualEffectView, got {class_name:?}")
    );

    let material: NSInteger = unsafe { send0(new_content_view, sel("material")) };
    check!(
        material == 7,
        "VibrancyMaterial::Sidebar (raw 7) must round-trip onto the real NSVisualEffectView"
    );

    let state: NSInteger = unsafe { send0(new_content_view, sel("state")) };
    check!(
        state == 1,
        "VibrancyState::Active (raw 1) must round-trip onto the real NSVisualEffectView"
    );

    let subviews: Id = unsafe { send0(new_content_view, sel("subviews")) };
    let subview_count: NSUInteger = unsafe { send0(subviews, sel("count")) };
    check!(
        subview_count == 1,
        "the vibrancy view must carry exactly the original content view as its one subview"
    );
    let first_subview: Id = unsafe { send1(subviews, sel("objectAtIndex:"), 0usize) };
    check!(
        first_subview == original_content_view,
        "the original content view must survive, re-added as the vibrancy view's subview"
    );

    fn to_objc_bool(value: bool) -> ObjcBool {
        value
    }

    if failures.is_empty() {
        println!("macos_vibrancy: all checks passed");
    } else {
        eprintln!("macos_vibrancy: {} check(s) failed:", failures.len());
        for failure in &failures {
            eprintln!("  - {failure}");
        }
        std::process::exit(1);
    }
}

#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
fn main() {
    // Non-aarch64 (or non-macOS) legs: nothing to exercise — keeps
    // `cargo test --workspace` green everywhere without special-casing
    // this crate. See this file's own module doc for why aarch64
    // specifically.
}
