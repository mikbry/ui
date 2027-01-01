//! GPU coverage of the public half-resolution snapshot policy.

use super::*;
use crate::{EmbeddedBackdropPolicy, OffscreenRenderer, Primitive};
use mikui_text::BitmapTextSystem;

const SIZE: (u32, u32) = (1920, 1080);
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const HALF: EmbeddedBackdropPolicy = EmbeddedBackdropPolicy::HalfResolutionLargeRadius;
const FULL: EmbeddedBackdropPolicy = EmbeddedBackdropPolicy::FullFrame;
const FULL_BYTES: u64 = SIZE.0 as u64 * SIZE.1 as u64 * 4;

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::new(Point::new(x, y), Size::new(width, height))
}

fn upload(host: &OffscreenRenderer, snapshot: &wgpu::Texture, color: impl Fn(u32, u32) -> [u8; 4]) {
    let mut bytes = Vec::with_capacity((snapshot.width() * snapshot.height() * 4) as usize);
    for y in 0..snapshot.height() {
        for x in 0..snapshot.width() {
            bytes.extend(color(x, y));
        }
    }
    host.queue().write_texture(
        snapshot.as_image_copy(),
        &bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(snapshot.width() * 4),
            rows_per_image: Some(snapshot.height()),
        },
        snapshot.size(),
    );
}

fn render(
    host: &OffscreenRenderer,
    renderer: &mut EmbeddedRenderer,
    snapshot: &wgpu::Texture,
    target: &wgpu::Texture,
    scene: &Scene,
    policy: EmbeddedBackdropPolicy,
) -> Vec<u8> {
    let mut encoder = host.device().create_command_encoder(&Default::default());
    clear(
        &mut encoder,
        &target.create_view(&Default::default()),
        wgpu::Color::BLUE,
    );
    let target = EmbeddedBackdropTarget {
        source: snapshot,
        destination: target,
    };
    let text = BitmapTextSystem::new();
    if policy == FULL {
        renderer.render_into_with_backdrop(
            host.device(),
            host.queue(),
            &mut encoder,
            target,
            scene,
            &text,
        )
    } else {
        renderer.render_into_with_backdrop_policy(
            host.device(),
            host.queue(),
            &mut encoder,
            target,
            scene,
            &text,
            policy,
        )
    }
    .unwrap();
    host.queue().submit([encoder.finish()]);
    read(host.device(), host.queue(), target.destination)
}

fn targets(
    device: &wgpu::Device,
    size: (u32, u32),
    format: wgpu::TextureFormat,
) -> (wgpu::Texture, wgpu::Texture) {
    (
        texture(
            device,
            size,
            format,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        ),
        texture(
            device,
            size,
            format,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        ),
    )
}

