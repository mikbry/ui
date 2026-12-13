use super::WgpuApp;
use crate::theme::{SliderStyle, WgpuTheme};
use crate::{CornerRadii, Point, Primitive, Quad, Rect, Scene, Size, Stroke, WgpuRendererRegistry};
use mikui_core::components::{Mikui, Slider, View};

fn legacy_quads(track: Rect, fraction: f32, style: SliderStyle) -> [Quad; 3] {
    let fraction = fraction.clamp(0.0, 1.0);
    let diameter = style.thumb_diameter;
    let thumb = Rect::new(
        Point::new(
            track.origin.x + track.size.width * fraction - diameter / 2.0,
            track.origin.y + (track.size.height - diameter) / 2.0,
        ),
        Size::new(diameter, diameter),
    );
    let radii = CornerRadii::all(style.track_corner_radius);
    [
        Quad {
            rect: track,
            fill: style.track_fill,
            corner_radii: radii,
            stroke: Some(Stroke {
                color: style.track_stroke,
                width: style.track_stroke_width,
            }),
        },
        Quad {
            rect: Rect::new(
                track.origin,
                Size::new(track.size.width * fraction, track.size.height),
            ),
            fill: style.filled_fill,
            corner_radii: radii,
            stroke: None,
        },
        Quad {
            rect: thumb,
            fill: style.thumb_fill,
            corner_radii: CornerRadii::all(diameter / 2.0),
            stroke: Some(Stroke {
                color: style.thumb_stroke,
                width: 1.0,
            }),
        },
    ]
}

fn legacy_scene(viewport: Size, quads: [Quad; 3]) -> Scene {
    let mut scene = Scene::new(viewport);
    for quad in quads {
        scene.quad(quad);
    }
    scene
}

fn assert_chrome(actual: &Scene, quads: [Quad; 3], vector: [bool; 3]) {
    assert_eq!(actual.primitives.len(), quads.len());
    for ((primitive, quad), vector) in actual.primitives.iter().zip(quads).zip(vector) {
        #[cfg(feature = "slug")]
        if vector {
            let path = match (primitive, quad.stroke) {
                (
                    Primitive::VectorPathWithBorder {
                        fill, border_color, ..
                    },
                    Some(stroke),
                ) => {
                    assert_eq!(*border_color, stroke.color);
                    fill
                }
                (Primitive::VectorPath(path), None) => path,
                _ => panic!("expected matching Slug chrome, got {primitive:?}"),
            };
            assert_eq!(path.origin_px, [quad.rect.origin.x, quad.rect.origin.y]);
            assert_eq!(path.fill_color, Some(quad.fill));
            assert_eq!(path.scale_px_per_unit, 1.0);
            continue;
        }
        let _ = vector;
        assert_eq!(*primitive, Primitive::Quad(quad));
    }
}

#[test]
fn slider_retains_quad_fallback_per_shape() {
    let viewport = Size::new(192.0, 64.0);
    let track = Rect::new(Point::new(16.25, 28.5), Size::new(160.0, 8.0));
    let style = WgpuTheme::light().slider();
    let square = SliderStyle {
        track_corner_radius: 0.0,
        ..style
    };
    let invalid_stroke = SliderStyle {
        track_stroke_width: f32::INFINITY,
        ..style
    };
    let degenerate = Rect::new(track.origin, Size::new(0.0, 8.0));
    for (track, fraction, style, vector) in [
        (track, -0.5, style, [true, false, true]),
        (track, 0.003125, style, [true, false, true]),
        (track, 0.375, style, [true, true, true]),
        (track, 1.5, style, [true, true, true]),
        (track, 0.5, square, [true, false, true]),
        (track, 0.5, invalid_stroke, [false, true, true]),
        (degenerate, 0.5, style, [false, false, true]),
    ] {
        let quads = legacy_quads(track, fraction, style);
        let mut actual = Scene::new(viewport);
        let regions = crate::components::slider(&mut actual, track, fraction, &style);
        assert_eq!(regions.track_rect, track);
        assert_eq!(regions.thumb_rect, quads[2].rect);
        assert_eq!(
            regions.hit_rect,
            Rect::new(
                Point::new(track.origin.x, track.origin.y - style.hit_padding),
                Size::new(
                    track.size.width,
                    track.size.height + 2.0 * style.hit_padding
                ),
            )
        );
        assert_chrome(&actual, quads, vector);
        #[cfg(not(feature = "slug"))]
        assert_eq!(
            crate::tessellate_scene(&actual),
            crate::tessellate_scene(&legacy_scene(viewport, quads))
        );
    }
}

