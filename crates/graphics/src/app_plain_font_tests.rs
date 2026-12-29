use super::*;
use crate as backend;
use crate::types::{FontWeight, Primitive, Rect};
use mikui_text::{HintingMode, TextRenderClass};
use mikui_vector::{SlugBlobCache, SlugConfig};

#[path = "../examples/plain_font/fixture.rs"]
mod fixture;

fn fonts(app: &WgpuApp) -> [Option<FontId>; 3] {
    [
        app.slug_font_id(),
        app.slug_font_id_bold(),
        app.slug_font_id_medium(),
    ]
}

fn paragraph(app: &WgpuApp) -> Rect {
    app.scene()
        .primitives
        .iter()
        .find_map(|p| match p {
            Primitive::Text(t) if t.content.starts_with("A decorative") => Some(t.rect),
            _ => None,
        })
        .unwrap()
}

fn check_text_lanes(app: &WgpuApp) {
    let mut cache = SlugBlobCache::new(SlugConfig::new(4, 4, 1));
    let [regular, bold, medium] = fonts(app);
    let expand = |primitives: &[Primitive], cache: &mut SlugBlobCache| {
        crate::slug_text::expand_slug_text(
            primitives,
            regular,
            bold,
            medium,
            HintingMode::None,
            app.ui_scale(),
            &**app.text_system(),
            cache,
        )
    };
    let mut weights = [false; 3];
    let mut positioned_slug = 0;
    let mut bitmap_missing = 0;
    let mut system_drawn = 0;
    for primitive in &app.scene().primitives {
        match primitive {
            Primitive::Text(text) => {
                weights[match text.style.weight {
                    FontWeight::Regular => 0,
                    FontWeight::Bold => 1,
                    FontWeight::Medium => 2,
                }] = true;
                let expanded = expand(std::slice::from_ref(primitive), &mut cache);
                assert!(expanded
                    .iter()
                    .any(|p| matches!(p, Primitive::SlugGlyph(_))));
                assert!(
                    !expanded
                        .iter()
                        .any(|p| matches!(p, Primitive::Text(t) if !t.content.trim().is_empty())),
                    "visible ASCII component {:?} must not silently degrade to bitmap: {:?}",
                    text.content,
                    expanded
                        .iter()
                        .filter_map(|p| if let Primitive::Text(t) = p {
                            Some(&t.content)
                        } else {
                            None
                        })
                        .collect::<Vec<_>>()
                );
            }
            Primitive::PositionedText { run, .. }
                if app.text_system().is_system_face(run.font_id) =>
            {
                system_drawn += expand(std::slice::from_ref(primitive), &mut cache)
                    .iter()
                    .filter(|p| matches!(p, Primitive::Image(_) | Primitive::SlugGlyph(_)))
                    .count();
            }
            Primitive::PositionedText { run, .. } if run.render_class == TextRenderClass::Slug => {
                assert!([regular, bold].contains(&Some(run.font_id)));
                positioned_slug += run.glyphs.len();
                assert!(expand(std::slice::from_ref(primitive), &mut cache)
                    .iter()
                    .any(|p| matches!(p, Primitive::SlugGlyph(_))));
            }
            Primitive::PositionedText { run, .. }
                if run.render_class == TextRenderClass::Bitmap =>
            {
                assert_eq!(run.font_id, FontId::BITMAP);
                bitmap_missing += run
                    .glyphs
                    .iter()
                    .filter(|g| g.fallback_char == Some('🦀'))
                    .count();
            }
            _ => {}
        }
    }
    assert_eq!(weights, [true; 3]);
    assert!(positioned_slug > 0);
    // Where the system's fonts are used, the app draws the unmapped scalar.
    // A Linux system may have no font for it, and then draws the box.
    #[cfg(target_os = "linux")]
    let by_system = {
        let found = mikui_native::system_text::__debug_has_font("🦀", None);
        assert!(
            found || std::env::var_os("MIKUI_REQUIRE_SYSTEM_FONTS").is_none(),
            "no font for 🦀"
        );
        found
    };
    #[cfg(not(target_os = "linux"))]
    let by_system = cfg!(any(target_os = "macos", target_os = "windows"));
    let expected = if by_system { (0, 1) } else { (1, 0) };
    assert_eq!(
        (bitmap_missing, system_drawn),
        expected,
        "unmapped scalar is drawn once, by the system or as a placeholder"
    );
}

