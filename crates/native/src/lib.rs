//! Native OS menu bar + tray icon (#555) and window vibrancy (#558),
//! macOS first. The opt-in macOS `appkit::AppKitWindow`
//! API also provides a renderer-independent window owner.
//!
//! **Zero external dependencies on macOS and Linux**; on Windows, the
//! `windows` crates, for [`system_text`], which on Linux loads fontconfig,
//! FreeType and HarfBuzz at run time. No `muda`, no `tray-icon`, no `objc2`,
//! no `cacao`, no `window-vibrancy` — the macOS backend (a private
//! `macos` module, cfg-gated in) hand-writes the Objective-C
//! message-send ABI directly (`objc_msgSend`, manual class/selector
//! lookup via `objc_getClass`/`sel_registerName`, manual retain/release),
//! informed by reading `objc2-app-kit`'s, `muda`'s, and (for
//! [`install_vibrancy`]) `window-vibrancy`'s own sources only as a
//! *correctness reference* for selector signatures and
//! memory-management conventions — this crate depends on none of them.
//!
//! A private `model` module (re-exported at the crate root) is the
//! platform-agnostic menu/tray/vibrancy shape: [`MenuBar`], [`Menu`],
//! [`MenuItem`], [`StatusItem`], [`VibrancyMaterial`], [`VibrancyState`].
//! It compiles, and is fully unit-testable, on every target. The model's
//! functions ([`install_menu_bar`], [`install_status_item`], [`poll_actions`],
//! [`install_vibrancy`]) compile off macOS to documented
//! no-ops (a private `stub` module) rather than being `cfg`-gated out,
//! so calling code never needs a `#[cfg(target_os = "macos")]` of its
//! own.
//!
//! # Installing before (or instead of) replacing a host's own menu
//!
//! [`install_menu_bar`] replaces the process's entire `NSApplication`
//! main menu. If the host already created one — notably, `winit`'s
//! macOS backend installs its own default menu bar (About/Hide/Quit)
//! from inside `applicationDidFinishLaunching:`, which runs the moment
//! its event loop starts — calling [`install_menu_bar`] *before* that
//! point gets silently overwritten the instant the host's own default
//! menu installs afterwards. Call it only after that point (e.g. from a
//! `winit::application::ApplicationHandler::resumed` callback, which
//! fires after `applicationDidFinishLaunching:`), or disable the host's
//! own default menu first (`winit`'s
//! `EventLoopBuilderExtMacOS::with_default_menu(false)`).
//!
//! Replacing the menu bar also replaces whatever `Cmd+Q` was wired to.
//! Add a `MenuItem` with a `q` + `Command` [`KeyEquivalent`] to an app
//! menu and act on its id from [`poll_actions`] (e.g. by exiting the
//! event loop) if the app should keep a Quit shortcut.
//!
//! # Copy and Select all
//!
//! [`MenuItem::copy`] and [`MenuItem::select_all`] are not reported like other
//! items. On macOS they send the platform's commands down the responder chain,
//! and are enabled only while something there answers: an owned AppKit window
//! with an owner of its content does. The menu takes the item's key, so in a
//! window that does not answer the key does nothing.
//!
//! # Action delivery
//!
//! A menu item's [`MenuItem::id`] (and nothing else — no callback
//! closures) is reported through [`poll_actions`] when the item is
//! clicked. Poll it on whatever cadence the host already uses to drain
//! other pending work (a redraw tick, an idle-loop pass, …); see that
//! function's own doc for why this crate does not call back into host
//! code directly.
//!
//! # Traffic lights (close/minimize/zoom)
//!
//! AppKit provides the standard traffic-light buttons on titled windows.
//! The "embedded" look (no separate
//! opaque titlebar bar, buttons sitting directly in the content view,
//! #557) is covered by `mikui-graphics`'s own `Mikui::with_embedded_titlebar`
//! instead, since winit's own `WindowAttributesExtMacOS` flags
//! (`with_fullsize_content_view` + `with_titlebar_transparent` +
//! `with_title_hidden`) turned out sufficient — no FFI needed here.
//! Verified against a real `NSWindow`, not just "the flags compile", by
//! `crates/graphics/tests/macos_embedded_titlebar.rs`. Custom traffic-light
//! *repositioning*/inset (moving the buttons off
//! their default spot) is a separate, still-unimplemented concern,
//! explicitly out of #557's own scope too.

