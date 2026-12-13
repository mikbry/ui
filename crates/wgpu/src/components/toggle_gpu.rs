//! Opt-in GPU acceptance tests. Vulkan/Lavapipe by default; set
//! MIKUI_TOGGLE_GPU_BACKEND=metal for an explicit macOS host fallback.
use super::*;
use crate::render::{build_ui_pipeline, gui_vertices};
use crate::{EmbeddedColorSpace, EmbeddedRenderer, OffscreenRenderer};
use mikui_text::BitmapTextSystem;
use wgpu::util::DeviceExt;

fn harness() -> OffscreenRenderer {
    let metal = std::env::var("MIKUI_TOGGLE_GPU_BACKEND").as_deref() == Ok("metal");
    let backends = if metal {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    let host = OffscreenRenderer::with_backends(backends, 64, 64).expect("toggle GPU adapter");
    eprintln!("toggle chrome adapter: {:?}", host.adapter_info());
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
        label: Some("toggle MSAA target"),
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
        label: Some("toggle legacy vertices"),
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
            label: Some("toggle coverage"),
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
    host.read_rgba().expect("toggle readback")
}

#[test]
fn toggle_gpu_coverage_border_and_paint_order_at_1x_and_4x_msaa() {
    let host = harness();
    for samples in [1, 4] {
        for checked in [false, true] {
            let style = style();
            let mut actual = scene();
            toggle(&mut actual, rect(), checked, &style);
            let legacy = legacy(checked, &style);
            let area = |image: &[u8]| {
                image
                    .chunks(4)
                    .map(|p| f64::from(p[3]) / 255.0)
                    .sum::<f64>()
            };
            // Measure the new primitive on transparency too: the opaque
            // track otherwise hides errors in the thumb's edge coverage.
            for source in [&actual, &legacy] {
                let mut thumb = scene();
                thumb.push(source.primitives[1].clone());
                let image = render(&host, &thumb, samples);
                let circle_area = std::f64::consts::PI * 9.0 * 9.0;
                assert!((0.97..=1.03).contains(&(area(&image) / circle_area)));
                assert!(
                    image.chunks(4).filter(|p| (3..252).contains(&p[3])).count() >= 8,
                    "thumb boundary must have partial coverage at {samples}x MSAA"
                );
                assert_eq!(
                    pixel(&image, if checked { 35 } else { 11 }, 23),
                    [0; 4],
                    "thumb's circular corner"
                );
            }
            let actual = render(&host, &actual, samples);
            let legacy = render(&host, &legacy, samples);
            let ratio = area(&actual) / area(&legacy);
            assert!(
                (0.95..=1.05).contains(&ratio),
                "coverage ratio {ratio}, samples {samples}"
            );
            for image in [&actual, &legacy] {
                assert!(image.chunks(4).filter(|p| (3..252).contains(&p[3])).count() >= 16);
                assert_eq!(pixel(image, 8, 20), [0; 4], "pill corner");
                assert_eq!(pixel(image, 32, 19), [0; 4], "inset border stays inside");
                assert_eq!(
                    pixel(image, if checked { 44 } else { 20 }, 32),
                    [255; 4],
                    "thumb paints over track"
                );
                assert_eq!(
                    pixel(image, if checked { 20 } else { 44 }, 32),
                    if checked {
                        [0, 255, 0, 255]
                    } else {
                        [0, 0, 255, 255]
                    }
                );
                let border = pixel(image, 32, 20);
                assert!(
                    border[0] > 60 && border[3] > 160,
                    "translucent track border {border:?}"
                );
                let thumb_border = pixel(image, if checked { 44 } else { 20 }, 23);
                assert!(
                    thumb_border[0] > 160 && thumb_border[1] < 96 && thumb_border[2] < 96,
                    "thumb's red inset border covers the track: {thumb_border:?}"
                );
            }
            #[cfg(not(feature = "slug"))]
            assert_eq!(actual, legacy);
        }
    }
}

fn embedded(host: &OffscreenRenderer, scene: &Scene) -> Vec<u8> {
    let mut renderer =
        EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
    host.clear(wgpu::Color::TRANSPARENT);
    let mut encoder = host.device().create_command_encoder(&Default::default());
    renderer.render_into(
        host.device(),
        host.queue(),
        &mut encoder,
        host.view(),
        host.size(),
        scene,
        &BitmapTextSystem::new(),
    );
    host.queue().submit([encoder.finish()]);
    host.read_rgba().unwrap()
}

#[test]
fn toggle_gpu_scissor_rounded_mask_and_opacity_match_legacy() {
    use crate::types::NodeTransform;
    let host = harness();
    for rounded in [false, true] {
        let render_scene = |fallback| {
            let mut scene = scene();
            let clip = Rect::new(Point::new(16.0, 22.0), Size::new(32.0, 20.0));
            if rounded {
                scene.push_clip_rounded(clip, CornerRadii::all(8.0));
            } else {
                scene.push_clip(clip);
            }
            scene.push_transform(NodeTransform {
                pivot: Point::new(32.0, 32.0),
                rotation: 0.0,
                scale: 1.0,
                opacity: 0.5,
            });
            if fallback {
                scene.primitives.extend(legacy(true, &style()).primitives);
            } else {
                toggle(&mut scene, rect(), true, &style());
            }
            scene.pop_transform();
            scene.pop_clip();
            embedded(&host, &scene)
        };
        let actual = render_scene(false);
        let legacy = render_scene(true);
        for image in [&actual, &legacy] {
            assert_eq!(pixel(image, 15, 32), [0; 4], "scissor left");
            assert_eq!(pixel(image, 48, 32), [0; 4], "scissor right");
            assert_eq!(pixel(image, 32, 21), [0; 4], "scissor top");
            assert_eq!(pixel(image, 32, 42), [0; 4], "scissor bottom");
            assert_eq!(pixel(image, 16, 22)[3] == 0, rounded, "rounded mask");
        }
        for (x, y) in [(20, 32), (32, 32), (42, 32), (32, 22)] {
            let actual = pixel(&actual, x, y);
            let expected = pixel(&legacy, x, y);
            for (a, b) in actual.into_iter().zip(expected) {
                assert!(
                    a.abs_diff(b) <= 2,
                    "compositing at ({x}, {y}): {actual:?} vs {expected:?}"
                );
            }
        }
        #[cfg(not(feature = "slug"))]
        assert_eq!(actual, legacy);
    }
}

#[test]
fn toggle_gpu_whole_pixel_track_preserves_alpha_and_thumb_order() {
    let host = harness();
    for checked in [false, true] {
        let mut style = style();
        style.on_fill = style.on_fill.with_alpha(0.9);
        for bounds in [
            Rect::new(Point::new(8.0, 20.0), Size::new(48.0, 24.0)),
            rect(),
        ] {
            let mut actual = scene();
            toggle(&mut actual, bounds, checked, &style);
            let legacy = legacy_at(bounds, checked, &style);
            let image = embedded(&host, &actual);
            let expected = embedded(&host, &legacy);

            if !cfg!(feature = "slug") {
                assert_eq!(image, expected, "bitmap frame vs legacy");
            } else if bounds == rect() {
                let mut legacy_track = legacy;
                legacy_track.primitives[1] = actual.primitives[1].clone();
                assert_eq!(
                    image,
                    embedded(&host, &legacy_track),
                    "fractional track fallback"
                );
            }
            let thumb_x = if checked { 44 } else { 20 };
            let track_x = if checked { 20 } else { 44 };
            assert_eq!(pixel(&image, thumb_x, 32), [255; 4], "thumb is above track");
            assert_eq!(pixel(&image, track_x, 32), pixel(&expected, track_x, 32));
            assert_eq!(pixel(&image, 8, 20), [0; 4], "outside the pill");
            for (a, b) in pixel(&image, 32, 20)
                .into_iter()
                .zip(pixel(&expected, 32, 20))
            {
                assert!(a.abs_diff(b) <= 2, "translucent border over track fill");
            }
            let coverage = |frame: &[u8]| frame.chunks(4).map(|p| f64::from(p[3])).sum::<f64>();
            assert!((coverage(&image) / coverage(&expected) - 1.0).abs() <= 0.05);
        }
    }
}
