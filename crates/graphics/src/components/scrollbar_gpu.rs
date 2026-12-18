//! Opt-in GPU acceptance tests. Vulkan/Lavapipe by default; set
//! MIKUI_SCROLLBAR_GPU_BACKEND=metal for an explicit macOS host fallback.
use super::*;
use crate::render::{build_ui_pipeline, gui_vertices};
use crate::{EmbeddedColorSpace, EmbeddedRenderer, OffscreenRenderer};
use mikui_text::BitmapTextSystem;
use wgpu::util::DeviceExt;

fn harness() -> OffscreenRenderer {
    let metal = std::env::var("MIKUI_SCROLLBAR_GPU_BACKEND").as_deref() == Ok("metal");
    let backends = if metal {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    let host = OffscreenRenderer::with_backends(backends, 64, 64).expect("scrollbar GPU adapter");
    eprintln!("scrollbar chrome adapter: {:?}", host.adapter_info());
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
        label: Some("scrollbar MSAA target"),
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
        label: Some("scrollbar legacy vertices"),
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
            label: Some("scrollbar coverage"),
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
    host.read_rgba().expect("scrollbar readback")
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
    host.read_rgba().expect("scrollbar glyph readback")
}

fn assert_close(actual: [u8; 4], expected: [u8; 4]) {
    assert!(
        actual
            .into_iter()
            .zip(expected)
            .all(|(a, b)| a.abs_diff(b) <= 2),
        "{actual:?} vs {expected:?}"
    );
}

fn capture(name: &str, image: &[u8], old: &[u8]) {
    if let Ok(dir) = std::env::var("MIKUI_SCROLLBAR_READBACK_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(format!("{dir}/{name}.rgba"), image).unwrap();
        std::fs::write(format!("{dir}/{name}.legacy.rgba"), old).unwrap();
    }
}

#[test]
fn scrollbar_gpu_frames_preserve_paints_clips_invalid_and_separate_tiny_endpoints() {
    let host = harness();
    let mut renderer =
        EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
    let text = BitmapTextSystem::new();
    for (style_index, style) in styles().iter().enumerate() {
        for (name, track, thumb) in geometries() {
            for clip in ["none", "rect", "rounded", "empty"] {
                let (mut actual, mut old) = pair(track, thumb, style);
                for scene in [&mut actual, &mut old] {
                    let paints = std::mem::take(&mut scene.primitives);
                    match clip {
                        "rect" => scene.push_clip(rect(10.0, 10.0, 34.0, 34.0)),
                        "rounded" => scene
                            .push_clip_rounded(rect(8.0, 8.0, 40.0, 40.0), CornerRadii::all(12.0)),
                        "empty" => scene.push_clip(rect(60.0, 60.0, 0.0, 0.0)),
                        _ => (),
                    }
                    scene.primitives.extend(paints);
                    if clip != "none" {
                        scene.pop_clip();
                    }
                    // A later ordinary draw checks PopClip and vector/triangle ordering.
                    scene.quad(Quad {
                        rect: rect(54.0, 54.0, 4.0, 4.0),
                        fill: Color::rgb(1.0, 0.0, 0.0),
                        corner_radii: CornerRadii::all(0.0),
                        stroke: None,
                    });
                }
                let image = embedded(&host, &mut renderer, &actual, &text);
                let expected = embedded(&host, &mut renderer, &old, &text);
                #[cfg(not(feature = "slug"))]
                assert_eq!(
                    image, expected,
                    "exact no-Slug whole frame {name}/{style_index}/{clip}"
                );
                assert_eq!(pixel(&image, 55, 55), [255, 0, 0, 255], "PopClip/order");
                assert_eq!(pixel(&image, 60, 60), [0; 4]);
                if clip == "empty" || style_index == 4 {
                    assert_eq!(image, expected, "fully invisible or empty clip");
                }
                if clip == "rect" {
                    for (x, y) in [(9, 20), (44, 20), (20, 9), (20, 44)] {
                        assert_eq!(pixel(&image, x, y), [0; 4]);
                    }
                }
                if clip == "rounded" {
                    assert_eq!(pixel(&image, 8, 8), [0; 4], "current rounded mask");
                }
                let area = |frame: &[u8]| {
                    frame
                        .chunks(4)
                        .map(|p| f64::from(p[3]) / 255.0)
                        .sum::<f64>()
                };
                assert!(
                    (area(&image) - area(&expected)).abs() <= 4.0 + area(&expected) * 0.05,
                    "coverage {name}/{style_index}/{clip}"
                );
                capture(&format!("{name}-{style_index}-{clip}"), &image, &expected);
            }
        }
    }
}

#[test]
fn scrollbar_gpu_track_and_thumb_have_independent_rounding_at_1x_and_4x() {
    let host = harness();
    for samples in [1, 4] {
        for track_only in [true, false] {
            for bounds in [rect(8.0, 8.0, 24.0, 48.0), rect(8.0, 8.0, 48.0, 24.0)] {
                let style = ScrollbarStyle {
                    track_fill: if track_only {
                        Color::rgb(0.0, 0.0, 1.0)
                    } else {
                        Color::TRANSPARENT
                    },
                    thumb_fill: if track_only {
                        Color::TRANSPARENT
                    } else {
                        Color::rgb(0.0, 0.0, 1.0)
                    },
                    ..WgpuTheme::light().scrollbar()
                };
                let (actual, old) = pair(bounds, bounds, &style);
                let image = render(&host, &actual, samples);
                #[cfg(not(feature = "slug"))]
                assert_eq!(image, render(&host, &old, samples));
                #[cfg(feature = "slug")]
                let _ = old;
                assert_eq!(pixel(&image, 8, 8), [0; 4]);
                assert_eq!(pixel(&image, 10, 10), [0; 4]);
                assert_eq!(pixel(&image, 20, 20), [0, 0, 255, 255]);
                assert_eq!(pixel(&image, 7, 20), [0; 4]);
                assert!(
                    image.chunks(4).filter(|p| (1..255).contains(&p[3])).count() >= 8,
                    "curved coverage"
                );
            }
        }
    }
}

#[test]
fn scrollbar_gpu_track_before_thumb_and_later_quad_remain_in_paint_order() {
    let host = harness();
    let mut renderer =
        EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
    for style in styles().iter().skip(2).take(2) {
        let (mut actual, mut old) = pair(
            rect(8.0, 8.0, 24.0, 48.0),
            rect(12.0, 16.0, 16.0, 24.0),
            style,
        );
        for scene in [&mut actual, &mut old] {
            scene.quad(Quad {
                rect: rect(18.0, 22.0, 4.0, 4.0),
                fill: Color::rgb(1.0, 0.0, 0.0),
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            });
        }
        let image = embedded(&host, &mut renderer, &actual, &BitmapTextSystem::new());
        let expected = embedded(&host, &mut renderer, &old, &BitmapTextSystem::new());
        for (x, y) in [(20, 12), (20, 30), (19, 23)] {
            assert_close(pixel(&image, x, y), pixel(&expected, x, y));
        }
        assert_eq!(pixel(&image, 19, 23), [255, 0, 0, 255]);
        if style.thumb_fill.a == 1.0 {
            assert_eq!(pixel(&image, 20, 30), [0, 255, 0, 255]);
        } else {
            assert_close(pixel(&image, 20, 30), [0, 153, 61, 214]);
        }
        #[cfg(not(feature = "slug"))]
        assert_eq!(image, expected);
    }
}

#[test]
fn scrollbar_gpu_transparent_track_759_baseline_and_visible_controls() {
    let host = harness();
    let mut renderer =
        EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
    for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
        for bg in [
            Color::rgb(1.0, 1.0, 1.0),
            Color::from_srgb(245.0 / 255.0, 245.0 / 255.0, 245.0 / 255.0),
            Color::from_srgb(10.0 / 255.0, 10.0 / 255.0, 10.0 / 255.0),
            Color::from_srgb(23.0 / 255.0, 23.0 / 255.0, 23.0 / 255.0),
            Color::rgba(0.1, 0.4, 0.7, 0.5),
        ] {
            let style = theme.scrollbar();
            assert_eq!(style.track_fill, Color::TRANSPARENT);
            let (mut actual, _) = pair(
                rect(24.0, 8.0, 10.0, 48.0),
                rect(26.0, 9.0, 7.0, 24.0),
                &style,
            );
            assert!(
                matches!(actual.primitives[0], Primitive::Quad(_)),
                "authored transparent track"
            );
            let mut control = actual.clone();
            control.primitives.remove(0);
            for scene in [&mut actual, &mut control] {
                scene.primitives.insert(
                    0,
                    Primitive::Quad(Quad {
                        rect: rect(0.0, 0.0, 64.0, 64.0),
                        fill: bg,
                        corner_radii: CornerRadii::all(0.0),
                        stroke: None,
                    }),
                );
            }
            let image = embedded(&host, &mut renderer, &actual, &BitmapTextSystem::new());
            assert_eq!(
                image,
                embedded(&host, &mut renderer, &control, &BitmapTextSystem::new()),
                "removing track changes no frame bytes"
            );
            assert_eq!(pixel(&image, 29, 44), pixel(&image, 0, 0));
            assert_eq!(pixel(&image, 29, 50), pixel(&image, 0, 0));
            // The dark theme's translucent white thumb can equal a white
            // backdrop. Use a chromatic backdrop for that themed-ink probe,
            // and an independent opaque track control for every backdrop.
            if bg.b != bg.r {
                assert_ne!(
                    pixel(&image, 29, 20),
                    pixel(&image, 0, 0),
                    "themed thumb ink"
                );
            }
            let mut visible = actual.clone();
            let Primitive::Quad(track) = &mut visible.primitives[1] else {
                panic!("track Quad")
            };
            track.fill = Color::rgb(1.0, 0.0, 0.0);
            let control_image = embedded(&host, &mut renderer, &visible, &BitmapTextSystem::new());
            assert_ne!(image, control_image, "visible track control");
            assert_eq!(pixel(&control_image, 29, 44), [255, 0, 0, 255]);
        }
    }
}

