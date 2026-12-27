use super::*;
use crate as backend;
use crate::types::Primitive;
#[path = "../examples/contrast/fixture.rs"]
mod fixture;

#[test]
fn selection_restores_colors_without_changing_geometry_focus_state_or_scaled_hits() {
    use crate::platform::{KeyCode, PhysicalKey};
    for scale in [1.0, 2.0] {
        let (mut app, preference) = fixture::demo(scale);
        assert!(app.update_frame());
        assert!(app.apply_tab_press(false));
        app.rebuild_scene_from_tree();
        let focus = app.focused_node;
        let order = app.focus_order();
        let standard = app.scene().clone();
        let hits = app.hit_tests.clone();
        let theme = *app.theme();
        app.redraw_requested = false;
        assert!(!app.update_frame());
        let key = PhysicalKey::Code(KeyCode::Space);
        assert!(app.handle_activation_key(key, " ", true, false));
        assert!(app.handle_activation_key(key, " ", false, false));
        assert_eq!(preference.mode(), ContrastMode::High);
        assert!(app.update_frame());
        assert!(app.redraw_requested);
        assert_eq!(app.focused_node, focus);
        assert_eq!(app.focus_order(), order);
        assert_eq!(app.hit_tests, hits);
        assert_ne!(app.scene(), &standard);
        let geometry = |scene: &crate::Scene| {
            let mut scene = scene.clone();
            for p in &mut scene.primitives {
                match p {
                    Primitive::Quad(q) => {
                        q.fill = crate::Color::rgba(0.0, 0.0, 0.0, 1.0);
                        if let Some(stroke) = &mut q.stroke {
                            stroke.color = crate::Color::rgba(0.0, 0.0, 0.0, 1.0);
                        }
                    }
                    #[cfg(feature = "slug")]
                    Primitive::VectorPath(path) => {
                        path.stroke_color = crate::Color::rgb(0.0, 0.0, 0.0);
                        path.fill_color = path.fill_color.map(|_| crate::Color::rgb(0.0, 0.0, 0.0));
                    }
                    #[cfg(feature = "slug")]
                    Primitive::VectorPathWithBorder {
                        fill, border_color, ..
                    } => {
                        fill.stroke_color = crate::Color::rgb(0.0, 0.0, 0.0);
                        fill.fill_color = fill.fill_color.map(|_| crate::Color::rgb(0.0, 0.0, 0.0));
                        *border_color = crate::Color::rgb(0.0, 0.0, 0.0);
                    }
                    Primitive::Text(t) => t.style.color = crate::Color::rgba(0.0, 0.0, 0.0, 1.0),
                    _ => {}
                }
            }
            scene
        };
        assert_eq!(geometry(app.scene()), geometry(&standard));
        app.redraw_requested = false;
        assert!(!app.update_frame());
        assert!(!app.redraw_requested);
        preference.select(ContrastMode::Standard);
        assert!(app.update_frame());
        assert_eq!(app.theme(), &theme);
        assert_eq!(app.scene(), &standard);
        assert_eq!(app.hit_tests, hits);
        // Real pointer dispatch at physical coordinates under the existing scale.
        for (index, mode) in [(0, ContrastMode::High), (1, ContrastMode::Standard)] {
            let hit = app
                .hit_tests
                .iter()
                .find(|h| h.node == order[index])
                .unwrap()
                .clone();
            let center = hit.rect.center();
            app.pointer.update_cursor_raw(
                center.x as f64 * app.cursor_scale_factor(),
                center.y as f64 * app.cursor_scale_factor(),
            );
            let cursor = app
                .pointer
                .cursor_logical(app.cursor_scale_factor())
                .unwrap();
            app.handle_mouse_press(cursor, std::time::Instant::now());
            assert_eq!(app.pointer.armed(), Some(hit.node));
            app.handle_mouse_release(cursor);
            assert_eq!(preference.mode(), mode);
            assert!(app.update_frame());
        }
        assert_eq!(app.hit_tests, hits);
    }
}

