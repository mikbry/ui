//! Opt-in contrast demo. Tab + Enter/Space or click the two selection buttons.
//! `--scale=2` uses the existing UI scale. Bitmap fallback is supported.
#[cfg(not(target_arch = "wasm32"))]
use mikui_graphics as backend;
#[cfg(not(target_arch = "wasm32"))]
#[path = "contrast/fixture.rs"]
mod fixture;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let scale = if std::env::args().any(|a| a == "--scale=2") {
        2.0
    } else {
        1.0
    };
    let (app, _) = fixture::demo(scale);
    let mut app = app.with_window_title("Native contrast preference");
    winit::event_loop::EventLoop::new()?
        .run_app(&mut mikui_graphics::winit_loop::Handler(&mut app))?;
    Ok(())
}
#[cfg(target_arch = "wasm32")]
fn main() {}
