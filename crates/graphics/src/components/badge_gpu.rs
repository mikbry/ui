//! Opt-in GPU acceptance tests. Vulkan/Lavapipe by default; set
//! MIKUI_BADGE_GPU_BACKEND=metal for an explicit macOS host fallback.
use super::*;
use crate::render::{build_ui_pipeline, gui_vertices};
use crate::{EmbeddedColorSpace, EmbeddedRenderer, OffscreenRenderer};
use mikui_text::BitmapTextSystem;
use wgpu::util::DeviceExt;

fn harness() -> OffscreenRenderer {
    let metal = std::env::var("MIKUI_BADGE_GPU_BACKEND").as_deref() == Ok("metal");
    let backends = if metal {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    let host = OffscreenRenderer::with_backends(backends, 64, 64).expect("badge GPU adapter");
    eprintln!("badge chrome adapter: {:?}", host.adapter_info());
    assert_eq!(
        host.adapter_info().backend,
        if metal {
            wgpu::Backend::Metal
        } else {
            wgpu::Backend::Vulkan
        }
    );
    if !metal {
        assert_eq!(host.adapter_info().device_type, wgpu::DeviceType::Cpu);
    }
    host
}

fn pixel(image: &[u8], x: usize, y: usize) -> [u8; 4] {
    image[(y * 64 + x) * 4..(y * 64 + x + 1) * 4]
        .try_into()
        .unwrap()
}

// Exercise the real pipelines at both sample counts; EmbeddedRenderer's
// public host contract is single-sampled, so clipping is tested separately.
fn render(host: &OffscreenRenderer, scene: &Scene, samples: u32) -> Vec<u8> {
    let device = host.device();
    let msaa = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("badge MSAA target"),
        size: wgpu::Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format: host.format(),
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = msaa.create_view(&Default::default());
    let pipeline = build_ui_pipeline(device, host.format(), samples, "fs_ui_triangles");
    let vertices = gui_vertices(&crate::tessellate_scene(scene), 64.0, 64.0, None);
    let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("badge legacy vertices"),
        contents: bytemuck::cast_slice(&vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    #[cfg(feature = "slug")]
    let adapter = crate::SlugAdapter::new(device, host.format(), samples);
    #[cfg(feature = "slug")]
    let paints: Vec<_> = scene
        .primitives
        .iter()
        .filter_map(|primitive| {
            use mikui_vector2d_wgpu::{PathPaint, PlacedVectorPath};
            let Primitive::VectorPathWithBorder {
                fill,
                border,
                border_color,
            } = primitive
            else {
                if let Primitive::VectorPath(path) = primitive {
                    return Some(PathPaint::Fill(PlacedVectorPath {
                        path: (*path.path).clone(),
                        origin_px: path.origin_px,
                        scale_px_per_unit: path.scale_px_per_unit,
                        color: path.fill_color.unwrap().to_linear_rgba(),
                    }));
                }
                return None;
            };
            Some(PathPaint::BorderedFill {
                fill: PlacedVectorPath {
                    path: (*fill.path).clone(),
                    origin_px: fill.origin_px,
                    scale_px_per_unit: fill.scale_px_per_unit,
                    color: fill.fill_color.unwrap().to_linear_rgba(),
                },
                border: (**border).clone(),
                border_color: border_color.to_linear_rgba(),
                opacity: 1.0,
            })
        })
        .collect();
    #[cfg(feature = "slug")]
    let prepared = adapter.prepare_path_paints(device, host.queue(), [64.0, 64.0], 1.0, &paints);
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("badge coverage"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: if samples == 1 { host.view() } else { &view },
                depth_slice: None,
                resolve_target: (samples > 1).then_some(host.view()),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if !vertices.is_empty() {
            pass.set_pipeline(&pipeline);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..vertices.len() as u32, 0..1);
        }
        #[cfg(feature = "slug")]
        if let Some(prepared) = &prepared {
            adapter.draw(&mut pass, prepared);
        }
    }
    host.queue().submit([encoder.finish()]);
    host.read_rgba().expect("badge readback")
}

fn embedded(
    host: &OffscreenRenderer,
    renderer: &mut EmbeddedRenderer,
    scene: &Scene,
    text: &dyn mikui_text::TextSystem,
) -> Vec<u8> {
    host.clear(wgpu::Color::TRANSPARENT);
    let mut encoder = host.device().create_command_encoder(&Default::default());
    renderer.render_into(
        host.device(),
        host.queue(),
        &mut encoder,
        host.view(),
        host.size(),
        scene,
        text,
    );
    host.queue().submit([encoder.finish()]);
    host.read_rgba().expect("badge glyph readback")
}

fn assert_pixel_close(actual: [u8; 4], expected: [u8; 4]) {
    assert!(
        actual
            .into_iter()
            .zip(expected)
            .all(|(a, b)| a.abs_diff(b) <= 2),
        "{actual:?} vs {expected:?}"
    );
}

fn themes() -> [WgpuTheme; 3] {
    let mut translucent = WgpuTheme::light();
    translucent.tokens.primary = Color::rgba(0.0, 0.0, 1.0, 0.6);
    translucent.tokens.destructive = Color::rgba(1.0, 0.0, 0.0, 0.6);
    translucent.tokens.secondary = Color::rgba(0.0, 1.0, 1.0, 0.6);
    translucent.tokens.border = Color::rgba(1.0, 0.0, 0.0, 0.5);
    [WgpuTheme::light(), WgpuTheme::dark(), translucent]
}

#[test]
fn badge_gpu_all_variants_sizes_colors_interior_outline_and_transparency() {
    let host = harness();
    for samples in [1, 4] {
        for theme in themes() {
            for size in SIZES {
                for variant in VARIANTS {
                    for width in [0.0, 0.25, 2.0, 48.0] {
                        let mut theme = theme;
                        theme.tokens.spacing.stroke_width_hairline = width;
                        let mut actual = scene();
                        badge(&mut actual, chip(size), "", variant, size, &theme);
                        actual.primitives.pop();
                        let mut expected = scene();
                        legacy(&mut expected, chip(size), "", variant, size, &theme);
                        expected.primitives.pop();
                        let actual = render(&host, &actual, samples);
                        let expected = render(&host, &expected, samples);
                        for image in [&actual, &expected] {
                            for (x, y) in [(8, 20), (32, 19), (7, 26), (56, 26)] {
                                assert_eq!(
                                    pixel(image, x, y),
                                    [0; 4],
                                    "outside/corner {variant:?}/{size:?}"
                                );
                            }
                        }
                        // Straight edges and interior: preserve the old color and
                        // fractional top-edge coverage, including inset stroke clamps.
                        for (x, y) in [(32, 20), (32, 21), (32, 24), (32, 26)] {
                            assert_pixel_close(pixel(&actual, x, y), pixel(&expected, x, y));
                        }
                        let area =
                            |image: &[u8]| image.chunks(4).map(|p| f64::from(p[3])).sum::<f64>();
                        if area(&expected) > 0.0 {
                            let ratio = area(&actual) / area(&expected);
                            assert!(
                                (0.95..=1.05).contains(&ratio),
                                "coverage {ratio}, {variant:?}/{size:?}, {samples}x width {width}"
                            );
                            assert!(
                                actual
                                    .chunks(4)
                                    .filter(|p| (3..252).contains(&p[3]))
                                    .count()
                                    >= 8
                            );
                        } else {
                            assert!(actual.iter().all(|v| *v == 0), "transparent {variant:?}");
                        }
                        #[cfg(not(feature = "slug"))]
                        assert_eq!(actual, expected);
                    }
                }
            }
        }
    }
}

#[test]
fn badge_gpu_independent_radius_clamps_at_1x_and_4x() {
    let host = harness();
    for samples in [1, 4] {
        for size in SIZES {
            for dimensions in [
                Size::new(48.0, 22.0),
                Size::new(22.0, 48.0),
                Size::new(48.0, 14.0),
                Size::new(20.0, 20.0),
            ] {
                for (radius, corner, inset) in [
                    (-2.0, 255, 255),
                    (0.0, 255, 255),
                    (6.0, 0, 255),
                    (100.0, 0, 0),
                ] {
                    let mut theme = WgpuTheme::light();
                    theme.tokens.primary = Color::rgb(0.0, 0.0, 1.0);
                    theme.tokens.spacing.radius_compact = if size == BadgeSize::Default {
                        radius
                    } else {
                        3.0
                    };
                    theme.tokens.spacing.radius_tight =
                        if size == BadgeSize::Sm { radius } else { 3.0 };
                    let mut actual = scene();
                    badge(
                        &mut actual,
                        Rect::new(Point::new(8.0, 8.0), dimensions),
                        "",
                        BadgeVariant::Default,
                        size,
                        &theme,
                    );
                    actual.primitives.pop();
                    let image = render(&host, &actual, samples);
                    assert_eq!(
                        pixel(&image, 8, 8)[3],
                        corner,
                        "radius {radius}, {dimensions:?}, {size:?}, {samples}x"
                    );
                    // The 14px pill's clamped radius is 7, so (10,10)
                    // is inside; for radius >=10 it is outside.
                    let inset = if radius == 100.0 && dimensions.height == 14.0 {
                        255
                    } else {
                        inset
                    };
                    assert_eq!(
                        pixel(&image, 10, 10)[3],
                        inset,
                        "radius {radius}, {dimensions:?}, {size:?}, {samples}x"
                    );
                    assert_eq!(pixel(&image, 20, 14), [0, 0, 255, 255]);
                    assert_eq!(pixel(&image, 7, 14), [0; 4]);
                }
            }
        }
    }
}

#[test]
fn badge_gpu_real_glyphs_preserve_label_placement_and_paint_order() {
    let host = harness();
    // On a whole pixel, where a stroked quad is put. The fractional edge is
    // compared in `badge_gpu_all_variants_sizes_colors_interior_outline_and_transparency`.
    let chip = |size| Rect::new(Point::new(8.0, 20.0), chip(size).size);
    let mut renderer =
        EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
    let bitmap = BitmapTextSystem::new();
    #[cfg(feature = "slug")]
    let (sfnt, font) = {
        let mut text = mikui_text::CompositeTextSystem::new();
        let font = text
            .register_sfnt_face(
                std::sync::Arc::from(
                    &include_bytes!("../../../text/tests/fixtures/abel/Abel-Regular.ttf")[..],
                ),
                0,
            )
            .expect("Abel fixture");
        (text, font)
    };
    let text_lanes: Vec<(
        &str,
        &dyn mikui_text::TextSystem,
        Option<mikui_text::FontId>,
    )> = vec![
        ("bitmap", &bitmap, None),
        #[cfg(feature = "slug")]
        ("slug", &sfnt, Some(font)),
    ];
    let mut bitmap_label = None;
    for (lane, text, _font) in text_lanes {
        #[cfg(feature = "slug")]
        renderer.set_slug_font(_font);
        for (theme_index, theme) in themes().iter().enumerate() {
            for size in SIZES {
                for variant in VARIANTS {
                    let mut actual = scene();
                    badge(&mut actual, chip(size), "Mg", variant, size, theme);
                    let mut expected = scene();
                    legacy(&mut expected, chip(size), "Mg", variant, size, theme);
                    let mut label = scene();
                    label
                        .primitives
                        .push(actual.primitives.last().unwrap().clone());
                    let label_image = embedded(&host, &mut renderer, &label, text);
                    let Primitive::Text(label) = &label.primitives[0] else {
                        unreachable!()
                    };
                    let ink: Vec<_> = label_image
                        .chunks(4)
                        .enumerate()
                        .filter(|(_, p)| p[3] > 0)
                        .map(|(i, _)| (i % 64, i / 64))
                        .collect();
                    assert!(
                        ink.len() > 10,
                        "real glyphs must draw: {lane}/{size:?}/{variant:?}"
                    );
                    assert!(ink.iter().all(|&(x, y)| x as f32 >= label.rect.origin.x
                        && (x as f32) < label.rect.width_end()
                        && y as f32 >= label.rect.origin.y.floor()
                        && (y as f32) < label.rect.height_end().ceil()));
                    let actual_image = embedded(&host, &mut renderer, &actual, text);
                    let expected_image = embedded(&host, &mut renderer, &expected, text);
                    let mut chrome = actual.clone();
                    chrome.primitives.pop();
                    let chrome_image = embedded(&host, &mut renderer, &chrome, text);
                    assert_ne!(actual_image, chrome_image, "label paints above chrome");
                    for &(x, y) in &ink {
                        assert_pixel_close(
                            pixel(&actual_image, x, y),
                            pixel(&expected_image, x, y),
                        );
                    }
                    if matches!(variant, BadgeVariant::Ghost | BadgeVariant::Link) {
                        assert_eq!(actual_image, label_image, "transparent chrome");
                        assert_eq!(actual_image, expected_image);
                    }
                    #[cfg(not(feature = "slug"))]
                    assert_eq!(actual_image, expected_image);
                    if theme_index == 0
                        && size == BadgeSize::Default
                        && variant == BadgeVariant::Default
                    {
                        if lane == "bitmap" {
                            bitmap_label = Some(label_image);
                        } else {
                            assert_ne!(
                                bitmap_label.as_ref().unwrap(),
                                &label_image,
                                "real SFNT routing changes glyph pixels"
                            );
                        }
                    }
                    // Optional local evidence for cross-adapter comparisons.
                    if let Ok(dir) = std::env::var("MIKUI_BADGE_READBACK_DIR") {
                        std::fs::create_dir_all(&dir).unwrap();
                        std::fs::write(
                            format!("{dir}/{lane}-{theme_index}-{size:?}-{variant:?}.rgba"),
                            actual_image,
                        )
                        .unwrap();
                        std::fs::write(
                            format!("{dir}/{lane}-{theme_index}-{size:?}-{variant:?}.legacy.rgba"),
                            expected_image,
                        )
                        .unwrap();
                    }
                }
            }
        }
    }
}
