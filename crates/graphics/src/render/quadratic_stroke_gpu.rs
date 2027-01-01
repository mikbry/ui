//! Readbacks and an opt-in comparison against CPU expansion plus Slug.

use std::{path::Path, time::Instant};

use mikui_vector::{
    Bounds, FillRule, PathCommand, PathPaint, PlacedStroke, PlacedVectorPath, Vec2, VectorPath,
};
use mikui_vector::{DashPattern, LineCap, LineJoin, Stroke};
use mikui_wgpu::{PreparedSlug, SlugAdapter};

use super::offscreen::OffscreenRenderer;
use crate::{
    render::embedded::{EmbeddedColorSpace, EmbeddedRenderer},
    scene::{PlacedVectorPath as ScenePath, Scene},
    types::{Color, CornerRadii, Point, Rect, Size},
};
use mikui_text::BitmapTextSystem;

const W: u32 = 256;
const H: u32 = 160;
const VIEWPORT: [f32; 2] = [W as f32, H as f32];
const A: [f64; 2] = [24.5, 120.5];
const B: [f64; 2] = [40.5, 24.5];
const C: [f64; 2] = [128.5, 72.5];
const D: [f64; 2] = [216.5, 120.5];
const E: [f64; 2] = [232.5, 22.5];

fn vec([x, y]: [f64; 2]) -> Vec2 {
    Vec2::new(x as f32, -y as f32)
}

fn path(commands: Vec<PathCommand>) -> VectorPath {
    VectorPath::new(
        commands,
        FillRule::NonZero,
        Bounds::new(Vec2::ZERO, Vec2::ZERO),
    )
}

fn ribbon(cap: LineCap, dash: Option<DashPattern>) -> PlacedStroke {
    PlacedStroke {
        path: path(vec![
            PathCommand::MoveTo(vec(A)),
            PathCommand::QuadTo {
                control: vec(B),
                to: vec(C),
            },
            PathCommand::QuadTo {
                control: vec(D),
                to: vec(E),
            },
        ]),
        stroke: Stroke {
            width_px: 8.0,
            cap,
            join: LineJoin::Round,
            dash,
        },
        origin_px: [0.0, 0.0],
        scale_px_per_unit: 1.0,
        color: [1.0, 1.0, 1.0, 0.5],
    }
}

fn harness() -> OffscreenRenderer {
    let backend = if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    let host = OffscreenRenderer::with_limits(backend, W, H, wgpu::Limits::default()).unwrap();
    let info = host.adapter_info();
    if cfg!(target_os = "linux") {
        assert_eq!(info.backend, wgpu::Backend::Vulkan);
        assert_eq!(info.device_type, wgpu::DeviceType::Cpu);
    }
    assert!(host.device().features().is_empty());
    eprintln!(
        "quadratic strokes: {} / {:?} / {:?}, features={:?}",
        info.name,
        info.backend,
        info.device_type,
        host.device().features()
    );
    host
}

fn prepare(
    host: &OffscreenRenderer,
    adapter: &SlugAdapter,
    paints: &[PathPaint],
    analytic: bool,
) -> Vec<PreparedSlug> {
    if analytic {
        adapter.prepare_vector_paints(host.device(), host.queue(), VIEWPORT, 1.0, paints, 0.0)
    } else {
        adapter
            .prepare_path_paints(host.device(), host.queue(), VIEWPORT, 1.0, paints)
            .into_iter()
            .collect()
    }
}

fn record(
    host: &OffscreenRenderer,
    adapter: &SlugAdapter,
    draws: &[PreparedSlug],
    count: usize,
) -> wgpu::CommandBuffer {
    let mut encoder = host.device().create_command_encoder(&Default::default());
    for _ in 0..count {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: host.view(),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        for draw in draws {
            adapter.draw(&mut pass, draw);
        }
    }
    encoder.finish()
}

