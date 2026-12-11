//! Real-AppKit integration smoke, macOS only.
//!
//! `harness = false` (see `Cargo.toml`): libtest runs each `#[test]` on a
//! spawned worker thread, never the process's real main thread, and
//! `NSApplication`/`NSMenu`/`NSStatusBar` are only safe to drive from
//! there. This file is its own `fn main()` instead, run directly as the
//! test binary's entry point — which libtest's harness guarantees stays
//! the process main thread.
//!
//! Every assertion here checks real, observed AppKit state (menu item
//! counts, title round-trips, delegate/target identity, a real
//! `performActionForItemAtIndex:` dispatch landing in
//! `mikui_native::poll_actions`) — never just "the call didn't crash".

#[cfg(target_os = "macos")]
fn main() {
    use mikui_native::{Menu, MenuBar, MenuItem, StatusItem};

    let mut failures: Vec<String> = Vec::new();
    macro_rules! check {
        ($cond:expr, $msg:expr) => {
            if !($cond) {
                failures.push(format!("{} ({})", $msg, stringify!($cond)));
            }
        };
    }

    // --- Menu bar: build, install, and verify real NSMenu state -------
    let bar = MenuBar::new()
        .menu(
            Menu::new("File")
                .item(MenuItem::new(1, "New"))
                .separator()
                .item(MenuItem::new(2, "Disabled").enabled(false)),
        )
        .menu(Menu::new("Window").item(MenuItem::new(3, "Minimize")));

    mikui_native::install_menu_bar(&bar);

    let titles = mikui_native::__debug_top_level_menu_titles();
    check!(
        titles == vec!["File".to_string(), "Window".to_string()],
        "top-level menu titles must round-trip in order"
    );

    check!(
        mikui_native::__debug_top_level_menu_delegate_is_shared_target(0),
        "the \"File\" submenu's delegate must be the shared target instance"
    );
    check!(
        mikui_native::__debug_top_level_menu_delegate_is_shared_target(1),
        "the \"Window\" submenu's delegate must be the shared target instance too"
    );

    check!(
        mikui_native::__debug_windows_menu_is_top_level_submenu(1),
        "NSApplication.windowsMenu must be the installed \"Window\" submenu"
    );
    check!(
        !mikui_native::__debug_windows_menu_is_top_level_submenu(0),
        "NSApplication.windowsMenu must NOT be the unrelated \"File\" submenu"
    );

    // Drain anything stale (there shouldn't be any yet), then prove a
    // real `performActionForItemAtIndex:` dispatch reaches
    // `poll_actions` end to end — this is the actual click-routing path
    // a real mouse click goes through, not a shortcut around it.
    let _ = mikui_native::poll_actions();
    mikui_native::__debug_trigger_top_level_submenu_item(0, 0);
    let actions = mikui_native::poll_actions();
    check!(
        actions == vec![1u64],
        "triggering \"File > New\" (tag 1) must deliver exactly that id"
    );

    // --- Status item: install, verify, trigger, then drop/remove ------
    let status = StatusItem::new()
        .title("42%")
        .menu(Menu::new("Battery").item(MenuItem::new(9, "Open Settings")));
    let handle = mikui_native::install_status_item(&status);

    check!(
        mikui_native::__debug_status_item_title(&handle) == Some("42%".to_string()),
        "the status item's button title must round-trip"
    );
    check!(
        mikui_native::__debug_status_item_menu_item_count(&handle) == 1,
        "the status item's attached menu must carry exactly the one configured item"
    );

    mikui_native::__debug_trigger_status_item_menu(&handle, 0);
    let status_actions = mikui_native::poll_actions();
    check!(
        status_actions == vec![9u64],
        "triggering the status item's \"Open Settings\" (tag 9) must deliver that id"
    );

    drop(handle);

    if failures.is_empty() {
        println!("macos_appkit: all checks passed");
    } else {
        eprintln!("macos_appkit: {} check(s) failed:", failures.len());
        for failure in &failures {
            eprintln!("  - {failure}");
        }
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
