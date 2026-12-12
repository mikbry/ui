//! #250 probes of the shipped blur. EmbeddedRenderer still skips Backdrop.

use super::{BackdropBlur, BackdropCompositeTarget};
use crate::render::{build_clip_mask_bind_group, build_clip_mask_bind_group_layout};
use crate::theme::{GlassMode, WgpuTheme};
use crate::{
    Backdrop, Color, CornerRadii, EmbeddedColorSpace, EmbeddedRenderer, Point, Quad, Rect, Scene,
    Size,
};
use std::time::Instant;

fn backends() -> wgpu::Backends {
    if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    }
}

fn texture(
    device: &wgpu::Device,
    size: (u32, u32),
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("#250 host texture"),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

fn clear(encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, color: wgpu::Color) {
    drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(color),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    }));
}

fn quad(scene: &mut Scene, rect: Rect, fill: Color) {
    scene.quad(Quad {
        rect,
        fill,
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    });
}

fn mapped(device: &wgpu::Device, buffer: &wgpu::Buffer) -> Vec<u8> {
    let (tx, rx) = std::sync::mpsc::channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let bytes = buffer.slice(..).get_mapped_range().unwrap().to_vec();
    buffer.unmap();
    bytes
}

fn read(device: &wgpu::Device, queue: &wgpu::Queue, target: &wgpu::Texture) -> Vec<u8> {
    let stride = (target.width() * 4).div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("#250 coverage readback"),
        size: u64::from(stride * target.height()),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: Some(target.height()),
            },
        },
        target.size(),
    );
    queue.submit([encoder.finish()]);
    mapped(device, &buffer)
        .chunks_exact(stride as usize)
        .flat_map(|row| row[..target.width() as usize * 4].iter().copied())
        .collect()
}

fn pixel(bytes: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * width + x) * 4) as usize;
    bytes[offset..offset + 4].try_into().unwrap()
}