#[cfg(target_os = "macos")]
pub mod appkit_platform;
#[doc(hidden)]
pub mod loop_parts;
/// The keys of a Mac keyboard by their virtual key codes.
#[cfg(target_os = "macos")]
pub mod mac_keys;
/// AppKit text input for a window of winit.
#[cfg(all(feature = "winit", target_os = "macos"))]
#[doc(hidden)]
pub mod macos_ime;
mod model;
/// The end of an input method session on Wayland, for a window of winit.
#[cfg(all(feature = "winit", target_os = "linux"))]
#[doc(hidden)]
pub mod wayland_ime;
/// What a window of winit reports, in neutral types.
#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
pub mod winit_events;
/// The loop of winit for an app that asks for its one window itself.
#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
pub mod winit_loop;
#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
pub mod winit_platform;
/// A window of winit as the neutral window contract.
#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
pub mod winit_window;
pub use model::*;

pub mod system_text;

/// Those of the Windows backend alone.
#[cfg(any(target_os = "windows", test))]
mod dwrite_text;
/// The parts of the text backends that call nothing of the system.
#[cfg(any(target_os = "windows", target_os = "linux", test))]
mod shaped_text;
#[cfg(target_os = "windows")]
mod win32_text;

/// The Linux text backend. Built for tests on macOS too, where Homebrew has
/// the same libraries.
#[cfg(any(target_os = "linux", all(test, target_os = "macos")))]
mod fontconfig_ffi;
#[cfg(any(target_os = "linux", all(test, target_os = "macos")))]
mod fontconfig_paint;
#[cfg(any(target_os = "linux", all(test, target_os = "macos")))]
mod fontconfig_text;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as platform;

/// Opt-in AppKit window ownership for applications with a main-thread host loop.
#[cfg(target_os = "macos")]
pub mod appkit {
    pub use crate::macos::input::{
        AppKitInput, AppKitInputSession, AppKitInputSessionId, AppKitInputSnapshot,
        AppKitModifiers, AppKitPointerPosition, AppKitScrollDelta, AppKitWindowId,
    };
    #[doc(hidden)]
    pub use crate::macos::window::accessibility_tree_is_publishable;
    pub use crate::macos::window::{
        AccessibilityAction, AccessibilityAttachment, AccessibilityControls, AccessibilityEditor,
        AccessibilityExtras, AccessibilityGeneration, AccessibilityNode, AccessibilityRole,
        AccessibilityTextRequest, AccessibilityValue, AppKitApplication, AppKitCommand,
        AppKitCommandAttachment, AppKitContentView, AppKitEvent, AppKitEventRef,
        AppKitRetainedEvent, AppKitTextCaret, AppKitTextEdit, AppKitTextEditKind, AppKitTextFocus,
        AppKitTextGeneration, AppKitTextInputError, AppKitTextInputSession, AppKitTextState,
        AppKitTextVersion, AppKitWake, AppKitWindow, AppKitWindowChrome, WindowMetrics,
    };
    pub use crate::macos::{
        __debug_private_pasteboard_round_trip, pasteboard_text, set_cursor, set_pasteboard_text,
        AppKitCursor,
    };
}

/// The window and the loop of an application on iPhone and iPad.
#[cfg(target_os = "ios")]
pub mod uikit;
#[cfg(any(target_os = "ios", test))]
mod uikit_scene;

