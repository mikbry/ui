//! harness=false keeps AppKit and callback teardown on the process main thread.
#[cfg(target_os = "macos")]
#[path = "../examples/run_loop_probe/appkit.rs"]
mod appkit;

#[cfg(target_os = "macos")]
fn main() {
    appkit::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("macos_run_loop_probe: unsupported platform; no AppKit checks ran");
}
