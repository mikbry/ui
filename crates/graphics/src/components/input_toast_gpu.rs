//! Native adapter acceptance: no adapter skip, independent old Quad scenes.
use super::*;
use crate::render::{build_ui_pipeline, gui_vertices};
use crate::{EmbeddedColorSpace, EmbeddedRenderer, OffscreenRenderer};
use mikui_text::{FontId, TextSystem};
use wgpu::util::DeviceExt;
fn harness() -> OffscreenRenderer {
    let backend =
        std::env::var("MIKUI_INPUT_TOAST_GPU_BACKEND").unwrap_or_else(|_| "vulkan".into());
    let (backends, expected) = match backend.as_str() {
        "metal" => (wgpu::Backends::METAL, wgpu::Backend::Metal),
        "vulkan" => (wgpu::Backends::VULKAN, wgpu::Backend::Vulkan),
        _ => panic!("expected metal or vulkan"),
    };
    let host =
        OffscreenRenderer::with_backends(backends, 192, 192).expect("native input/toast adapter");
    eprintln!("input/toast adapter: {:?}", host.adapter_info());
    assert_eq!(host.adapter_info().backend, expected);
    if expected == wgpu::Backend::Metal {
        assert!(
            matches!(
                host.adapter_info().device_type,
                wgpu::DeviceType::IntegratedGpu | wgpu::DeviceType::DiscreteGpu
            ),
            "hardware Metal required"
        );
    } else {
        assert_eq!(
            host.adapter_info().device_type,
            wgpu::DeviceType::Cpu,
            "Lavapipe required"
        );
    }
    host
}
fn pixel(image: &[u8], x: usize, y: usize) -> [u8; 4] {
    image[(y * 192 + x) * 4..(y * 192 + x + 1) * 4]
        .try_into()
        .unwrap()
}
fn embedded(
    host: &OffscreenRenderer,
    renderer: &mut EmbeddedRenderer,
    scene: &Scene,
    text: &dyn TextSystem,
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
    host.read_rgba().expect("input/toast readback")
}
fn capture(name: &str, image: &[u8], old: &[u8]) {
    if let Ok(dir) = std::env::var("MIKUI_INPUT_TOAST_READBACK_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(format!("{dir}/{name}.rgba"), image).unwrap();
        std::fs::write(format!("{dir}/{name}.legacy.rgba"), old).unwrap();
    }
}

fn render(host: &OffscreenRenderer, scene: &Scene, samples: u32) -> Vec<u8> {
    let device = host.device();
    let msaa = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("input/toast MSAA target"),
        size: wgpu::Extent3d {
            width: 192,
            height: 192,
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
    let vertices = gui_vertices(&crate::tessellate_scene(scene), 192.0, 192.0, None);
    let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("input/toast legacy vertices"),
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
    let prepared = adapter.prepare_path_paints(device, host.queue(), [192.0, 192.0], 1.0, &paints);
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("input/toast coverage"),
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
    host.read_rgba().expect("input/toast readback")
}

fn close_pixels(actual: &[u8], old: &[u8], authored: &Scene, indices: &[usize], name: &str) {
    let delta = actual
        .iter()
        .zip(old)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap();
    eprintln!("{name}: max channel delta {delta}");
    // Independent analytic boundary oracle, not the production path builder.
    // Slug and SDF use different AA at the silhouette and inset edge. Every
    // changed pixel must lie within one pixel of one of those authored edges.
    for (i, (a, b)) in actual.chunks(4).zip(old.chunks(4)).enumerate() {
        if a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 2) {
            continue;
        }
        let (x, y) = ((i % 192) as f32 + 0.5, (i / 192) as f32 + 0.5);
        assert!(
            indices.iter().any(|&index| {
                let Primitive::Quad(q) = authored.primitives[index] else {
                    panic!("legacy Quad")
                };
                let (w, h) = (q.rect.size.width * 0.5, q.rect.size.height * 0.5);
                let r = q.corner_radii.top_left.max(0.0).min(w.min(h));
                let dx = (x - q.rect.origin.x - w).abs() - w + r;
                let dy = (y - q.rect.origin.y - h).abs() - h + r;
                let d = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
                d.abs() <= 1.0 || (d + q.stroke.unwrap().width.max(1.0).min(w.min(h))).abs() <= 1.0
            }),
            "{name}: changed interior/exterior pixel ({x},{y}): {a:?}/{b:?}"
        );
    }
    let area = |frame: &[u8]| {
        frame
            .chunks(4)
            .map(|p| f64::from(p[3]) / 255.0)
            .sum::<f64>()
    };
    assert!(
        (area(actual) - area(old)).abs() <= 4.0 + area(old) * 0.05,
        "{name}: coverage drift"
    );
    #[cfg(not(feature = "slug"))]
    assert_eq!(actual, old, "exact no-Slug full RGBA");
}

