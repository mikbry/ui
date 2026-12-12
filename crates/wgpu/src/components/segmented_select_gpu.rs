//! Opt-in GPU acceptance tests. Vulkan/Lavapipe by default; set
//! MIKUI_SEGMENTED_GPU_BACKEND=metal for an explicit macOS host fallback.
use super::*;
use crate::render::{build_ui_pipeline, gui_vertices};
use crate::{EmbeddedColorSpace, EmbeddedRenderer, OffscreenRenderer};
use mikui_text::BitmapTextSystem;
use wgpu::util::DeviceExt;

fn harness() -> OffscreenRenderer {
    let metal = std::env::var("MIKUI_SEGMENTED_GPU_BACKEND").as_deref() == Ok("metal");
    let backends = if metal {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    let host =
        OffscreenRenderer::with_backends(backends, 64, 64).expect("segmented select GPU adapter");
    eprintln!("segmented select chrome adapter: {:?}", host.adapter_info());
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
// public host contract is single-sampled.
fn render(host: &OffscreenRenderer, scene: &Scene, samples: u32) -> Vec<u8> {
    let device = host.device();
    let msaa = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("segmented select MSAA target"),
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
        label: Some("segmented select legacy vertices"),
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
            label: Some("segmented select coverage"),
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
    host.read_rgba().expect("segmented select readback")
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
    host.read_rgba().expect("segmented select glyph readback")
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

fn styles() -> Vec<SegmentedStyle> {
    let light = WgpuTheme::light().segmented_select();
    let dark = WgpuTheme::dark().segmented_select();
    let translucent = SegmentedStyle {
        track_fill: Color::rgba(0.0, 0.0, 1.0, 0.6),
        track_stroke: Color::rgba(1.0, 0.0, 0.0, 0.5),
        highlight_fill: Color::rgba(0.0, 1.0, 0.0, 0.6),
        ..light
    };
    let disabled = SegmentedStyle {
        track_fill: light.track_fill.multiply_alpha(0.45),
        track_stroke: light.track_stroke.multiply_alpha(0.45),
        highlight_fill: light.highlight_fill.multiply_alpha(0.45),
        label_idle: light.label_idle.multiply_alpha(0.45),
        label_active: light.label_active.multiply_alpha(0.45),
        ..light
    };
    let transparent = SegmentedStyle {
        track_fill: Color::TRANSPARENT,
        track_stroke: Color::TRANSPARENT,
        highlight_fill: Color::TRANSPARENT,
        ..light
    };
    vec![light, dark, translucent, disabled, transparent]
}

#[test]
fn segmented_gpu_colors_selection_tight_single_and_exact_bitmap_readbacks() {
    let host = harness();
    let mut renderer =
        EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
    let text = BitmapTextSystem::new();
    for (style_index, style) in styles().iter().enumerate() {
        for (geometry, bounds, count) in [
            ("normal", rect(48.0, 24.0), 3),
            ("single", rect(48.0, 24.0), 1),
            ("tight", rect(8.0, 8.0), 3),
            ("consumed", rect(4.0, 4.0), 1),
        ] {
            for selected in 0..=count {
                for width in [0.0, 0.25, 2.0, 48.0] {
                    let style = SegmentedStyle {
                        track_stroke_width: width,
                        ..*style
                    };
                    let labels = vec![""; count];
                    let (mut actual, mut expected) = pair(bounds, &labels, selected, &style);
                    actual
                        .primitives
                        .retain(|p| !matches!(p, Primitive::Text(_)));
                    expected
                        .primitives
                        .retain(|p| !matches!(p, Primitive::Text(_)));
                    let image = embedded(&host, &mut renderer, &actual, &text);
                    let old = embedded(&host, &mut renderer, &expected, &text);
                    #[cfg(not(feature = "slug"))]
                    assert_eq!(image, old, "exact no-Slug frame");
                    assert_eq!(pixel(&image, 7, 8), [0; 4]);
                    assert_eq!(pixel(&image, 56, 20), [0; 4]);
                    if geometry == "normal" || geometry == "single" {
                        for (x, y) in [(32, 8), (32, 9), (16, 20), (32, 20), (48, 20)] {
                            assert_pixel_close(pixel(&image, x, y), pixel(&old, x, y));
                        }
                    }
                    let area = |frame: &[u8]| frame.chunks(4).map(|p| f64::from(p[3])).sum::<f64>();
                    if area(&old) == 0.0 {
                        assert!(image.iter().all(|v| *v == 0));
                    } else {
                        let ratio = area(&image) / area(&old);
                        assert!(
                            (0.95..=1.05).contains(&ratio),
                            "{geometry}/{style_index}/{selected}, width {width}: coverage {ratio}"
                        );
                    }
                    if let Ok(dir) = std::env::var("MIKUI_SEGMENTED_READBACK_DIR") {
                        std::fs::create_dir_all(&dir).unwrap();
                        let stem = format!("{dir}/{geometry}-{style_index}-{selected}-{width}");
                        std::fs::write(format!("{stem}.rgba"), image).unwrap();
                        std::fs::write(format!("{stem}.legacy.rgba"), old).unwrap();
                    }
                }
            }
        }
    }
}

#[test]
fn segmented_gpu_independent_track_and_highlight_radius_at_1x_and_4x() {
    let host = harness();
    for samples in [1, 4] {
        for highlight in [false, true] {
            for (requested, corner, inset) in [
                (-2.0, 255, 255),
                (0.0, 255, 255),
                (6.0, 0, 255),
                (100.0, 0, 0),
            ] {
                let style = SegmentedStyle {
                    track_fill: if highlight {
                        Color::TRANSPARENT
                    } else {
                        Color::rgb(0.0, 0.0, 1.0)
                    },
                    track_stroke: Color::TRANSPARENT,
                    highlight_fill: Color::rgb(0.0, 0.0, 1.0),
                    track_corner_radius: if highlight { 3.0 } else { requested },
                    segment_corner_radius: if highlight { requested } else { 2.0 },
                    highlight_inset: 0.0,
                    ..WgpuTheme::light().segmented_select()
                };
                // The selected geometry is independently 24x24 inside a 48x24 track.
                let (mut actual, _) = pair(
                    rect(48.0, 24.0),
                    &["", ""],
                    if highlight { 0 } else { 2 },
                    &style,
                );
                actual
                    .primitives
                    .retain(|p| !matches!(p, Primitive::Text(_)));
                let image = render(&host, &actual, samples);
                assert_eq!(
                    pixel(&image, 8, 8)[3],
                    corner,
                    "radius {requested}, highlight {highlight}, {samples}x"
                );
                assert_eq!(
                    pixel(&image, 10, 10)[3],
                    inset,
                    "radius {requested}, highlight {highlight}, {samples}x"
                );
                assert_eq!(pixel(&image, 20, 20), [0, 0, 255, 255]);
                assert_eq!(pixel(&image, 7, 20), [0; 4]);
                #[cfg(feature = "slug")]
                assert!(
                    image.chunks(4).filter(|p| (1..255).contains(&p[3])).count()
                        >= if requested > 0.0 { 8 } else { 0 }
                );
            }
        }
    }
}

#[test]
fn segmented_gpu_real_glyphs_remain_above_chrome_in_both_text_lanes() {
    let host = harness();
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
            .unwrap();
        (text, font)
    };
    let lanes: Vec<(
        &str,
        &dyn mikui_text::TextSystem,
        Option<mikui_text::FontId>,
    )> = vec![
        ("bitmap", &bitmap, None),
        #[cfg(feature = "slug")]
        ("slug", &sfnt, Some(font)),
    ];
    let mut bitmap_ink = None;
    for (lane, text, _font) in lanes {
        #[cfg(feature = "slug")]
        renderer.set_slug_font(_font);
        for (style_index, style) in styles().iter().take(4).enumerate() {
            for selected in [0, 1, 2] {
                let (actual, expected) = pair(rect(48.0, 24.0), &["M", "g"], selected, style);
                let mut labels = actual.clone();
                labels
                    .primitives
                    .retain(|p| matches!(p, Primitive::Text(_)));
                let ink = embedded(&host, &mut renderer, &labels, text);
                assert!(
                    ink.chunks(4).filter(|p| p[3] > 0).count() > 10,
                    "real label glyphs"
                );
                let image = embedded(&host, &mut renderer, &actual, text);
                let old = embedded(&host, &mut renderer, &expected, text);
                for (i, _) in ink.chunks(4).enumerate().filter(|(_, p)| p[3] > 0) {
                    assert_pixel_close(pixel(&image, i % 64, i / 64), pixel(&old, i % 64, i / 64));
                }
                let mut chrome = actual.clone();
                chrome
                    .primitives
                    .retain(|p| !matches!(p, Primitive::Text(_)));
                assert_ne!(
                    image,
                    embedded(&host, &mut renderer, &chrome, text),
                    "labels paint above chrome"
                );
                #[cfg(not(feature = "slug"))]
                assert_eq!(image, old);
                if style_index == 0 && selected == 0 {
                    if lane == "bitmap" {
                        bitmap_ink = Some(ink);
                    } else {
                        assert_ne!(bitmap_ink.as_ref().unwrap(), &ink, "actual SFNT routing");
                    }
                }
            }
        }
    }
}