#[test]
fn embedded_glass_modes_on_an_unsampleable_host_target() {
    let host = crate::render::offscreen::OffscreenRenderer::with_backends(backends(), 64, 64)
        .expect("#250 adapter");
    eprintln!("#250 coverage adapter={:?}", host.adapter_info());
    let device = host.device();
    for format in [
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Rgba8UnormSrgb,
    ] {
        // COPY_SRC is solely for the oracle; no TEXTURE_BINDING is supplied.
        let target = texture(
            device,
            (64, 64),
            format,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let view = target.create_view(&Default::default());
        let mut embedded = EmbeddedRenderer::new(device, format, EmbeddedColorSpace::Linear);
        let mut style = WgpuTheme::dark().glass_panel_style();
        // Isolate interior behavior from shadow/stroke coverage.
        style.shadow.color = Color::TRANSPARENT;
        style.tint = Color::rgba(0.0, 1.0, 0.0, 1.0);
        style.solid_fill = style.tint;
        let mut results = Vec::new();
        for mode in [GlassMode::Blur, GlassMode::Solid] {
            let mut scene = Scene::new(Size::new(64.0, 64.0));
            crate::components::glass_panel(
                &mut scene,
                Rect::new(Point::new(8.0, 8.0), Size::new(48.0, 48.0)),
                style,
                mode,
            );
            let mut encoder = device.create_command_encoder(&Default::default());
            clear(&mut encoder, &view, wgpu::Color::RED);
            embedded.render_into(
                device,
                host.queue(),
                &mut encoder,
                &view,
                (64, 64),
                &scene,
                &mikui_text::BitmapTextSystem::new(),
            );
            host.queue().submit([encoder.finish()]);
            results.push(pixel(&read(device, host.queue(), &target), 64, 32, 32));
        }
        assert_eq!(
            results[0],
            [255, 0, 0, 255],
            "Blur currently loses its tint as well as blur"
        );
        assert_eq!(
            results[1],
            [0, 255, 0, 255],
            "Solid is the explicit usable embedded fallback"
        );
        eprintln!("#250 fallback {format:?} blur/solid={results:?}");
    }
}

#[test]
fn borrowed_source_composes_in_one_host_submission() {
    let host = crate::render::offscreen::OffscreenRenderer::with_backends(backends(), 64, 64)
        .expect("#250 adapter");
    let device = host.device();
    let text = mikui_text::BitmapTextSystem::new();
    for format in [
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Rgba8UnormSrgb,
    ] {
        for dpr in [1.0, 2.0] {
            let source = texture(
                device,
                (64, 64),
                format,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            );
            // COPY_SRC is only for the later oracle submission. Rendering
            // neither samples nor copies from the destination.
            let target = texture(
                device,
                (64, 64),
                format,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            );
            let source_view = source.create_view(&Default::default());
            let view = target.create_view(&Default::default());
            let layout = build_clip_mask_bind_group_layout(device);
            let clip = build_clip_mask_bind_group(device, &layout, &[], dpr, dpr);
            let blur = BackdropBlur::new(device, format, 64, 64, 1, &layout);
            let mut embedded = EmbeddedRenderer::new(device, format, EmbeddedColorSpace::Linear);
            let panel = Backdrop {
                rect: Rect::new(
                    Point::new(8.0 / dpr, 8.0 / dpr),
                    Size::new(48.0 / dpr, 48.0 / dpr),
                ),
                corner_radii: CornerRadii::all(12.0 / dpr),
                blur_radius: 16.0 / dpr,
                tint: Color::TRANSPARENT,
            };
            let viewport = Size::new(64.0 / dpr, 64.0 / dpr);
            for left in [
                Color::rgba(1.0, 0.0, 0.0, 1.0),
                Color::rgba(0.0, 1.0, 0.0, 1.0),
            ] {
                let mut background = Scene::new(viewport);
                quad(
                    &mut background,
                    Rect::new(Point::new(0.0, 0.0), viewport),
                    left,
                );
                quad(
                    &mut background,
                    Rect::new(
                        Point::new(32.0 / dpr, 0.0),
                        Size::new(32.0 / dpr, 64.0 / dpr),
                    ),
                    Color::rgba(0.0, 0.0, 1.0, 1.0),
                );
                let mut foreground = Scene::new(viewport);
                quad(
                    &mut foreground,
                    Rect::new(
                        Point::new(30.0 / dpr, 20.0 / dpr),
                        Size::new(4.0 / dpr, 4.0 / dpr),
                    ),
                    Color::rgba(1.0, 1.0, 1.0, 1.0),
                );
                let mut encoder = device.create_command_encoder(&Default::default());
                clear(&mut encoder, &source_view, wgpu::Color::BLACK);
                clear(&mut encoder, &view, wgpu::Color::BLACK);
                embedded.render_into(
                    device,
                    host.queue(),
                    &mut encoder,
                    &source_view,
                    (64, 64),
                    &background,
                    &text,
                );
                // The host explicitly chooses source freshness and insertion
                // point. No intermediate submission or destination copy.
                blur.composite(
                    device,
                    &mut encoder,
                    BackdropCompositeTarget {
                        source: &source_view,
                        draw_target: &view,
                        resolve_target: None,
                    },
                    &panel,
                    None,
                    dpr,
                    None,
                    (0, 0, 64, 64),
                    &clip,
                    |_| {},
                );
                embedded.render_into(
                    device,
                    host.queue(),
                    &mut encoder,
                    &view,
                    (64, 64),
                    &foreground,
                    &text,
                );
                host.queue().submit([encoder.finish()]);
                let bytes = read(device, host.queue(), &target);
                let seam = pixel(&bytes, 64, 32, 32);
                let channel = if left.r > 0.5 { 0 } else { 1 };
                assert!(
                    seam[channel] > 20 && seam[channel] < 235 && seam[2] > 20 && seam[2] < 235,
                    "fresh blurred seam: {seam:?}"
                );
                assert_eq!(seam[1 - channel], 0, "previous frame must not leak");
                assert_eq!(
                    pixel(&bytes, 64, 9, 9),
                    [0, 0, 0, 255],
                    "rounded corner preserves destination"
                );
                assert_eq!(
                    pixel(&bytes, 64, 2, 32),
                    [0, 0, 0, 255],
                    "outside panel preserved"
                );
                assert_eq!(
                    pixel(&bytes, 64, 31, 21),
                    [255, 255, 255, 255],
                    "later UI stays sharp"
                );
                eprintln!("#250 composition {format:?} dpr={dpr} left={channel} seam={seam:?}");
            }
        }
    }
}

// Empty control only. Blur measurements timestamp the actual horizontal-pass
// beginning and composite-pass end, using test-only hooks in BackdropBlur.
fn marker(
    encoder: &mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    queries: &wgpu::QuerySet,
    index: u32,
) {
    drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("#250 timestamp boundary"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            },
        })],
        timestamp_writes: Some(wgpu::RenderPassTimestampWrites {
            query_set: queries,
            beginning_of_pass_write_index: Some(index),
            end_of_pass_write_index: None,
        }),
        ..Default::default()
    }));
}