#[test]
fn explicit_selection_restores_layout_focus_and_scaled_hits_in_both_text_lanes() {
    use crate::platform::{KeyCode, PhysicalKey};
    for scale in [1.0, 2.0] {
        let (mut app, preference) = fixture::demo(scale);
        assert_eq!(preference.mode(), FontMode::Authored);
        assert!(app.update_frame());
        assert!(app.apply_tab_press(false));
        app.rebuild_scene_from_tree();
        let focus = app.focused_node;
        let authored_fonts = fonts(&app);
        let authored_scene = app.scene().clone();
        let authored_hits = app.hit_tests.clone();
        let order = app.focus_order();
        let authored_paragraph = paragraph(&app);
        check_text_lanes(&app);
        assert!(
            !app.update_frame(),
            "unchanged preference leaves a clean tree idle"
        );
        app.redraw_requested = false;

        let key = PhysicalKey::Code(KeyCode::Space);
        assert!(app.handle_activation_key(key, " ", true, false));
        assert!(app.handle_activation_key(key, " ", false, false));
        assert_eq!(
            preference.mode(),
            FontMode::Plain,
            "real Button callback selects Plain"
        );
        assert!(app.update_frame());
        assert!(app.redraw_requested);
        assert_eq!(app.focused_node, focus);
        assert_ne!(fonts(&app), authored_fonts);
        check_text_lanes(&app);
        let plain_paragraph = paragraph(&app);
        println!("paragraph authored={authored_paragraph:?} plain={plain_paragraph:?}");
        assert_ne!(plain_paragraph.size.height, authored_paragraph.size.height);
        assert_ne!(
            app.hit_tests[0].rect.origin.y,
            authored_hits[0].rect.origin.y
        );
        assert_eq!(
            app.hit_tests.iter().map(|h| h.node).collect::<Vec<_>>(),
            authored_hits.iter().map(|h| h.node).collect::<Vec<_>>()
        );
        for hit in &app.hit_tests {
            assert!(hit.rect.origin.x >= 0.0 && hit.rect.width_end() <= app.scene().viewport.width);
            assert!(
                hit.rect.origin.y >= 0.0 && hit.rect.height_end() <= app.scene().viewport.height
            );
        }
        println!("scale={scale}: paragraph height {} -> {}, first action top {} -> {}; focus={focus:?}; ordinary regular/bold/medium + positioned SFNT/bitmap passed", authored_paragraph.size.height, plain_paragraph.size.height, authored_hits[0].rect.origin.y, app.hit_tests[0].rect.origin.y);

        // Reverse without transferring keyboard focus. Exact scene/hit restoration
        // detects stale subtree metrics even though tree revisions did not change.
        preference.select(FontMode::Authored);
        assert!(app.update_frame());
        assert_eq!(fonts(&app), authored_fonts);
        assert_eq!(app.focused_node, focus);
        assert_eq!(app.scene(), &authored_scene);
        assert_eq!(app.hit_tests, authored_hits);
        app.redraw_requested = false;
        assert!(!app.update_frame());
        assert!(
            !app.redraw_requested,
            "identical selection must not schedule redraw"
        );

        // Real app press/release dispatch at fresh, physically scaled centers.
        // The second target has moved after the first callback's font reflow.
        for (index, mode) in [(0, FontMode::Plain), (1, FontMode::Authored)] {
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
        app.set_focused_node(focus);
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, Some(order[1]));
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node, focus, "disabled action is skipped");
    }
}