#[test]
fn scrollbar_gpu_tiny_endpoint_cannot_drop_or_move_the_separate_visible_endpoint() {
    let host = harness();
    let mut renderer =
        EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
    let style = styles()[2];
    for tiny in [rect(8.0, 8.0, 0.001, 24.0), rect(8.0, 8.0, 24.0, 0.001)] {
        let good = rect(40.0, 8.0, 8.0, 32.0);
        for (track, thumb, tiny_index) in [(tiny, good, 0), (good, tiny, 1)] {
            let (actual, old) = pair(track, thumb, &style);
            let mut control = actual.clone();
            control.primitives.remove(tiny_index);
            let image = embedded(&host, &mut renderer, &actual, &BitmapTextSystem::new());
            let expected = embedded(&host, &mut renderer, &control, &BitmapTextSystem::new());
            for y in 0..64 {
                for x in 36..64 {
                    assert_eq!(pixel(&image, x, y), pixel(&expected, x, y));
                }
            }
            assert_eq!(
                pixel(&image, 44, 20),
                if tiny_index == 0 {
                    [0, 255, 0, 255]
                } else {
                    [0, 0, 255, 255]
                }
            );
            #[cfg(not(feature = "slug"))]
            assert_eq!(
                image,
                embedded(&host, &mut renderer, &old, &BitmapTextSystem::new())
            );
            #[cfg(feature = "slug")]
            let _ = old;
        }
    }
}

