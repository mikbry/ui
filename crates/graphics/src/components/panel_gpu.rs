//! Opt-in GPU acceptance tests. Vulkan/Lavapipe by default; set
//! MIKUI_PANEL_GPU_BACKEND=metal for an explicit macOS host fallback.
use super::*;
use crate::render::{build_ui_pipeline, gui_vertices};
use crate::{EmbeddedColorSpace, EmbeddedRenderer, OffscreenRenderer};
use mikui_text::BitmapTextSystem;
use wgpu::util::DeviceExt;

fn harness() -> OffscreenRenderer {
    let metal = std::env::var("MIKUI_PANEL_GPU_BACKEND").as_deref() == Ok("metal");
    let backends = if metal {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    let host = OffscreenRenderer::with_backends(backends, 64, 64).expect("panel GPU adapter");
    eprintln!("panel chrome adapter: {:?}", host.adapter_info());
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
        label: Some("panel MSAA target"),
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
        label: Some("panel legacy vertices"),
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
            label: Some("panel coverage"),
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
    host.read_rgba().expect("panel readback")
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
    host.read_rgba().expect("panel readback")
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
    if let Ok(dir) = std::env::var("MIKUI_PANEL_READBACK_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(format!("{dir}/{name}.rgba"), image).unwrap();
        std::fs::write(format!("{dir}/{name}.legacy.rgba"), old).unwrap();
    }
}

#[test]
fn panel_gpu_full_rgba_legacy_matrix_including_titles_tight_geometry_and_clips() {
    let host = harness();
    let mut renderer =
        EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
    for (si, style) in styles().into_iter().enumerate() {
        for (name, bounds) in geometries() {
            for kind in 0..5 {
                for clip in ["none", "rect", "rounded", "empty"] {
                    let (mut actual, mut old) = pair(bounds, style, kind);
                    for s in [&mut actual, &mut old] {
                        let paints = std::mem::take(&mut s.primitives);
                        match clip {
                            "rect" => s.push_clip(rect(10.25, 10.25, 35.5, 35.5)),
                            "rounded" => s.push_clip_rounded(
                                rect(8.0, 8.0, 40.0, 40.0),
                                CornerRadii::all(12.0),
                            ),
                            "empty" => s.push_clip(rect(60.0, 60.0, 0.0, 0.0)),
                            _ => (),
                        }
                        s.primitives.extend(paints);
                        if clip != "none" {
                            s.pop_clip();
                        }
                        s.quad(Quad {
                            rect: rect(54.0, 54.0, 4.0, 4.0),
                            fill: Color::rgb(1.0, 0.0, 0.0),
                            corner_radii: CornerRadii::all(0.0),
                            stroke: None,
                        });
                    }
                    let image = embedded(&host, &mut renderer, &actual);
                    let expected = embedded(&host, &mut renderer, &old);
                    #[cfg(not(feature = "slug"))]
                    assert_eq!(
                        image, expected,
                        "exact no-Slug RGBA {si}/{name}/{kind}/{clip}"
                    );
                    if matches!(name, "subpixel" | "tiny-width" | "tiny-height") {
                        assert_eq!(
                            image, expected,
                            "fractional bounds retain exact legacy RGBA"
                        );
                    }
                    assert_eq!(
                        pixel(&image, 55, 55),
                        [255, 0, 0, 255],
                        "later Quad / PopClip"
                    );
                    if clip == "empty" || si == 6 {
                        assert_eq!(image, expected, "invisible chrome/empty clip");
                    }
                    if clip == "rect" {
                        for (x, y) in [(9, 20), (46, 20), (20, 9), (20, 46)] {
                            assert_eq!(pixel(&image, x, y), [0; 4]);
                        }
                    }
                    if clip == "rounded" {
                        assert_eq!(pixel(&image, 8, 8), [0; 4]);
                    }
                    let area = |frame: &[u8]| {
                        frame
                            .chunks(4)
                            .map(|p| f64::from(p[3]) / 255.0)
                            .sum::<f64>()
                    };
                    assert!(
                        (area(&image) - area(&expected)).abs() <= 4.0 + area(&expected) * 0.05,
                        "coverage {si}/{name}/{kind}/{clip}: {} vs {}",
                        area(&image),
                        area(&expected)
                    );
                    capture(&format!("{si}-{name}-{kind}-{clip}"), &image, &expected);
                }
            }
        }
    }
}

// Isolate chrome for multisample probes. Shadow and interleaving are exercised
// through EmbeddedRenderer above and below, rather than a reordered test pass.
fn chrome_only(bounds: Rect, style: PanelStyle, old: bool) -> Scene {
    let mut s = scene();
    if old {
        legacy(&mut s, bounds, style, 0);
    } else {
        panel(&mut s, bounds, style);
    }
    s.primitives.remove(0);
    s
}

#[test]
fn panel_gpu_independent_radius_thickness_and_rgba_at_1x_and_4x() {
    let host = harness();
    for samples in [1, 4] {
        for bounds in [rect(8.0, 8.0, 48.0, 24.0), rect(8.0, 8.0, 24.0, 48.0)] {
            for (radius, corner, inset) in [
                (-2.0, 255, 255),
                (0.0, 255, 255),
                (6.0, 0, 255),
                (100.0, 0, 0),
            ] {
                let mut style = styles()[3];
                style.corner_radius = radius;
                style.stroke.color = Color::TRANSPARENT;
                let image = render(&host, &chrome_only(bounds, style, false), samples);
                assert_eq!(pixel(&image, 8, 8)[3], corner, "radius {radius}/{samples}");
                assert_eq!(pixel(&image, 10, 10)[3], inset, "radius {radius}/{samples}");
                assert_eq!(pixel(&image, 20, 20), [0, 0, 255, 255]);
                assert_eq!(pixel(&image, 7, 20), [0; 4]);
                #[cfg(not(feature = "slug"))]
                assert_eq!(
                    image,
                    render(&host, &chrome_only(bounds, style, true), samples)
                );
            }
        }
        for (width, second_row, center) in [
            (-2.0, [0, 0, 255, 255], [0, 0, 255, 255]),
            (0.25, [0, 0, 255, 255], [0, 0, 255, 255]),
            (2.0, [255, 0, 0, 255], [0, 0, 255, 255]),
            (100.0, [255, 0, 0, 255], [255, 0, 0, 255]),
        ] {
            let mut style = styles()[3];
            style.stroke = Stroke {
                color: Color::rgb(1.0, 0.0, 0.0),
                width,
            };
            let bounds = rect(8.0, 8.0, 48.0, 24.0);
            let image = render(&host, &chrome_only(bounds, style, false), samples);
            assert_eq!(
                pixel(&image, 32, 8),
                [255, 0, 0, 255],
                "minimum inset border {width}"
            );
            assert_eq!(pixel(&image, 32, 9), second_row, "thickness {width}");
            assert_eq!(pixel(&image, 32, 20), center, "collapsed inset {width}");
            assert_eq!(pixel(&image, 32, 7), [0; 4], "border stays inside");
            #[cfg(not(feature = "slug"))]
            assert_eq!(
                image,
                render(&host, &chrome_only(bounds, style, true), samples)
            );
        }
        for (fill, stroke) in [(true, false), (false, true), (false, false)] {
            let mut style = styles()[2];
            if !fill {
                style.fill = Color::TRANSPARENT;
            }
            if !stroke {
                style.stroke.color = Color::TRANSPARENT;
            }
            let bounds = rect(8.0, 8.0, 48.0, 24.0);
            let image = render(&host, &chrome_only(bounds, style, false), samples);
            assert_close(
                pixel(&image, 32, 8),
                if stroke {
                    [128, 0, 0, 128]
                } else if fill {
                    [0, 0, 153, 153]
                } else {
                    [0; 4]
                },
            );
            assert_close(
                pixel(&image, 32, 20),
                if fill { [0, 0, 153, 153] } else { [0; 4] },
            );
            if !fill && !stroke {
                assert!(image.iter().all(|v| *v == 0));
            }
            #[cfg(not(feature = "slug"))]
            assert_eq!(
                image,
                render(&host, &chrome_only(bounds, style, true), samples)
            );
        }
        let style = styles()[2];
        let bounds = rect(8.0, 8.0, 48.0, 24.0);
        let image = render(&host, &chrome_only(bounds, style, false), samples);
        assert_close(pixel(&image, 32, 20), [0, 0, 153, 153]);
        assert_close(pixel(&image, 32, 8), [128, 0, 77, 204]);
        assert_eq!(pixel(&image, 8, 8), [0; 4]);
        assert!(
            image.chunks(4).filter(|p| (1..100).contains(&p[3])).count() >= 4,
            "rounded coverage"
        );
        #[cfg(not(feature = "slug"))]
        assert_eq!(
            image,
            render(&host, &chrome_only(bounds, style, true), samples)
        );
    }
}

#[test]
fn panel_gpu_authored_shadow_and_title_order_have_negative_controls() {
    let host = harness();
    let mut renderer =
        EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
    let bounds = rect(8.0, 8.0, 48.0, 40.0);
    for (index, mut style) in [styles()[2], styles()[1]].into_iter().enumerate() {
        style.padding = Insets::all(4.0);
        let (actual, old) = pair(bounds, style, 3);
        let image = embedded(&host, &mut renderer, &actual);
        let expected = embedded(&host, &mut renderer, &old);
        let mut no_shadow = actual.clone();
        no_shadow.primitives.remove(1);
        let no_shadow = embedded(&host, &mut renderer, &no_shadow);
        assert_ne!(image, no_shadow, "authored shadow has visible ink");
        // Outside the panel silhouette the original analytic shadow is exact.
        for y in 49..58 {
            for x in 16..40 {
                assert_eq!(
                    pixel(&image, x, y),
                    pixel(&expected, x, y),
                    "shadow footprint"
                );
            }
        }
        let mut no_title = actual.clone();
        no_title.primitives.pop();
        let no_title = embedded(&host, &mut renderer, &no_title);
        assert_ne!(image, no_title, "green title is visible above chrome");
        let mut glyphs = 0;
        for y in 12..32 {
            for x in 12..52 {
                if pixel(&image, x, y) != pixel(&no_title, x, y) {
                    glyphs += 1;
                    assert_close(pixel(&image, x, y), pixel(&expected, x, y));
                }
            }
        }
        assert!(glyphs > 12, "title alignment/color");
        #[cfg(not(feature = "slug"))]
        assert_eq!(image, expected);
        capture(
            if index == 0 {
                "authored-chromatic-shadow"
            } else {
                "authored-dark-halo"
            },
            &image,
            &expected,
        );
    }
    // Invisible chrome must leave exactly its authored shadow and title.
    let (actual, _) = pair(bounds, styles()[6], 1);
    let mut control = actual.clone();
    control.primitives.remove(1);
    assert_eq!(
        embedded(&host, &mut renderer, &actual),
        embedded(&host, &mut renderer, &control)
    );
    // Entirely clipped content paints nothing; an unclipped positive control
    // must differ. This catches accidental clear-only/empty adapter readbacks.
    let (mut clipped, _) = pair(bounds, styles()[3], 1);
    let mut hidden = scene();
    hidden.push_clip(rect(60.0, 60.0, 0.0, 0.0));
    hidden.primitives.append(&mut clipped.primitives);
    hidden.pop_clip();
    assert!(embedded(&host, &mut renderer, &hidden)
        .iter()
        .all(|v| *v == 0));
    assert!(image_has_ink(&embedded(&host, &mut renderer, &control)));
}

fn image_has_ink(image: &[u8]) -> bool {
    image.chunks(4).any(|p| p[3] > 0)
}

#[test]
fn panel_gpu_tiny_chrome_cannot_drop_title_shadow_or_later_panel() {
    let host = harness();
    let mut renderer =
        EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
    for tiny in [rect(8.0, 8.0, 0.001, 24.0), rect(8.0, 8.0, 24.0, 0.001)] {
        let (mut actual, mut old) = pair(tiny, styles()[2], 1);
        let good = rect(40.0, 8.0, 16.0, 40.0);
        paint(&mut actual, good, styles()[3], 0);
        legacy(&mut old, good, styles()[3], 0);
        let mut control = actual.clone();
        control.primitives.remove(1);
        let image = embedded(&host, &mut renderer, &actual);
        let control = embedded(&host, &mut renderer, &control);
        for y in 0..64 {
            for x in 36..64 {
                assert_eq!(pixel(&image, x, y), pixel(&control, x, y));
            }
        }
        assert_eq!(pixel(&image, 48, 30), [0, 0, 255, 255]);
        #[cfg(not(feature = "slug"))]
        assert_eq!(image, embedded(&host, &mut renderer, &old));
    }
}
