//! Compare the public component emitters with their original quads through
//! the same embedded renderer with and without Slug on Vulkan or macOS Metal.

#![cfg(feature = "gpu-tests")]

use mikui_graphics::components::{progress_bar, slider};
use mikui_graphics::theme::WgpuTheme;
use mikui_graphics::types::NodeTransform;
use mikui_graphics::{
    Color, CornerRadii, EmbeddedColorSpace, EmbeddedRenderer, OffscreenRenderer, Point, Primitive,
    Quad, Rect, Scene, Size, Stroke,
};
use mikui_text::BitmapTextSystem;

const SIDE: u32 = 64;

struct Harness {
    target: OffscreenRenderer,
    renderer: EmbeddedRenderer,
}

impl Harness {
    fn new() -> Self {
        let backend = if cfg!(target_os = "macos") {
            wgpu::Backend::Metal
        } else {
            wgpu::Backend::Vulkan
        };
        let target = OffscreenRenderer::with_backends(backend.into(), SIDE, SIDE)
            .expect("rounded chrome offscreen adapter");
        eprintln!(
            "rounded component chrome adapter: {:?}",
            target.adapter_info()
        );
        assert_eq!(target.adapter_info().backend, backend);
        if backend == wgpu::Backend::Vulkan {
            assert_eq!(target.adapter_info().device_type, wgpu::DeviceType::Cpu);
        }
        let renderer =
            EmbeddedRenderer::new(target.device(), target.format(), EmbeddedColorSpace::Linear);
        Self { target, renderer }
    }

    fn render(&mut self, scene: &Scene) -> Vec<u8> {
        self.target.clear(wgpu::Color::TRANSPARENT);
        let device = self.target.device();
        let queue = self.target.queue();
        let mut encoder = device.create_command_encoder(&Default::default());
        self.renderer.render_into(
            device,
            queue,
            &mut encoder,
            self.target.view(),
            self.target.size(),
            scene,
            &BitmapTextSystem::new(),
        );
        queue.submit(Some(encoder.finish()));
        self.target.read_rgba().expect("chrome readback")
    }
}

fn scene() -> Scene {
    Scene::new(Size::new(SIDE as f32, SIDE as f32))
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::new(Point::new(x, y), Size::new(width, height))
}

fn pixel(image: &[u8], x: usize, y: usize) -> [u8; 4] {
    let offset = (y * SIDE as usize + x) * 4;
    image[offset..offset + 4].try_into().unwrap()
}

fn assert_chrome(actual: &Scene, legacy: &Scene, vector_count: usize) {
    #[cfg(feature = "slug")]
    {
        assert_eq!(actual.primitives.len(), vector_count);
        assert!(actual.primitives.iter().all(|p| matches!(
            p,
            Primitive::VectorPath(path) | Primitive::VectorPathWithBorder { fill: path, .. }
                if path.fill_color.is_some()
        )));
        assert!(legacy
            .primitives
            .iter()
            .all(|p| matches!(p, Primitive::Quad(_))));
    }
    #[cfg(not(feature = "slug"))]
    {
        let _ = vector_count;
        assert_eq!(actual.primitives, legacy.primitives);
        assert!(actual
            .primitives
            .iter()
            .all(|p| matches!(p, Primitive::Quad(_))));
        assert_eq!(
            mikui_graphics::tessellate_scene(actual),
            mikui_graphics::tessellate_scene(legacy)
        );
    }
}

fn assert_coverage(actual: &[u8], legacy: &[u8]) {
    let area = |image: &[u8]| {
        image
            .chunks_exact(4)
            .map(|p| f32::from(p[3]) / 255.0)
            .sum::<f32>()
    };
    for image in [actual, legacy] {
        assert!(
            image
                .chunks_exact(4)
                .filter(|p| (3..252).contains(&p[3]))
                .count()
                >= 8,
            "rounded boundary should have partial coverage"
        );
    }
    let ratio = area(actual) / area(legacy);
    assert!(
        (0.95..=1.05).contains(&ratio),
        "coverage area ratio: {ratio}"
    );
    #[cfg(not(feature = "slug"))]
    assert_eq!(actual, legacy);
}