#[test]
fn input_toast_gpu_independent_radius_inset_alpha_and_msaa_probes() {
    let host = harness();
    for samples in [1, 4] {
        for (radius, corner, inset) in [
            (-2.0, 255, 255),
            (0.0, 255, 255),
            (6.0, 0, 255),
            (100.0, 0, 0),
        ] {
            let style = InputStyle {
                corner_radius: radius,
                stroke: Color::rgb(0.0, 0.0, 1.0),
                ..input_style()
            };
            let (mut actual, mut old) = input_pair(rect(8.0, 8.0, 48.0, 24.0), style, None);
            actual.primitives.truncate(1);
            old.primitives.truncate(1);
            let image = render(&host, &actual, samples);
            let expected = render(&host, &old, samples);
            assert_eq!(pixel(&image, 8, 8)[3], corner);
            assert_eq!(pixel(&image, 10, 10)[3], inset);
            assert_eq!(pixel(&image, 32, 20), [0, 0, 255, 255]);
            assert_eq!(pixel(&image, 32, 7), [0; 4]);
            #[cfg(not(feature = "slug"))]
            assert_eq!(image, expected);
            // MSAA resolve coverage at curved edges is adapter dependent;
            // whole-frame tolerance is qualified in the ordered 1x pass below.
            capture(
                &format!("msaa-{samples}-radius-{radius}"),
                &image,
                &expected,
            );
        }
        for (width, second, center) in [
            (-2.0, [0, 0, 255, 255], [0, 0, 255, 255]),
            (0.25, [0, 0, 255, 255], [0, 0, 255, 255]),
            (2.0, [255, 0, 0, 255], [0, 0, 255, 255]),
            (100.0, [255, 0, 0, 255], [255, 0, 0, 255]),
        ] {
            let style = InputStyle {
                stroke_width: width,
                ..input_style()
            };
            let (mut actual, mut old) = input_pair(rect(8.0, 8.0, 48.0, 24.0), style, None);
            actual.primitives.truncate(1);
            old.primitives.truncate(1);
            let image = render(&host, &actual, samples);
            let expected = render(&host, &old, samples);
            assert_eq!(
                pixel(&image, 32, 8),
                [255, 0, 0, 255],
                "minimum 1px inset {width}"
            );
            assert_eq!(pixel(&image, 32, 9), second, "inset {width}");
            assert_eq!(pixel(&image, 32, 20), center, "collapsed inset {width}");
            assert_eq!(pixel(&image, 32, 7), [0; 4]);
            #[cfg(not(feature = "slug"))]
            assert_eq!(image, expected);
            capture(&format!("msaa-{samples}-width-{width}"), &image, &expected);
        }
    }
}

