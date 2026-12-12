//! Standalone AppKit scheduling diagnostic; no renderer or backend API.
#[cfg(target_os = "macos")]
#[path = "run_loop_probe/appkit.rs"]
mod appkit;

#[cfg(target_os = "macos")]
fn main() {
    appkit::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("run_loop_probe requires macOS; no AppKit checks ran");
    std::process::exit(1);
}
