//! Runs on the process main thread, including on Intel (no ABI skip).
#[cfg(target_os = "macos")]
#[path = "../examples/window_probe/appkit.rs"]
mod appkit;

#[cfg(target_os = "macos")]
fn main() {
    appkit::run(false);
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("macos_window_probe: unsupported platform; no AppKit checks ran");
}