#[test]
fn defaults_custom_theme_and_light_dark_system_updates_remain_reversible() {
    let (mut app, preference) = fixture::demo(1.0);
    assert_eq!(preference.mode(), ContrastMode::Standard);
    assert_eq!(app.theme(), &WgpuTheme::default());
    assert!(app.enable_contrast(preference.clone()).is_err());
    let mut custom = WgpuTheme::light();
    custom.tokens.spacing.radius_card = 13.0;
    custom.tokens.body_foreground = crate::Color::rgba(0.2, 0.3, 0.4, 1.0);
    app.set_theme(custom);
    assert!(app.update_frame());
    let standard = app.scene().clone();
    preference.select(ContrastMode::High);
    assert!(app.update_frame());
    assert_eq!(app.theme().tokens.spacing, custom.tokens.spacing);
    preference.select(ContrastMode::Standard);
    assert!(app.update_frame());
    assert_eq!(app.theme(), &custom);
    assert_eq!(app.scene(), &standard);
    preference.select(ContrastMode::High);
    assert!(app.update_frame());
    app.set_theme_mode(mikui_core::theme::ThemeMode::System);
    assert_eq!(app.theme_mode(), mikui_core::theme::ThemeMode::System);
    assert_eq!(app.theme(), &WgpuTheme::light().with_high_contrast());
    app.apply_theme_preset(true); // the existing OS ThemeChanged landing seam
    assert_eq!(app.theme(), &WgpuTheme::dark().with_high_contrast());
    preference.select(ContrastMode::Standard);
    assert!(app.update_frame());
    assert_eq!(app.theme(), &WgpuTheme::dark());
    app.toggle_theme();
    assert_eq!(app.theme(), &WgpuTheme::light());
    preference.select(ContrastMode::High);
    assert!(app.update_frame());
    app.toggle_theme();
    assert_eq!(app.theme_mode(), mikui_core::theme::ThemeMode::Dark);
    assert_eq!(app.theme(), &WgpuTheme::dark().with_high_contrast());
    app.set_theme(custom);
    assert_eq!(app.theme(), &custom.with_high_contrast());
    preference.select(ContrastMode::Standard);
    assert!(app.update_frame());
    assert_eq!(app.theme(), &custom);
    let mut scene_only = WgpuApp::new(crate::Scene::new(crate::Size::new(100.0, 100.0)));
    assert!(scene_only
        .enable_contrast(ContrastPreference::default())
        .is_err());
}

#[cfg(all(feature = "offscreen", target_os = "macos"))]
#[test]
#[ignore = "requires real Metal; run explicitly with --ignored --nocapture"]
fn metal_readback_measures_selected_colors_states_and_restoration() {
    metal_readback_for_font(false);
}

#[cfg(all(feature = "offscreen", feature = "slug", target_os = "macos"))]
#[test]
#[ignore = "requires real Metal; run explicitly with --ignored --nocapture"]
fn metal_readback_with_registered_sfnt() {
    metal_readback_for_font(true);
}