#[test]
fn embedded_half_resolution_matches_smooth_premultiplied_content_and_coverage() {
    let host = OffscreenRenderer::with_backends(backends(), 1, 1).unwrap();
    eprintln!("#250 half-resolution adapter={:?}", host.adapter_info());
    let device = host.device();
    let (snapshot, target) = targets(device, SIZE, FORMAT);
    let mut half = EmbeddedRenderer::new(device, FORMAT, EmbeddedColorSpace::Linear);
    let mut full = EmbeddedRenderer::new(device, FORMAT, EmbeddedColorSpace::Linear);
    upload(&host, &snapshot, |x, y| {
        let a = (40 + 140 * y / SIZE.1) as u8;
        [(u32::from(a) * x / SIZE.0) as u8, a / 2, a / 4, a]
    });

    let mut scene = Scene::new(Size::new(960.0, 540.0));
    // Screen-edge pane with fractional bounds under a rounded clip, at DPR 2.
    let panel = Backdrop {
        rect: rect(-7.25, 16.25, 448.5, 330.0),
        corner_radii: CornerRadii::all(40.0),
        blur_radius: 64.0,
        tint: Color::rgba(0.7, 0.3, 0.4, 0.2),
    };
    scene.push_clip_rounded(rect(0.0, 30.0, 500.0, 280.0), CornerRadii::all(24.0));
    scene.push(Primitive::Backdrop(panel));
    scene.pop_clip();
    scene.push(Primitive::Backdrop(Backdrop {
        rect: rect(290.0, 130.0, 480.0, 325.0),
        tint: Color::rgba(0.2, 0.4, 0.3, 0.35),
        ..panel
    }));
    quad(
        &mut scene,
        rect(400.0, 240.0, 1.0, 1.0),
        Color::rgba(1.0, 1.0, 1.0, 1.0),
    );

    let reference = render(&host, &mut full, &snapshot, &target, &scene, FULL);
    let actual = render(&host, &mut half, &snapshot, &target, &scene, HALF);
    assert_eq!(half.backdrop_scratch_bytes(), FULL_BYTES / 2);
    assert_eq!(full.backdrop_scratch_bytes(), FULL_BYTES);
    let mut covered = 0;
    for offset in (0..actual.len()).step_by(4) {
        let a = &actual[offset..offset + 4];
        let b = &reference[offset..offset + 4];
        if b[3] == 255 {
            assert_eq!(a, b, "uncovered and opaque foreground pixels stay exact");
        } else {
            assert!(a[3] < 255, "covered pixel cannot be the host clear");
            assert!(a[..3].iter().all(|c| *c <= a[3]));
            assert!(
                a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 3),
                "{a:?} vs {b:?}"
            );
            covered += 1;
        }
    }
    assert!(covered > 400_000);
    assert_eq!(pixel(&actual, SIZE.0, 0, 61), [0, 0, 255, 255]);
    assert_eq!(pixel(&actual, SIZE.0, 800, 480), [255; 4]);

    // The full-resolution default after the opt-in still produces its exact
    // output and accounts for both cached scratch sizes.
    assert_eq!(
        render(&host, &mut half, &snapshot, &target, &scene, FULL),
        reference
    );
    assert_eq!(half.backdrop_scratch_bytes(), FULL_BYTES + FULL_BYTES / 2);
    let (small_source, small_target) = targets(device, (127, 73), FORMAT);
    let mut small_scene = Scene::new(Size::new(127.0, 73.0));
    small_scene.push(Primitive::Backdrop(panel));
    assert_eq!(
        render(
            &host,
            &mut half,
            &small_source,
            &small_target,
            &small_scene,
            HALF
        ),
        render(
            &host,
            &mut full,
            &small_source,
            &small_target,
            &small_scene,
            FULL
        ),
    );
    assert_eq!(half.backdrop_scratch_bytes(), 127 * 73 * 4);
    assert_eq!(
        render(&host, &mut half, &snapshot, &target, &scene, HALF),
        actual
    );
    assert_eq!(half.backdrop_scratch_bytes(), FULL_BYTES / 2);
    half.release_backdrop_resources();
    assert_eq!(half.backdrop_scratch_bytes(), 0);
}

#[test]
fn embedded_half_resolution_averages_matching_rgba_and_bgra_in_linear_light() {
    let host = OffscreenRenderer::with_backends(backends(), 1, 1).unwrap();
    let device = host.device();
    let mut scene = Scene::new(Size::new(SIZE.0 as f32, SIZE.1 as f32));
    scene.push(Primitive::Backdrop(Backdrop {
        rect: rect(240.0, 100.0, 960.0, 720.0),
        corner_radii: CornerRadii::all(0.0),
        blur_radius: 128.0,
        tint: Color::TRANSPARENT,
    }));
    quad(
        &mut scene,
        rect(800.0, 400.0, 1.0, 1.0),
        Color::rgba(0.0, 1.0, 0.0, 1.0),
    );

    use wgpu::TextureFormat::{Bgra8Unorm, Bgra8UnormSrgb, Rgba8UnormSrgb};
    for (format, red, blue) in [
        (Rgba8UnormSrgb, 0, 2),
        (Bgra8Unorm, 2, 0),
        (Bgra8UnormSrgb, 2, 0),
    ] {
        let (snapshot, target) = targets(device, SIZE, format);
        upload(&host, &snapshot, |x, _| {
            let mut texel = [0, 0, 0, 255];
            texel[red] = if x % 2 == 0 { 255 } else { 0 };
            texel
        });
        let mut renderer = EmbeddedRenderer::new(device, format, EmbeddedColorSpace::Linear);
        let reduced = render(&host, &mut renderer, &snapshot, &target, &scene, HALF);
        assert_eq!(renderer.backdrop_scratch_bytes(), FULL_BYTES / 2);

        // Equal shares of linear 0 and 1 store as 128 in UNORM and 188 in sRGB.
        // Test both stripe phases and the destination's raw channel order.
        let expected = if format.is_srgb() { 188 } else { 128 };
        for x in [900, 901] {
            let pane = pixel(&reduced, SIZE.0, x, 400);
            assert!(pane[red].abs_diff(expected) <= 1, "{format:?}: {pane:?}");
            assert_eq!([pane[blue], pane[1], pane[3]], [0, 0, 255]);
        }
        let outside = pixel(&reduced, SIZE.0, 100, 400);
        assert_eq!(
            [outside[red], outside[1], outside[blue], outside[3]],
            [0, 0, 255, 255]
        );
        assert_eq!(pixel(&reduced, SIZE.0, 800, 400), [0, 255, 0, 255]);

        let full = render(&host, &mut renderer, &snapshot, &target, &scene, FULL);
        assert_eq!(pixel(&full, SIZE.0, 900, 400)[red], 255);
        assert_eq!(pixel(&full, SIZE.0, 901, 400)[red], 0);
    }

    let (snapshot, _) = targets(device, SIZE, FORMAT);
    upload(&host, &snapshot, |x, _| {
        [if x % 2 == 0 { 255 } else { 0 }, 0, 0, 255]
    });
    let format = Bgra8UnormSrgb;
    let (_, target) = targets(device, SIZE, format);
    let mut renderer = EmbeddedRenderer::new(device, format, EmbeddedColorSpace::Linear);
    let fallback = render(&host, &mut renderer, &snapshot, &target, &scene, HALF);
    assert_eq!(renderer.backdrop_scratch_bytes(), FULL_BYTES);
    let full = render(&host, &mut renderer, &snapshot, &target, &scene, FULL);
    assert!(
        fallback == full,
        "mixed formats must retain the full-frame output"
    );
}

