//! Independent pre-Slug Quad oracle. Do not use the rounded path builders here.
use super::*;
use crate::theme::WgpuTheme;
use crate::types::{Color, Point, Primitive};

fn scene() -> Scene {
    Scene::new(Size::new(64.0, 64.0))
}

fn rect(width: f32, height: f32) -> Rect {
    Rect::new(Point::new(8.0, 8.0), Size::new(width, height))
}

fn legacy(scene: &mut Scene, track: Rect, fraction: f32, style: &ProgressBarStyle) {
    let fraction = fraction.clamp(0.0, 1.0);
    scene.quad(Quad {
        rect: track,
        fill: style.track_fill,
        corner_radii: CornerRadii::all(style.corner_radius),
        stroke: Some(Stroke {
            color: style.track_stroke,
            width: style.track_stroke_width,
        }),
    });
    if fraction > 0.0 {
        scene.quad(Quad {
            rect: Rect::new(
                track.origin,
                Size::new(track.size.width * fraction, track.size.height),
            ),
            fill: style.filled_fill,
            corner_radii: CornerRadii::all(style.corner_radius),
            stroke: None,
        });
    }
}

fn pair(track: Rect, fraction: f32, style: &ProgressBarStyle) -> (Scene, Scene) {
    let (mut actual, mut expected) = (scene(), scene());
    progress_bar(&mut actual, track, fraction, style);
    legacy(&mut expected, track, fraction, style);
    assert!(actual.animations.is_empty());
    (actual, expected)
}

#[cfg(not(feature = "slug"))]
fn vertices(scene: &Scene) -> Vec<u8> {
    bytemuck::cast_slice(&crate::render::gui_vertices(
        &crate::tessellate_scene(scene),
        64.0,
        64.0,
        None,
    ))
    .to_vec()
}

#[test]
fn progress_chrome_preserves_exact_bitmap_primitives_and_vertex_bytes() {
    for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
        for radius in [-2.0, 0.0, 6.0, 100.0] {
            for stroke in [-1.0, 0.0, 0.25, 2.0, 48.0] {
                let style = ProgressBarStyle {
                    corner_radius: radius,
                    track_stroke_width: stroke,
                    ..theme.progress_bar()
                };
                for bounds in [
                    rect(48.0, 24.0),
                    rect(24.0, 48.0),
                    rect(4.0, 4.0),
                    rect(0.0, 24.0),
                    rect(48.0, 0.0),
                    rect(0.0, 0.0),
                    rect(-1.0, 24.0),
                    rect(48.0, -1.0),
                ] {
                    for fraction in [
                        f32::NEG_INFINITY,
                        -0.5,
                        -0.0,
                        0.0,
                        0.001,
                        0.25,
                        0.5,
                        1.0,
                        1.5,
                        f32::INFINITY,
                        f32::NAN,
                    ] {
                        let (actual, _expected) = pair(bounds, fraction, &style);
                        #[cfg(not(feature = "slug"))]
                        {
                            assert_eq!(actual.primitives, _expected.primitives);
                            assert_eq!(vertices(&actual), vertices(&_expected));
                        }
                        // ProgressBar remains paint-only: no labels, shadows, transforms
                        // or other primitives can appear as a side effect of this port.
                        assert!(actual.primitives.iter().all(|p| match p {
                            Primitive::Quad(_) => true,
                            #[cfg(feature = "slug")]
                            Primitive::VectorPath(_) | Primitive::VectorPathWithBorder { .. } =>
                                true,
                            _ => false,
                        }));
                    }
                }
            }
        }
    }
}

#[cfg(feature = "slug")]
fn assert_contour(commands: &[mikui_vector2d::PathCommand], width: f32, height: f32, radius: f32) {
    use mikui_vector2d::{PathCommand, Vec2};
    assert_eq!(commands.len(), 10);
    let points = [
        (radius, 0.0),
        (width - radius, 0.0),
        (width, -radius),
        (width, -(height - radius)),
        (width - radius, -height),
        (radius, -height),
        (0.0, -(height - radius)),
        (0.0, -radius),
        (radius, 0.0),
    ];
    for (command, (x, y)) in commands.iter().zip(points) {
        let to = match command {
            PathCommand::MoveTo(to) | PathCommand::LineTo(to) | PathCommand::CubicTo { to, .. } => {
                *to
            }
            other => panic!("unexpected contour: {other:?}"),
        };
        assert_eq!(to, Vec2::new(x, y));
    }
    assert!(matches!(commands[0], PathCommand::MoveTo(_)));
    assert!(matches!(commands[1], PathCommand::LineTo(_)));
    assert_eq!(commands[9], PathCommand::Close);
    // Independently check an arc's controls as well as its tangent endpoints.
    let PathCommand::CubicTo {
        control1, control2, ..
    } = commands[2]
    else {
        panic!("corner cubic")
    };
    assert_eq!(
        control1,
        Vec2::new(width - radius + radius * 0.552_284_8, 0.0)
    );
    assert_eq!(control2, Vec2::new(width, -(radius - radius * 0.552_284_8)));
}

