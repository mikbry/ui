//! Opt-in owned-app demo: `cargo run -p mikui-graphics --example plain_font --locked`.
//! Select either visible button with pointer or Tab + Enter/Space.
//! `--scale=2` uses the established UI-scale setting. No HUD/parity defaults.

#[cfg(all(feature = "slug", not(target_arch = "wasm32")))]
use mikui_graphics as backend;
#[cfg(all(feature = "slug", not(target_arch = "wasm32")))]
#[path = "plain_font/fixture.rs"]
mod fixture;

#[cfg(all(feature = "slug", not(target_arch = "wasm32")))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let scale = if std::env::args().any(|arg| arg == "--scale=2") {
        2.0
    } else {
        1.0
    };
    let (app, _) = fixture::demo(scale);
    let mut app = app.with_window_title("Plain font preference — select and restore");
    winit::event_loop::EventLoop::new()?
        .run_app(&mut mikui_graphics::winit_loop::Handler(&mut app))?;
    Ok(())
}

#[cfg(any(not(feature = "slug"), target_arch = "wasm32"))]
fn main() {
    println!(
        "plain_font requires native WGPU with the slug feature; bitmap defaults are unchanged"
    );
}