#[test]
fn embedded_half_resolution_preserves_premultiplied_alpha_in_bgra_srgb() {
    let host = OffscreenRenderer::with_backends(backends(), 1, 1).unwrap();
    let device = host.device();
    let format = wgpu::TextureFormat::Bgra8UnormSrgb;
    let (snapshot, target) = targets(device, SIZE, format);
    // 188 sRGB encodes about 0.5 linear red. The alternating texels
    // have equal half coverage, so reducing them yields 0.25 red and
    // retains 0.5 alpha. sRGB applies to RGB only.
    upload(&host, &snapshot, |x, _| {
        [0, 0, if x % 2 == 0 { 188 } else { 0 }, 128]
    });

    let mut scene = Scene::new(Size::new(SIZE.0 as f32, SIZE.1 as f32));
    scene.push(Primitive::Backdrop(Backdrop {
        rect: rect(240.0, 100.0, 960.0, 720.0),
        corner_radii: CornerRadii::all(0.0),
        blur_radius: 128.0,
        tint: Color::TRANSPARENT,
    }));
    let mut renderer = EmbeddedRenderer::new(device, format, EmbeddedColorSpace::Linear);
    let reduced = render(&host, &mut renderer, &snapshot, &target, &scene, HALF);
    assert_eq!(renderer.backdrop_scratch_bytes(), FULL_BYTES / 2);
    for x in [900, 901] {
        let pane = pixel(&reduced, SIZE.0, x, 400);
        assert!(pane[2].abs_diff(137) <= 1, "premultiplied red: {pane:?}");
        assert_eq!([pane[0], pane[1], pane[3]], [0, 0, 128]);
    }
    assert_eq!(pixel(&reduced, SIZE.0, 100, 400), [255, 0, 0, 255]);
}