#[cfg(all(feature = "offscreen", target_os = "macos"))]
fn metal_readback_for_font(sfnt: bool) {
    use crate::types::{linear_to_srgb, Rect};
    use crate::{render::offscreen::OffscreenRenderer, EmbeddedColorSpace, EmbeddedRenderer};
    let gpu = OffscreenRenderer::with_backends(wgpu::Backends::METAL, 800, 1200).unwrap();
    assert_eq!(gpu.adapter_info().backend, wgpu::Backend::Metal);
    assert_ne!(gpu.adapter_info().device_type, wgpu::DeviceType::Cpu);
    println!("Metal adapter (sfnt={sfnt}): {:?}", gpu.adapter_info());
    let mut renderer =
        EmbeddedRenderer::new(gpu.device(), gpu.format(), EmbeddedColorSpace::Linear);
    let mut capture = |app: &WgpuApp| {
        #[cfg(feature = "slug")]
        renderer.set_slug_font(app.slug_font_id());
        let c = app.theme().tokens.surface.to_linear_rgba();
        gpu.clear(wgpu::Color {
            r: c[0] as f64,
            g: c[1] as f64,
            b: c[2] as f64,
            a: 1.0,
        });
        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.render_into(
            gpu.device(),
            gpu.queue(),
            &mut encoder,
            gpu.view(),
            gpu.size(),
            app.scene(),
            &**app.text_system(),
        );
        gpu.queue().submit([encoder.finish()]);
        gpu.read_rgba().unwrap()
    };
    let save = |name: &str, raw: &[u8]| {
        if let Some(dir) = std::env::var_os("MIKUI_CONTRAST_CAPTURE_DIR") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir).unwrap();
            let mut display = raw.to_vec();
            for pixel in display.chunks_exact_mut(4) {
                for c in &mut pixel[..3] {
                    *c = (linear_to_srgb(*c as f32 / 255.0) * 255.0).round() as u8;
                }
            }
            let mut png = png::Encoder::new(
                std::fs::File::create(dir.join(format!("sfnt-{sfnt}-{name}"))).unwrap(),
                800,
                1200,
            );
            png.set_color(png::ColorType::Rgba);
            png.set_depth(png::BitDepth::Eight);
            png.write_header()
                .unwrap()
                .write_image_data(&display)
                .unwrap();
        }
    };
    let luminance =
        |p: &[u8]| (0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64) / 255.0;
    let display = |p: &[u8]| {
        std::array::from_fn::<_, 3, _>(|i| {
            (linear_to_srgb(p[i] as f32 / 255.0) * 255.0).round() as u8
        })
    };
    let measure = |pixels: &[u8], rect: Rect, scale: f32, label: &str, minimum: f64| {
        let left = (rect.origin.x * scale).ceil().max(0.0) as usize;
        let top = (rect.origin.y * scale).ceil().max(0.0) as usize;
        let right = (rect.width_end() * scale).floor().min(800.0) as usize;
        let bottom = (rect.height_end() * scale).floor().min(1200.0) as usize;
        let mut low = &pixels[0..4];
        let mut high = low;
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for y in top..bottom {
            for x in left..right {
                let p = &pixels[(y * 800 + x) * 4..(y * 800 + x) * 4 + 4];
                let l = luminance(p);
                if l < lo {
                    lo = l;
                    low = p;
                }
                if l > hi {
                    hi = l;
                    high = p;
                }
            }
        }
        let ratio = (hi + 0.05) / (lo + 0.05);
        println!(
            "scale={scale} {label}: {:?} / {:?}, ratio={ratio:.4}",
            display(low),
            display(high)
        );
        assert!(
            ratio >= minimum,
            "{label}: actual contrast {ratio} < {minimum}"
        );
        (display(low), display(high))
    };
    for scale in [1.0, 2.0] {
        let (mut app, preference) = fixture::demo(scale);
        #[cfg(feature = "slug")]
        if sfnt {
            let mut system = mikui_text::CompositeTextSystem::new();
            let id = system
                .register_sfnt_face(
                    std::sync::Arc::from(
                        &include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf")[..],
                    ),
                    0,
                )
                .unwrap();
            app.set_text_system(std::sync::Arc::new(system));
            app.set_slug_font_id(Some(id));
        }
        assert!(app.update_frame());
        assert!(app.apply_tab_press(false));
        app.rebuild_scene_from_tree();
        let standard_scene = app.scene().clone();
        let standard_hits = app.hit_tests.clone();
        let standard = capture(&app);
        save(&format!("{scale}-standard.png"), &standard);
        preference.select(ContrastMode::High);
        assert!(app.update_frame());
        let high = capture(&app);
        assert_ne!(high, standard);
        let changed = high
            .chunks_exact(4)
            .zip(standard.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        println!(
            "scale={scale} sfnt={sfnt}: {changed} changed pixels; hit count={}",
            app.hit_tests.len()
        );
        save(&format!("{scale}-high.png"), &high);
        for label in [
            "Native semantic contrast",
            "Muted text",
            "High contrast",
            "Standard contrast",
            "Disabled action",
            "Destructive action",
            "Selected value",
            "Placeholder",
            "Disabled value",
        ] {
            let text = app
                .scene()
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Text(t) if t.content == label => Some(t),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing visible text {label}"));
            let (low, high_color) = measure(
                &high,
                text.rect,
                scale,
                label,
                if label.starts_with("Disabled") || label.starts_with("Destructive") {
                    4.5
                } else {
                    7.0
                },
            );
            assert_eq!(low, [0; 3]);
            let expected = match label {
                "Native semantic contrast" => [247, 247, 247],
                "Muted text" | "Placeholder" => [221, 221, 221],
                "High contrast" => [255, 255, 0],
                "Disabled action" => [128, 128, 0],
                "Destructive action" => [203, 121, 121],
                "Disabled value" => [186, 186, 186],
                _ => [255; 3],
            };
            let tolerance = if sfnt && label == "Disabled value" {
                10
            } else {
                2
            };
            assert!(
                high_color
                    .iter()
                    .zip(expected)
                    .all(|(&a, b)| a.abs_diff(b) <= tolerance),
                "{label}: unexpected actual color {high_color:?}"
            );
        }
        let focus = app.focused_node;
        let button = app
            .hit_tests
            .iter()
            .find(|h| Some(h.node) == focus)
            .unwrap()
            .rect;
        let ring = Rect::new(
            crate::Point::new(button.origin.x + 20.0, button.origin.y - 2.0),
            crate::Size::new(16.0, 1.0),
        );
        // Sample an interior ring pixel against the independently read page.
        let sample = |pixels: &[u8], x: f32, y: f32| {
            let offset = (((y * scale) as usize) * 800 + (x * scale) as usize) * 4;
            pixels[offset..offset + 4].to_vec()
        };
        let ring_pixel = sample(&high, ring.origin.x, ring.origin.y);
        let page_pixel = sample(&high, 4.0, 4.0);
        assert_eq!(display(&page_pixel), [0, 0, 0]);
        for (index, label, expected) in [
            (3, "invalid border", [255, 154, 154]),
            (4, "input border", [170, 170, 170]),
        ] {
            let rect = app
                .hit_tests
                .iter()
                .find(|h| h.node == app.focus_order()[index])
                .unwrap()
                .rect;
            let pixel = sample(&high, rect.center().x, rect.origin.y);
            let ratio = (luminance(&pixel) + 0.05) / (luminance(&page_pixel) + 0.05);
            println!(
                "scale={scale} {label}: {:?} / page {:?}, ratio={ratio:.4}",
                display(&pixel),
                display(&page_pixel)
            );
            assert!(ratio >= 3.0);
            assert!(display(&pixel)
                .iter()
                .zip(expected)
                .all(|(&a, b)| a.abs_diff(b) <= 2));
        }
        let ratio = (luminance(&ring_pixel) + 0.05) / (luminance(&page_pixel) + 0.05);
        println!(
            "scale={scale} focus ring {:?} / page {:?}, ratio={ratio:.4}",
            display(&ring_pixel),
            display(&page_pixel)
        );
        assert!(ratio >= 3.0);
        // CSS mixes `ring/50` with the page in sRGB: 0.5 * 255 + 0.5 * 0.
        assert!(display(&ring_pixel)
            .iter()
            .zip([128, 128, 0])
            .all(|(&a, b)| a.abs_diff(b) <= 1));
        // Real hover and armed press retain input routing and paint active fill.
        let center = button.center();
        app.pointer.update_cursor_raw(
            center.x as f64 * app.cursor_scale_factor(),
            center.y as f64 * app.cursor_scale_factor(),
        );
        app.rebuild_scene_from_tree();
        let hovered = capture(&app);
        assert_ne!(hovered, high);
        app.handle_mouse_press(center, std::time::Instant::now());
        app.rebuild_scene_from_tree();
        let active = capture(&app);
        assert_eq!(
            active, hovered,
            "primary hover and pressed share existing paint"
        );
        let text = app
            .scene()
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Text(t) if t.content == "High contrast" => Some(t),
                _ => None,
            })
            .unwrap();
        measure(&active, text.rect, scale, "pressed primary", 7.0);
        app.handle_mouse_release(center);
        // Focus/edit state and full selection survive the color-only transition.
        let field = app.focus_order()[3];
        app.handle_text_field_focus_click(Some(field));
        app.core
            .as_ref()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .set_text_field_value(field, "Selected value", 14, Some(0));
        app.rebuild_scene_from_tree();
        let selected_high = capture(&app);
        let field_bounds = app.hit_tests.iter().find(|h| h.node == field).unwrap().rect;
        let invalid_ring = sample(
            &selected_high,
            field_bounds.center().x,
            field_bounds.origin.y - 2.0,
        );
        let invalid_ring_ratio =
            (luminance(&invalid_ring) + 0.05) / (luminance(&page_pixel) + 0.05);
        println!(
            "scale={scale} invalid focus ring {:?} / page {:?}, ratio={invalid_ring_ratio:.4}",
            display(&invalid_ring),
            display(&page_pixel)
        );
        assert!(invalid_ring_ratio >= 3.0);
        assert!(display(&invalid_ring)
            .iter()
            .zip([255, 154, 154])
            .all(|(&a, b)| a.abs_diff(b) <= 2));
        save(&format!("{scale}-selected-high.png"), &selected_high);
        let field_rect = app.hit_tests.iter().find(|h| h.node == field).unwrap().rect;
        let selected_pair = measure(
            &selected_high,
            field_rect.inset(app.theme().input(true).padding),
            scale,
            "selected text on primary",
            7.0,
        );
        assert_eq!(selected_pair, ([0, 0, 0], [255, 255, 0]));
        let state = app
            .core
            .as_ref()
            .unwrap()
            .borrow()
            .tree()
            .get(field)
            .unwrap()
            .kind
            .clone();
        preference.select(ContrastMode::Standard);
        assert!(app.update_frame());
        assert_eq!(
            app.core
                .as_ref()
                .unwrap()
                .borrow()
                .tree()
                .focused_text_field(),
            Some(field)
        );
        assert_eq!(
            app.core
                .as_ref()
                .unwrap()
                .borrow()
                .tree()
                .get(field)
                .unwrap()
                .kind,
            state
        );
        preference.select(ContrastMode::High);
        assert!(app.update_frame());
        assert_eq!(capture(&app), selected_high);
        // Reset interaction state, then prove byte-exact standard restoration.
        app.core
            .as_ref()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .set_text_field_value(field, "Selected value", 14, None);
        app.blur_focused_text_field();
        app.set_focused_node(focus);
        app.pointer.on_cursor_left();
        preference.select(ContrastMode::Standard);
        assert!(app.update_frame());
        assert_eq!(app.scene(), &standard_scene);
        assert_eq!(app.hit_tests, standard_hits);
        assert_eq!(capture(&app), standard);
        let selection = app.contrast.take();
        app.rebuild_scene_from_tree();
        assert_eq!(
            capture(&app),
            standard,
            "unconfigured default pixels are unchanged"
        );
        app.contrast = selection;
        let mut custom = WgpuTheme::dark();
        custom.tokens.spacing.radius_card = 13.0;
        custom.tokens.body_foreground = crate::Color::rgba(0.1, 0.7, 0.9, 1.0);
        app.set_theme(custom);
        assert!(app.update_frame());
        let custom_scene = app.scene().clone();
        let custom_hits = app.hit_tests.clone();
        let custom_pixels = capture(&app);
        save(&format!("{scale}-custom.png"), &custom_pixels);
        preference.select(ContrastMode::High);
        assert!(app.update_frame());
        assert_eq!(app.theme().tokens.spacing, custom.tokens.spacing);
        assert_eq!(app.hit_tests, custom_hits);
        assert_ne!(capture(&app), custom_pixels);
        preference.select(ContrastMode::Standard);
        assert!(app.update_frame());
        assert_eq!(app.scene(), &custom_scene);
        assert_eq!(
            capture(&app),
            custom_pixels,
            "custom theme restores byte exactly"
        );
        println!("scale={scale}: default opt-out and custom pixels restore exactly; hits/focus/selection preserved");
    }
}