#[test]
fn input_toast_gpu_ordered_full_rgba_matrix_both_text_lanes_and_scopes() {
    let host = harness();
    let bitmap = BitmapTextSystem::new();
    let mut lanes: Vec<(&str, Box<dyn TextSystem>, FontId)> =
        vec![("bitmap", Box::new(bitmap), FontId::BITMAP)];
    #[cfg(feature = "slug")]
    {
        let mut sys = mikui_text::CompositeTextSystem::new();
        let font = sys
            .register_sfnt_face(
                std::sync::Arc::from(
                    include_bytes!("../../../text/tests/fixtures/abel/Abel-Regular.ttf")
                        .to_vec()
                        .into_boxed_slice(),
                ),
                0,
            )
            .unwrap();
        lanes.push(("sfnt", Box::new(sys), font));
    }
    #[cfg(not(feature = "slug"))]
    let _ = &mut lanes;
    for (lane, system, font) in lanes {
        let mut renderer =
            EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
        #[cfg(feature = "slug")]
        renderer.set_slug_font((lane == "sfnt").then_some(font));
        #[cfg(feature = "slug")]
        if lane == "sfnt" {
            let (probe, _) = input_pair(
                rect(8.0, 8.0, 120.0, 36.0),
                input_style(),
                Some(&states()[5]),
            );
            let mut cache =
                mikui_vector2d::SlugBlobCache::new(mikui_vector2d::SlugConfig::new(16, 16, 1));
            let expanded = crate::slug_text::expand_slug_text(
                &probe.primitives,
                Some(font),
                None,
                None,
                mikui_text::HintingMode::None,
                1.0,
                &*system,
                &mut cache,
            );
            assert!(
                expanded
                    .iter()
                    .any(|p| matches!(p, Primitive::SlugGlyph(_))),
                "real font Slug ink required"
            );
            assert!(
                expanded.iter().any(|p| matches!(p, Primitive::Text(_))),
                "mixed bitmap fallback required"
            );
        }
        let mut count = 0;
        for (si, style) in [
            input_style(),
            InputStyle {
                fill: Color::TRANSPARENT,
                ..input_style()
            },
            InputStyle {
                stroke: Color::rgba(1.0, 0.0, 0.0, 0.5),
                ..input_style()
            },
            InputStyle {
                fill: Color::rgba(0.0, 0.0, 1.0, 0.6),
                ..input_style()
            },
            InputStyle {
                stroke: Color::TRANSPARENT,
                ..input_style()
            },
            InputStyle {
                stroke_width: 1.5,
                ..input_style()
            },
            WgpuTheme::light().input(false),
            WgpuTheme::dark().input(true),
        ]
        .into_iter()
        .enumerate()
        {
            for (gi, bounds) in [
                rect(8.0, 8.0, 120.0, 36.0),
                rect(8.25, 8.5, 119.5, 35.5),
                rect(8.0, 8.0, 12.0, 8.0),
                rect(8.0, 8.0, 0.001, 36.0),
                rect(-8.0, -4.0, 40.0, 32.0),
            ]
            .into_iter()
            .enumerate()
            {
                let (actual, old) = input_pair(bounds, style, None);
                let image = embedded(&host, &mut renderer, &actual, &*system);
                let expected = embedded(&host, &mut renderer, &old, &*system);
                let name = format!("{lane}-readonly-{si}-{gi}");
                if actual.primitives == old.primitives {
                    assert_eq!(image, expected, "exact readonly fallback {name}");
                }
                capture(&name, &image, &expected);
                close_pixels(&image, &expected, &old, &[0], &name);
                count += 1;
                for (ei, state) in states().iter().enumerate() {
                    let (mut actual, mut old) = (scene(), scene());
                    let a = text_field_editable(
                        &mut actual,
                        bounds,
                        state,
                        style,
                        &*system,
                        font,
                        true,
                    );
                    let b = legacy::text_field_editable(
                        &mut old, bounds, state, style, &*system, font, true,
                    );
                    assert_eq!(a, b);
                    let image = embedded(&host, &mut renderer, &actual, &*system);
                    let expected = embedded(&host, &mut renderer, &old, &*system);
                    let name = format!("{lane}-input-{si}-{gi}-{ei}");
                    if actual.primitives == old.primitives {
                        assert_eq!(image, expected, "exact fallback {name}");
                    }
                    capture(&name, &image, &expected);
                    close_pixels(&image, &expected, &old, &[0], &name);
                    count += 1;
                }
            }
        }
        for (ti, theme) in [WgpuTheme::light(), WgpuTheme::dark()]
            .into_iter()
            .enumerate()
        {
            for (vi, variant) in [
                ToastVariant::Info,
                ToastVariant::Success,
                ToastVariant::Warning,
                ToastVariant::Destructive,
            ]
            .into_iter()
            .enumerate()
            {
                for minimised in [false, true] {
                    let stack = single_toast(variant, minimised);
                    let (actual, old, indices) =
                        toast_pair(rect(8.0, 8.0, 176.0, 184.0), &stack, &theme);
                    let image = embedded(&host, &mut renderer, &actual, &*system);
                    let expected = embedded(&host, &mut renderer, &old, &*system);
                    let name = format!("{lane}-toast-variant-{ti}-{vi}-{minimised}");
                    capture(&name, &image, &expected);
                    close_pixels(&image, &expected, &old, &indices, &name);
                    count += 1;
                }
            }

            for (gi, bounds) in [
                rect(8.0, 8.0, 176.0, 184.0),
                rect(8.25, 8.5, 175.5, 183.5),
                rect(8.0, 8.0, 176.0, 56.0),
                rect(8.0, 8.0, 66.0, 184.0),
            ]
            .into_iter()
            .enumerate()
            {
                let (actual, old, _) = toast_pair(bounds, &stack(), &theme);
                let image = embedded(&host, &mut renderer, &actual, &*system);
                let expected = embedded(&host, &mut renderer, &old, &*system);
                if actual.primitives == old.primitives {
                    assert_eq!(image, expected);
                }
                capture(&format!("{lane}-toast-{count}-{gi}"), &image, &expected);
                let indices: Vec<_> = old
                    .primitives
                    .iter()
                    .enumerate()
                    .filter_map(|(i, p)| matches!(p, Primitive::Quad(_)).then_some(i))
                    .collect();
                close_pixels(&image, &expected, &old, &indices, "toast rows");
                count += 1;
            }
        }
        for kind in 0..6 {
            let (mut actual, mut old) = (scene(), scene());
            for s in [&mut actual, &mut old] {
                scope(s, kind);
            }
            text_field(
                &mut actual,
                rect(8.0, 8.0, 120.0, 36.0),
                "scope",
                input_style(),
            );
            legacy::text_field(
                &mut old,
                rect(8.0, 8.0, 120.0, 36.0),
                "scope",
                input_style(),
            );
            let mut a = PanelLayout::default();
            let mut b = PanelLayout::default();
            toast_stack(
                &mut actual,
                &mut a,
                rect(8.0, 50.0, 176.0, 140.0),
                &stack(),
                &WgpuTheme::light(),
                |t| t,
            );
            legacy::toast_stack(
                &mut old,
                &mut b,
                rect(8.0, 50.0, 176.0, 140.0),
                &stack(),
                &WgpuTheme::light(),
                |t| t,
            );
            for s in [&mut actual, &mut old] {
                close(s, kind);
                s.quad(Quad {
                    rect: rect(180.0, 180.0, 4.0, 4.0),
                    fill: Color::rgb(1.0, 0.0, 0.0),
                    corner_radii: CornerRadii::all(0.0),
                    stroke: None,
                });
            }
            assert_eq!(actual.primitives, old.primitives);
            let image = embedded(&host, &mut renderer, &actual, &*system);
            let expected = embedded(&host, &mut renderer, &old, &*system);
            assert_eq!(image, expected, "exact scope fallback {kind}");
            assert_eq!(
                pixel(&image, 181, 181),
                [255, 0, 0, 255],
                "later draw/PopClip"
            );
            capture(&format!("{lane}-scope-{kind}"), &image, &expected);
            count += 1;
        }
        eprintln!("{lane}: {count} full RGBA comparisons");
    }
}

