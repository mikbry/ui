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
//! `crates/graphics/tests/macos_embedded_titlebar.rs` documents for its own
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
//! `crates/graphics/tests/macos_embedded_titlebar.rs`, nothing in this file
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

    // Same arch split `mikui_native::macos`'s own private `send0_rect`
    // documents: a 4-`f64` struct return is a Homogeneous Floating-point
    // Aggregate on arm64 (plain `objc_msgSend` is correct), but needs the
    // indirect-return `objc_msgSend_stret` entry point everywhere else.
    #[cfg(target_arch = "aarch64")]
    unsafe fn send0_rect(receiver: Id, selector: Sel) -> NSRect {
        send0(receiver, selector)
    }

    #[cfg(not(target_arch = "aarch64"))]
    unsafe fn send0_rect(receiver: Id, selector: Sel) -> NSRect {
        extern "C" {
            fn objc_msgSend_stret();
        }
        let imp = std::mem::transmute::<*const (), unsafe extern "C" fn(*mut NSRect, Id, Sel)>(
            objc_msgSend_stret as *const (),
        );
        let mut out = std::mem::MaybeUninit::<NSRect>::uninit();
        imp(out.as_mut_ptr(), receiver, selector);
        out.assume_init()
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
    // The returned handle is kept alive for the rest of this function
    // (#558 vibrancy review round 14, Finding 2): `install_vibrancy` no
    // longer owns the installed view itself — dropping this handle
    // immediately would remove it right away, which is exactly the
    // bug Finding 2 reports for a caller that discards it.
    let vibrancy_handle = unsafe {
        mikui_native::install_vibrancy(
            original_content_view,
            mikui_native::VibrancyMaterial::Sidebar,
            mikui_native::VibrancyState::Active,
        )
    };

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

    // #558 vibrancy review round 14, Finding 3: `Sidebar` is only
    // genuinely available from macOS 10.11 onward (round 13) — on an
    // older OS, production substitutes `Titlebar` instead, so this
    // test's own expectation must track the *effective* material for
    // the OS it's actually running on, via the real production
    // fallback pipeline (`__debug_effective_material_raw_value`), not
    // a hardcoded raw value that silently assumed the fallback never
    // fires.
    let expected_material_raw =
        mikui_native::__debug_effective_material_raw_value(mikui_native::VibrancyMaterial::Sidebar)
            as NSInteger;
    let material: NSInteger = unsafe { send0(effect_view, sel("material")) };
    check!(
        material == expected_material_raw,
        "VibrancyMaterial::Sidebar must round-trip onto the real NSVisualEffectView as \
         whatever the real effective-material fallback resolves to on this OS"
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

    // --- Finding 3 regression (#558 round 11): the vibrancy view must
    // track its *target*'s own frame on resize, not the target's
    // superview's. A fixed-width sidebar inside a window that otherwise
    // grows is exactly the case the old autoresizing-mask recipe (width
    // + height both flexible, relative to the common superview) got
    // wrong: the sidebar itself stays the same width (its own
    // autoresizing mask has no width-flexible bit), but the old recipe's
    // effect view stretched with the superview regardless, drifting the
    // blur into the content beside the sidebar. ---
    const NS_VIEW_HEIGHT_SIZABLE: NSUInteger = 1 << 4;

    let sidebar: Id = unsafe { send0(class("NSView"), sel("alloc")) };
    let sidebar_frame = NSRect {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 400.0,
    };
    let sidebar: Id = unsafe { send1(sidebar, sel("initWithFrame:"), sidebar_frame) };
    unsafe {
        // Height-flexible only — never width-flexible — so this sidebar
        // keeps its own 100pt width no matter how much wider the window
        // (and so `original_content_view`, its own superview) grows.
        send1::<NSUInteger, ()>(sidebar, sel("setAutoresizingMask:"), NS_VIEW_HEIGHT_SIZABLE);
        send1::<Id, ()>(original_content_view, sel("addSubview:"), sidebar);
    }
    // Kept alive alongside `vibrancy_handle` above, same reasoning.
    let sidebar_vibrancy_handle = unsafe {
        mikui_native::install_vibrancy(
            sidebar,
            mikui_native::VibrancyMaterial::Sidebar,
            mikui_native::VibrancyState::Active,
        )
    };

    let sidebar_effect_view: Id = {
        let siblings: Id = unsafe { send0(original_content_view, sel("subviews")) };
        let count: NSUInteger = unsafe { send0(siblings, sel("count")) };
        let mut found: Id = std::ptr::null_mut();
        for i in 0..count {
            let candidate: Id = unsafe { send1(siblings, sel("objectAtIndex:"), i) };
            if candidate != sidebar && class_name_of(candidate) == "NSVisualEffectView" {
                found = candidate;
            }
        }
        found
    };
    check!(
        !sidebar_effect_view.is_null(),
        "install_vibrancy against the sidebar must install its own NSVisualEffectView \
         sibling inside the sidebar's own superview"
    );

    let wider_frame = NSRect {
        x: 0.0,
        y: 0.0,
        width: 900.0,
        height: 400.0,
    };
    unsafe {
        send2::<NSRect, ObjcBool, ()>(
            window,
            sel("setFrame:display:"),
            wider_frame,
            to_objc_bool(true),
        );
        // `setFrame:display:` schedules a redraw but not necessarily a
        // synchronous Auto Layout pass — force one now so the frames
        // read back below reflect the resize, not a stale pre-resize
        // layout (Apple's own recommended pattern for reading geometry
        // right after a resize in a test).
        send0::<()>(original_content_view, sel("layoutSubtreeIfNeeded"));
    }

    let sidebar_frame_after: NSRect = unsafe { send0_rect(sidebar, sel("frame")) };
    // `check!`'s own `if !($cond)` would otherwise negate a `<` comparison
    // directly (`clippy::neg_cmp_op_on_partial_ord`, since `f64` is only
    // `PartialOrd`) — pre-computing the bool here sidesteps that, since
    // negating an already-`bool` value isn't the same pattern.
    let sidebar_kept_its_width = (sidebar_frame_after.width - 100.0).abs() < 0.5;
    check!(
        sidebar_kept_its_width,
        "the sidebar's own fixed-width autoresizing mask must keep its width at ~100pt \
         after the window widens — this is the test's own precondition, not the fix \
         under test"
    );

    if !sidebar_effect_view.is_null() {
        let effect_frame_after: NSRect = unsafe { send0_rect(sidebar_effect_view, sel("frame")) };
        let effect_view_tracked_the_sidebars_width =
            (effect_frame_after.width - sidebar_frame_after.width).abs() < 0.5;
        check!(
            effect_view_tracked_the_sidebars_width,
            "after the window widens, the vibrancy view's own width must track the \
             sidebar's real (still ~100pt) width, not grow with the window — got \
             effect width vs sidebar width"
        );
    }

    // --- Finding 2 regression (#558 round 14): dropping a
    // VibrancyHandle must actually remove its NSVisualEffectView, and
    // reinstalling afterward must not leave a second one behind. ---
    fn effect_view_count_among(superview_subviews_owner: Id) -> usize {
        let siblings: Id = unsafe { send0(superview_subviews_owner, sel("subviews")) };
        let count: NSUInteger = unsafe { send0(siblings, sel("count")) };
        (0..count)
            .filter(|&i| {
                let candidate: Id = unsafe { send1(siblings, sel("objectAtIndex:"), i) };
                class_name_of(candidate) == "NSVisualEffectView"
            })
            .count()
    }

    let sidebar_effect_view_ptr =
        mikui_native::__debug_vibrancy_handle_effect_view_ptr(&sidebar_vibrancy_handle);
    check!(
        sidebar_effect_view_ptr == sidebar_effect_view as usize,
        "the handle's own tracked effect view must be the exact same object the earlier \
         subview scan found"
    );
    check!(
        effect_view_count_among(original_content_view) == 1,
        "exactly one NSVisualEffectView must exist in the sidebar's superview before removal"
    );

    drop(sidebar_vibrancy_handle);

    check!(
        effect_view_count_among(original_content_view) == 0,
        "dropping a VibrancyHandle must remove its NSVisualEffectView from the \
         superview — an orphaned effect view here means a caller that tears down the \
         view vibrancy was installed against (while keeping the window open) would \
         leak it forever"
    );

    // Reinstalling against the same (not torn down) sidebar afterward
    // must leave exactly one effect view, not stack a second one on
    // top of a leaked first.
    let reinstalled_handle = unsafe {
        mikui_native::install_vibrancy(
            sidebar,
            mikui_native::VibrancyMaterial::Sidebar,
            mikui_native::VibrancyState::Active,
        )
    };
    check!(
        effect_view_count_among(original_content_view) == 1,
        "reinstalling vibrancy against the same target after a proper removal must \
         leave exactly one NSVisualEffectView, never two"
    );

    // --- the reviewer's own exact scenario: the TARGET itself is torn
    // down (removed from its superview) while its window stays open,
    // before the handle is ever dropped — not just the handle dropped
    // against a still-attached target, which is a strictly easier case.
    // `pin_edges_to_target`'s constraints reference `sidebar` directly;
    // removing it first exercises constraint teardown with the
    // constrained *target* gone, not just the constrained effect view.
    unsafe {
        send0::<()>(sidebar, sel("removeFromSuperview"));
    }
    drop(reinstalled_handle);
    check!(
        effect_view_count_among(original_content_view) == 0,
        "dropping a VibrancyHandle after its own target was already removed from the \
         superview (the reviewer's exact reported scenario) must still cleanly remove \
         the effect view and must not crash"
    );

    // Recreate a brand new sidebar (not the removed one) and install
    // vibrancy against it: must leave exactly one effect view, not a
    // second one stacked on an orphan the old (pre-handle) code would
    // have left behind.
    let new_sidebar: Id = unsafe { send0(class("NSView"), sel("alloc")) };
    let new_sidebar: Id = unsafe { send1(new_sidebar, sel("initWithFrame:"), sidebar_frame) };
    let new_sidebar_handle = unsafe {
        send1::<Id, ()>(original_content_view, sel("addSubview:"), new_sidebar);
        mikui_native::install_vibrancy(
            new_sidebar,
            mikui_native::VibrancyMaterial::Sidebar,
            mikui_native::VibrancyState::Active,
        )
    };
    check!(
        effect_view_count_among(original_content_view) == 1,
        "installing vibrancy against a brand new sidebar, after the old one was torn \
         down and its handle dropped, must leave exactly one NSVisualEffectView — the \
         reviewer's own \"recreating the sidebar\" complaint"
    );
    drop(new_sidebar_handle);
    check!(
        effect_view_count_among(original_content_view) == 0,
        "the recreated sidebar's own handle drop must remove its effect view too"
    );

    // `vibrancy_handle` (installed against `original_content_view`
    // itself, in *its* superview) is still alive here and is dropped
    // naturally at the end of `main` along with everything else —
    // nothing left to additionally assert about it beyond what the
    // checks above already cover for the sidebar case.
    drop(vibrancy_handle);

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
