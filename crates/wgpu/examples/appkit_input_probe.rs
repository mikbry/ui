//! Bounded owned-AppKit input/host-router proof for #676 after #755.
//! No event posting, GPU, physical-input injection or production integration.

#[cfg(target_os = "macos")]
#[allow(dead_code)] // Shared fixture also contains the standalone interactive pump.
#[path = "../../native/examples/window_probe/appkit.rs"]
mod appkit;

#[cfg(target_os = "macos")]
#[path = "appkit_input_probe/proof.rs"]
mod proof;

#[cfg(target_os = "macos")]
fn main() {
    proof::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("appkit_input_probe requires macOS; no input checks ran");
    std::process::exit(1);
}