#[test]
fn missing_and_bitmap_faces_reject_configuration_without_mutating_defaults() {
    use crate::{
        bridge::WgpuRendererRegistry,
        types::{Scene, Size},
    };
    use mikui_core::components::{Mikui, Text};
    use mikui_text::FontIdAllocator;
    let mut app = WgpuApp::with_app_tree(
        Mikui::new().child(Text::new("Bitmap default")),
        WgpuRendererRegistry::with_defaults(),
    );
    // #1197: this test's subject is the no-font-configured state, so it opts
    // into the bitmap face rather than the default Lato.
    app.set_text_system(std::sync::Arc::new(mikui_text::BitmapTextSystem::new()));
    assert!(app.update_frame());
    let scene = app.scene().clone();
    for regular in [FontId::BITMAP, FontIdAllocator::new().allocate().unwrap()] {
        assert!(app
            .enable_plain_font(
                FontFaces {
                    regular,
                    bold: None,
                    medium: None
                },
                FontPreference::default()
            )
            .is_err());
        assert!(app.plain_font.is_none());
        assert_eq!(fonts(&app), [None; 3]);
        assert!(!app.update_frame());
        assert_eq!(app.scene(), &scene);
    }
    let (mut configured, _) = fixture::demo(1.0);
    let original = configured.plain_font.take().unwrap();
    let mut invalid_weight = original.plain;
    invalid_weight.medium = Some(FontId::BITMAP);
    assert!(configured
        .enable_plain_font(invalid_weight, FontPreference::default())
        .is_err());
    assert!(configured.plain_font.is_none());
    assert_eq!(fonts(&configured), original.authored);
    let mut raw = WgpuApp::new(Scene::new(Size::new(100.0, 100.0)));
    assert!(raw
        .enable_plain_font(original.plain, FontPreference::default())
        .is_err());
}

#[test]
fn owned_event_tick_consumes_selection_and_requests_one_relayout() {
    let (mut app, preference) = fixture::demo(1.0);
    assert!(app.update_frame());
    preference.select(FontMode::Plain);
    app.on_about_to_wait_tick();
    assert_eq!(app.plain_font.as_ref().unwrap().applied, FontMode::Plain);
    assert!(app.core().unwrap().borrow().tree().is_dirty());
    assert!(app.update_frame());
    preference.select(FontMode::Plain);
    app.on_about_to_wait_tick();
    assert!(!app.update_frame());
}

#[test]
fn absent_plain_weights_preserve_existing_resolution_and_restore_bitmap() {
    use crate::bridge::WgpuRendererRegistry;
    use mikui_core::components::{Button, Mikui, Text};
    let (source, _) = fixture::demo(1.0);
    let regular = source.plain_font.as_ref().unwrap().plain.regular;
    let bold = source.plain_font.as_ref().unwrap().plain.bold.unwrap();
    let core = Mikui::new()
        .child(Text::from_markup("Regular <strong>bold</strong>"))
        .child(Button::new("Medium").on_press(|| {}));
    let mut app = WgpuApp::with_app_tree_and_text_system(
        core,
        WgpuRendererRegistry::with_defaults(),
        source.text_system().clone(),
    );
    let preference = FontPreference::default();
    app.enable_plain_font(
        FontFaces {
            regular,
            bold: None,
            medium: None,
        },
        preference.clone(),
    )
    .unwrap();
    assert!(app.update_frame());
    let bitmap = app.scene().clone();
    preference.select(FontMode::Plain);
    assert!(app.update_frame());
    assert_eq!(fonts(&app), [Some(regular), None, None]);
    assert!(app.scene().primitives.iter().any(|p| matches!(p, Primitive::PositionedText { run, .. } if run.render_class == TextRenderClass::Slug)));
    assert!(
        app.scene()
            .primitives
            .iter()
            .any(|p| matches!(p, Primitive::PositionedText { run, .. } if run.font_id == bold)),
        "rich strong retains existing same-family bold resolution"
    );
    preference.select(FontMode::Authored);
    assert!(app.update_frame());
    assert_eq!(fonts(&app), [None; 3]);
    assert_eq!(app.scene(), &bitmap);
}

