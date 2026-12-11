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
//! - `window.contentView` is the exact same object after the call as
//!   before it — **not** replaced. `install_vibrancy` deliberately
//!   never touches `contentView` at all (see `mikui_native::macos`'s
//!   own module doc for why: a host that keeps an unchecked-cast
//!   reference to `contentView`'s concrete type, such as winit's own
//!   `WinitView`, would otherwise see memory corruption the moment
//!   that cast ran against the wrong object);
//! - a new sibling view is installed instead, in the content view's own
//!   `superview`, ordered directly behind it;
//! - that sibling's real class is genuinely `NSVisualEffectView` (not
//!   just "some NSView"), and its `material`/`state` round-trip the
//!   exact values passed in;
//! - the window keeps responding to ordinary operations afterward
//!   (becoming key, resizing) without crashing — the category of
//!   "normal window operation" a broken `contentView` identity would
//!   put at risk.
//!
//! No `#[cfg(target_arch = "aarch64")]` restriction here: unlike
//! `crates/wgpu/tests/macos_embedded_titlebar.rs`, nothing in this file
//! reads an `NSRect` *return value* (the one case needing architecture-
//! aware `objc_msgSend`/`objc_msgSend_stret` dispatch — see
//! `mikui_native::macos`'s own `send0_rect` doc) — `NSRect` only ever
//! appears here as a plain *parameter*, which needs no such split on
//! any architecture.

#[cfg(target_os = "macos")]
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
    // `BOOL`'s representation differs by architecture — real C `bool`
    // on arm64, `signed char` on x86_64 — same split
    // `mikui_native::macos`'s own `ObjcBool` documents.
    #[cfg(target_arch = "aarch64")]
    type ObjcBool = bool;
    #[cfg(not(target_arch = "aarch64"))]
    type ObjcBool = i8;

    #[cfg(target_arch = "aarch64")]
    fn to_objc_bool(value: bool) -> ObjcBool {
        value
    }
    #[cfg(not(target_arch = "aarch64"))]
    fn to_objc_bool(value: bool) -> ObjcBool {
        value as i8
    }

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

    unsafe fn send2<A1, A2, R>(receiver: Id, selector: Sel, a1: A1, a2: A2) -> R {
        let imp = std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel, A1, A2) -> R>(
            objc_msgSend as *const (),
        );
        imp(receiver, selector, a1, a2)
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

    // --- Finding 1 regression: contentView identity must be untouched ---
    let content_view_after: Id = unsafe { send0(window, sel("contentView")) };
    check!(
        content_view_after == original_content_view,
        "install_vibrancy must NEVER replace window.contentView — a host (e.g. winit) \
         may hold an unchecked-cast reference to its concrete type"
    );

    // --- the vibrancy view must exist as a sibling, ordered behind it ---
    let superview: Id = unsafe { send0(original_content_view, sel("superview")) };
    check!(
        !superview.is_null(),
        "the content view must still have a superview to search for the installed \
         vibrancy view"
    );

    fn class_name_of(candidate: Id) -> String {
        let class_obj: Id = unsafe { send0(candidate, sel("class")) };
        let class_name_nsstring: Id = unsafe { NSStringFromClass(class_obj) };
        let class_name_ptr: *const c_char =
            unsafe { send0(class_name_nsstring, sel("UTF8String")) };
        unsafe { CStr::from_ptr(class_name_ptr) }
            .to_string_lossy()
            .into_owned()
    }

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

    check!(
        !effect_view.is_null(),
        "a new NSVisualEffectView sibling must be installed alongside the content view"
    );
    check!(
        content_view_index.is_some(),
        "the original content view must still be among its superview's subviews"
    );
    if let (Some(ev_idx), Some(cv_idx)) = (effect_view_index, content_view_index) {
        check!(
            ev_idx < cv_idx,
            "the vibrancy view must be ordered BEHIND the content view (lower subview \
             index) — real UI must keep rendering on top of the blur"
        );
    }

    let material: NSInteger = unsafe { send0(effect_view, sel("material")) };
    check!(
        material == 7,
        "VibrancyMaterial::Sidebar (raw 7) must round-trip onto the real NSVisualEffectView"
    );

    let state: NSInteger = unsafe { send0(effect_view, sel("state")) };
    check!(
        state == 1,
        "VibrancyState::Active (raw 1) must round-trip onto the real NSVisualEffectView"
    );

    // --- normal window operations must keep working after install ------
    // `makeKeyAndOrderFront:`/`isKeyWindow` is deliberately not asserted
    // on here — a CLI test process may never be frontmost/activated on a
    // CI runner, so `isKeyWindow` can legitimately read false there even
    // though nothing is broken. Still called (not just skipped) so a
    // real crash from a broken contentView identity would still surface.
    unsafe {
        send1::<Id, ()>(window, sel("makeKeyAndOrderFront:"), std::ptr::null_mut());
    }

    let resized_frame = NSRect {
        x: 0.0,
        y: 0.0,
        width: 500.0,
        height: 400.0,
    };
    unsafe {
        send2::<NSRect, ObjcBool, ()>(
            window,
            sel("setFrame:display:"),
            resized_frame,
            to_objc_bool(false),
        );
    }
    let content_view_still_there: Id = unsafe { send0(window, sel("contentView")) };
    check!(
        content_view_still_there == original_content_view,
        "resizing the window after vibrancy install must not disturb contentView identity"
    );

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

#[cfg(not(target_os = "macos"))]
fn main() {
    // Non-macOS legs: nothing to exercise — keeps `cargo test --workspace`
    // green everywhere without special-casing this crate.
}