fn read(host: &OffscreenRenderer, adapter: &SlugAdapter, draws: &[PreparedSlug]) -> Vec<u8> {
    host.queue().submit([record(host, adapter, draws, 1)]);
    host.read_rgba().unwrap()
}

fn pixel(image: &[u8], x: usize, y: usize) -> [u8; 4] {
    let i = (y * W as usize + x) * 4;
    image[i..i + 4].try_into().unwrap()
}

fn alpha_at(image: &[u8], [x, y]: [f64; 2]) -> u8 {
    pixel(image, x.floor() as usize, y.floor() as usize)[3]
}

fn rgba(image: &[u8]) -> &[[u8; 4]] {
    bytemuck::cast_slice(image)
}

#[test]
fn quadratic_stroke_solid_coverage_caps_and_union() {
    let host = harness();
    let adapter = SlugAdapter::new(host.device(), host.format(), 1);
    let mut stroke = ribbon(LineCap::Round, None);
    // Duplicate the contour to exercise union under translucent paint.
    stroke.path.commands.extend(stroke.path.commands.clone());
    let draws = prepare(&host, &adapter, &[PathPaint::Stroke(stroke)], true);
    assert_eq!(draws.len(), 1);
    assert!(draws[0].is_quadratic_stroke());
    let image = read(&host, &adapter, &draws);
    assert_eq!(alpha_at(&image, C), 128, "join must blend once");
    // B(0.5) on the first quadratic is (58.5, 60.5), far from its chord.
    assert_eq!(alpha_at(&image, [58.5, 60.5]), 128);
    assert_eq!(alpha_at(&image, [76.5, 96.5]), 0);
    assert_eq!(alpha_at(&image, [24.5, 123.5]), 128, "round cap");
    assert!(
        rgba(&image).iter().any(|p| (1..128).contains(&p[3])),
        "AA ramp"
    );
    assert!(rgba(&image).iter().all(|p| p[3] <= 128));

    // A gentler arch allows both cap planes throughout the offset sweep.
    let mut butt = ribbon(LineCap::Butt, None);
    butt.path.commands = vec![
        PathCommand::MoveTo(vec([24.5, 100.5])),
        PathCommand::QuadTo {
            control: vec([80.5, 76.5]),
            to: vec([144.5, 100.5]),
        },
    ];
    let draws = prepare(&host, &adapter, &[PathPaint::Stroke(butt)], true);
    assert!(draws[0].is_quadratic_stroke());
    let image = read(&host, &adapter, &draws);
    assert_eq!(
        alpha_at(&image, [22.5, 101.5]),
        0,
        "butt must stop at tangent plane"
    );
    assert_eq!(alpha_at(&image, [26.5, 99.5]), 128);
}

fn evaluate([a, b, c]: [[f64; 2]; 3], t: f64) -> [f64; 2] {
    let s = 1.0 - t;
    std::array::from_fn(|i| s * s * a[i] + 2.0 * s * t * b[i] + t * t * c[i])
}

