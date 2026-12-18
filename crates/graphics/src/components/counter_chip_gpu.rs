//! Opt-in GPU acceptance tests. Vulkan/Lavapipe by default; set
//! MIKUI_COUNTER_CHIP_GPU_BACKEND=metal for an explicit macOS host fallback.
use super::*;
use crate::render::{build_ui_pipeline, gui_vertices};
use crate::types::Primitive;
use crate::{EmbeddedColorSpace, EmbeddedRenderer, OffscreenRenderer};
use mikui_text::BitmapTextSystem;
use wgpu::util::DeviceExt;

fn harness() -> OffscreenRenderer {
    let metal = std::env::var("MIKUI_COUNTER_CHIP_GPU_BACKEND").as_deref() == Ok("metal");
    let backends = if metal {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    let host =
        OffscreenRenderer::with_backends(backends, 64, 64).expect("counter chip GPU adapter");
    eprintln!("counter chip chrome adapter: {:?}", host.adapter_info());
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
        label: Some("counter chip MSAA target"),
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
        label: Some("counter chip legacy vertices"),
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
            label: Some("counter chip coverage"),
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
    host.read_rgba().expect("counter chip readback")
}

#[test]
fn counter_chip_gpu_chrome_coverage_border_and_alpha_at_1x_and_4x_msaa() {
    let host = harness();
    let viewport = Size::new(64.0, 64.0);
    let chip = rect(8.25, 32.25, 48.0, 20.0);
    let bubble = rect(25.5, 12.25, 13.5, 16.0);
    for samples in [1, 4] {
        for (fill, stroke) in [(true, true), (true, false), (false, true), (false, false)] {
            let mut style = style();
            if !fill {
                style.chip_fill = Color::TRANSPARENT;
                style.tooltip_fill = Color::TRANSPARENT;
            }
            if !stroke {
                style.chip_stroke = Color::TRANSPARENT;
                style.tooltip_stroke = Color::TRANSPARENT;
            }
            let mut actual = Scene::new(viewport);
            counter_chip(&mut actual, chip, IconId(1), 7, "i", false, true, &style);
            let mut expected = legacy(viewport, chip, Some(bubble), &style);
            // Isolate chrome for the direct MSAA pipeline test. The next test
            // exercises full payload ordering through EmbeddedRenderer.
            for scene in [&mut actual, &mut expected] {
                scene.primitives.retain(|p| match p {
                    Primitive::Quad(_) => true,
                    #[cfg(feature = "slug")]
                    Primitive::VectorPath(_) | Primitive::VectorPathWithBorder { .. } => true,
                    _ => false,
                });
            }
            let actual = render(&host, &actual, samples);
            let expected = render(&host, &expected, samples);
            for image in [&actual, &expected] {
                for (x, y) in [(8, 32), (25, 12), (32, 11), (32, 53)] {
                    assert_eq!(
                        pixel(image, x, y),
                        [0; 4],
                        "bounds and rounded corners ({x},{y})"
                    );
                }
                for (x, y) in [(32, 42), (32, 20)] {
                    assert!(pixel(image, x, y)[3].abs_diff(if fill { 153 } else { 0 }) <= 1);
                }
                if fill || stroke {
                    assert!(
                        image.chunks(4).filter(|p| (1..120).contains(&p[3])).count() >= 16,
                        "partial rounded edge coverage at {samples}x MSAA"
                    );
                }
            }
            for (x, y) in [(32, 42), (32, 33), (9, 42), (32, 50), (32, 20), (32, 13)] {
                let a = pixel(&actual, x, y);
                let b = pixel(&expected, x, y);
                assert!(
                    a.into_iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2),
                    "({x},{y}) at {samples}x: {a:?} vs {b:?}"
                );
            }
            let area = |image: &[u8]| image.chunks(4).map(|p| f64::from(p[3])).sum::<f64>();
            if area(&expected) > 0.0 {
                let ratio = area(&actual) / area(&expected);
                assert!((0.97..=1.03).contains(&ratio), "coverage ratio {ratio}");
            }
            #[cfg(not(feature = "slug"))]
            assert_eq!(actual, expected);
        }
    }
}

