//! A GPU with lower limits than wgpu's defaults, and windows larger than its
//! largest texture.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use super::device_loss::{Kept, Scale};
use super::limit_cap::small_gpu;
use super::offscreen::{OffscreenError, OffscreenRenderer};
use super::shared::ApplicationGpu;
use super::shared_state_tests::{fonts, read, rect, scene, Window};
use super::ApplicationRenderer;
use crate::scene::{ImageEncoding, ImageSource, PlacedImage, Primitive, Quad, Scene, Scrim};
use crate::types::{Color, CornerRadii, Rect};

fn backend() -> wgpu::Backends {
    if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    }
}

fn offscreen(width: u32, height: u32) -> Result<OffscreenRenderer, OffscreenError> {
    OffscreenRenderer::with_backends(backend(), width, height)
}

pub(super) fn assert_small(limits: &wgpu::Limits) {
    assert_eq!(limits.max_color_attachments, 4);
    assert_eq!(limits.max_inter_stage_shader_variables, 15);
    assert_eq!(limits.max_texture_dimension_1d, 4096);
    assert_eq!(limits.max_texture_dimension_2d, 4096);
}

fn refusal(result: Result<OffscreenRenderer, OffscreenError>) -> String {
    match result {
        Err(OffscreenError::DeviceUnavailable(message)) => message,
        Err(other) => panic!("another error: {other}"),
        Ok(_) => panic!("a renderer was made"),
    }
}

#[test]
fn an_offscreen_renderer_asks_for_what_the_adapter_offers() {
    let _cap = small_gpu();
    assert_small(&offscreen(16, 16).unwrap().device().limits());
}

#[test]
fn limits_given_by_the_caller_are_not_lowered_or_replaced() {
    let _cap = small_gpu();
    let given = |limits| OffscreenRenderer::with_limits(backend(), 16, 16, limits);
    let host = given(wgpu::Limits::default()).unwrap();
    assert_eq!(host.device().limits().max_color_attachments, 8);
    refusal(given(wgpu::Limits {
        max_texture_dimension_2d: u32::MAX,
        ..wgpu::Limits::default()
    }));
}

#[test]
fn an_offscreen_target_larger_than_the_largest_texture_is_an_error() {
    let _cap = small_gpu();
    for (width, height) in [(4097, 16), (16, 4097)] {
        let message = refusal(offscreen(width, height));
        assert!(message.contains("4097"), "{message}");
        assert!(message.contains("4096"), "{message}");
    }
}

/// A red picture one pixel high.
fn strip(width: u32, at: Rect, cache_key: u64) -> PlacedImage {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&[255, 0, 0, 255].repeat(width as usize))
        .unwrap();
    writer.finish().unwrap();
    PlacedImage {
        rect: at,
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        corner_radii: CornerRadii::all(0.0),
        source: ImageSource::Encoded {
            encoding: ImageEncoding::Png,
            bytes: bytes.into(),
            cache_key,
        },
    }
}

fn mark(scene: &mut Scene, at: Rect) {
    scene.quad(Quad {
        rect: at,
        fill: Color::rgb(0.0, 1.0, 0.0),
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    });
}

/// Draw a window of `size` logical and physical pixels on the small GPU.
fn draw_oversized(size: (u32, u32), fitted: (u32, u32)) {
    let _cap = small_gpu();
    let host = offscreen(1, 1).unwrap();
    let device = host.device();
    assert_eq!(
        ApplicationRenderer::default().fit_window(
            device,
            &Kept::new(
                size,
                Scale::any(),
                false,
                crate::render_defaults::default_page_colour()
            )
        ),
        fitted
    );
    let fonts = fonts();
    let gpu = ApplicationGpu::new(device.clone(), host.queue().clone());
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut window = Window::new(&gpu, format, false, fitted, &fonts);

    // The far corner, in the window's pixels.
    let (x, y) = (size.0 as f32 - 96.0, size.1 as f32 - 96.0);
    let mut drawn = scene(size.0, size.1);
    drawn.push(Primitive::Scrim(Scrim {
        rect: rect(0.0, 0.0, size.0 as f32, size.1 as f32),
        color: Color::rgba(0.0, 0.0, 0.0, 0.5),
        sigma: 4.0,
        fallback: Color::rgba(0.0, 0.0, 0.0, 0.5),
    }));
    mark(&mut drawn, rect(x, y, 48.0, 48.0));
    // Two pictures over marks: the longest there is, and one longer.
    let drawable = rect(x - 192.0, y, 48.0, 48.0);
    let too_long = rect(x - 96.0, y, 48.0, 48.0);
    mark(&mut drawn, drawable);
    mark(&mut drawn, too_long);
    drawn.image(strip(4096, drawable, 8));
    drawn.image(strip(4097, too_long, 9));
    // A layer as large as the window: half of red over a mark.
    let layered = rect(x - 288.0, y, 48.0, 48.0);
    mark(&mut drawn, layered);
    drawn.push_layer_with_opacity(rect(0.0, 0.0, size.0 as f32, size.1 as f32), 0.5);
    drawn.quad(Quad {
        rect: layered,
        fill: Color::rgb(1.0, 0.0, 0.0),
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    });
    drawn.pop_layer();

    let (commands, target) = window.encode_scene(&fonts, &drawn, fitted);
    window.frame.queue.submit([commands]);
    let pixels = read(&window.frame.device, &window.frame.queue, &target);
    // A point of the window, in the target.
    let at = |x: f32, y: f32| {
        let column = (x * fitted.0 as f32 / size.0 as f32) as usize;
        let row = (y * fitted.1 as f32 / size.1 as f32) as usize;
        let start = (row * fitted.0 as usize + column) * 4;
        <[u8; 4]>::try_from(&pixels[start..start + 4]).unwrap()
    };
    let green = [0, 255, 0, 255];
    assert_eq!(at(x + 24.0, y + 24.0), green, "the mark, scaled");
    assert_ne!(at(x + 72.0, y + 24.0), green, "beyond the mark");
    assert_eq!(at(x - 168.0, y + 24.0), [255, 0, 0, 255], "a picture");
    assert_eq!(at(x - 72.0, y + 24.0), green, "under the longer picture");
    let [r, g, b, _] = at(x - 264.0, y + 24.0);
    let half = 100..=220;
    assert!(
        half.contains(&r) && half.contains(&g) && b == 0,
        "the layer: {r} {g} {b}"
    );
}

/// The first device, a resize and a new device all fit the window through
/// `fit_window`, so a scale that changed in between counts from then on.
#[test]
fn a_window_is_fitted_with_the_scale_it_has_now() {
    let _cap = small_gpu();
    let host = offscreen(1, 1).unwrap();
    let application = ApplicationRenderer::default();
    let scale = Arc::new(AtomicU32::new(1));
    let read = scale.clone();
    let now = Scale(Box::new(move || f64::from(read.load(Ordering::Relaxed))));
    let window = Kept::new(
        (6000, 1000),
        now,
        false,
        crate::render_defaults::default_page_colour(),
    );
    let fitted = || application.fit_window(host.device(), &window);
    assert_eq!(fitted(), (4096, 683));
    scale.store(2, Ordering::Relaxed);
    assert_eq!(fitted(), (4096, 682));
    scale.store(5, Ordering::Relaxed);
    assert_eq!(fitted(), (4095, 685));
}

#[test]
fn a_window_wider_than_the_largest_texture_is_drawn_scaled() {
    draw_oversized((8192, 512), (4096, 256));
}

#[test]
fn a_window_higher_than_the_largest_texture_is_drawn_scaled() {
    draw_oversized((512, 8192), (256, 4096));
}