#[test]
fn quadratic_stroke_dash_phase_follows_arc_length_across_curves() {
    let host = harness();
    let adapter = SlugAdapter::new(host.device(), host.format(), 1);
    let mut stroke = ribbon(
        LineCap::Round,
        Some(DashPattern::new(vec![19.0, 15.0], -11.0)),
    );
    // A second contour must restart the phase.
    let extra = [[90.5, 127.5], [112.5, 145.5], [154.5, 128.5]];
    stroke.path.commands.extend([
        PathCommand::MoveTo(vec(extra[0])),
        PathCommand::QuadTo {
            control: vec(extra[1]),
            to: vec(extra[2]),
        },
    ]);
    let draws = prepare(&host, &adapter, &[PathPaint::Stroke(stroke)], true);
    assert!(draws[0].is_quadratic_stroke());
    let image = read(&host, &adapter, &draws);
    // Independent fine-step length oracle, including the authored segment
    // boundary and the reflected curvature of the second quadratic.
    let mut samples = 0;
    for contour in [&[[A, B, C], [C, D, E]][..], &[extra][..]] {
        let mut arc = 0.0;
        for &curve in contour {
            let mut last = curve[0];
            for i in 1..=4096 {
                let point = evaluate(curve, f64::from(i) / 4096.0);
                arc += (point[0] - last[0]).hypot(point[1] - last[1]);
                last = point;
                if i % 31 != 0 {
                    continue;
                }
                let phase = (arc - 11.0).rem_euclid(34.0);
                let alpha = alpha_at(&image, point);
                if (2.0..17.0).contains(&phase) {
                    assert_eq!(
                        alpha, 128,
                        "missing ink at arc {arc}, phase {phase}, point {point:?}"
                    );
                    samples += 1;
                } else if (25.0..28.0).contains(&phase) {
                    assert_eq!(
                        alpha, 0,
                        "filled gap at arc {arc}, phase {phase}, point {point:?}"
                    );
                    samples += 1;
                }
            }
        }
    }
    assert!(samples > 140);
}

#[test]
fn quadratic_stroke_tiny_dashes_fall_back_to_visible_dots() {
    let host = harness();
    let adapter = SlugAdapter::new(host.device(), host.format(), 1);
    let mut stroke = ribbon(
        LineCap::Round,
        Some(DashPattern::new(vec![1.5e-6, 10.0], 0.0)),
    );
    stroke.path.commands = vec![
        PathCommand::MoveTo(vec([24.5, 80.5])),
        PathCommand::QuadTo {
            control: vec([74.5, 79.5]),
            to: vec([124.5, 80.5]),
        },
    ];
    let paints = [PathPaint::Stroke(stroke.clone())];
    let draws = prepare(&host, &adapter, &paints, true);
    assert_eq!(draws.len(), 1);
    assert!(!draws[0].is_quadratic_stroke());
    let image = read(&host, &adapter, &draws);
    assert_eq!(
        image,
        read(&host, &adapter, &prepare(&host, &adapter, &paints, false))
    );
    assert_eq!(alpha_at(&image, [24.5, 83.5]), 128, "round dash dot");
    assert_eq!(alpha_at(&image, [34.5, 82.5]), 128, "next dot");
    assert_eq!(alpha_at(&image, [29.5, 80.5]), 0, "gap between dots");

    // Tiny alternating intervals exceed the baseline work budget. Both
    // dispatch paths must render the same complete solid fallback.
    stroke.stroke.dash = Some(DashPattern::new(vec![1.5e-6; 2], 0.0));
    let paints = [PathPaint::Stroke(stroke.clone())];
    let draws = prepare(&host, &adapter, &paints, true);
    assert_eq!(draws.len(), 1);
    assert!(!draws[0].is_quadratic_stroke());
    let image = read(&host, &adapter, &draws);
    assert_eq!(
        image,
        read(&host, &adapter, &prepare(&host, &adapter, &paints, false))
    );
    stroke.stroke.dash = None;
    assert_eq!(
        image,
        read(
            &host,
            &adapter,
            &prepare(&host, &adapter, &[PathPaint::Stroke(stroke)], false,)
        )
    );
    assert_eq!(alpha_at(&image, [29.5, 80.5]), 128);
}

