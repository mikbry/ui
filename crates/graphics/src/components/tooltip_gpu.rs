//! Opt-in GPU acceptance tests. Vulkan/Lavapipe by default; set
//! MIKUI_TOOLTIP_GPU_BACKEND=metal for an explicit macOS host fallback.
use super::*;
use crate::render::{build_ui_pipeline, gui_vertices};
use crate::{EmbeddedColorSpace, EmbeddedRenderer, OffscreenRenderer};
use mikui_text::BitmapTextSystem;
use wgpu::util::DeviceExt;

fn harness() -> OffscreenRenderer {
    let metal = std::env::var("MIKUI_TOOLTIP_GPU_BACKEND").as_deref() == Ok("metal");
    let backends = if metal {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    let host = OffscreenRenderer::with_backends(backends, 64, 64).expect("tooltip GPU adapter");
    eprintln!("tooltip chrome adapter: {:?}", host.adapter_info());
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
        label: Some("tooltip MSAA target"),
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
        label: Some("tooltip legacy vertices"),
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
            label: Some("tooltip coverage"),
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
    host.read_rgba().expect("tooltip readback")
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
    host.read_rgba().expect("tooltip readback")
}

#[test]
fn tooltip_gpu_chrome_coverage_border_and_alpha_at_1x_and_4x_msaa() {
    let host = harness();
    for samples in [1, 4] {
        for (fill, stroke) in [(true, true), (true, false), (false, true), (false, false)] {
            let mut theme = theme();
            if !fill {
                theme.tokens.card_fill = Color::TRANSPARENT;
            }
            if !stroke {
                theme.tokens.card_border = Color::TRANSPARENT;
            }
            for width in [0.25, 2.0, 48.0] {
                theme.tokens.spacing.stroke_width_hairline = width;
                let mut actual = scene();
                tooltip(&mut actual, bubble(), "", &theme);
                actual.primitives.pop(); // Isolate chrome coverage from bitmap text.
                let mut expected = scene();
                legacy(&mut expected, bubble(), "", &theme);
                expected.primitives.pop();
                let actual = render(&host, &actual, samples);
                let expected = render(&host, &expected, samples);
                for image in [&actual, &expected] {
                    assert_eq!(pixel(image, 8, 20), [0; 4], "rounded corner");
                    assert_eq!(pixel(image, 32, 19), [0; 4], "inset border");
                    assert_eq!(pixel(image, 56, 32), [0; 4], "outside bubble");
                    if fill || stroke {
                        assert!(image.chunks(4).filter(|p| (3..252).contains(&p[3])).count() >= 8);
                    } else {
                        assert!(image.iter().all(|v| *v == 0));
                    }
                }
                for (x, y) in [(32, 20), (32, 21), (32, 24), (32, 32)] {
                    let a = pixel(&actual, x, y);
                    let b = pixel(&expected, x, y);
                    assert!(
                        a.into_iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2),
                        "({x},{y}), {samples}x, width {width}: {a:?} vs {b:?}"
                    );
                }
                if fill || stroke {
                    let area = |image: &[u8]| image.chunks(4).map(|p| f64::from(p[3])).sum::<f64>();
                    let ratio = area(&actual) / area(&expected);
                    assert!((0.95..=1.05).contains(&ratio), "coverage ratio {ratio}");
                }
                #[cfg(not(feature = "slug"))]
                assert_eq!(actual, expected);
            }
        }
    }
}

#[test]
fn tooltip_gpu_radius_clamps_at_1x_and_4x_msaa() {
    let host = harness();
    for samples in [1, 4] {
        for size in [Size::new(48.0, 24.0), Size::new(24.0, 48.0)] {
            // Probe pixels distinguish square corners, radius 6, and the
            // half-short-side radius 12 without consulting a path helper.
            for (radius, corner_alpha, inset_alpha) in [
                (-2.0, 255, 255),
                (0.0, 255, 255),
                (6.0, 0, 255),
                (100.0, 0, 0),
            ] {
                let mut theme = theme();
                theme.tokens.spacing.radius_compact = radius;
                theme.tokens.card_border = Color::TRANSPARENT;
                let mut actual = scene();
                tooltip(
                    &mut actual,
                    Rect::new(Point::new(8.0, 8.0), size),
                    "",
                    &theme,
                );
                actual.primitives.pop();
                let actual = render(&host, &actual, samples);
                assert_eq!(
                    pixel(&actual, 8, 8)[3],
                    corner_alpha,
                    "radius {radius}, {samples}x, {size:?}"
                );
                assert_eq!(
                    pixel(&actual, 10, 10)[3],
                    inset_alpha,
                    "radius {radius}, {samples}x, {size:?}"
                );
                assert_eq!(pixel(&actual, 20, 20), [0, 0, 255, 255]);
                assert_eq!(pixel(&actual, 7, 20), [0; 4]);
            }
        }
    }
}

#[test]
fn tooltip_gpu_bitmap_text_paint_order_clipping_and_opacity() {
    use crate::types::NodeTransform;
    let host = harness();
    let mut renderer =
        EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
    for rounded in [false, true] {
        for opacity in [1.0, 0.5] {
            let mut render_scene = |fallback| {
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
                    opacity,
                });
                // An earlier opaque quad must remain underneath the tooltip.
                scene.quad(Quad {
                    rect: bubble(),
                    fill: Color::rgb(1.0, 1.0, 0.0),
                    corner_radii: CornerRadii::all(0.0),
                    stroke: None,
                });
                if fallback {
                    legacy(&mut scene, bubble(), "Save", &theme());
                } else {
                    tooltip(&mut scene, bubble(), "Save", &theme());
                }
                scene.pop_transform();
                scene.pop_clip();
                embedded(&host, &mut renderer, &scene)
            };
            let actual = render_scene(false);
            let expected = render_scene(true);
            for image in [&actual, &expected] {
                for (x, y) in [(15, 32), (48, 32), (32, 21), (32, 42)] {
                    assert_eq!(pixel(image, x, y), [0; 4], "clipped visibility");
                }
                assert_eq!(pixel(image, 16, 22)[3] == 0, rounded, "rounded mask");
                assert!(
                    image
                        .chunks(4)
                        .any(|p| p[1] > p[0].saturating_add(40) && p[1] > p[2].saturating_add(40)),
                    "bitmap glyphs paint over chrome"
                );
                assert!(pixel(image, 32, 38)[2] > 100, "bubble covers earlier quad");
            }
            for (a, b) in actual.iter().zip(&expected) {
                assert!(a.abs_diff(*b) <= 2, "clipped interior: {a} vs {b}");
            }
            #[cfg(not(feature = "slug"))]
            assert_eq!(actual, expected);
        }
    }
    let mut hidden = scene();
    hidden.push_clip(Rect::new(Point::new(0.0, 0.0), Size::new(4.0, 4.0)));
    tooltip(&mut hidden, bubble(), "Save", &theme());
    hidden.pop_clip();
    assert!(embedded(&host, &mut renderer, &hidden)
        .iter()
        .all(|v| *v == 0));
}