#[test]
#[ignore = "explicit offscreen GPU timing experiment; run release with --ignored --nocapture"]
fn profile_full_resolution_host_glass() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = backends();
    let instance = wgpu::Instance::new(descriptor);
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        apply_limit_buckets: false,
        ..Default::default()
    }))
    .expect("#250 timing adapter");
    let info = adapter.get_info();
    assert!(
        adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY),
        "#250 timing needs GPU timestamps"
    );
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: wgpu::Features::TIMESTAMP_QUERY,
        ..crate::render::device_descriptor()
    }))
    .expect("#250 timestamp device");
    let period = queue.get_timestamp_period();
    assert!(period.is_finite() && period > 0.0);
    eprintln!("#250 timing adapter={info:?} period_ns={period} mode=offscreen timing=actual-passes source=8px-checkerboard samples=1 format=Rgba8Unorm dpr=1 cold=1 warm=30");
    let queries = device.create_query_set(&wgpu::QuerySetDescriptor {
        label: None,
        ty: wgpu::QueryType::Timestamp,
        count: 2,
    });
    let resolve = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 16,
        usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 16,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    for (width, height) in [(1920, 1080), (3840, 2160)] {
        let source = texture(
            &device,
            (width, height),
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let target = texture(
            &device,
            (width, height),
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let source_view = source.create_view(&Default::default());
        let view = target.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        // A nonuniform source avoids measuring only a compressible solid
        // clear. Upload and host scene generation are outside the interval.
        let pixels: Vec<u8> = (0..height)
            .flat_map(|y| {
                (0..width).flat_map(move |x| {
                    if (x / 8 + y / 8) % 2 == 0 {
                        [255, 32, 0, 255]
                    } else {
                        [0, 64, 255, 255]
                    }
                })
            })
            .collect();
        queue.write_texture(
            source.as_image_copy(),
            &pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            source.size(),
        );
        clear(&mut encoder, &view, wgpu::Color::BLACK);
        queue.submit([encoder.finish()]);
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let layout = build_clip_mask_bind_group_layout(&device);
        let clip = build_clip_mask_bind_group(&device, &layout, &[], 1.0, 1.0);
        // The first pass remains full-screen even for a quarter-area panel.
        // Radius changes tap spacing, not tap count or scratch resolution.
        for (case, radius, fraction) in [
            ("empty", 0.0, 1.0),
            ("small", 16.0, 1.0),
            ("large", 128.0, 1.0),
            ("quarter", 128.0, 0.5),
        ] {
            let setup = Instant::now();
            let mut blur = BackdropBlur::new(
                &device,
                wgpu::TextureFormat::Rgba8Unorm,
                width,
                height,
                1,
                &layout,
            );
            let setup_ms = setup.elapsed().as_secs_f64() * 1000.0;
            blur.timing_queries = Some(queries.clone());
            let panel = Backdrop {
                rect: Rect::new(
                    Point::new(0.0, 0.0),
                    Size::new(width as f32 * fraction, height as f32 * fraction),
                ),
                corner_radii: CornerRadii::all(12.0),
                blur_radius: radius,
                tint: Color::rgba(0.0, 0.0, 0.0, 0.2),
            };
            for frame in 0..31 {
                let mut encoder = device.create_command_encoder(&Default::default());
                if case == "empty" {
                    marker(&mut encoder, &view, &queries, 0);
                }
                let start = Instant::now();
                if case != "empty" {
                    blur.composite(
                        &device,
                        &mut encoder,
                        BackdropCompositeTarget {
                            source: &source_view,
                            draw_target: &view,
                            resolve_target: None,
                        },
                        &panel,
                        None,
                        1.0,
                        None,
                        (0, 0, width, height),
                        &clip,
                        |_| {},
                    );
                }
                let cpu_encode_ms = start.elapsed().as_secs_f64() * 1000.0;
                if case == "empty" {
                    marker(&mut encoder, &view, &queries, 1);
                }
                let wait = Instant::now();
                queue.submit([encoder.finish()]);
                device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                let submit_wait_ms = wait.elapsed().as_secs_f64() * 1000.0;
                // Resolve after query completion, as in #694. Resolve/map
                // overhead is excluded from CPU encode and submit/wait.
                let mut encoder = device.create_command_encoder(&Default::default());
                encoder.resolve_query_set(&queries, 0..2, &resolve, 0);
                encoder.copy_buffer_to_buffer(&resolve, 0, &readback, 0, 16);
                queue.submit([encoder.finish()]);
                let bytes = mapped(&device, &readback);
                let ticks: &[u64] = bytemuck::cast_slice(&bytes);
                assert!(ticks[1] > ticks[0], "invalid timestamp interval: {ticks:?}");
                let gpu_ms = (ticks[1] - ticks[0]) as f64 * f64::from(period) / 1e6;
                eprintln!("glass_sample width={width} height={height} case={case} radius={radius} area_fraction={} frame={frame} phase={} setup_ms={setup_ms:.6} cpu_encode_ms={cpu_encode_ms:.6} submit_wait_ms={submit_wait_ms:.6} gpu_pass_ms={gpu_ms:.6} scratch_bytes={} begin_tick={} end_tick={}", fraction*fraction, if frame==0 { "cold" } else { "warm" }, u64::from(width)*u64::from(height)*4, ticks[0],ticks[1]);
            }
        }
    }
}
