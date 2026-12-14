//! #250 bounded feasibility at the real host entry point. No shipping policy.
use super::*;
use crate::theme::TextVariant;
use crate::types::NodeTransform;

#[path = "host_4k_qualification.rs"]
mod host_4k_qualification;

const ID: &str = "host-local-exact-region-feasibility-v1";

fn text_system() -> (mikui_text::CompositeTextSystem, Option<mikui_text::FontId>) {
    #[cfg(feature = "slug")]
    {
        let mut system = mikui_text::CompositeTextSystem::new();
        let font = system
            .register_sfnt_face(
                std::sync::Arc::from(
                    include_bytes!("../../../text/tests/fixtures/abel/Abel-Regular.ttf").as_slice(),
                ),
                0,
            )
            .unwrap();
        (system, Some(font))
    }
    #[cfg(not(feature = "slug"))]
    {
        (mikui_text::CompositeTextSystem::new(), None)
    }
}

fn renderer(
    device: &wgpu::Device,
    candidate: bool,
    font: Option<mikui_text::FontId>,
) -> EmbeddedRenderer {
    renderer_with_format(device, candidate, font, wgpu::TextureFormat::Rgba8Unorm)
}

fn renderer_with_format(
    device: &wgpu::Device,
    candidate: bool,
    font: Option<mikui_text::FontId>,
    format: wgpu::TextureFormat,
) -> EmbeddedRenderer {
    let mut renderer = EmbeddedRenderer::new(device, format, EmbeddedColorSpace::Linear);
    renderer.study_host_regions = candidate;
    #[cfg(feature = "slug")]
    renderer.set_slug_font(font);
    #[cfg(not(feature = "slug"))]
    let _ = font;
    renderer
}

fn scene(size: (u32, u32), dpr: f32, radius: f32, layout: &str) -> Scene {
    let viewport = Size::new(size.0 as f32 / dpr, size.1 as f32 / dpr);
    let mut scene = Scene::new(viewport);
    if layout == "empty" {
        return scene;
    }
    if layout == "adjacent" {
        scene.push_clip_rounded(
            Rect::new(Point::new(0.0, 0.0), viewport),
            CornerRadii::all(13.0 / dpr),
        );
        for panel in panels(size, radius / dpr, dpr, "overlap") {
            scene.backdrop(panel);
        }
        scene.pop_clip();
        return scene;
    }
    let theme = WgpuTheme::dark();
    // Keep row density and label size stable; themed buttons and shadows
    // retain their normal DPR behavior.
    let rect = |x: f32, y: f32, w: f32, h: f32| {
        Rect::new(Point::new(x / dpr, y / dpr), Size::new(w / dpr, h / dpr))
    };
    let w = size.0 as f32;
    let h = size.1 as f32;
    let mut glass = theme.glass_panel_style();
    glass.blur_radius = radius / dpr;
    glass.corner_radius = 18.0 / dpr;
    let full = layout == "full";
    let count = if matches!(layout, "grouped" | "mixed") {
        3
    } else {
        1
    };
    for pane in 0..count {
        // Group markers and intersecting rounded/rectangular clips are handled
        // by the production command planner, never flattened by this probe.
        scene.push_clip(rect(0.0, 0.0, w, h));
        scene.push_clip_rounded(
            rect(w * 0.05, h * 0.04, w * 0.9, h * 0.92),
            CornerRadii::all(23.0 / dpr),
        );
        let panel = if full {
            rect(-8.0, -8.0, w + 16.0, h + 16.0)
        } else if layout == "edge" {
            rect(-w * 0.1 - 0.25, h * 0.8 + 0.5, w * 0.42, h * 0.44)
        } else {
            rect(
                w * (0.12 + pane as f32 * 0.14) + 0.25,
                h * (0.14 + pane as f32 * 0.13) - 0.5,
                w * 0.42,
                h * 0.44,
            )
        };
        // Mixed includes a rotated exterior-halo pane that MUST fall back.
        if layout == "mixed" && pane == 2 {
            scene.push_transform(NodeTransform {
                pivot: panel.origin,
                rotation: 0.08,
                scale: 1.0,
                opacity: 1.0,
            });
            crate::components::glass_panel_with_exterior_halo(
                &mut scene,
                panel,
                glass,
                GlassMode::Blur,
            );
            scene.pop_transform();
        } else {
            crate::components::glass_panel(
                &mut scene,
                panel,
                glass,
                if layout == "solid" {
                    GlassMode::Solid
                } else {
                    GlassMode::Blur
                },
            );
        }
        // Intervening sharp UI, shadows, text and Slug-backed button geometry.
        // Every pane still samples the same immutable host source.
        for row in 0..12 {
            let x = panel.origin.x * dpr + 28.0;
            let y = panel.origin.y * dpr + 24.0 + row as f32 * 24.0;
            quad(
                &mut scene,
                rect(x, y, w * 0.28, 17.0),
                Color::rgba(0.1, 0.3, 0.6, 0.25),
            );
            let mut style = theme.text_style(TextVariant::Body);
            style.font_size_px = 14.0 / dpr;
            style.line_height_px = 18.0 / dpr;
            crate::components::label(
                &mut scene,
                rect(x + 4.0, y, w * 0.27, 18.0),
                format!("Inventory {pane:02} / item {row:02} / ready"),
                style,
            );
        }
        crate::components::button(
            &mut scene,
            rect(
                panel.origin.x * dpr + 20.0,
                panel.origin.y * dpr + 330.0,
                120.0,
                30.0,
            ),
            "Apply",
            crate::theme::ButtonVariant::Secondary,
            crate::theme::ButtonSize::Sm,
            crate::theme::ButtonState::Idle,
            false,
            false,
            &theme,
            true,
        );
        scene.pop_clip();
        scene.pop_clip();
    }
    scene
}