#[test]
#[cfg(feature = "slug")]
fn progress_slug_track_and_fill_have_independent_effective_radii_and_inset_border() {
    use mikui_vector2d::{PathCommand, Vec2};
    for (bounds, track_limit) in [
        (rect(48.0, 24.0), 12.0),
        (rect(24.0, 48.0), 12.0),
        (rect(4.0, 4.0), 2.0),
    ] {
        for fraction in [0.0, 0.001, 0.25, 0.5, 1.0] {
            for radius in [-2.0_f32, 0.0, 6.0, 100.0] {
                for (width, inset) in [
                    (-1.0, 1.0_f32),
                    (0.0, 1.0),
                    (0.25, 1.0),
                    (2.0, 2.0),
                    (48.0, track_limit),
                ] {
                    let style = ProgressBarStyle {
                        corner_radius: radius,
                        track_stroke_width: width,
                        ..WgpuTheme::light().progress_bar()
                    };
                    let (actual, _) = pair(bounds, fraction, &style);
                    assert_eq!(actual.primitives.len(), 1 + usize::from(fraction > 0.0));
                    let Primitive::VectorPathWithBorder {
                        fill,
                        border,
                        border_color,
                    } = &actual.primitives[0]
                    else {
                        panic!("bordered track")
                    };
                    let track_radius = radius.max(0.0).min(track_limit);
                    assert_contour(
                        &fill.path.commands,
                        bounds.size.width,
                        bounds.size.height,
                        track_radius,
                    );
                    assert_eq!(fill.origin_px, [8.0, 8.0]);
                    assert_eq!(fill.scale_px_per_unit, 1.0);
                    assert_eq!(fill.fill_color, Some(style.track_fill));
                    assert_eq!(fill.stroke, None);
                    assert_eq!(*border_color, style.track_stroke);
                    assert_eq!(&border.commands[..10], &fill.path.commands[..]);
                    assert_eq!(border.commands.len(), 20);
                    assert_eq!(border.commands[19], PathCommand::Close);
                    let inner_radius = (track_radius - inset).max(0.0);
                    assert_eq!(
                        border.commands[10],
                        PathCommand::MoveTo(Vec2::new(inset + inner_radius, -inset))
                    );
                    // Opposite inner winding, including a fully consumed hole.
                    let PathCommand::CubicTo { to, .. } = border.commands[11] else {
                        panic!("reverse inner arc")
                    };
                    assert_eq!(to, Vec2::new(inset, -(inset + inner_radius)));
                    if fraction > 0.0 {
                        let Primitive::VectorPath(fill) = &actual.primitives[1] else {
                            panic!("unbordered progress fill")
                        };
                        let fill_width = bounds.size.width * fraction;
                        let fill_radius = radius
                            .max(0.0)
                            .min(fill_width.min(bounds.size.height) * 0.5);
                        assert_contour(
                            &fill.path.commands,
                            fill_width,
                            bounds.size.height,
                            fill_radius,
                        );
                        assert_eq!(fill.fill_color, Some(style.filled_fill));
                        assert_eq!(fill.origin_px, [8.0, 8.0]);
                        assert_eq!(fill.scale_px_per_unit, 1.0);
                        assert_eq!(fill.stroke, None);
                    }
                }
            }
        }
    }
}

#[test]
fn progress_current_degenerate_and_nonfinite_geometry_fallback_is_preserved() {
    let style = WgpuTheme::dark().progress_bar();
    for bounds in [
        rect(0.0, 24.0),
        rect(48.0, 0.0),
        rect(0.0, 0.0),
        rect(-1.0, 24.0),
        rect(48.0, -1.0),
        rect(f32::NAN, 24.0),
        rect(48.0, f32::INFINITY),
        rect(f32::NEG_INFINITY, 24.0),
        Rect::new(Point::new(f32::NAN, 8.0), Size::new(48.0, 24.0)),
        Rect::new(Point::new(8.0, f32::INFINITY), Size::new(48.0, 24.0)),
    ] {
        for fraction in [0.0, 0.5, 1.0, f32::NAN] {
            let (actual, _expected) = pair(bounds, fraction, &style);
            #[cfg(feature = "slug")]
            assert!(
                actual.primitives.is_empty(),
                "the existing helper omits unsupported rectangles"
            );
            #[cfg(not(feature = "slug"))]
            // Debug preserves NaNs for this structural check; GPU execution uses finite geometry.
            assert_eq!(
                format!("{:?}", actual.primitives),
                format!("{:?}", _expected.primitives)
            );
        }
    }
}

