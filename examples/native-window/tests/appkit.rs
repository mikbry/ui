//! Run the actual binary on the foreground console, with its own process main.
#![cfg(target_os = "macos")]

#[cfg(not(feature = "winit"))]
#[test]
fn appkit_only_rejects_legacy_options_before_launch() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_native-window"))
        .env("HEADLESS", "1")
        .env("MIKUI_APPKIT", "smoke")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("requires winit"));
}

#[test]
#[ignore = "requires an unlocked foreground macOS console and Metal"]
fn appkit_window_presents_edits_resizes_wakes_and_closes() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_native-window"))
        .env_remove("HEADLESS")
        .env_remove("MIKUI_EMBEDDED_TITLEBAR")
        .env("MIKUI_APPKIT", "smoke")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("native-window AppKit passed"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    print!("{stdout}");
}