#[test]
fn scrollbar_gpu_current_rounded_mask_nested_scissor_and_fractional_edges() {
    let host = harness();
    let mut renderer =
        EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
    let style = styles()[2];
    for rounded in [false, true] {
        let (mut actual, mut old) = pair(
            rect(8.0, 8.0, 48.0, 48.0),
            rect(8.0, 8.0, 48.0, 48.0),
            &style,
        );
        for scene in [&mut actual, &mut old] {
            let paints = std::mem::take(&mut scene.primitives);
            let clip = rect(16.0, 16.0, 24.0, 24.0);
            if rounded {
                scene.push_clip_rounded(clip, CornerRadii::all(10.0));
            } else {
                scene.push_clip(clip);
            }
            scene.primitives.extend(paints.clone());
            // Nest a fractional scissor, retaining the current outward floor/ceil convention.
            scene.push_clip(rect(20.25, 24.25, 15.5, 7.5));
            scene.primitives.extend(paints);
            scene.pop_clip();
            scene.pop_clip();
        }
        let image = embedded(&host, &mut renderer, &actual, &BitmapTextSystem::new());
        assert_eq!(
            pixel(&image, 16, 16),
            if rounded { [0; 4] } else { [0, 255, 0, 255] }
        );
        assert_eq!(pixel(&image, 28, 28), [0, 255, 0, 255]);
        assert_eq!(pixel(&image, 15, 28), [0; 4]);
        assert_eq!(pixel(&image, 40, 28), [0; 4]);
        #[cfg(not(feature = "slug"))]
        assert_eq!(
            image,
            embedded(&host, &mut renderer, &old, &BitmapTextSystem::new())
        );
    }
    let (mut actual, mut old) = pair(
        rect(8.0, 8.0, 48.0, 48.0),
        rect(8.0, 8.0, 48.0, 48.0),
        &style,
    );
    for scene in [&mut actual, &mut old] {
        let paints = std::mem::take(&mut scene.primitives);
        scene.push_clip(rect(20.25, 24.25, 15.5, 7.5));
        scene.primitives.extend(paints);
        scene.pop_clip();
    }
    let image = embedded(&host, &mut renderer, &actual, &BitmapTextSystem::new());
    for (x, y) in [(20, 24), (35, 31)] {
        assert_eq!(pixel(&image, x, y), [0, 255, 0, 255], "outward scissor");
    }
    for (x, y) in [(19, 28), (36, 28), (28, 23), (28, 32)] {
        assert_eq!(pixel(&image, x, y), [0; 4]);
    }
    #[cfg(not(feature = "slug"))]
    assert_eq!(
        image,
        embedded(&host, &mut renderer, &old, &BitmapTextSystem::new())
    );
}
