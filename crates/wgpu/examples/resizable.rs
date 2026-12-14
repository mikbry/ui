//! Native scene recipe for the two-panel split.
//! Run with `cargo run -p mikui-wgpu --locked --example resizable`.

#[cfg(not(target_arch = "wasm32"))]
#[path = "resizable/native.rs"]
mod native;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    native::run()
}

#[cfg(target_arch = "wasm32")]
fn main() {}