/// Test-only AppKit introspection seam — not part of this crate's real
/// public contract (hence `#[doc(hidden)]`). `macos` is a private
/// module, so without this re-export these would be unreachable from
/// both `tests/macos_appkit.rs` (an external crate, like any other
/// integration test) and, per `rustc`'s own dead-code analysis, from
/// anything else in this crate either. See `macos`'s own doc for why
/// `tests/macos_appkit.rs` needs a seam like this at all (real AppKit
/// state `install_menu_bar`/`install_status_item`'s minimal public API
/// deliberately exposes nothing about).
#[cfg(target_os = "macos")]
#[doc(hidden)]
pub use macos::{
    __debug_effective_material_raw_value, __debug_status_item_menu_item_count,
    __debug_status_item_title, __debug_top_level_menu_delegate_is_shared_target,
    __debug_top_level_menu_titles, __debug_trigger_status_item_menu,
    __debug_trigger_top_level_submenu_item, __debug_vibrancy_handle_effect_view_ptr,
    __debug_windows_menu_is_none, __debug_windows_menu_is_top_level_submenu,
    __debug_windows_menu_item_count,
};

#[cfg(not(target_os = "macos"))]
mod stub;
#[cfg(not(target_os = "macos"))]
use stub as platform;

/// Install `menu_bar` as the process's `NSApplication` main menu,
/// replacing whatever main menu (the host's own, or a previous call's)
/// was installed before. See the [module docs](self) for the timing
/// caveat around a host's own default menu, and for `Cmd+Q`.
///
/// A top-level [`Menu`] titled exactly `"Window"` additionally becomes
/// the real `NSApplication`'s "Windows" menu (`setWindowsMenu:`), so
/// macOS auto-populates it with the live open-window list — see
/// [`MenuBar::windows_menu`]. Replacing a menu bar that had one with a
/// `menu_bar` that doesn't empties the *previous* "Window" menu's
/// items rather than literally clearing `NSApplication.windowsMenu`
/// back to nil: real AppKit (confirmed empirically, not from any
/// documented behavior) ignores every further `setWindowsMenu:` call,
/// nil included, once that property already holds a real menu — so
/// nothing from the old menu stays reachable through it, even though
/// the property itself keeps pointing at that same, now-empty,
/// `NSMenu` instance.
///
/// A documented no-op on every non-macOS target.
///
/// # Panics
///
/// On macOS, if this isn't called from the main thread, or if a
/// required AppKit class can't be found — both of which indicate a
/// broken process environment (AppKit not linked, or not launched the
/// normal way), not a normal runtime condition this crate can recover
/// from.
pub fn install_menu_bar(menu_bar: &MenuBar) {
    platform::install_menu_bar(menu_bar);
}

/// A live tray/menu-bar status item, installed via
/// [`install_status_item`]. Dropping it removes the status item from the
/// menu bar (macOS); a no-op `Drop` on every non-macOS target.
pub struct StatusItemHandle(platform::StatusItemHandleImpl);

/// Install `config` as a new tray/menu-bar status item. See
/// [`StatusItem`]'s own doc for why there is no icon/image field.
///
/// A documented no-op on every non-macOS target — the returned handle's
/// `Drop` there is a no-op too.
///
/// # Panics
///
/// Same as [`install_menu_bar`].
pub fn install_status_item(config: &StatusItem) -> StatusItemHandle {
    StatusItemHandle(platform::install_status_item(config))
}

/// Drain every [`MenuItem::id`] whose item was clicked since the last
/// call (FIFO order), from either [`install_menu_bar`]'s menu or any
/// [`install_status_item`] status item's menu — both route through the
/// same queue, since nothing about a click says which installation it
/// came from and a caller with more than one installed menu already
/// knows its own ids don't collide.
///
/// Delivered as plain ids on a plain queue, not as host callback
/// invocations: the click itself happens inside an Objective-C method
/// implementation reached through this crate's own hand-registered
/// runtime class, on whatever thread/stack AppKit chooses to call it
/// from (the main thread, inside its own event dispatch) — calling
/// arbitrary host Rust code back out from there, synchronously, would
/// make the host's own borrow/panic/unwind discipline AppKit's problem
/// too. Polling from the host's own already-synchronized main-thread
/// loop sidesteps that entirely.
///
/// Always empty on every non-macOS target.
pub fn poll_actions() -> Vec<MenuItemId> {
    platform::poll_actions()
}

