//! Retained WGPU UIA fixture. Run with --features windows-accessibility.
//! Tab / Shift+Tab move focus. Space, Enter and UIA Invoke share handlers.
#[cfg(not(target_os = "windows"))]
fn main() {}

#[cfg(target_os = "windows")]
fn main() {
    winit::event_loop::EventLoop::new()
        .unwrap()
        .run_app(&mut fixture::Host::default())
        .unwrap();
}

#[cfg(target_os = "windows")]
#[path = "retained_accessibility/mod.rs"]
mod fixture;
