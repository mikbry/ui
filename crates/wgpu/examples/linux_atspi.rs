//! Retained WGPU AT-SPI fixture. Run with --features linux-accessibility.
//! Tab / Shift+Tab move focus. Space, Enter and AT-SPI Press share handlers.
#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
fn main() {
    winit::event_loop::EventLoop::new()
        .unwrap()
        .run_app(&mut fixture::Host::default())
        .unwrap();
}

#[cfg(target_os = "linux")]
#[path = "retained_accessibility/mod.rs"]
mod fixture;
