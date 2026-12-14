//! Owned AppKit input regression for the production window and router adapters.

#[cfg(target_os = "macos")]
#[path = "appkit_input_probe/events.rs"]
mod events;

#[cfg(target_os = "macos")]
#[path = "appkit_input_probe/proof.rs"]
mod proof;

#[cfg(target_os = "macos")]
#[path = "appkit_input_probe/ime.rs"]
mod ime;

#[cfg(target_os = "macos")]
fn main() {
    proof::run();
    ime::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("appkit_input_probe requires macOS; no input checks ran");
    std::process::exit(1);
}
