//! Exercise Slug draw data across delayed submissions on Metal and Lavapipe.
#![cfg(all(feature = "gpu-tests", feature = "slug"))]

use std::sync::Arc;

use mikui_text::BitmapTextSystem;
use mikui_vector2d::{
    encode_vector_path, Bounds, FillRule, PathCommand, SlugConfig, Vec2, VectorPath,
};
use mikui_wgpu::{
    CornerRadii, EmbeddedColorSpace, EmbeddedRenderer, OffscreenRenderer, PlacedSlugGlyph, Point,
    Rect, Scene, Size,
};

#[test]
fn slug_draws_keep_their_viewport_and_order_until_submission() {
    let shared = render_draws(wgpu::Limits::default());
    // The two glyphs fit exactly, forcing a separate viewport uniform.
    let separate = render_draws(wgpu::Limits {
        max_storage_buffer_binding_size: 2 * 112,
        ..Default::default()
    });
    assert_eq!(shared, separate);
}

fn render_draws(limits: wgpu::Limits) -> (Vec<u8>, Vec<u8>) {
    let backend = if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    let host = OffscreenRenderer::with_limits(backend, 64, 64, limits).unwrap();
    let device = host.device();
    let queue = host.queue();
    let mut renderer = EmbeddedRenderer::new(device, host.format(), EmbeddedColorSpace::Linear);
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
    let blue = PlacedSlugGlyph {
        color: [0.0, 0.0, 1.0, 0.5],
        ..red.clone()
    };
    let mut original = Scene::new(Size::new(64.0, 64.0));
    original.slug_glyph(red.clone());
    original.slug_glyph(blue.clone());
    let mut changed = Scene::new(Size::new(32.0, 32.0));
    changed.push_clip_rounded(
        Rect::new(Point::new(8.0, 8.0), Size::new(16.0, 16.0)),
        CornerRadii::all(4.0),
    );
    changed.slug_glyph(blue);
    changed.slug_glyph(red);
    changed.pop_clip();

    let mut record = |scene: &Scene, cold: bool| {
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
        assert_eq!(renderer.last_frame_slug_bytes(), 16 + 2 * 112);
        assert_eq!(renderer.last_frame_slug_geometry_uploaded_bytes() > 0, cold);
        encoder.finish()
    };
    let first = record(&original, true);
    let repeat = record(&original, false);
    let clipped = record(&changed, false);
    let restored = record(&original, false);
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
    let [r, _, b, a] = pixel(&warm, 20, 20);
    assert!(b > r && r > 0 && (190..=192).contains(&a));
    let [r, _, b, a] = pixel(&other, 20, 20);
    assert!(r > b && b > 0 && (190..=192).contains(&a));
    assert_eq!(pixel(&warm, 40, 40), [0; 4]);
    assert_ne!(pixel(&other, 40, 40), [0; 4]);
    assert_eq!(pixel(&other, 16, 16), [0; 4]);
    assert_eq!(pixel(&other, 12, 24), [0; 4]);
    (warm, other)
}