#[test]
#[cfg(feature = "slug")]
fn progress_current_nonfinite_style_clamps_and_nan_fraction_remain_unchanged() {
    use mikui_vector2d::{PathCommand, Vec2};
    for (radius, effective) in [
        (f32::NAN, 0.0),
        (f32::NEG_INFINITY, 0.0),
        (f32::INFINITY, 12.0),
    ] {
        let style = ProgressBarStyle {
            corner_radius: radius,
            ..WgpuTheme::light().progress_bar()
        };
        let (actual, _) = pair(rect(48.0, 24.0), f32::NAN, &style);
        assert_eq!(actual.primitives.len(), 1, "NaN progress paints track only");
        let Primitive::VectorPathWithBorder { fill, .. } = &actual.primitives[0] else {
            panic!("track")
        };
        assert_contour(&fill.path.commands, 48.0, 24.0, effective);
    }
    for (width, inset) in [
        (f32::NAN, 1.0),
        (f32::NEG_INFINITY, 1.0),
        (f32::INFINITY, 12.0),
    ] {
        let style = ProgressBarStyle {
            track_stroke_width: width,
            corner_radius: 0.0,
            ..WgpuTheme::light().progress_bar()
        };
        let (actual, _) = pair(rect(48.0, 24.0), 0.0, &style);
        let Primitive::VectorPathWithBorder { border, .. } = &actual.primitives[0] else {
            panic!("track")
        };
        assert_eq!(
            border.commands[10],
            PathCommand::MoveTo(Vec2::new(inset, -inset))
        );
    }
}

#[test]
fn progress_transparency_preserves_visible_paints_and_bitmap_quads() {
    for (track, border, fill) in [
        (false, false, false),
        (true, false, true),
        (false, true, true),
        (true, true, false),
    ] {
        let base = WgpuTheme::light().progress_bar();
        let style = ProgressBarStyle {
            track_fill: if track {
                base.track_fill
            } else {
                Color::TRANSPARENT
            },
            track_stroke: if border {
                base.track_stroke
            } else {
                Color::TRANSPARENT
            },
            filled_fill: if fill {
                base.filled_fill
            } else {
                Color::TRANSPARENT
            },
            ..base
        };
        let (actual, _expected) = pair(rect(48.0, 24.0), 0.5, &style);
        #[cfg(not(feature = "slug"))]
        assert_eq!(actual.primitives, _expected.primitives);
        #[cfg(feature = "slug")]
        {
            assert_eq!(
                actual.primitives.len(),
                usize::from(track || border) + usize::from(fill)
            );
            if border && !track {
                let Primitive::VectorPath(path) = &actual.primitives[0] else {
                    panic!("border only")
                };
                assert_eq!(path.fill_color, Some(style.track_stroke));
                assert_eq!(path.path.commands.len(), 20);
            }
        }
    }
}

#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
#[path = "progress_bar_gpu.rs"]
mod gpu;

#[test]
fn retained_progress_respects_layout_and_is_inert() {
    use mikui_core::components::{Mikui, Progress};

    let style = WgpuTheme::default().progress_bar();
    for (value, disabled, offset, width) in [
        (Some(1.0), false, 0.0, 48.0),
        (Some(4.0), true, 0.0, 192.0),
        (None, false, 64.0, 64.0),
    ] {
        let core = Mikui::new().child(
            Progress::new("Export")
                .value(value)
                .max(4.0)
                .disabled(disabled)
                .class("w-48 h-3"),
        );
        let out = crate::walker::test_walk(&core);
        assert!(out.hit_tests.is_empty());
        assert!(out.scene.animations.is_empty());

        // Only the standalone owner can tell us whether another frame is due.
        #[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
        {
            let mut app = crate::Mikui::from_core(core).unwrap().into_app();
            assert!(app.update_frame());
            assert!(app.hit_test_entries().is_empty());
            assert!(app.scene().animations.is_empty());
            assert!(!app.update_frame());
            assert_eq!(app.scene().primitives, out.scene.primitives);
        }

        let mut color = style.filled_fill;
        if disabled {
            color = color.multiply_alpha(crate::components::DISABLED_ALPHA_FACTOR);
        }
        let primitives = &out.scene.primitives;
        #[cfg(feature = "slug")]
        {
            let [Primitive::VectorPathWithBorder { fill: track, .. }, Primitive::VectorPath(bar)] =
                primitives.as_slice()
            else {
                panic!("{primitives:?}")
            };
            assert_eq!(bar.fill_color, Some(color));
            assert_eq!(
                bar.origin_px,
                [track.origin_px[0] + offset, track.origin_px[1]]
            );
            assert_contour(
                &bar.path.commands,
                width,
                12.0,
                style.corner_radius.min(6.0),
            );
        }
        #[cfg(not(feature = "slug"))]
        {
            let [Primitive::Quad(track), Primitive::Quad(bar)] = primitives.as_slice() else {
                panic!("{primitives:?}")
            };
            assert_eq!(bar.fill, color);
            assert_eq!(bar.rect.origin.x, track.rect.origin.x + offset);
            assert_eq!(bar.rect.size, Size::new(width, 12.0));
        }
    }
}
