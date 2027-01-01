//! Independent pre-port Quad/Text oracle for the standard Badge atom.
use super::*;
use crate::scene::Primitive;
use crate::types::Color;

const VARIANTS: [BadgeVariant; 6] = [
    BadgeVariant::Default,
    BadgeVariant::Destructive,
    BadgeVariant::Outline,
    BadgeVariant::Secondary,
    BadgeVariant::Ghost,
    BadgeVariant::Link,
];
const SIZES: [BadgeSize; 2] = [BadgeSize::Default, BadgeSize::Sm];

fn scene() -> Scene {
    Scene::new(Size::new(64.0, 64.0))
}

fn chip(size: BadgeSize) -> Rect {
    Rect::new(
        Point::new(8.0, 20.25),
        Size::new(
            48.0,
            match size {
                BadgeSize::Default => 22.0,
                BadgeSize::Sm => 14.0,
            },
        ),
    )
}

// The original emitter, without badge() or rounded path builders.
fn legacy(
    scene: &mut Scene,
    rect: Rect,
    label: &str,
    variant: BadgeVariant,
    size: BadgeSize,
    theme: &WgpuTheme,
) {
    let style = theme.badge_style(variant, size);
    scene.quad(Quad {
        rect,
        fill: style.fill,
        corner_radii: CornerRadii::all(style.corner_radius),
        stroke: if style.stroke_width > 0.0 {
            Some(Stroke {
                color: style.stroke,
                width: style.stroke_width,
            })
        } else {
            None
        },
    });
    let label_style = TextStyle {
        color: style.label_color,
        ..style.label_style
    };
    scene.text(Text {
        rect: Rect::new(
            Point::new(
                rect.origin.x + style.padding.left,
                rect.origin.y + (rect.size.height - label_style.line_height_px) * 0.5,
            ),
            Size::new(
                (rect.size.width - style.padding.left - style.padding.right).max(0.0),
                label_style.line_height_px,
            ),
        ),
        content: label.into(),
        style: label_style,
    });
}