#[test]
fn embedded_half_resolution_shares_only_the_first_eligible_radius_per_call() {
    let host = OffscreenRenderer::with_backends(backends(), 1, 1).unwrap();
    let device = host.device();
    let (snapshot, target) = targets(device, SIZE, FORMAT);
    let mut half = EmbeddedRenderer::new(device, FORMAT, EmbeddedColorSpace::Linear);
    let mut full = EmbeddedRenderer::new(device, FORMAT, EmbeddedColorSpace::Linear);
    // A one-pixel alternating premultiplied source has an analytic 2x2
    // box average of (96,0,0,96). At radius 128, the full filter's 16px
    // spacing instead preserves stripe phase far from the texture edges.
    upload(&host, &snapshot, |x, _| {
        if x % 2 == 0 {
            [192, 0, 0, 192]
        } else {
            [0; 4]
        }
    });
    let panel = Backdrop {
        rect: rect(150.0, 100.0, 420.0, 540.0),
        corner_radii: CornerRadii::all(0.0),
        blur_radius: 128.0,
        tint: Color::TRANSPARENT,
    };
    let mut scene = Scene::new(Size::new(1920.0, 1080.0));
    scene.push(Primitive::Backdrop(Backdrop {
        blur_radius: 63.0,
        ..panel
    }));
    scene.push(Primitive::Backdrop(Backdrop {
        rect: rect(420.0, 100.0, 390.0, 540.0),
        ..panel
    }));
    scene.push(Primitive::Backdrop(Backdrop {
        rect: rect(710.0, 100.0, 410.0, 540.0),
        blur_radius: 64.0,
        ..panel
    }));
    // This transformed scope falls back even though it uses the shared radius.
    scene.push_transform(crate::types::NodeTransform {
        pivot: Point::new(1200.0, 350.0),
        rotation: 0.1,
        scale: 1.0,
        opacity: 1.0,
    });
    scene.push(Primitive::Backdrop(Backdrop {
        rect: rect(1040.0, 100.0, 410.0, 540.0),
        ..panel
    }));
    scene.pop_transform();
    scene.push(Primitive::Backdrop(Backdrop {
        rect: rect(1410.0, 100.0, 380.0, 540.0),
        ..panel
    }));

    let reference = render(&host, &mut full, &snapshot, &target, &scene, FULL);
    let actual = render(&host, &mut half, &snapshot, &target, &scene, HALF);
    for x in [300, 301, 900, 901, 1200, 1201] {
        assert_eq!(
            pixel(&actual, SIZE.0, x, 350),
            pixel(&reference, SIZE.0, x, 350)
        );
    }
    for x in [600, 601, 1600, 1601] {
        assert!(pixel(&actual, SIZE.0, x, 350)
            .iter()
            .zip([96, 0, 0, 96])
            .all(|(a, b)| a.abs_diff(b) <= 1));
    }
    assert_ne!(
        pixel(&reference, SIZE.0, 600, 350),
        pixel(&reference, SIZE.0, 601, 350)
    );
    assert_eq!(half.backdrop_scratch_bytes(), FULL_BYTES + FULL_BYTES / 2);

    upload(&host, &snapshot, |_, _| [0, 32, 0, 64]);
    let next = render(&host, &mut half, &snapshot, &target, &scene, HALF);
    assert_eq!(pixel(&next, SIZE.0, 1600, 350), [0, 32, 0, 64]);
}

#[test]
fn embedded_half_resolution_ignores_panes_outside_the_scissor_for_radius_selection() {
    let host = OffscreenRenderer::with_backends(backends(), 1, 1).unwrap();
    let device = host.device();
    let (snapshot, target) = targets(device, SIZE, FORMAT);
    let mut renderer = EmbeddedRenderer::new(device, FORMAT, EmbeddedColorSpace::Linear);
    // Both full-frame radii sample the same stripe phase. The reduced lane
    // averages each pair and makes incorrect selection visible in readback.
    upload(&host, &snapshot, |x, _| {
        if x % 2 == 0 {
            [192, 0, 0, 192]
        } else {
            [0; 4]
        }
    });
    let visible = Backdrop {
        rect: rect(700.0, 100.0, 460.0, 450.0),
        corner_radii: CornerRadii::all(0.0),
        blur_radius: 64.0,
        tint: Color::TRANSPARENT,
    };
    let mut scissored = Scene::new(Size::new(1920.0, 1080.0));
    scissored.push_clip(rect(0.0, 0.0, 320.0, 1080.0));
    scissored.push(Primitive::Backdrop(Backdrop {
        rect: rect(400.0, 100.0, 240.0, 450.0),
        blur_radius: 128.0,
        ..visible
    }));
    scissored.pop_clip();
    scissored.push(Primitive::Backdrop(visible));

    let mut control = Scene::new(Size::new(1920.0, 1080.0));
    control.push(Primitive::Backdrop(visible));
    let expected = render(&host, &mut renderer, &snapshot, &target, &control, HALF);
    let full = render(&host, &mut renderer, &snapshot, &target, &control, FULL);
    assert_ne!(
        pixel(&expected, SIZE.0, 900, 350),
        pixel(&full, SIZE.0, 900, 350)
    );
    let actual = render(&host, &mut renderer, &snapshot, &target, &scissored, HALF);
    assert!(
        actual == expected,
        "clipped pane claimed the radius of the visible pane"
    );
}

#[test]
#[ignore = "explicit GPU timing and actual-pass count for the production policy"]
fn profile_embedded_half_resolution() {
    for format in [FORMAT, wgpu::TextureFormat::Bgra8UnormSrgb] {
        profile_embedded_half_resolution_format(format);
    }
}