#[test]
fn quadratic_stroke_fallback_and_mixed_order() {
    let host = harness();
    let adapter = SlugAdapter::new(host.device(), host.format(), 1);
    let mut stroke = ribbon(LineCap::Round, None);
    let mut square_cap = stroke.clone();
    square_cap.stroke.cap = LineCap::Square;
    let mut shear = stroke.clone();
    shear.path.transform.c = 0.15;
    let mut cubic = stroke.clone();
    cubic.path.commands[1] = PathCommand::CubicTo {
        control1: vec(A),
        control2: vec(B),
        to: vec(C),
    };
    let mut closed_dash = stroke.clone();
    closed_dash.path.commands.push(PathCommand::Close);
    closed_dash.stroke.dash = Some(DashPattern::new(vec![15.0, 6.0], 0.0));
    let fallback = [square_cap, shear, cubic, closed_dash].map(PathPaint::Stroke);
    let with_dispatch = prepare(&host, &adapter, &fallback, true);
    assert_eq!(with_dispatch.len(), 1);
    assert!(!with_dispatch[0].is_quadratic_stroke());
    assert_eq!(
        read(&host, &adapter, &with_dispatch),
        read(&host, &adapter, &prepare(&host, &adapter, &fallback, false)),
    );

    let mut fill = PlacedVectorPath {
        path: path(vec![
            PathCommand::MoveTo(vec([100.0, 52.0])),
            PathCommand::LineTo(vec([142.0, 52.0])),
            PathCommand::LineTo(vec([142.0, 92.0])),
            PathCommand::LineTo(vec([100.0, 92.0])),
            PathCommand::Close,
        ]),
        origin_px: [0.0, 0.0],
        scale_px_per_unit: 1.0,
        color: [1.0, 0.0, 0.0, 1.0],
    };
    let before = PathPaint::Fill(fill.clone());
    fill.path.transform.tx = 20.0;
    fill.color = [0.0, 0.0, 1.0, 1.0];
    stroke.color = [0.0, 1.0, 0.0, 1.0];
    let paints = [before, PathPaint::Stroke(stroke), PathPaint::Fill(fill)];
    let draws = prepare(&host, &adapter, &paints, true);
    assert_eq!(
        draws
            .iter()
            .map(PreparedSlug::is_quadratic_stroke)
            .collect::<Vec<_>>(),
        [false, true, false]
    );
    let image = read(&host, &adapter, &draws);
    assert_eq!(pixel(&image, 110, 63), [0, 255, 0, 255]);
    assert_eq!(pixel(&image, 128, 72), [0, 0, 255, 255]);
    assert_eq!(pixel(&image, 110, 80), [255, 0, 0, 255]);
}

#[test]
fn quadratic_stroke_embedded_scissor_and_rounded_mask() {
    let host = harness();
    let mut renderer = EmbeddedRenderer::new(
        host.device(),
        host.format(),
        EmbeddedColorSpace::EncodedUnorm,
    );
    let stroke = ribbon(LineCap::Round, None);
    let path = ScenePath {
        path: stroke.path.into(),
        stroke: Some(stroke.stroke),
        stroke_color: Color::rgb(0.5, 0.0, 0.0),
        fill_color: None,
        origin_px: stroke.origin_px,
        scale_px_per_unit: stroke.scale_px_per_unit,
    };
    let clip = Rect::new(Point::new(56.0, 58.0), Size::new(86.0, 44.0));
    for rounded in [false, true] {
        let mut scene = Scene::new(Size::new(VIEWPORT[0], VIEWPORT[1]));
        if rounded {
            scene.push_clip_rounded(clip, CornerRadii::all(16.0));
        } else {
            scene.push_clip(clip);
        }
        scene.vector_path(path.clone());
        scene.pop_clip();
        host.clear(wgpu::Color::TRANSPARENT);
        let mut encoder = host.device().create_command_encoder(&Default::default());
        renderer.render_into(
            host.device(),
            host.queue(),
            &mut encoder,
            host.view(),
            host.size(),
            &scene,
            &BitmapTextSystem::new(),
        );
        host.queue().submit([encoder.finish()]);
        let image = host.read_rgba().unwrap();
        assert_eq!(pixel(&image, 54, 60), [0; 4], "scissor");
        let [r, g, b, a] = pixel(&image, 128, 72);
        assert!((127..=128).contains(&r), "encoded red: {r}");
        assert_eq!([g, b, a], [0, 0, 255]);
        if rounded {
            assert_eq!(pixel(&image, 58, 60), [0; 4], "rounded mask cuts the curve");
            assert!(renderer.last_frame_slug_geometry_resident_bytes() > 0);
        } else {
            assert_eq!(pixel(&image, 58, 60)[3], 255);
            assert_eq!(renderer.last_frame_slug_geometry_resident_bytes(), 0);
            assert!(renderer.last_frame_slug_geometry_uploaded_bytes() > 0);
        }
    }
}

