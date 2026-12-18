//! Bounded owned AppKit host ingress, using the real WGPU walk and input owner.
#[cfg(target_os = "macos")]
#[allow(dead_code)] // Reuse #782's audited ownership and fixed-signature helpers.
#[path = "../../a11y/tests/appkit_node/ffi.rs"]
mod ffi;
#[cfg(target_os = "macos")]
#[path = "a11y_host/proof.rs"]
mod proof;

#[cfg(target_os = "macos")]
fn main() {
    proof::run();
}
#[cfg(not(target_os = "macos"))]
fn main() {
    println!("macos_a11y_host: unsupported platform; no AppKit checks ran");
}