#[test]
fn preselected_handle_and_owned_tick_apply_without_remounting() {
    let mut app = WgpuApp::with_app_tree(
        mikui_core::components::Mikui::new()
            .child(mikui_core::components::Text::new("Owner settings")),
        crate::bridge::WgpuRendererRegistry::with_defaults(),
    );
    assert!(app.contrast.is_none());
    assert!(app.update_frame());
    let standard = app.scene().clone();
    let preference = ContrastPreference::default();
    preference.select(ContrastMode::High);
    app.enable_contrast(preference.clone()).unwrap();
    assert_eq!(app.theme(), &WgpuTheme::light().with_high_contrast());
    assert!(app.update_frame());
    preference.select(ContrastMode::Standard);
    app.on_about_to_wait_tick();
    assert_eq!(app.theme(), &WgpuTheme::light());
    assert!(app.update_frame());
    assert_eq!(app.scene(), &standard);
}

#[cfg(feature = "slug")]
#[test]
fn contrast_and_plain_font_preferences_restore_independently() {
    use super::super::{FontFaces, FontPreference};
    use std::sync::Arc;
    let (mut app, contrast) = fixture::demo(1.0);
    let mut system = mikui_text::CompositeTextSystem::new();
    let authored = system
        .register_sfnt_face(
            Arc::from(&include_bytes!("../../text/tests/fixtures/abel/Abel-Regular.ttf")[..]),
            0,
        )
        .unwrap();
    let plain = system
        .register_sfnt_face(
            Arc::from(&include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf")[..]),
            0,
        )
        .unwrap();
    app.set_text_system(Arc::new(system));
    app.set_slug_font_id(Some(authored));
    let font = FontPreference::default();
    app.enable_plain_font(
        FontFaces {
            regular: plain,
            bold: None,
            medium: None,
        },
        font.clone(),
    )
    .unwrap();
    assert!(app.update_frame());
    let standard = app.scene().clone();
    font.select(super::super::FontMode::Plain);
    contrast.select(ContrastMode::High);
    assert!(app.update_frame());
    assert_eq!(font.mode(), super::super::FontMode::Plain);
    assert_eq!(app.theme(), &WgpuTheme::light().with_high_contrast());
    contrast.select(ContrastMode::Standard);
    assert!(app.update_frame());
    assert_eq!(font.mode(), super::super::FontMode::Plain);
    assert_eq!(app.theme(), &WgpuTheme::light());
    font.select(super::super::FontMode::Authored);
    assert!(app.update_frame());
    assert_eq!(contrast.mode(), ContrastMode::Standard);
    assert_eq!(app.scene(), &standard);
}