fn memory(renderer: &EmbeddedRenderer, size: (u32, u32)) -> serde_json::Value {
    #[cfg(feature = "slug")]
    let (slug_draw, slug_resident) = (
        renderer.last_frame_slug_bytes(),
        renderer.last_frame_slug_geometry_resident_bytes(),
    );
    #[cfg(not(feature = "slug"))]
    let (slug_draw, slug_resident) = (0, 0);
    serde_json::json!({
        "scratch_logical_bytes":renderer.backdrop_scratch_bytes(),
        "host_source_output_logical_bytes":u64::from(size.0)*u64::from(size.1)*8,
        "triangle_allocation_bytes":renderer.last_frame_memory().triangle_vertex_bytes,
        "shadow_allocation_bytes":renderer.last_frame_shadow_vertex_bytes(),
        "blur_transient_buffer_bytes":renderer.study_blur_transient_bytes(),
        "slug_draw_allocation_bytes":slug_draw,"slug_geometry_resident_bytes":slug_resident
    })
}

#[test]
fn warm_host_region_study_counts_only_fresh_triangle_allocations() {
    let host =
        crate::render::offscreen::OffscreenRenderer::with_backends(backends(), 64, 64).unwrap();
    let (text, font) = text_system();
    let mut renderers = [
        renderer(host.device(), false, font),
        renderer(host.device(), true, font),
    ];
    let size = (1920, 1080);
    for warm in [false, true] {
        quality_case(
            &host,
            &mut renderers,
            &text,
            size,
            4.0,
            "scene",
            "quarter",
            false,
            false,
        );
        for renderer in &renderers {
            let frame = renderer.last_frame_memory();
            // The Slug fixture includes vector button geometry and bypasses this cache.
            let hit = warm && !cfg!(feature = "slug");
            assert_eq!(frame.triangle_reused_bytes > 0, hit);
            assert_eq!(frame.triangle_vertex_bytes == 0, hit);
            assert_eq!(frame.triangle_cache_bytes > 0, !cfg!(feature = "slug"));
            assert_eq!(
                memory(renderer, size)["triangle_allocation_bytes"],
                frame.triangle_vertex_bytes
            );
        }
    }
}