#[test]
fn input_toast_gpu_negative_controls_detect_border_fill_text_selection_caret_and_shadow() {
    let host = harness();
    let mut renderer =
        EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
    let text = BitmapTextSystem::new();
    let mut state = TextEditState::new("Wi o");
    state.select_all();
    let (actual, _) = input_pair(rect(8.0, 8.0, 120.0, 36.0), input_style(), Some(&state));
    let image = embedded(&host, &mut renderer, &actual, &text);
    for (name, index) in [
        ("chrome", 0),
        (
            "selected text",
            actual
                .primitives
                .iter()
                .rposition(|p| matches!(p, Primitive::Text(_)))
                .unwrap(),
        ),
        (
            "selection",
            actual
                .primitives
                .iter()
                .position(
                    |p| matches!(p,Primitive::Quad(q) if q.fill == input_style().selection_fill),
                )
                .unwrap(),
        ),
        ("caret", actual.primitives.len() - 1),
    ] {
        let mut mutant = actual.clone();
        mutant.primitives.remove(index);
        assert_ne!(
            image,
            embedded(&host, &mut renderer, &mutant, &text),
            "negative control {name}"
        );
    }
    // Independent color/thickness mutations must affect the readback too.
    for style in [
        InputStyle {
            fill: Color::rgb(1.0, 0.0, 0.0),
            ..input_style()
        },
        InputStyle {
            stroke_width: 4.0,
            ..input_style()
        },
    ] {
        let (mutant, _) = input_pair(rect(8.0, 8.0, 120.0, 36.0), style, Some(&state));
        assert_ne!(image, embedded(&host, &mut renderer, &mutant, &text));
    }
    let (actual, _, _) = toast_pair(rect(8.0, 8.0, 176.0, 184.0), &stack(), &WgpuTheme::light());
    let image = embedded(&host, &mut renderer, &actual, &text);
    for index in [0, 2] {
        // authored shadow and message, independent of chrome
        let mut mutant = actual.clone();
        mutant.primitives.remove(index);
        assert_ne!(image, embedded(&host, &mut renderer, &mutant, &text));
    }
}
