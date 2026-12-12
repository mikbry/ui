//! Same bounded proof as the example, executed on the process main thread.
#[cfg(target_os = "macos")]
#[allow(dead_code)] // Shared fixture also contains the interactive window pump.
#[path = "../../native/examples/window_probe/appkit.rs"]
mod appkit;

#[cfg(target_os = "macos")]
#[path = "../examples/appkit_input_probe/proof.rs"]
mod proof;

#[cfg(target_os = "macos")]
fn main() {
    proof::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("macos_appkit_input_probe: unsupported platform; no AppKit checks ran");
}
