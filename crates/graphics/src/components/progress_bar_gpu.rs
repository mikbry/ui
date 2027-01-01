//! Opt-in GPU acceptance tests. Vulkan/Lavapipe by default; set
//! MIKUI_PROGRESS_GPU_BACKEND=metal for an explicit macOS host fallback.
use super::*;
use crate::render::{build_ui_pipeline, gui_vertices};
use crate::{EmbeddedColorSpace, EmbeddedRenderer, OffscreenRenderer};
use mikui_text::BitmapTextSystem;
use wgpu::util::DeviceExt;

fn harness() -> OffscreenRenderer {
    let metal = std::env::var("MIKUI_PROGRESS_GPU_BACKEND").as_deref() == Ok("metal");
    let backends = if metal {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    let host =
        OffscreenRenderer::with_backends(backends, 64, 64).expect("progress bar GPU adapter");
    eprintln!("progress bar chrome adapter: {:?}", host.adapter_info());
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
        label: Some("progress bar MSAA target"),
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
        label: Some("progress bar legacy vertices"),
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
            use mikui_vector::{PathPaint, PlacedVectorPath};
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
            label: Some("progress bar coverage"),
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
    host.read_rgba().expect("progress bar readback")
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
    host.read_rgba().expect("progress bar glyph readback")
}

fn styles() -> Vec<ProgressBarStyle> {
    let light = WgpuTheme::light().progress_bar();
    let translucent = ProgressBarStyle {
        track_fill: Color::rgba(0.0, 0.0, 1.0, 0.6),
        track_stroke: Color::rgba(1.0, 0.0, 0.0, 0.5),
        filled_fill: Color::rgba(0.0, 1.0, 0.0, 0.6),
        ..light
    };
    vec![
        light,
        WgpuTheme::dark().progress_bar(),
        translucent,
        ProgressBarStyle {
            track_fill: Color::TRANSPARENT,
            track_stroke: Color::TRANSPARENT,
            filled_fill: Color::TRANSPARENT,
            ..light
        },
        ProgressBarStyle {
            track_fill: Color::TRANSPARENT,
            ..translucent
        },
        ProgressBarStyle {
            track_stroke: Color::TRANSPARENT,
            ..translucent
        },
        ProgressBarStyle {
            filled_fill: Color::TRANSPARENT,
            ..translucent
        },
    ]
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

#[test]
fn progress_gpu_finished_frames_preserve_fraction_geometry_colors_and_exact_bitmap() {
    let host = harness();
    let mut renderer =
        EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
    let text = BitmapTextSystem::new();
    for (style_index, base) in styles().iter().enumerate() {
        for (geometry, bounds) in [
            ("wide", rect(48.0, 24.0)),
            ("tall", rect(24.0, 48.0)),
            ("tight", rect(4.0, 4.0)),
            ("zero-width", rect(0.0, 24.0)),
            ("zero-height", rect(48.0, 0.0)),
            ("zero", rect(0.0, 0.0)),
            ("negative-width", rect(-1.0, 24.0)),
            ("negative-height", rect(48.0, -1.0)),
            (
                "subpixel",
                Rect::new(Point::new(8.25, 8.5), Size::new(47.5, 12.0)),
            ),
        ] {
            for (progress, fraction) in [
                ("below", -0.5),
                ("zero", 0.0),
                ("tiny", 0.001),
                ("quarter", 0.25),
                ("half", 0.5),
                ("full", 1.0),
                ("above", 1.5),
                ("nan", f32::NAN),
            ] {
                for width in [-1.0, 0.0, 0.25, 2.0, 48.0] {
                    let style = ProgressBarStyle {
                        track_stroke_width: width,
                        ..*base
                    };
                    let (actual, expected) = pair(bounds, fraction, &style);
                    let image = embedded(&host, &mut renderer, &actual, &text);
                    let old = embedded(&host, &mut renderer, &expected, &text);
                    #[cfg(not(feature = "slug"))]
                    assert_eq!(
                        image, old,
                        "exact no-Slug whole frame: {geometry}/{progress}/{style_index}/{width}"
                    );
                    for (x, y) in [(7, 8), (57, 20), (20, 57)] {
                        assert_eq!(pixel(&image, x, y), [0; 4]);
                    }
                    if bounds.size.width <= 0.0 || bounds.size.height <= 0.0 || style_index == 3 {
                        assert!(image.iter().all(|v| *v == 0), "empty track/paint");
                    }
                    if geometry == "wide" || geometry == "tall" {
                        for (x, y) in [(20, 20), (28, 20), (20, 28)] {
                            // Away from each curved/fractional edge, both lanes retain the same paints.
                            if fraction.is_nan()
                                || fraction <= 0.0
                                || fraction >= 1.0
                                || fraction == 0.5
                            {
                                assert_pixel_close(pixel(&image, x, y), pixel(&old, x, y));
                            }
                        }
                    }
                    let area = |frame: &[u8]| {
                        frame
                            .chunks(4)
                            .map(|p| f64::from(p[3]) / 255.0)
                            .sum::<f64>()
                    };
                    assert!(
                        (area(&image) - area(&old)).abs() <= 8.0 + area(&old) * 0.05,
                        "coverage {geometry}/{progress}/{style_index}/{width}"
                    );
                    if let Ok(dir) = std::env::var("MIKUI_PROGRESS_READBACK_DIR") {
                        std::fs::create_dir_all(&dir).unwrap();
                        let stem = format!("{dir}/{geometry}-{progress}-{style_index}-{width}");
                        std::fs::write(format!("{stem}.rgba"), image).unwrap();
                        std::fs::write(format!("{stem}.legacy.rgba"), old).unwrap();
                    }
                }
            }
        }
    }
}

#[test]
fn progress_gpu_independent_track_and_fill_radius_at_1x_and_4x_msaa() {
    let host = harness();
    for samples in [1, 4] {
        for fill_only in [false, true] {
            for (bounds, fraction) in [
                (rect(48.0, 24.0), if fill_only { 0.5 } else { 0.0 }),
                (rect(24.0, 48.0), if fill_only { 1.0 } else { 0.0 }),
            ] {
                for (radius, corner, inset) in [
                    (-2.0, 255, 255),
                    (0.0, 255, 255),
                    (6.0, 0, 255),
                    (100.0, 0, 0),
                ] {
                    let style = ProgressBarStyle {
                        track_fill: if fill_only {
                            Color::TRANSPARENT
                        } else {
                            Color::rgb(0.0, 0.0, 1.0)
                        },
                        track_stroke: Color::TRANSPARENT,
                        filled_fill: Color::rgb(0.0, 0.0, 1.0),
                        corner_radius: radius,
                        ..WgpuTheme::light().progress_bar()
                    };
                    let (actual, expected) = pair(bounds, fraction, &style);
                    let image = render(&host, &actual, samples);
                    #[cfg(not(feature = "slug"))]
                    assert_eq!(image, render(&host, &expected, samples));
                    #[cfg(feature = "slug")]
                    let _ = expected;
                    assert_eq!(
                        pixel(&image, 8, 8)[3],
                        corner,
                        "radius {radius}, fill {fill_only}, {samples}x"
                    );
                    assert_eq!(
                        pixel(&image, 10, 10)[3],
                        inset,
                        "radius {radius}, fill {fill_only}, {samples}x"
                    );
                    assert_eq!(pixel(&image, 20, 20), [0, 0, 255, 255]);
                    assert_eq!(pixel(&image, 7, 20), [0; 4]);
                    if radius > 0.0 {
                        assert!(
                            image.chunks(4).filter(|p| (1..255).contains(&p[3])).count() >= 8,
                            "smooth curved edge"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn progress_gpu_fill_is_flush_at_full_and_proportional_at_intermediate_progress() {
    let host = harness();
    let mut renderer =
        EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
    let style = ProgressBarStyle {
        track_fill: Color::rgb(0.0, 0.0, 1.0),
        track_stroke: Color::rgb(1.0, 0.0, 0.0),
        filled_fill: Color::rgb(0.0, 1.0, 0.0),
        corner_radius: 6.0,
        track_stroke_width: 0.25,
    };
    for (fraction, left, right, top) in [
        (-0.5, [0, 0, 255, 255], [0, 0, 255, 255], [255, 0, 0, 255]),
        (0.0, [0, 0, 255, 255], [0, 0, 255, 255], [255, 0, 0, 255]),
        (0.5, [0, 255, 0, 255], [0, 0, 255, 255], [255, 0, 0, 255]),
        (1.0, [0, 255, 0, 255], [0, 255, 0, 255], [0, 255, 0, 255]),
        (1.5, [0, 255, 0, 255], [0, 255, 0, 255], [0, 255, 0, 255]),
    ] {
        let (actual, _) = pair(rect(48.0, 24.0), fraction, &style);
        let image = embedded(&host, &mut renderer, &actual, &BitmapTextSystem::new());
        assert_eq!(pixel(&image, 20, 20), left);
        assert_eq!(pixel(&image, 46, 20), right);
        assert_eq!(
            pixel(&image, 40, 8),
            top,
            "minimum one-pixel track border and fill order"
        );
        assert_eq!(pixel(&image, 40, 7), [0; 4], "border is inside track");
    }
}

#[test]
fn progress_gpu_surrounding_real_text_and_missing_slug_font_fallback_stay_above_chrome() {
    use crate::scene::Text;
    use crate::types::TextAlign;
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
        #[cfg(feature = "slug")]
        ("missing-font", &sfnt, None),
    ];
    let mut bitmap_ink = None;
    for (lane, text, _font) in lanes {
        #[cfg(feature = "slug")]
        renderer.set_slug_font(_font);
        for base in styles().iter().take(3) {
            for fraction in [0.0, 0.5, 1.0] {
                let (mut actual, mut expected) = pair(rect(48.0, 24.0), fraction, base);
                let label = Text {
                    rect: Rect::new(Point::new(8.0, 12.0), Size::new(48.0, 20.0)),
                    content: "Mg".into(),
                    style: crate::types::TextStyle {
                        color: Color::rgb(1.0, 1.0, 1.0),
                        align: TextAlign::Center,
                        ..WgpuTheme::light().segmented_select().label_style
                    },
                };
                actual.text(label.clone());
                expected.text(label.clone());
                let mut labels = scene();
                labels.text(label);
                let ink = embedded(&host, &mut renderer, &labels, text);
                assert!(
                    ink.chunks(4).filter(|p| p[3] > 0).count() > 10,
                    "real surrounding text"
                );
                let image = embedded(&host, &mut renderer, &actual, text);
                let old = embedded(&host, &mut renderer, &expected, text);
                for (i, p) in ink.chunks(4).enumerate() {
                    if p[3] > 0 {
                        assert_pixel_close(
                            pixel(&image, i % 64, i / 64),
                            pixel(&old, i % 64, i / 64),
                        );
                    }
                }
                actual.primitives.pop();
                assert_ne!(
                    image,
                    embedded(&host, &mut renderer, &actual, text),
                    "text remains above chrome"
                );
                #[cfg(not(feature = "slug"))]
                assert_eq!(image, old);
                // The text fixture is identical across all chrome styles and fractions.
                if lane == "bitmap" {
                    bitmap_ink = Some(ink);
                } else if lane == "slug" {
                    assert_ne!(bitmap_ink.as_ref().unwrap(), &ink, "actual SFNT lane");
                } else {
                    assert_eq!(
                        bitmap_ink.as_ref().unwrap(),
                        &ink,
                        "existing bitmap fallback without a selected SFNT font"
                    );
                }
            }
        }
    }
}