#[test]
fn badge_preserves_all_variant_size_labels_and_exact_bitmap_vertices() {
    for mut theme in [WgpuTheme::light(), WgpuTheme::dark()] {
        for radius in [-2.0, 0.0, 6.0, 100.0] {
            theme.tokens.spacing.radius_compact = radius;
            theme.tokens.spacing.radius_tight = radius;
            for width in [-1.0, 0.0, 0.25, 2.0, 48.0] {
                theme.tokens.spacing.stroke_width_hairline = width;
                for variant in VARIANTS {
                    for size in SIZES {
                        for rect in [
                            chip(size),
                            Rect::new(Point::new(8.5, 9.0), Size::new(4.0, 14.0)),
                        ] {
                            let mut actual = scene();
                            badge(&mut actual, rect, "v1.0", variant, size, &theme);
                            let mut expected = scene();
                            legacy(&mut expected, rect, "v1.0", variant, size, &theme);
                            assert_eq!(
                                actual.primitives.last(),
                                expected.primitives.last(),
                                "{variant:?}/{size:?}"
                            );
                            #[cfg(not(feature = "slug"))]
                            assert_eq!(actual.primitives, expected.primitives);
                            #[cfg(feature = "slug")]
                            {
                                let style = theme.badge_style(variant, size);
                                let color =
                                    if matches!(variant, BadgeVariant::Outline) && width > 0.0 {
                                        style.stroke
                                    } else {
                                        style.fill
                                    };
                                if color.a > 0.0 {
                                    let Primitive::VectorPath(path) = &actual.primitives[0] else {
                                        panic!("expected fill or inset border")
                                    };
                                    assert_eq!(path.origin_px, [rect.origin.x, rect.origin.y]);
                                    assert_eq!(path.scale_px_per_unit, 1.0);
                                    assert_eq!(path.fill_color, Some(color));
                                    assert_eq!(path.stroke, None);
                                    assert_eq!(path.path.bounds.min.x, 0.0);
                                    assert_eq!(path.path.bounds.min.y, -rect.size.height);
                                    assert_eq!(path.path.bounds.max.x, rect.size.width);
                                    assert_eq!(path.path.bounds.max.y, 0.0);
                                    assert_eq!(actual.primitives.len(), 2);
                                } else {
                                    assert_eq!(actual.primitives.len(), 1);
                                }
                                expected.primitives.remove(0);
                                actual
                                    .primitives
                                    .retain(|p| matches!(p, Primitive::Text(_)));
                            }
                            let vertices = |s: &Scene| {
                                crate::render::gui_vertices(
                                    &crate::tessellate_scene(s),
                                    64.0,
                                    64.0,
                                    None,
                                )
                            };
                            assert_eq!(
                                bytemuck::cast_slice::<_, u8>(&vertices(&actual)),
                                bytemuck::cast_slice::<_, u8>(&vertices(&expected))
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
#[cfg(feature = "slug")]
fn badge_uses_independent_effective_corner_constraints() {
    use mikui_vector::{PathCommand, Vec2};
    for (width, height, limit) in [
        (48.0, 22.0, 11.0),
        (22.0, 48.0, 11.0),
        (20.0, 20.0, 10.0),
        (48.0, 14.0, 7.0),
    ] {
        for (requested, effective) in [(-2.0, 0.0), (0.0, 0.0), (6.0, 6.0), (100.0, limit)] {
            let mut theme = WgpuTheme::light();
            for size in SIZES {
                // Keep the other size different so choosing its token fails.
                theme.tokens.spacing.radius_compact = if size == BadgeSize::Default {
                    requested
                } else {
                    3.0
                };
                theme.tokens.spacing.radius_tight = if size == BadgeSize::Sm {
                    requested
                } else {
                    3.0
                };
                for variant in [BadgeVariant::Default, BadgeVariant::Outline] {
                    let mut actual = scene();
                    badge(
                        &mut actual,
                        Rect::new(Point::new(8.0, 8.0), Size::new(width, height)),
                        "",
                        variant,
                        size,
                        &theme,
                    );
                    let Primitive::VectorPath(path) = &actual.primitives[0] else {
                        panic!("vector chrome")
                    };
                    let expected = [
                        Vec2::new(effective, 0.0),
                        Vec2::new(width - effective, 0.0),
                        Vec2::new(width, -effective),
                        Vec2::new(width, -(height - effective)),
                        Vec2::new(width - effective, -height),
                        Vec2::new(effective, -height),
                        Vec2::new(0.0, -(height - effective)),
                        Vec2::new(0.0, -effective),
                        Vec2::new(effective, 0.0),
                    ];
                    for (command, point) in path.path.commands.iter().zip(expected) {
                        let to = match command {
                            PathCommand::MoveTo(to)
                            | PathCommand::LineTo(to)
                            | PathCommand::CubicTo { to, .. } => *to,
                            other => panic!("unexpected contour: {other:?}"),
                        };
                        assert_eq!(
                            to, point,
                            "{variant:?}/{size:?}: radius {requested}, {width}x{height}"
                        );
                    }
                    assert_eq!(path.path.commands[9], PathCommand::Close);
                    if matches!(variant, BadgeVariant::Default) {
                        assert_eq!(path.path.commands.len(), 10);
                    }
                }
            }
        }
    }
}

#[test]
fn badge_transparent_tokens_leave_only_the_original_label() {
    let mut theme = WgpuTheme::light();
    theme.tokens.primary = Color::TRANSPARENT;
    theme.tokens.destructive = Color::TRANSPARENT;
    theme.tokens.secondary = Color::TRANSPARENT;
    theme.tokens.border = Color::TRANSPARENT;
    for variant in VARIANTS {
        for size in SIZES {
            let mut actual = scene();
            badge(&mut actual, chip(size), "v1.0", variant, size, &theme);
            let mut expected = scene();
            legacy(&mut expected, chip(size), "v1.0", variant, size, &theme);
            assert_eq!(actual.primitives.last(), expected.primitives.last());
            #[cfg(feature = "slug")]
            assert_eq!(actual.primitives.len(), 1);
            #[cfg(not(feature = "slug"))]
            assert_eq!(actual.primitives, expected.primitives);
        }
    }
}

#[test]
fn badge_unsupported_geometry_retains_original_quad_and_label() {
    for size in SIZES {
        for variant in VARIANTS {
            for rect in [
                Rect::new(Point::new(8.0, 20.0), Size::new(0.0, 22.0)),
                Rect::new(Point::new(8.0, 20.0), Size::new(-1.0, 22.0)),
                Rect::new(Point::new(f32::INFINITY, 20.0), Size::new(48.0, 22.0)),
                Rect::new(Point::new(8.0, 20.0), Size::new(48.0, f32::INFINITY)),
            ] {
                let mut actual = scene();
                let mut expected = scene();
                let theme = WgpuTheme::light();
                badge(&mut actual, rect, "x", variant, size, &theme);
                legacy(&mut expected, rect, "x", variant, size, &theme);
                assert_eq!(actual.primitives, expected.primitives);
            }
        }
        for (radius, width) in [
            (f32::INFINITY, 1.0),
            (f32::NAN, 1.0),
            (6.0, f32::INFINITY),
            (6.0, f32::NAN),
        ] {
            let mut theme = WgpuTheme::light();
            theme.tokens.spacing.radius_compact = radius;
            theme.tokens.spacing.radius_tight = radius;
            theme.tokens.spacing.stroke_width_hairline = width;
            let mut actual = scene();
            badge(
                &mut actual,
                chip(size),
                "x",
                BadgeVariant::Outline,
                size,
                &theme,
            );
            let Primitive::Quad(quad) = actual.primitives[0] else {
                panic!("quad fallback")
            };
            assert_eq!(quad.corner_radii.top_left.to_bits(), radius.to_bits());
            assert_eq!(
                quad.stroke.map(|s| s.width.to_bits()),
                (width > 0.0).then_some(width.to_bits())
            );
            assert!(matches!(actual.primitives[1], Primitive::Text(_)));
        }
    }
}

#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
#[path = "badge_gpu.rs"]
mod gpu;
