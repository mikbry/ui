//! Exercise Slug draw data across delayed submissions on Metal and Lavapipe.
#![cfg(all(feature = "gpu-tests", feature = "slug"))]

use std::sync::Arc;

use mikui_graphics::{
    Color, CornerRadii, EmbeddedColorSpace, EmbeddedRenderer, OffscreenRenderer, PlacedSlugGlyph,
    PlacedVectorPath, Point, Primitive, Quad, Rect, Scene, Size,
};
use mikui_text::BitmapTextSystem;
use mikui_vector::{
    encode_vector_path, Bounds, FillRule, PathCommand, SlugConfig, Vec2, VectorPath,
};

fn host(limits: wgpu::Limits) -> OffscreenRenderer {
    let backend = if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    OffscreenRenderer::with_limits(backend, 64, 64, limits).unwrap()
}

fn square() -> (VectorPath, PlacedSlugGlyph) {
    let path = VectorPath::new(
        vec![
            PathCommand::MoveTo(Vec2::ZERO),
            PathCommand::LineTo(Vec2::new(24.0, 0.0)),
            PathCommand::LineTo(Vec2::new(24.0, 24.0)),
            PathCommand::LineTo(Vec2::new(0.0, 24.0)),
            PathCommand::Close,
        ],
        FillRule::NonZero,
        Bounds::new(Vec2::ZERO, Vec2::new(24.0, 24.0)),
    );
    let red = PlacedSlugGlyph {
        blob: Arc::new(encode_vector_path(&path, &SlugConfig::new(2, 2, 1)).unwrap()),
        origin_px: [4.0, 28.0],
        scale_px_per_unit: 1.0,
        color: [1.0, 0.0, 0.0, 0.5],
        cap_height_px: f32::INFINITY,
        snap_pen_x: false,
        snap_baseline: false,
        rotation: 0.0,
    };
    (path, red)
}

#[test]
fn shared_storage_splits_at_the_staging_limit_without_splitting_a_run() {
    let host = host(wgpu::Limits::default());
    let mut renderer =
        EmbeddedRenderer::new(host.device(), host.format(), EmbeddedColorSpace::Linear);
    let (_, red) = square();
    let capacity = 64 * 1024 / 112;
    for (counts, buffers) in [
        ([capacity - 1, 1], 1),
        ([capacity, 1], 2),
        ([capacity + 1, 0], 1),
    ] {
        let mut scene = Scene::new(Size::new(64.0, 64.0));
        for count in counts {
            scene.push_clip(Rect::new(Point::new(0.0, 0.0), scene.viewport));
            for _ in 0..count {
                scene.slug_glyph(red.clone());
            }
            scene.pop_clip();
        }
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
        assert_eq!(
            renderer.last_frame_slug_bytes(),
            buffers * 16 + counts.iter().sum::<usize>() * 112
        );
        host.queue().submit([encoder.finish()]);
    }
}

fn interleaved_scene(path: VectorPath, red: &PlacedSlugGlyph, blue: &PlacedSlugGlyph) -> Scene {
    // Three runs across a triangle draw and a rounded mask. The middle
    // run also has a coverage-only record that must never draw on its own.
    let mut mixed = Scene::new(Size::new(64.0, 64.0));
    mixed.slug_glyph(red.clone());
    mixed.quad(Quad {
        rect: Rect::new(Point::new(12.0, 4.0), Size::new(16.0, 24.0)),
        fill: Color::rgb(0.0, 1.0, 0.0),
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    });
    let path = Arc::new(path);
    mixed.primitives.push(Primitive::VectorPathWithBorder {
        fill: PlacedVectorPath {
            path: path.clone(),
            origin_px: [32.0, 28.0],
            scale_px_per_unit: 1.0,
            fill_color: Some(Color::rgb(1.0, 0.0, 0.0)),
            stroke: None,
            stroke_color: Color::rgb(0.0, 0.0, 0.0),
        },
        border: path,
        border_color: Color::rgba(0.0, 0.0, 1.0, 0.5),
    });
    mixed.push_clip_rounded(
        Rect::new(Point::new(8.0, 8.0), Size::new(16.0, 16.0)),
        CornerRadii::all(4.0),
    );
    mixed.slug_glyph(blue.clone());
    mixed.pop_clip();

    mixed
}

#[test]
fn slug_draws_keep_their_viewport_and_order_until_submission() {
    let shared = render_draws(wgpu::Limits::default(), 1);
    // The first glyph and bordered fill fit exactly, forcing a separate
    // viewport uniform and a second buffer for the final glyph.
    let separate = render_draws(
        wgpu::Limits {
            max_storage_buffer_binding_size: 3 * 112,
            ..Default::default()
        },
        2,
    );
    assert_eq!(shared, separate);
}