#[test]
fn progress_bar_preserves_track_border_and_fill_at_empty_partial_and_full_progress() {
    let mut gpu = Harness::new();
    let mut style = WgpuTheme::default().progress_bar();
    style.track_fill = Color::rgb(0.0, 0.0, 1.0);
    style.track_stroke = Color::rgba(1.0, 0.0, 0.0, 0.5);
    style.track_stroke_width = 0.25;
    style.filled_fill = Color::rgb(0.0, 1.0, 0.0);
    style.corner_radius = 6.0;
    let track = rect(8.0, 12.0, 48.0, 12.0);
    let radii = CornerRadii::all(6.0);

    for (fraction, fill_width) in [(-0.2, 0.0), (0.5, 24.0), (1.2, 48.0)] {
        let mut actual = scene();
        progress_bar(&mut actual, track, fraction, &style);
        let mut legacy = scene();
        legacy.quad(Quad {
            rect: track,
            fill: style.track_fill,
            corner_radii: radii,
            stroke: Some(Stroke {
                color: style.track_stroke,
                width: 0.25,
            }),
        });
        if fill_width > 0.0 {
            legacy.quad(Quad {
                rect: rect(8.0, 12.0, fill_width, 12.0),
                fill: style.filled_fill,
                corner_radii: radii,
                stroke: None,
            });
        }
        assert_chrome(&actual, &legacy, 1 + usize::from(fill_width > 0.0));
        let actual = gpu.render(&actual);
        let legacy = gpu.render(&legacy);
        assert_coverage(&actual, &legacy);

        assert_eq!(pixel(&actual, 8, 12), [0; 4], "rounded outer corner");
        assert_eq!(pixel(&actual, 55, 24), [0; 4], "outside track");
        for (x, covered_by_fill) in [(20, fill_width > 0.0), (46, fill_width == 48.0)] {
            let expected = if covered_by_fill {
                [0, 255, 0, 255]
            } else {
                [0, 0, 255, 255]
            };
            assert_eq!(pixel(&actual, x, 18), expected);
        }
        if fill_width < 48.0 {
            let border = pixel(&actual, 46, 12);
            assert!(border[0] > 95 && border[2] > 95, "inset border: {border:?}");
            assert_eq!(pixel(&actual, 46, 11), [0; 4], "stroke stays inside track");
        }
    }
}

#[test]
fn progress_track_composites_border_before_transform_opacity() {
    let mut gpu = Harness::new();
    let mut style = WgpuTheme::default().progress_bar();
    style.track_fill = Color::rgb(0.0, 0.0, 1.0);
    style.corner_radius = 6.0;
    let track = rect(8.0, 12.25, 48.0, 12.0);

    for (width, stroke_alpha) in [(2.0, 1.0), (2.0, 0.5), (12.0, 1.0)] {
        style.track_stroke = Color::rgba(1.0, 0.0, 0.0, stroke_alpha);
        style.track_stroke_width = width;
        let render = |gpu: &mut Harness, legacy, opacity, rotation, scale| {
            let mut scene = scene();
            scene.push_transform(NodeTransform {
                pivot: Point::new(32.0, 18.25),
                rotation,
                scale,
                opacity,
            });
            if legacy {
                scene.quad(Quad {
                    rect: track,
                    fill: style.track_fill,
                    corner_radii: CornerRadii::all(style.corner_radius),
                    stroke: Some(Stroke {
                        color: style.track_stroke,
                        width,
                    }),
                });
            } else {
                progress_bar(&mut scene, track, 0.0, &style);
            }
            scene.pop_transform();
            gpu.render(&scene)
        };
        // A stroked quad is put on whole pixels unless it is transformed. This
        // rotation moves nothing visibly and keeps the fractional edge.
        let still = 1e-6;
        let faded = render(&mut gpu, false, 0.5, still, 1.0);
        let legacy = render(&mut gpu, true, 0.5, still, 1.0);
        for (y, alpha) in [(11, 0), (12, 96), (13, 128), (14, 128), (18, 128)] {
            let actual = pixel(&faded, 32, y);
            let expected = pixel(&legacy, 32, y);
            assert!(actual[3].abs_diff(alpha) <= 1, "alpha at y={y}: {actual:?}");
            for (actual, expected) in actual.into_iter().zip(expected) {
                assert!(
                    actual.abs_diff(expected) <= 2,
                    "width {width}, stroke alpha {stroke_alpha}, y={y}: {actual} vs {expected}"
                );
            }
        }

        let rotation = std::f32::consts::FRAC_PI_2;
        let full = render(&mut gpu, false, 1.0, rotation, 0.75);
        let faded = render(&mut gpu, false, 0.5, rotation, 0.75);
        assert_eq!(pixel(&full, 32, 18)[3], 255);
        assert_eq!(pixel(&full, 46, 18), [0; 4]);
        for (full, faded) in full.into_iter().zip(faded) {
            assert!(
                (u16::from(faded) * 2).abs_diff(u16::from(full)) <= 2,
                "rotation and scale: {faded} vs half of {full}"
            );
        }
    }
}

