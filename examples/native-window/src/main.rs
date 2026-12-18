//! Minimal native-window example.
//!
//! Opens a winit window via `Mikui::run()` and paints a clear color plus a
//! single quad emitted by the existing `Scene` API. This is the smoke
//! test referenced by issue #20's acceptance criteria — the window
//! shouldn't show anything more elaborate than that, so any visual
//! regression in the render pipeline is immediately obvious.
//!
//! `cargo run -p native-window --release` opens the window. This is a
//! workspace package, so the `-p <package>` form is correct — not the
//! `cargo run --example <name>` form, which does not apply here.
//!
//! `MIKUI_EMBEDDED_TITLEBAR=1 cargo run -p native-window --release`
//! (macOS only) opens the same window with #557's "modern Mac app"
//! embedded-traffic-lights chrome armed instead of the default titlebar
//! — the one-command visual repro for `Mikui::with_embedded_titlebar`,
//! same `*_ENV_VAR=1` opt-in shape as `Mikui::run`'s own `HEADLESS=1`.
//! Off by default so this smoke test's own regression-visibility goal
//! (above) stays the untouched baseline.
//!
//! On macOS, `MIKUI_APPKIT=1` opens a retained text form in an owned
//! AppKit window. Build with `--no-default-features` on macOS to launch
//! that form directly without linking winit.

#[cfg(target_os = "macos")]
mod appkit;

#[cfg(any(feature = "winit", not(target_os = "macos")))]
use mikui_graphics::{Color, CornerRadii, Mikui, Point, Primitive, Quad, Rect, Scene, Size};

/// Build the single-quad demo scene. Factored out of `main` so the
/// displayless render-input test (#93 regression gate) can assert it
/// tessellates to non-empty triangles without opening a window.
#[cfg(any(feature = "winit", not(target_os = "macos")))]
fn build_scene() -> Scene {
    let viewport = Size::new(800.0, 600.0);
    let mut scene = Scene::new(viewport);
    scene.push(Primitive::Quad(Quad {
        rect: Rect::new(Point::new(200.0, 150.0), Size::new(400.0, 300.0)),
        fill: Color::rgba(0.42, 0.66, 0.84, 1.0),
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    }));
    scene
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let embedded_titlebar = std::env::var_os("MIKUI_EMBEDDED_TITLEBAR").is_some();
    #[cfg(target_os = "macos")]
    if let Some(smoke) = appkit::selection(
        std::env::var("MIKUI_APPKIT").ok().as_deref(),
        std::env::var_os("HEADLESS").is_some(),
        embedded_titlebar,
    ) {
        return appkit::run(smoke);
    }
    #[cfg(any(feature = "winit", not(target_os = "macos")))]
    {
        // Keep the original raw Scene smoke on the compatibility path.
        Mikui::with_scene(build_scene())
            .with_embedded_titlebar(embedded_titlebar)
            .run()?;
        Ok(())
    }
    #[cfg(all(not(feature = "winit"), target_os = "macos"))]
    Err("this selection requires winit; rebuild native-window with default features".into())
}

#[cfg(all(test, any(feature = "winit", not(target_os = "macos"))))]
mod tests {
    use super::*;
    use mikui_graphics::tessellate_scene;

    #[test]
    fn build_scene_tessellates_to_non_empty_triangles() {
        // #93 regression gate: the raw-scene quad must reach the GPU stage
        // as non-empty triangles. A tessellation regression (or an empty
        // scene) trips here without needing a display server.
        let scene = build_scene();
        assert_eq!(scene.primitives.len(), 1, "one quad pushed");
        let triangles = tessellate_scene(&scene);
        assert_eq!(triangles.len(), 2, "one quad → two triangles");
    }
}