fn save_comparison(path: &Path, rows: &[[Vec<u8>; 2]; 2]) {
    let mut encoder = png::Encoder::new(std::fs::File::create(path).unwrap(), 2 * W, 2 * H);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    let mut image = Vec::new();
    let row_bytes = (4 * W) as usize;
    for [baseline, analytic] in rows {
        for row in 0..H as usize {
            let range = row * row_bytes..(row + 1) * row_bytes;
            image.extend_from_slice(&baseline[range.clone()]);
            image.extend_from_slice(&analytic[range]);
        }
    }
    // The target RGB was already blended over black. Store that appearance
    // in the comparison PNG without applying the readback alpha a second time.
    for alpha in image.iter_mut().skip(3).step_by(4) {
        *alpha = 255;
    }
    writer.write_image_data(&image).unwrap();
}

#[test]
#[ignore = "opt-in GPU timing and side-by-side readback"]
fn quadratic_stroke_compare() {
    let host = harness();
    let adapter = SlugAdapter::new(host.device(), host.format(), 1);
    let rows = [None, Some(DashPattern::new(vec![19.0, 15.0], -11.0))].map(|dash| {
        let label = if dash.is_some() { "dash" } else { "solid" };
        let paints = [PathPaint::Stroke(ribbon(LineCap::Round, dash))];
        let images = [false, true].map(|analytic| {
            let draw = prepare(&host, &adapter, &paints, analytic);
            assert_eq!(draw[0].is_quadratic_stroke(), analytic);
            let image = read(&host, &adapter, &draw);
            let mut prep_us = Vec::new();
            let mut draw_us = Vec::new();
            for _ in 0..9 {
                let start = Instant::now();
                for _ in 0..64 {
                    std::hint::black_box(prepare(&host, &adapter, &paints, analytic));
                }
                prep_us.push(start.elapsed().as_secs_f64() * 1e6 / 64.0);

                let batch = record(&host, &adapter, &draw, 128);
                let start = Instant::now();
                host.queue().submit([batch]);
                host.device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
                draw_us.push(start.elapsed().as_secs_f64() * 1e6 / 128.0);
            }
            prep_us.sort_by(f64::total_cmp);
            draw_us.sort_by(f64::total_cmp);
            let bytes: u64 = draw.iter().map(PreparedSlug::memory_bytes).sum();
            let resident = draw[0].resident_geometry_arena().map_or(0, |(_, bytes)| bytes);
            eprintln!("{label} analytic={analytic}: prepare median {:.2} us, submit+wait median {:.2} us/pass, {bytes} transient bytes, {resident} resident arena bytes", prep_us[4], draw_us[4]);
            image
        });
        let mut delta = 0u64;
        let mut ink_pixels = 0;
        let mut max_delta = 0;
        let mut large_delta = 0;
        for (a, b) in rgba(&images[0]).iter().zip(rgba(&images[1])) {
            if a[3] != 0 || b[3] != 0 {
                let diff = a[3].abs_diff(b[3]);
                ink_pixels += 1;
                delta += u64::from(diff);
                max_delta = max_delta.max(diff);
                large_delta += usize::from(diff > 16);
            }
        }
        eprintln!("{label} coverage: {ink_pixels} union pixels, mean alpha delta {:.2}/255, max {max_delta}/255, {large_delta} pixels above 16/255", delta as f64 / f64::from(ink_pixels));
        assert!(ink_pixels > 500);
        images
    });
    if let Some(path) = std::env::var_os("MIKUI_STROKE_COMPARISON_PNG") {
        save_comparison(Path::new(&path), &rows);
    }
}
