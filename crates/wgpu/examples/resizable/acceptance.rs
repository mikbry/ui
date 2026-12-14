//! Explicit real-adapter readback through the normal example scene.

use super::{app, logical_point, Demo};
use mikui_wgpu::{capture_scene_rgba, Color, OffscreenRenderer, Size};
use winit::dpi::PhysicalPosition;

#[test]
#[ignore = "requires a real Metal or Vulkan adapter"]
fn real_adapter_readback() -> Result<(), Box<dyn std::error::Error>> {
    let (backend, expected) = if cfg!(target_os = "macos") {
        (wgpu::Backends::METAL, wgpu::Backend::Metal)
    } else {
        (wgpu::Backends::VULKAN, wgpu::Backend::Vulkan)
    };
    let surface = (1000, 700);
    let gpu = OffscreenRenderer::with_backends(backend, surface.0, surface.1)?;
    assert_eq!(gpu.adapter_info().backend, expected);
    // Exercise OS 2x and UI 1.25x together.
    let scale = 2.5_f64;
    let size = Size::new(400.0, 280.0);
    let logical = |x, y| logical_point(PhysicalPosition::new(x, y), size, surface);
    let mut app = app(size);
    let mut theme = *app.theme();
    theme.tokens.muted = Color::rgb(0.82, 0.9, 0.97);
    theme.tokens.surface_sunken = Color::rgb(0.91, 0.84, 0.97);
    let mut demo = Demo::<u8>::new(false);
    let scene = demo.scene(size, &theme);
    #[cfg(feature = "slug")]
    let font = Some(app.slug_font_id().expect("registered Slug face"));
    #[cfg(not(feature = "slug"))]
    let font = None;
    let before = capture_scene_rgba(&gpu, &scene, app.text_system().as_ref(), font)?;
    let pixel = |pixels: &[u8], x: f32, y: f32| -> [u8; 4] {
        let px = (f64::from(x) * scale).floor() as usize;
        let py = (f64::from(y) * scale).floor() as usize;
        let offset = (py * surface.0 as usize + px) * 4;
        pixels[offset..offset + 4].try_into().unwrap()
    };
    assert!((22..38).any(|y| (16..175).any(|x| pixel(&before, x as f32, y as f32)[0] < 128)));
    #[cfg(feature = "slug")]
    {
        let bitmap = capture_scene_rgba(&gpu, &scene, app.text_system().as_ref(), None)?;
        assert_ne!(
            before, bitmap,
            "registered Slug text should change the readback"
        );
    }

    for (index, axis_key) in [(0, "ArrowRight"), (1, "ArrowDown")] {
        let split = &demo.splits[index];
        let initial = split.model().sizes();
        let center = split.regions().unwrap().divider.center();
        let start = logical(f64::from(center.x) * scale, f64::from(center.y) * scale);
        assert!(demo.pointer_down(1, start));
        assert!(!demo.pointer_down(2, start));
        assert!(!demo.key_down(axis_key, false));
        let outside = if index == 0 {
            logical(1300.0, 900.0)
        } else {
            logical(-200.0, 900.0)
        };
        assert!(!demo.pointer_moved(2, outside));
        assert!(demo.pointer_moved(1, outside));
        assert!(!demo.pointer_up(2, false));
        assert_eq!(demo.splits[index].model().sizes(), [75.0, 25.0]);
        assert!(demo.pointer_up(1, true));
        assert_eq!(demo.splits[index].model().sizes(), initial);

        assert!(demo.pointer_down(3, start));
        assert!(demo.pointer_moved(3, outside));
        assert!(demo.pointer_up(3, false));
        assert_eq!(demo.splits[index].model().sizes(), [75.0, 25.0]);
        assert!(demo.key_down("Home", false));
        assert!(demo.key_down(axis_key, false));
        assert_eq!(demo.splits[index].model().sizes(), [30.0, 70.0]);
    }
    assert!(demo.tab(false));
    assert!(demo.splits[0].is_focused());
    assert!(demo.key_down("End", false));
    assert!(demo.tab(true));
    assert!(demo.splits[1].is_focused());
    assert!(demo.key_down("End", false));
    app.set_scene(demo.scene(size, &theme));
    let after = capture_scene_rgba(&gpu, app.scene(), app.text_system().as_ref(), font)?;
    let background = pixel(&after, 2.0, 2.0);
    assert_eq!(pixel(&after, 10.0, 65.0), background, "outer clip leaked");
    for (i, split) in demo.splits.iter().enumerate() {
        let bounds = split.regions().unwrap();
        let d = bounds.divider.origin;
        assert_eq!(
            pixel(&after, d.x + 3.0, d.y + 3.0),
            background,
            "panel leaked under divider"
        );
        let [primary, secondary] = bounds.panels;
        let inside_primary = pixel(&after, primary.origin.x + 3.0, primary.origin.y + 3.0);
        let inside_secondary = pixel(&after, secondary.origin.x + 3.0, secondary.origin.y + 3.0);
        assert_ne!(inside_primary, inside_secondary);
        let (x, y) = if i == 0 {
            (d.x - 6.0, d.y + 3.0)
        } else {
            (d.x + 3.0, d.y - 6.0)
        };
        assert_eq!(pixel(&after, x, y), inside_primary);
        assert_eq!(
            pixel(&before, x, y),
            inside_secondary,
            "drag/keys should move the painted split"
        );
    }

    let smaller = Size::new(320.0, 240.0);
    let previous = demo.splits[0].regions().unwrap();
    demo.scene(smaller, &theme);
    assert_eq!(demo.splits[0].model().sizes(), [75.0, 25.0]);
    assert_ne!(demo.splits[0].regions().unwrap().divider, previous.divider);
    println!(
        "Resizable {:?} {} readback passed (both axes, 2.5x scale, ownership, keyboard, clipping)",
        expected,
        if font.is_some() { "Slug" } else { "bitmap" }
    );
    Ok(())
}