fn embedded(host: &OffscreenRenderer, renderer: &mut EmbeddedRenderer, scene: &Scene) -> Vec<u8> {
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
    host.read_rgba().expect("counter chip readback")
}

#[test]
fn counter_chip_gpu_preserves_payload_scissor_mask_opacity_and_paint_order() {
    use crate::types::NodeTransform;
    let host = harness();
    let mut renderer =
        EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
    for rounded in [false, true] {
        let render_scene = |renderer: &mut EmbeddedRenderer, fallback| {
            let viewport = Size::new(64.0, 64.0);
            let mut scene = Scene::new(viewport);
            let clip = rect(16.0, 16.0, 32.0, 32.0);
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
            let marker = |rect, fill| Quad {
                rect,
                fill,
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            };
            scene.quad(marker(clip, Color::rgb(0.0, 1.0, 0.0)));
            let chip = rect(8.25, 32.25, 48.0, 20.0);
            if fallback {
                scene.primitives.extend(
                    legacy(
                        viewport,
                        chip,
                        Some(rect(25.5, 12.25, 13.5, 16.0)),
                        &style(),
                    )
                    .primitives,
                );
            } else {
                counter_chip(&mut scene, chip, IconId(1), 7, "i", true, false, &style());
            }
            scene.quad(marker(
                rect(30.0, 40.0, 4.0, 4.0),
                Color::rgb(1.0, 1.0, 1.0),
            ));
            scene.pop_transform();
            scene.pop_clip();
            embedded(&host, renderer, &scene)
        };
        let actual = render_scene(&mut renderer, false);
        let expected = render_scene(&mut renderer, true);
        for image in [&actual, &expected] {
            for (x, y) in [(15, 32), (48, 32), (32, 15), (32, 48)] {
                assert_eq!(pixel(image, x, y), [0; 4], "scissor");
            }
            assert_eq!(pixel(image, 16, 16)[3] == 0, rounded, "rounded mask");
            let foreground = pixel(image, 32, 42);
            assert!(
                foreground[0] >= 127 && foreground[3] > 127 && foreground[3] < 255,
                "foreground and opacity: {foreground:?}"
            );
        }
        for (x, y) in [(20, 42), (32, 42), (45, 42), (32, 20), (30, 38)] {
            let a = pixel(&actual, x, y);
            let b = pixel(&expected, x, y);
            assert!(
                a.into_iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2),
                "payload/paint ({x},{y}): {a:?} vs {b:?}"
            );
        }
        #[cfg(not(feature = "slug"))]
        assert_eq!(actual, expected);
    }
}

#[test]
fn counter_chip_gpu_rebuilds_tooltip_on_resize_and_focus_changes() {
    let host = harness();
    let mut renderer =
        EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
    let chip = rect(8.25, 0.0, 48.0, 20.0);
    // Reuse the consumer through a viewport shrink, DPR change, and restore.
    for (side, bubble) in [
        (64.0, rect(25.5, 24.0, 13.5, 16.0)),
        (32.0, rect(18.5, 16.0, 13.5, 16.0)),
        (64.0, rect(25.5, 24.0, 13.5, 16.0)),
    ] {
        for (hovered, focused) in [(false, true), (false, false), (true, false)] {
            let viewport = Size::new(side, side);
            let mut scene = Scene::new(viewport);
            let regions = counter_chip(
                &mut scene,
                chip,
                IconId(1),
                7,
                "i",
                hovered,
                focused,
                &style(),
            );
            let bubble = (hovered || focused).then_some(bubble);
            assert_eq!(regions.tooltip_rect, bubble);
            let actual = embedded(&host, &mut renderer, &scene);
            let expected = embedded(
                &host,
                &mut renderer,
                &legacy(viewport, chip, bubble, &style()),
            );
            let dpr = 64.0 / side;
            let x = if side == 32.0 { 52 } else { 32 };
            let y = if side == 32.0 { 58 } else { 36 };
            assert_eq!(
                pixel(&actual, x, y)[3] > 0,
                bubble.is_some(),
                "tooltip at DPR {dpr}"
            );
            let a = pixel(&actual, x, y);
            let b = pixel(&expected, x, y);
            assert!(a.into_iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2));
            #[cfg(not(feature = "slug"))]
            assert_eq!(actual, expected);
        }
    }
}
