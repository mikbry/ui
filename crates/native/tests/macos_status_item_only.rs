//! Regression test for a real crash: `install_status_item` reaching
//! `NSStatusBar.systemStatusBar` without `NSApplication.sharedApplication`
//! ever running first aborts deep in CoreGraphics
//! (`CGSConnectionByID` assertion, exit code 134) because the
//! process's window-server connection was never established.
//!
//! This has to be its own test binary — a separate process, not just a
//! separate `#[test]` — because `tests/macos_appkit.rs` always calls
//! `install_menu_bar` first, which (via `NSApplication.sharedApplication`)
//! establishes that connection as a side effect and would silently mask
//! the bug for the rest of that process's lifetime. This binary's `main`
//! calls `install_status_item` and *nothing else* in AppKit beforehand,
//! so a regression here reproduces the crash directly instead of passing
//! only because some earlier call happened to have initialized
//! `NSApplication` already.

#[cfg(target_os = "macos")]
fn main() {
    use mikui_native::{Menu, MenuItem, StatusItem};

    let status = StatusItem::new()
        .title("42%")
        .menu(Menu::new("Battery").item(MenuItem::new(9, "Open Settings")));

    // The crash under test happens inside this call, before it would
    // ever return — if `NSApplication` isn't initialized first, the
    // process aborts here with exit code 134, not a Rust panic this
    // binary could catch and report instead.
    let handle = mikui_native::install_status_item(&status);

    let title_ok = mikui_native::__debug_status_item_title(&handle) == Some("42%".to_string());
    let menu_count_ok = mikui_native::__debug_status_item_menu_item_count(&handle) == 1;

    drop(handle);

    if title_ok && menu_count_ok {
        println!("macos_status_item_only: all checks passed");
    } else {
        eprintln!(
            "macos_status_item_only: check(s) failed (title_ok={title_ok}, menu_count_ok={menu_count_ok})"
        );
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {
    // v1 (#555) is macOS-only — nothing to exercise on this target, but
    // the test binary still needs to build and exit 0 so
    // `cargo test --workspace` (run on Linux/Windows CI legs too) stays
    // green without special-casing this crate.
}
