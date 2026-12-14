//! Run the owned AppKit input regression on the process main thread.
#[cfg(target_os = "macos")]
#[path = "../examples/appkit_input_probe/events.rs"]
mod events;

#[cfg(target_os = "macos")]
#[path = "../examples/appkit_input_probe/proof.rs"]
mod proof;

#[cfg(target_os = "macos")]
#[path = "../examples/appkit_input_probe/ime.rs"]
mod ime;

#[cfg(target_os = "macos")]
fn main() {
    proof::run();
    ime::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("macos_appkit_input_probe: unsupported platform; no AppKit checks ran");
}