fn profile_embedded_half_resolution_format(format: wgpu::TextureFormat) {
    use crate::render::embedded::StudyPassTiming;
    use std::sync::{atomic::Ordering, Arc};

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
        ..crate::render::device_descriptor(crate::render::device_limits(&adapter))
    }))
    .unwrap();
    let query_count = 12;
    let timing = Arc::new(StudyPassTiming {
        queries: device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("#250 production half-resolution timestamps"),
            ty: wgpu::QueryType::Timestamp,
            count: query_count,
        }),
        count: 0.into(),
    });
    let buffer = |usage| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(query_count) * 8,
            usage,
            mapped_at_creation: false,
        })
    };
    let resolve = buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC);
    let readback = buffer(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
    let size = (3840, 2160);
    let target = texture(
        &device,
        size,
        format,
        wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    let source = texture(
        &device,
        size,
        format,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
    );
    let mut init = device.create_command_encoder(&Default::default());
    clear(
        &mut init,
        &source.create_view(&Default::default()),
        wgpu::Color::BLUE,
    );
    clear(
        &mut init,
        &target.create_view(&Default::default()),
        wgpu::Color::BLACK,
    );
    queue.submit([init.finish()]);
    let panel = Backdrop {
        rect: rect(0.0, 0.0, 3840.0, 2160.0),
        corner_radii: CornerRadii::all(20.0),
        blur_radius: 128.0,
        tint: Color::rgba(0.12, 0.2, 0.3, 0.2),
    };
    let text = BitmapTextSystem::new();
    eprintln!(
        "#250 production timing {format:?} adapter={:?}",
        adapter.get_info()
    );
    for panels in [1, 3] {
        let mut scene = Scene::new(Size::new(3840.0, 2160.0));
        for n in 0..panels {
            scene.push(Primitive::Backdrop(if panels == 1 {
                panel
            } else {
                Backdrop {
                    rect: rect(400.0 + n as f32 * 650.0, 500.0, 1920.0, 1080.0),
                    ..panel
                }
            }));
        }
        let mut renderers = std::array::from_fn::<_, 2, _>(|_| {
            let mut renderer = EmbeddedRenderer::new(&device, format, EmbeddedColorSpace::Linear);
            renderer.study_host_timing = Some(timing.clone());
            renderer
        });
        let mut samples: [Vec<f64>; 2] = Default::default();
        for frame in 0..31 {
            for order in 0..2 {
                let route = (frame + order) % 2;
                let mut encoder = device.create_command_encoder(&Default::default());
                timing.count.store(0, Ordering::Relaxed);
                renderers[route]
                    .render_into_with_backdrop_policy(
                        &device,
                        &queue,
                        &mut encoder,
                        EmbeddedBackdropTarget {
                            source: &source,
                            destination: &target,
                        },
                        &scene,
                        &text,
                        [FULL, HALF][route],
                    )
                    .unwrap();
                let used = timing.count.load(Ordering::Relaxed);
                assert_eq!(used / 2, [2 * panels, 3 + panels][route]);
                queue.submit([encoder.finish()]);
                device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                let mut encoder = device.create_command_encoder(&Default::default());
                encoder.resolve_query_set(&timing.queries, 0..used, &resolve, 0);
                encoder.copy_buffer_to_buffer(&resolve, 0, &readback, 0, u64::from(used) * 8);
                queue.submit([encoder.finish()]);
                let bytes = mapped(&device, &readback);
                let (mut min, mut max) = (u64::MAX, 0);
                for offset in (0..used as usize * 8).step_by(16) {
                    let start = u64::from_ne_bytes(bytes[offset..offset + 8].try_into().unwrap());
                    let end =
                        u64::from_ne_bytes(bytes[offset + 8..offset + 16].try_into().unwrap());
                    assert!(start <= end, "inverted timestamp: {start}..{end}");
                    min = min.min(start);
                    max = max.max(end);
                }
                assert!(max > min);
                if frame > 0 {
                    samples[route]
                        .push((max - min) as f64 * f64::from(queue.get_timestamp_period()) / 1e6);
                }
            }
        }
        for (samples, policy) in samples.iter_mut().zip([FULL, HALF]) {
            samples.sort_by(f64::total_cmp);
            eprintln!(
                "{panels} panes {policy:?}: median {:.3} ms, p95 {:.3} ms",
                (samples[14] + samples[15]) / 2.0,
                samples[28]
            );
        }
    }
}