#[test]
fn host_region_bounds_reject_unsupported_and_invalid_inputs() {
    use super::super::super::host_region_bounds;
    let panel = panels((1920, 1080), 64.0, 1.0, "quarter")[0];
    assert!(host_region_bounds(&panel, 1.0, (1920, 1080)).is_some());
    let overflow = Backdrop {
        rect: Rect::new(Point::new(-1.0e38, 10.0), Size::new(2.0e38, 20.0)),
        blur_radius: 16.0,
        ..panel
    };
    assert!(host_region_bounds(&overflow, 4.0, (1920, 1080)).is_none());
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut p = panel;
        p.rect.origin.x = value;
        assert!(host_region_bounds(&p, 1.0, (1920, 1080)).is_none());
        p = panel;
        p.blur_radius = value;
        assert!(host_region_bounds(&p, 1.0, (1920, 1080)).is_none());
    }
    for p in [
        Backdrop {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(1920.0, 1080.0)),
            ..panel
        },
        Backdrop {
            rect: Rect::new(Point::new(-2000.0, 0.0), Size::new(1.0, 1.0)),
            ..panel
        },
        Backdrop {
            rect: Rect::new(Point::new(2000.0, 0.0), Size::new(1.0, 1.0)),
            ..panel
        },
        Backdrop {
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(0.0, 10.0)),
            ..panel
        },
        Backdrop {
            blur_radius: 129.0,
            ..panel
        },
    ] {
        assert!(host_region_bounds(&p, 1.0, (1920, 1080)).is_none());
    }
}

#[test]
#[ignore = "explicit production-seam exact quality and resize matrix"]
fn compare_host_region_quality() {
    let host =
        crate::render::offscreen::OffscreenRenderer::with_backends(backends(), 64, 64).unwrap();
    let device = host.device();
    let (text, font) = text_system();
    let mut renderers = [renderer(device, false, font), renderer(device, true, font)];
    eprintln!(
        "region_json {}",
        serde_json::json!({"type":"quality_header","candidate":ID,"adapter":format!("{:?}",host.adapter_info()),"slug":cfg!(feature="slug")})
    );
    // Reuse both renderers through every resize, including shrink/grow/odd.
    for size in [
        (1920, 1080),
        (1921, 1081),
        (640, 360),
        (3841, 2161),
        (1920, 1080),
    ] {
        for dpr in [1.0, 4.0] {
            for kind in ["scene", "alpha"] {
                for layout in [
                    "quarter", "grouped", "mixed", "full", "solid", "empty", "edge", "adjacent",
                ] {
                    quality_case(
                        &host,
                        &mut renderers,
                        &text,
                        size,
                        dpr,
                        kind,
                        layout,
                        false,
                        false,
                    );
                }
            }
        }
    }
    for (size, dpr) in [
        ((1920, 1080), 1.5),
        ((1920, 1079), 1.0),
        ((3842, 2162), 1.0),
    ] {
        quality_case(
            &host,
            &mut renderers,
            &text,
            size,
            dpr,
            "scene",
            "mixed",
            false,
            false,
        );
    }
    // Source format compatibility and nonuniform/unsupported scale exclusions.
    for dpr in [1.0, 1.5] {
        quality_case(
            &host,
            &mut renderers,
            &text,
            (1920, 1080),
            dpr,
            "scene",
            "mixed",
            true,
            false,
        );
        quality_case(
            &host,
            &mut renderers,
            &text,
            (1920, 1080),
            dpr,
            "scene",
            "mixed",
            false,
            true,
        );
    }
    for renderer in &mut renderers {
        renderer.release_backdrop_resources();
        assert_eq!(renderer.backdrop_scratch_bytes(), 0);
    }
}