#[cfg(feature = "slug")]
#[test]
fn slider_drops_nonfinite_shapes_instead_of_falling_back_to_quads() {
    let mut scene = Scene::new(Size::new(192.0, 64.0));
    let track = Rect::new(Point::new(16.25, 28.5), Size::new(160.0, 8.0));
    let style = WgpuTheme::light().slider();

    crate::components::slider(&mut scene, track, f32::NAN, &style);

    assert!(matches!(
        scene.primitives.as_slice(),
        [Primitive::VectorPathWithBorder { .. }]
    ));
}

fn native_frames(theme: WgpuTheme, mut check: impl FnMut(&str, &Scene, &Scene)) {
    for disabled in [false, true] {
        let core = Mikui::new().child(
            View::new().class("p-4").child(
                Slider::new()
                    .class("w-40")
                    .step(0.25)
                    .value(0.25)
                    .disabled(disabled),
            ),
        );
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.set_theme(theme);
        app.set_surface_size(192, 64, 1.0);
        app.rebuild_scene_from_tree();

        let hit = app.hit_tests[0].clone();
        let style = app.theme().slider();
        let style = if disabled {
            // The original native slider dims each authored paint by 45%.
            SliderStyle {
                track_fill: style.track_fill.multiply_alpha(0.45),
                track_stroke: style.track_stroke.multiply_alpha(0.45),
                filled_fill: style.filled_fill.multiply_alpha(0.45),
                thumb_fill: style.thumb_fill.multiply_alpha(0.45),
                thumb_stroke: style.thumb_stroke.multiply_alpha(0.45),
                ..style
            }
        } else {
            style
        };
        let track = Rect::new(Point::new(16.0, 24.0), Size::new(160.0, 8.0));
        assert_eq!(hit.value_rect, Some(track));
        assert_eq!(
            hit.rect,
            Rect::new(Point::new(9.0, 16.0), Size::new(174.0, 24.0))
        );
        assert_eq!(hit.disabled, disabled);
        let mut frame = |name, app: &WgpuApp, fraction| {
            assert_eq!(app.hit_tests, std::slice::from_ref(&hit));
            let scene = app.scene();
            let quads = legacy_quads(track, fraction, style);
            assert_chrome(scene, quads, [true; 3]);
            check(name, scene, &legacy_scene(scene.viewport, quads));
        };

        let press = Point::new(136.0, 28.0);
        if disabled {
            frame("disabled", &app, 0.25);
            app.handle_mouse_press(press, std::time::Instant::now());
            assert!(app.slider_drag.is_none());
            app.rebuild_scene_from_tree();
            frame("disabled after press", &app, 0.25);
        } else {
            frame("default", &app, 0.25);
            let default = app.scene().primitives.clone();
            // The native Slider has no Tab stop or separate focus chrome.
            // Verify its real walker output when the host supplies focus.
            app.set_focused_node(Some(hit.node));
            app.rebuild_scene_from_tree();
            assert_eq!(app.focused_node, Some(hit.node));
            assert_eq!(app.scene().primitives, default);
            frame("focused", &app, 0.25);

            assert!(app.handle_mouse_press(press, std::time::Instant::now()));
            assert_eq!(app.slider_drag, Some(hit.node));
            app.rebuild_scene_from_tree();
            frame("pressed", &app, 0.75);
        }
    }
}