/// A live macOS window-vibrancy installation, returned by
/// [`install_vibrancy`]. Dropping it removes the installed
/// `NSVisualEffectView` from its superview and releases it (macOS); a
/// no-op `Drop` on every non-macOS target.
///
/// Keep this alive for as long as the vibrancy effect should stay
/// installed — typically for the lifetime of the window/view it was
/// installed against (#558 vibrancy review round 14, Finding 2: before
/// this handle existed, `install_vibrancy` released its own ownership
/// immediately after installing, leaving the view's superview as its
/// only owner and giving the caller no way to ever remove it again, so
/// removing a view vibrancy had been installed against — e.g. tearing
/// down a sidebar while keeping its window open — orphaned the effect
/// view, and reinstalling against a recreated one stacked a second
/// view on top of the first). Dropping this handle immediately, without
/// storing it anywhere, removes the effect view right away.
#[derive(Debug)]
#[must_use = "dropping this immediately removes the NSVisualEffectView it installed — keep \
              it alive for as long as the vibrancy effect should stay installed (#558 \
              vibrancy review round 14, Finding 2)"]
pub struct VibrancyHandle(platform::VibrancyHandleImpl);

/// Apply macOS window vibrancy (#558): install a real `NSVisualEffectView`
/// as a new sibling of `ns_view`, in `ns_view`'s own `superview`, ordered
/// directly behind it — never as a replacement for `ns_view` or for
/// whatever its window's `contentView` happens to be. Hand-written
/// AppKit FFI, no external crates — informed by reading the
/// `window-vibrancy` crate's own macOS source for the general shape of
/// the recipe (not depended on), but deliberately diverging from its
/// exact mechanism (replacing `window.contentView` outright): see this
/// crate's private `macos` module doc (the real implementation behind
/// this function) for why that's unsafe specifically for a winit-owned
/// `ns_view` (unchecked `WinitView` casts inside winit's own IME/
/// focus-loss handling), and for a pointer to the (deliberately
/// unimplemented) `NSGlassEffectView` Liquid Glass material.
///
/// `ns_view` itself is left completely untouched by this call — never
/// read beyond its own `frame`/`superview`, never reparented, retained,
/// or released — so whatever identity/invariants its owner (e.g.
/// winit) depends on survive unchanged. `ns_view` is a raw platform
/// window handle — e.g. a winit window's
/// `raw_window_handle::RawWindowHandle::AppKit(handle).ns_view` on
/// macOS. A documented no-op on every non-macOS target (the pointer is
/// simply ignored there), same "caller stays cfg-free" shape as
/// [`install_menu_bar`]/[`install_status_item`] — a caller building for
/// every target can call this unconditionally rather than gating the
/// call itself behind `#[cfg(target_os = "macos")]`.
///
/// Returns a [`VibrancyHandle`] the caller must keep alive for as long
/// as the effect should stay installed (#558 vibrancy review round 14,
/// Finding 2) — see that type's own doc.
///
/// # Safety
///
/// On macOS, `ns_view` must be a valid, non-null pointer to a live
/// `NSView`, already installed in some window's view hierarchy (so it
/// has a real `superview` to install the vibrancy view alongside), for
/// the duration of this call — this crate has no way to verify that
/// from a bare pointer. Must also be called from the main thread (same
/// requirement as [`install_menu_bar`]).
///
/// # Panics
///
/// On macOS: if not called from the main thread, if `ns_view` is null,
/// if it isn't installed in a real window yet, or if it has no
/// `superview`. Never panics on any other target (the pointer is
/// unused there).
#[must_use = "dropping the returned handle immediately removes the installed \
              NSVisualEffectView — see VibrancyHandle's own doc"]
pub unsafe fn install_vibrancy(
    ns_view: *mut std::ffi::c_void,
    material: VibrancyMaterial,
    state: VibrancyState,
) -> VibrancyHandle {
    VibrancyHandle(platform::install_vibrancy(ns_view, material, state))
}
