//! Opt-in GPU acceptance tests. Vulkan/Lavapipe by default; set
//! MIKUI_SWATCH_GPU_BACKEND=metal for an explicit macOS host fallback.
use super::*;
use crate::render::{build_ui_pipeline, gui_vertices};
use crate::{EmbeddedColorSpace, EmbeddedRenderer, OffscreenRenderer};
use mikui_text::BitmapTextSystem;
use wgpu::util::DeviceExt;

fn harness() -> OffscreenRenderer {
    let metal = std::env::var("MIKUI_SWATCH_GPU_BACKEND").as_deref() == Ok("metal");
    let backends = if metal {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    let host = OffscreenRenderer::with_backends(backends, 64, 64).expect("swatch GPU adapter");
    eprintln!("swatch chrome adapter: {:?}", host.adapter_info());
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
        label: Some("swatch MSAA target"),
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
        label: Some("swatch legacy vertices"),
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
            label: Some("swatch coverage"),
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
    host.read_rgba().expect("swatch readback")
}

#[test]
fn swatch_gpu_coverage_inset_border_and_transparency_at_1x_and_4x_msaa() {
    let host = harness();
    for samples in [1, 4] {
        for fill in [fill(), Color::TRANSPARENT] {
            for stroke in [style().stroke, Color::TRANSPARENT] {
                let style = SwatchStyle { stroke, ..style() };
                let mut actual = scene();
                swatch(&mut actual, rect(), fill, style);
                let actual = render(&host, &actual, samples);
                let expected = render(&host, &legacy(rect(), fill, style), samples);
                for image in [&actual, &expected] {
                    assert_eq!(pixel(image, 8, 16), [0; 4], "rounded corner");
                    assert_eq!(pixel(image, 32, 15), [0; 4], "border stays inside");
                    let center = pixel(image, 32, 32);
                    assert!(center[0] == 0 && center[1] == 0);
                    assert!(
                        center[3].abs_diff(if fill.a > 0.0 { 153 } else { 0 }) <= 1,
                        "fill alpha: {center:?}"
                    );
                    if fill.a > 0.0 || stroke.a > 0.0 {
                        assert!(
                            image.chunks(4).filter(|p| p[3] > 0 && p[3] < 120).count() >= 16,
                            "partial edge coverage at {samples}x MSAA"
                        );
                    }
                }
                // Compare fully covered pixels; analytic edge coverage and MSAA
                // sample positions differ at the fractional outer boundary.
                for (x, y) in [(32, 32), (32, 17), (9, 32), (32, 47)] {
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
fn swatch_gpu_scissor_rounded_mask_opacity_and_paint_order_match_legacy() {
    use crate::types::NodeTransform;
    let host = harness();
    for rounded in [false, true] {
        let render_scene = |fallback| {
            let mut scene = scene();
            let clip = Rect::new(Point::new(16.0, 20.0), Size::new(32.0, 24.0));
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
            // Legacy quads on both sides of the vector paint exercise the
            // ordered consumer rather than grouping all triangles first.
            scene.quad(Quad {
                rect: rect(),
                fill: Color::rgb(0.0, 1.0, 0.0),
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            });
            if fallback {
                scene
                    .primitives
                    .extend(legacy(rect(), fill(), style()).primitives);
            } else {
                swatch(&mut scene, rect(), fill(), style());
            }
            scene.quad(Quad {
                rect: Rect::new(Point::new(30.0, 30.0), Size::new(4.0, 4.0)),
                fill: Color::rgb(1.0, 1.0, 1.0),
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            });
            scene.pop_transform();
            scene.pop_clip();
            embedded(&host, &scene)
        };
        let actual = render_scene(false);
        let expected = render_scene(true);
        for image in [&actual, &expected] {
            for (x, y) in [(15, 32), (48, 32), (32, 19), (32, 44)] {
                assert_eq!(pixel(image, x, y), [0; 4], "scissor");
            }
            assert_eq!(pixel(image, 16, 20)[3] == 0, rounded, "rounded mask");
            let center = pixel(image, 32, 32);
            assert!(
                center[0] >= 127 && center[3] > 127 && center[3] < 255,
                "foreground and opacity: {center:?}"
            );
        }
        for (x, y) in [(20, 32), (32, 32), (42, 32), (32, 20)] {
            let a = pixel(&actual, x, y);
            let b = pixel(&expected, x, y);
            assert!(
                a.into_iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2),
                "({x},{y}): {a:?} vs {b:?}"
            );
        }
        #[cfg(not(feature = "slug"))]
        assert_eq!(actual, expected);
    }
}
