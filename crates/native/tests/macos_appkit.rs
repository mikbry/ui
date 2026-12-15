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

    // --- Regression: only a genuine top-level "Window" menu may become
    // NSApplication.windowsMenu — never a same-titled submenu nested
    // anywhere else in the tree (a tray menu, or a submenu of a
    // submenu). Run before anything else installs a real top-level
    // "Window" menu, so `windowsMenu` starts observably nil.
    check!(
        mikui_native::__debug_windows_menu_is_none(),
        "a fresh process must start with no windowsMenu set"
    );

    let nested_window_bar = MenuBar::new()
        .menu(Menu::new("Tools").submenu(Menu::new("Window").item(MenuItem::new(100, "Nested"))));
    check!(
        nested_window_bar.windows_menu().is_none(),
        "this model has no top-level menu titled \"Window\" — only a nested one"
    );
    mikui_native::install_menu_bar(&nested_window_bar);
    check!(
        mikui_native::__debug_windows_menu_is_none(),
        "a nested \"Tools > Window\" submenu must not hijack NSApplication.windowsMenu"
    );

    let tray_with_nested_window = StatusItem::new().menu(
        Menu::new("Tray").submenu(Menu::new("Window").item(MenuItem::new(101, "Tray nested"))),
    );
    let tray_handle = mikui_native::install_status_item(&tray_with_nested_window);
    check!(
        mikui_native::__debug_windows_menu_is_none(),
        "a tray menu's nested \"Window\" submenu must not hijack NSApplication.windowsMenu either"
    );
    drop(tray_handle);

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

    // A background thread calling one of the `__debug_*` AppKit-reading
    // helpers must panic instead of touching the live NSMenu off the
    // main thread — the same `assert_main_thread` guard `install_menu_bar`/
    // `install_status_item` already enforce. `#[doc(hidden)]` only hides
    // documentation; it is not a runtime guard, so this is a real,
    // separate check, not a restatement of the install-time one.
    //
    // The panic itself is expected, so swap in a no-op hook around the
    // spawn/join to keep its backtrace out of this test's own output.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let off_main_thread_result =
        std::thread::spawn(mikui_native::__debug_top_level_menu_titles).join();
    std::panic::set_hook(default_hook);
    check!(
        off_main_thread_result.is_err(),
        "__debug_top_level_menu_titles must panic when called off the main thread"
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

    // --- Regression: replacing a menu bar that HAD a top-level
    // "Window" menu with one that doesn't must leave
    // NSApplication.windowsMenu with no items — specifically, nothing
    // from the old "Window" menu's own tag-3 item stays reachable
    // through it. `bar` above already installed a real "Window" menu
    // and confirmed windowsMenu points at it, so this is a genuine
    // replace-and-clear, not just "never set in the first place".
    //
    // NB: `windowsMenu` itself does NOT become null here — real AppKit
    // (verified empirically against it, this isn't from any doc)
    // ignores every `setWindowsMenu:` call, nil included, once it
    // already holds a real menu. `install_menu_bar` works around that
    // by emptying the *old* menu's own items instead of trying to
    // detach it, which is why the check below is an item count, not
    // `__debug_windows_menu_is_none` (that helper is for "never set in
    // the first place", exercised above, not "cleared after a
    // replacement").
    let replacement_without_window =
        MenuBar::new().menu(Menu::new("Tools").item(MenuItem::new(200, "Options")));
    check!(
        replacement_without_window.windows_menu().is_none(),
        "the replacement model has no top-level \"Window\" menu at all"
    );
    mikui_native::install_menu_bar(&replacement_without_window);
    check!(
        mikui_native::__debug_windows_menu_item_count() == 0,
        "replacing a \"Window\"-having menu bar with one that lacks it must empty windowsMenu"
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

    // The general pasteboard round-trips plain text, including non-ASCII.
    // Restore whatever text the user had copied.
    {
        use mikui_native::appkit::{pasteboard_text, set_pasteboard_text};
        let previous = pasteboard_text();
        let sample = "mikui clipboard — café 日本語";
        check!(
            set_pasteboard_text(sample),
            "the pasteboard accepts plain text"
        );
        check!(
            pasteboard_text().as_deref() == Some(sample),
            "the pasteboard returns the text just written"
        );
        if let Some(previous) = previous {
            set_pasteboard_text(&previous);
        }
    }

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
