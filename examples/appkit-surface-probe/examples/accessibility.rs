//! Foreground WGPU host for the opt-in owned AppKit accessibility API.
#[cfg(target_os = "macos")]
#[path = "accessibility/macos.rs"]
mod macos;

#[cfg(target_os = "macos")]
fn main() {
    macos::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("The owned accessibility example requires macOS.");
}