#[cfg(all(feature = "offscreen", target_os = "macos"))]
#[test]
#[ignore = "requires a real Metal adapter; run explicitly with --ignored --nocapture"]
fn metal_readback_changes_both_text_lanes_and_restores_pixels() {
    use crate::render::offscreen::OffscreenRenderer;
    use crate::{EmbeddedColorSpace, EmbeddedRenderer};
    let gpu = OffscreenRenderer::with_backends(wgpu::Backends::METAL, 640, 960).unwrap();
    assert_eq!(gpu.adapter_info().backend, wgpu::Backend::Metal);
    println!("real readback adapter: {:?}", gpu.adapter_info());
    // Keep the renderer and its Slug cache warm through every transition.
    let mut renderer =
        EmbeddedRenderer::new(gpu.device(), gpu.format(), EmbeddedColorSpace::Linear);
    let mut capture = |app: &WgpuApp, scene: &crate::Scene| {
        let [regular, bold, medium] = fonts(app);
        renderer.set_slug_font(regular);
        renderer.set_slug_font_bold(bold);
        renderer.set_slug_font_medium(medium);
        gpu.clear(wgpu::Color::WHITE);
        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer.render_into(
            gpu.device(),
            gpu.queue(),
            &mut encoder,
            gpu.view(),
            gpu.size(),
            scene,
            &**app.text_system(),
        );
        gpu.queue().submit([encoder.finish()]);
        let mut pixels = gpu.read_rgba().unwrap();
        // The target stores linear RGB; encode the opaque-white composition
        // for inspection as PNG without changing the equality/difference proof.
        for pixel in pixels.chunks_exact_mut(4) {
            for value in &mut pixel[..3] {
                *value =
                    (crate::types::linear_to_srgb(*value as f32 / 255.0) * 255.0).round() as u8;
            }
        }
        pixels
    };
    let save = |name: &str, pixels: &[u8]| {
        if let Some(directory) = std::env::var_os("MIKUI_PLAIN_FONT_CAPTURE_DIR") {
            let directory = std::path::PathBuf::from(directory);
            std::fs::create_dir_all(&directory).unwrap();
            let file = std::fs::File::create(directory.join(name)).unwrap();
            let mut encoder = png::Encoder::new(file, 640, 960);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(pixels)
                .unwrap();
        }
    };
    for scale in [1.0, 2.0] {
        let (mut app, preference) = fixture::demo(scale);
        assert!(app.update_frame());
        let authored = capture(&app, app.scene());
        save(&format!("{scale}-authored.png"), &authored);
        preference.select(FontMode::Plain);
        assert!(app.update_frame());
        let plain = capture(&app, app.scene());
        save(&format!("{scale}-plain.png"), &plain);
        assert_ne!(plain, authored);
        // Isolate each lane so unrelated changed chrome cannot satisfy the proof.
        for positioned in [false, true] {
            let mut plain_lane = app.scene().clone();
            plain_lane.primitives.retain(|p| {
                if positioned {
                    matches!(p, Primitive::PositionedText { .. })
                } else {
                    matches!(p, Primitive::Text(_))
                }
            });
            let plain_pixels = capture(&app, &plain_lane);
            preference.select(FontMode::Authored);
            assert!(app.update_frame());
            let mut authored_lane = app.scene().clone();
            authored_lane.primitives.retain(|p| {
                if positioned {
                    matches!(p, Primitive::PositionedText { .. })
                } else {
                    matches!(p, Primitive::Text(_))
                }
            });
            let authored_pixels = capture(&app, &authored_lane);
            let changed = plain_pixels
                .chunks_exact(4)
                .zip(authored_pixels.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count();
            assert!(changed > 100, "each text lane must visibly change");
            println!("Metal scale={scale} positioned={positioned}: {changed} changed pixels");
            preference.select(FontMode::Plain);
            assert!(app.update_frame());
        }
        preference.select(FontMode::Authored);
        assert!(app.update_frame());
        assert_eq!(
            capture(&app, app.scene()),
            authored,
            "byte-exact pixel restoration"
        );
    }
    let mut bitmap = WgpuApp::with_app_tree(
        mikui_core::components::Mikui::new()
            .child(mikui_core::components::Text::new("Bitmap default 🦀")),
        crate::bridge::WgpuRendererRegistry::with_defaults(),
    );
    bitmap.set_surface_size(640, 960, 1.0);
    assert!(bitmap.update_frame());
    let before = capture(&bitmap, bitmap.scene());
    assert!(
        before.chunks_exact(4).any(|p| p[..3] != [255; 3]),
        "bitmap lane must actually paint"
    );
    assert!(bitmap
        .enable_plain_font(
            FontFaces {
                regular: FontId::BITMAP,
                bold: None,
                medium: None
            },
            FontPreference::default()
        )
        .is_err());
    assert!(!bitmap.update_frame());
    assert_eq!(capture(&bitmap, bitmap.scene()), before);
    println!("Metal bitmap-only default paints and rejected preference leaves pixels unchanged");
}