fn render_draws(limits: wgpu::Limits, buffers: usize) -> [Vec<u8>; 3] {
    let host = host(limits);
    let device = host.device();
    let queue = host.queue();
    let mut renderer = EmbeddedRenderer::new(device, host.format(), EmbeddedColorSpace::Linear);
    let (path, red) = square();
    let blue = PlacedSlugGlyph {
        color: [0.0, 0.0, 1.0, 0.5],
        ..red.clone()
    };
    let mut original = Scene::new(Size::new(64.0, 64.0));
    original.slug_glyph(red.clone());
    original.slug_glyph(blue.clone());

    let mixed = interleaved_scene(path, &red, &blue);
    let mut changed = Scene::new(Size::new(32.0, 32.0));
    changed.push_clip_rounded(
        Rect::new(Point::new(8.0, 8.0), Size::new(16.0, 16.0)),
        CornerRadii::all(4.0),
    );
    changed.slug_glyph(blue);
    changed.slug_glyph(red);
    changed.pop_clip();

    let mut record = |scene: &Scene, cold: bool, bytes: usize| {
        let mut encoder = device.create_command_encoder(&Default::default());
        renderer.render_into(
            device,
            queue,
            &mut encoder,
            host.view(),
            host.size(),
            scene,
            &BitmapTextSystem::new(),
        );
        assert_eq!(renderer.last_frame_slug_bytes(), bytes);
        assert_eq!(renderer.last_frame_slug_geometry_uploaded_bytes() > 0, cold);
        encoder.finish()
    };
    let first = record(&original, true, 16 + 2 * 112);
    let repeat = record(&original, false, 16 + 2 * 112);
    let clipped = record(&changed, false, 16 + 2 * 112);
    let mixed_bytes = buffers * 16 + 4 * 112;
    let interleaved = record(&mixed, true, mixed_bytes);
    let interleaved_repeat = record(&mixed, false, mixed_bytes);
    let restored = record(&original, false, 16 + 2 * 112);
    let read = |commands| {
        host.clear(wgpu::Color::TRANSPARENT);
        queue.submit([commands]);
        host.read_rgba().unwrap()
    };
    // Submit out of recording order. Later preparations must never overwrite
    // an earlier viewport, color, or clip, even before the first submission.
    let warm = read(repeat);
    let other = read(clipped);
    assert_eq!(read(first), warm);
    assert_eq!(read(restored), warm);
    let pixel = |rgba: &[u8], x: usize, y: usize| -> [u8; 4] {
        let offset = (64 * y + x) * 4;
        rgba[offset..offset + 4].try_into().unwrap()
    };
    // The text curve takes each glyph's alpha; the later glyph lies on top.
    let shown = |rgb| mikui_color::text_coverage_for_linear_blend(0.5, rgb);
    let (red, blue) = (shown([1.0, 0.0, 0.0]), shown([0.0, 0.0, 1.0]));
    let near = |got: [u8; 4], [r, b]: [f32; 2]| {
        let want = [r, 0.0, b, r + b].map(|light| light * 255.0);
        let same = got
            .iter()
            .zip(want)
            .all(|(&got, want)| (f32::from(got) - want).abs() <= 1.5);
        assert!(same, "{got:?}, not {want:?}");
    };
    near(pixel(&warm, 20, 20), [red * (1.0 - blue), blue]);
    near(pixel(&other, 20, 20), [red, blue * (1.0 - red)]);
    assert_eq!(pixel(&warm, 40, 40), [0; 4]);
    assert_ne!(pixel(&other, 40, 40), [0; 4]);
    assert_eq!(pixel(&other, 16, 16), [0; 4]);
    assert_eq!(pixel(&other, 12, 24), [0; 4]);
    let mixed = read(interleaved_repeat);
    assert_eq!(mixed, read(interleaved));
    assert_eq!(pixel(&mixed, 20, 6), [0, 255, 0, 255]);
    assert_eq!(pixel(&mixed, 8, 8)[2], 0);
    let [r, g, b, a] = pixel(&mixed, 20, 20);
    assert!(r == 0 && g > 0 && b > 0 && a == 255);
    let [r, g, b, a] = pixel(&mixed, 40, 20);
    assert!(r.abs_diff(b) <= 2 && r > 0 && g == 0 && a == 255);
    [warm, other, mixed]
}