#[allow(clippy::too_many_arguments)] // Explicit experiment axes.
fn quality_case(
    host: &crate::render::offscreen::OffscreenRenderer,
    renderers: &mut [EmbeddedRenderer; 2],
    text: &dyn mikui_text::TextSystem,
    size: (u32, u32),
    dpr: f32,
    kind: &str,
    layout: &str,
    mismatch: bool,
    nonuniform: bool,
) {
    let source = texture(
        host.device(),
        size,
        if mismatch {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        },
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload(host.queue(), &source, &content(size, kind));
    let target = texture(
        host.device(),
        size,
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );
    let view = target.create_view(&Default::default());
    let mut scene = scene(size, dpr, 64.0, layout);
    if nonuniform {
        scene.viewport.height += 0.25;
    }
    let mut results = Vec::new();
    let mut draws = 0;
    for renderer in renderers.iter_mut() {
        let mut encoder = host.device().create_command_encoder(&Default::default());
        clear(
            &mut encoder,
            &view,
            wgpu::Color {
                r: 0.03,
                g: 0.07,
                b: 0.11,
                a: 0.4,
            },
        );
        renderer
            .render_into_with_backdrop(
                host.device(),
                host.queue(),
                &mut encoder,
                EmbeddedBackdropTarget {
                    source: &source,
                    destination: &target,
                },
                &scene,
                text,
            )
            .unwrap();
        host.queue().submit([encoder.finish()]);
        results.push(read(host.device(), host.queue(), &target));
        draws = renderer.study_region_draws();
    }
    assert_eq!(
        results[0], results[1],
        "exact host-region output {size:?} {dpr} {kind} {layout}"
    );
    let expected = if !(1920..=3841).contains(&size.0)
        || !(1080..=2161).contains(&size.1)
        || mismatch
        || nonuniform
        || dpr == 1.5
        || matches!(layout, "empty" | "solid" | "full")
    {
        0
    } else {
        match layout {
            "grouped" => 3,
            "mixed" | "adjacent" => 2,
            _ => 1,
        }
    };
    assert_eq!(
        draws, expected,
        "actual selective dispatch {size:?} {dpr} {layout}"
    );
    eprintln!(
        "region_json {}",
        serde_json::json!({"type":"quality","width":size.0,"height":size.1,"dpr":dpr,"content":kind,"layout":layout,"source_mismatch":mismatch,"nonuniform":nonuniform,"selected_draws":draws,"mismatched_bytes":0,"max_error":0,"memory":memory(&renderers[1],size)})
    );
}

#[test]
#[ignore = "explicit release paired complete embedded UI timing experiment"]
fn profile_host_region_seam() {
    if cfg!(debug_assertions) {
        panic!("timing requires --release");
    }
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = backends();
    let instance = wgpu::Instance::new(descriptor);
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        apply_limit_buckets: false,
        ..Default::default()
    }))
    .unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: wgpu::Features::TIMESTAMP_QUERY,
        ..crate::render::device_descriptor()
    }))
    .unwrap();
    let period = queue.get_timestamp_period();
    let queries = device.create_query_set(&wgpu::QuerySetDescriptor {
        label: None,
        ty: wgpu::QueryType::Timestamp,
        count: 64,
    });
    let resolve = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 512,
        usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 512,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let (text, font) = text_system();
    eprintln!(
        "region_json {}",
        serde_json::json!({"type":"timing_header","candidate":ID,"adapter":format!("{:?}",adapter.get_info()),"period_ns":period,"slug":cfg!(feature="slug"),"cold":1,"warm":100,"interval":"min actual pass beginning to max actual pass end; empty uses markers","mode":"offscreen submit/wait per sample; no present; setup/upload/readback excluded"})
    );
    let timing = std::sync::Arc::new(crate::render::embedded::StudyPassTiming {
        queries: queries.clone(),
        count: std::sync::atomic::AtomicU32::new(0),
    });
    let mut cases = Vec::new();
    for size in [(1920, 1080), (3840, 2160)] {
        for dpr in [1.0, 4.0] {
            for layout in ["quarter", "grouped", "mixed", "full"] {
                cases.push((size, dpr, 64.0, "scene", layout));
            }
            for layout in ["quarter", "grouped", "mixed"] {
                cases.push((size, dpr, 128.0, "alpha", layout));
            }
        }
    }
    cases.extend([
        ((640, 360), 1.0, 64.0, "scene", "quarter"),
        ((1921, 1081), 1.0, 64.0, "scene", "mixed"),
        ((1921, 1081), 4.0, 64.0, "scene", "mixed"),
        ((1920, 1080), 1.0, 64.0, "scene", "empty"),
        ((1920, 1080), 1.0, 64.0, "scene", "solid"),
    ]);
    for (case, (size, dpr, radius, kind, layout)) in cases.into_iter().enumerate() {
        let source = texture(
            &device,
            size,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        upload(&queue, &source, &content(size, kind));
        let target = texture(
            &device,
            size,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let view = target.create_view(&Default::default());
        let start = Instant::now();
        let scene = scene(size, dpr, radius, layout);
        let scene_build_ms = start.elapsed().as_secs_f64() * 1000.0;
        // Alternate construction order between cases; lazy scratch/pipeline
        // setup is recorded separately from all warm statistics.
        let mut renderers = Vec::new();
        let mut setup = [0.0; 2];
        for order in 0..2 {
            let candidate = (case + order) % 2 == 1;
            let start = Instant::now();
            let mut r = renderer(&device, candidate, font);
            r.study_host_timing = Some(timing.clone());
            setup[usize::from(candidate)] = start.elapsed().as_secs_f64() * 1000.0;
            renderers.push(r);
        }
        let mut init = device.create_command_encoder(&Default::default());
        clear(&mut init, &view, wgpu::Color::TRANSPARENT);
        queue.submit([init.finish()]);
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        for frame in 0..101 {
            for order in 0..2 {
                let candidate = (frame + order) % 2 == 1;
                let index = usize::from(candidate) ^ (case % 2);
                let renderer = &mut renderers[index];
                assert_eq!(renderer.study_host_regions, candidate);
                let mut encoder = device.create_command_encoder(&Default::default());
                timing.count.store(0, std::sync::atomic::Ordering::Relaxed);
                let start = Instant::now();
                renderer
                    .render_into_with_backdrop(
                        &device,
                        &queue,
                        &mut encoder,
                        EmbeddedBackdropTarget {
                            source: &source,
                            destination: &target,
                        },
                        &scene,
                        &text,
                    )
                    .unwrap();
                let cpu_encode_ms = start.elapsed().as_secs_f64() * 1000.0;
                let used = if layout == "empty" {
                    marker(&mut encoder, &view, &queries, 0);
                    marker(&mut encoder, &view, &queries, 1);
                    2
                } else {
                    timing.count.load(std::sync::atomic::Ordering::Relaxed)
                };
                assert!(used > 0);
                let start = Instant::now();
                queue.submit([encoder.finish()]);
                device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                let submit_wait_ms = start.elapsed().as_secs_f64() * 1000.0;
                let mut encoder = device.create_command_encoder(&Default::default());
                encoder.resolve_query_set(&queries, 0..used, &resolve, 0);
                encoder.copy_buffer_to_buffer(&resolve, 0, &readback, 0, u64::from(used) * 8);
                queue.submit([encoder.finish()]);
                let bytes = mapped(&device, &readback);
                let pass_ticks: Vec<[u64; 2]> = (0..used as usize / 2)
                    .map(|index| {
                        let pair = &bytes[index * 16..index * 16 + 16];
                        [
                            u64::from_ne_bytes(pair[..8].try_into().unwrap()),
                            u64::from_ne_bytes(pair[8..].try_into().unwrap()),
                        ]
                    })
                    .collect();
                assert!(pass_ticks.iter().all(|pair| pair[1] > pair[0]));
                let begin = pass_ticks.iter().map(|pair| pair[0]).min().unwrap();
                let end = pass_ticks.iter().map(|pair| pair[1]).max().unwrap();
                eprintln!(
                    "region_json {}",
                    serde_json::json!({"type":"timing","case":case,"width":size.0,"height":size.1,"dpr":dpr,"radius":radius,"content":kind,"layout":layout,"frame":frame,"order":order,"algorithm":if candidate {"region"}else{"full"},"phase":if frame==0{"cold"}else{"warm"},"setup_ms":setup[usize::from(candidate)],"scene_build_ms":scene_build_ms,"cpu_encode_ms":cpu_encode_ms,"submit_wait_ms":submit_wait_ms,"gpu_ms":(end-begin) as f64*f64::from(period)/1e6,"begin_tick":begin,"end_tick":end,"pass_ticks":pass_ticks,"actual_pass_count":if layout=="empty"{0}else{used/2},"selected_draws":renderer.study_region_draws(),"memory":memory(renderer,size)})
                );
            }
        }
    }
}