#[test]
fn slider_preserves_track_fill_and_thumb_paint_order() {
    let mut gpu = Harness::new();
    let mut style = WgpuTheme::default().slider();
    style.track_fill = Color::rgb(0.0, 0.0, 1.0);
    style.track_stroke = Color::rgba(1.0, 0.0, 0.0, 0.5);
    style.track_stroke_width = 1.0;
    style.filled_fill = Color::rgb(0.0, 1.0, 0.0);
    style.track_corner_radius = 6.0;
    style.thumb_fill = Color::rgb(1.0, 1.0, 1.0);
    style.thumb_stroke = Color::rgb(1.0, 0.0, 0.0);
    style.thumb_diameter = 16.0;
    let track = rect(8.0, 26.0, 48.0, 12.0);
    let thumb = rect(24.0, 24.0, 16.0, 16.0);

    let mut actual = scene();
    let regions = slider(&mut actual, track, 0.5, &style);
    assert_eq!(regions.thumb_rect, thumb);
    let mut legacy = scene();
    legacy.quad(Quad {
        rect: track,
        fill: style.track_fill,
        corner_radii: CornerRadii::all(6.0),
        stroke: Some(Stroke {
            color: style.track_stroke,
            width: 1.0,
        }),
    });
    legacy.quad(Quad {
        rect: rect(8.0, 26.0, 24.0, 12.0),
        fill: style.filled_fill,
        corner_radii: CornerRadii::all(6.0),
        stroke: None,
    });
    legacy.quad(Quad {
        rect: thumb,
        fill: style.thumb_fill,
        corner_radii: CornerRadii::all(8.0),
        stroke: Some(Stroke {
            color: style.thumb_stroke,
            width: 1.0,
        }),
    });
    assert_chrome(&actual, &legacy, 3);
    let actual = gpu.render(&actual);
    let legacy = gpu.render(&legacy);
    assert_coverage(&actual, &legacy);

    for (x, y, expected) in [
        (8, 26, [0; 4]),  // The track's rounded corner.
        (24, 24, [0; 4]), // The thumb's rounded corner.
        (20, 32, [0, 255, 0, 255]),
        (43, 32, [0, 0, 255, 255]),
        (28, 32, [255; 4]), // The thumb covers the filled track.
        (32, 32, [255; 4]), // The thumb also covers the unfilled track.
        (32, 23, [0; 4]),   // The thumb border stays inside its rect.
    ] {
        assert_eq!(pixel(&actual, x, y), expected, "pixel ({x}, {y})");
    }
    let thumb_border = pixel(&actual, 32, 24);
    assert!(
        thumb_border[0] > 240 && thumb_border[1] < 16,
        "thumb border: {thumb_border:?}"
    );
}