#[test]
fn slider_native_chrome_and_hit_geometry() {
    for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
        native_frames(theme, |_state, actual, legacy| {
            assert_eq!(actual.animations, legacy.animations);
            #[cfg(not(feature = "slug"))]
            assert_eq!(
                crate::tessellate_scene(actual),
                crate::tessellate_scene(legacy)
            );
        });
    }
}

#[cfg(feature = "gpu-tests")]
#[test]
fn slider_native_chrome_offscreen_matches_legacy() {
    use crate::{capture_scene_rgba_with_slug_weights, Color, OffscreenRenderer};
    use mikui_text::BitmapTextSystem;

    let backend = if cfg!(target_os = "macos") {
        wgpu::Backend::Metal
    } else {
        wgpu::Backend::Vulkan
    };
    let target = OffscreenRenderer::with_backends(backend.into(), 192, 64)
        .expect("native slider offscreen adapter");
    eprintln!("Slider chrome adapter: {:?}", target.adapter_info());
    assert_eq!(target.adapter_info().backend, backend);
    if backend == wgpu::Backend::Vulkan {
        assert_eq!(target.adapter_info().device_type, wgpu::DeviceType::Cpu);
    }
    let text = BitmapTextSystem::new();
    let render = |scene: &Scene| {
        capture_scene_rgba_with_slug_weights(
            &target,
            scene,
            &text,
            None,
            None,
            None,
            Some(Color::TRANSPARENT),
        )
        .expect("slider readback")
    };

    for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
        native_frames(theme, |state, actual, legacy| {
            let actual = render(actual);
            let legacy = render(legacy);
            #[cfg(not(feature = "slug"))]
            assert_eq!(actual, legacy, "{state}: exact no-Slug frame");

            let pixel = |frame: &[u8], x: usize, y: usize| {
                let offset = (y * 192 + x) * 4;
                <[u8; 4]>::try_from(&frame[offset..offset + 4]).unwrap()
            };
            let thumb_x = if state == "pressed" { 136 } else { 56 };
            for (x, y) in [(24, 28), (162, 28), (162, 24), (thumb_x, 28), (thumb_x, 21)] {
                let a = pixel(&actual, x, y);
                let b = pixel(&legacy, x, y);
                assert!(a[3] > 0 && b[3] > 0, "{state} ({x}, {y}): missing paint");
                assert!(
                    a.into_iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2),
                    "{state} ({x}, {y}): {a:?} vs {b:?}"
                );
            }
            assert_eq!(
                pixel(&actual, thumb_x, 20),
                [0; 4],
                "{state}: outside thumb"
            );
            assert_eq!(pixel(&actual, 162, 23), [0; 4], "{state}: outside track");
            let coverage = |frame: &[u8]| {
                frame
                    .iter()
                    .skip(3)
                    .step_by(4)
                    .copied()
                    .map(f32::from)
                    .sum::<f32>()
            };
            let ratio = coverage(&actual) / coverage(&legacy);
            assert!(
                (0.95..=1.05).contains(&ratio),
                "{state}: coverage ratio {ratio}"
            );
        });
    }

    let style = SliderStyle {
        track_fill: Color::TRANSPARENT,
        track_stroke: Color::TRANSPARENT,
        thumb_fill: Color::TRANSPARENT,
        thumb_stroke: Color::TRANSPARENT,
        ..WgpuTheme::dark().slider()
    };
    let track = Rect::new(Point::new(16.25, 28.5), Size::new(160.0, 8.0));
    let viewport = Size::new(192.0, 64.0);
    for (fraction, radius) in [(0.003125, 4.0), (0.25, 0.0)] {
        let style = SliderStyle {
            track_corner_radius: radius,
            ..style
        };
        let mut actual = Scene::new(viewport);
        crate::components::slider(&mut actual, track, fraction, &style);
        let actual = render(&actual);
        let legacy = render(&legacy_scene(
            viewport,
            legacy_quads(track, fraction, style),
        ));
        assert!(legacy.iter().skip(3).step_by(4).any(|&alpha| alpha > 0));
        assert_eq!(
            actual, legacy,
            "exact fallback frame at fraction {fraction}"
        );
    }
}
