//! mikui HUD rendered over a live Bevy scene (#665).
//!
//! Bevy owns the window, the wgpu device and the frame; mikui owns none of
//! them. This example shows the host-embedding path
//! ([`mikui_graphics::EmbeddedRenderer::render_into`], same as
//! `examples/host-embed-wgpu`) on top of a real game engine:
//!
//! - **wgpu compatibility** (checked first, per #665): Bevy 0.20.1's
//!   `bevy_render` depends on `wgpu ^30`, and the workspace pins `wgpu
//!   30.0.1` — the same major, so one `wgpu` is in the build graph and the
//!   `RenderDevice`/`RenderQueue`/swapchain view Bevy owns are directly the
//!   types `EmbeddedRenderer` borrows. No version bridge or shared-texture
//!   detour is needed.
//! - A system in Bevy's `Core3d` render schedule runs *after* Bevy's own
//!   upscaling pass and records mikui's UI pass into Bevy's command encoder,
//!   on the camera's final output texture (so the HUD is not tonemapped and
//!   the 3D scene keeps rendering underneath).
//! - Pointer and keyboard state is read from Bevy's input resources and fed
//!   to the engine-independent [`hud`] module, which uses mikui's public
//!   component API only.
//!
//! Bevy is a dependency of this example crate only, behind an opt-in
//! feature, so no default workspace build or CI leg compiles it:
//!
//! ```text
//! cargo run -p host-embed-bevy --features bevy --release
//! ```
//!
//! Controls: `Up`/`Down` + `Enter` or the mouse operate the panel; `Tab`
//! hides/shows it.

pub mod hud;
pub mod smoke;

#[cfg(feature = "bevy")]
mod app;

#[cfg(feature = "bevy")]
fn main() -> std::process::ExitCode {
    app::run()
}

#[cfg(not(feature = "bevy"))]
fn main() {
    eprintln!(
        "host-embed-bevy: build with `--features bevy` to run the Bevy scene \
         (`cargo run -p host-embed-bevy --features bevy --release`)."
    );
}
