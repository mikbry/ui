//! Isolated AppKit object proof; intentionally outside the unsafe-free library.
//! A custom harness keeps AppKit creation and destruction on the process main thread.
#[cfg(target_os = "macos")]
#[path = "appkit_node/ffi.rs"]
mod ffi;
#[cfg(target_os = "macos")]
#[path = "appkit_node/proof.rs"]
mod proof;

#[cfg(target_os = "macos")]
fn main() {
    proof::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("macos_appkit_node: unsupported platform; no AppKit checks ran");
}
