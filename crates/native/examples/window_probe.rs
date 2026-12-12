//! Standalone, bounded AppKit window/input experiment for ADR 0017.
//! Run with `--interactive` to show the window for fifteen seconds.
//! This is not a backend or a host-loop embedding API.

#[cfg(target_os = "macos")]
#[path = "window_probe/appkit.rs"]
mod appkit;

#[cfg(target_os = "macos")]
fn main() {
    let interactive = std::env::args().any(|arg| arg == "--interactive");
    appkit::run(interactive);
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("window_probe requires macOS; no window was created");
    std::process::exit(1);
}
