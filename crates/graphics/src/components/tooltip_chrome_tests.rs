//! Independent pre-port Quad/Text oracle, shared by both feature lanes.
use super::*;
use crate::scene::Primitive;
use crate::types::Color;

fn scene() -> Scene {
    Scene::new(Size::new(64.0, 64.0))
}

fn bubble() -> Rect {
    Rect::new(Point::new(8.0, 20.25), Size::new(48.0, 24.0))
}

fn theme() -> WgpuTheme {
    let mut theme = WgpuTheme::light();
    theme.tokens.card_fill = Color::rgb(0.0, 0.0, 1.0);
    theme.tokens.card_border = Color::rgba(1.0, 0.0, 0.0, 0.5);
    theme.tokens.surface_foreground = Color::rgb(0.0, 1.0, 0.0);
    theme.tokens.spacing.radius_compact = 6.0;
    theme
}

// Deliberately do not call tooltip or rounded_chrome here.
fn legacy(scene: &mut Scene, rect: Rect, content: &str, theme: &WgpuTheme) {
    let style = theme.tooltip_style();
    scene.quad(Quad {
        rect,
        fill: style.fill,
        corner_radii: CornerRadii::all(style.corner_radius),
        stroke: Some(Stroke {
            color: style.stroke,
            width: style.stroke_width,
        }),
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
        content: content.into(),
        style: label_style,
    });
}

#[test]
fn tooltip_chrome_preserves_text_and_legacy_triangles() {
    for mut theme in [WgpuTheme::light(), WgpuTheme::dark()] {
        for radius in [-2.0, 0.0, 6.0, 100.0] {
            for width in [0.0, 0.25, 2.0, 48.0] {
                theme.tokens.spacing.radius_compact = radius;
                theme.tokens.spacing.stroke_width_hairline = width;
                let mut actual = scene();
                tooltip(&mut actual, bubble(), "Save", &theme);
                let mut expected = scene();
                legacy(&mut expected, bubble(), "Save", &theme);
                assert_eq!(actual.primitives.len(), 2);
                assert_eq!(actual.primitives[1], expected.primitives[1]);
                #[cfg(not(feature = "slug"))]
                {
                    assert_eq!(actual.primitives, expected.primitives);
                    assert_eq!(
                        crate::tessellate_scene(&actual),
                        crate::tessellate_scene(&expected)
                    );
                }
                #[cfg(feature = "slug")]
                {
                    let Primitive::VectorPathWithBorder {
                        fill,
                        border,
                        border_color,
                    } = &actual.primitives[0]
                    else {
                        panic!("expected combined fill and inset border");
                    };
                    assert_eq!(fill.origin_px, [8.0, 20.25]);
                    assert_eq!(fill.scale_px_per_unit, 1.0);
                    assert_eq!(fill.fill_color, Some(theme.tooltip_style().fill));
                    assert_eq!(*border_color, theme.tooltip_style().stroke);
                    assert_eq!(fill.stroke, None);
                    assert!(border.commands.starts_with(&fill.path.commands));
                    assert_eq!(fill.path.bounds.min.x, 0.0);
                    assert_eq!(fill.path.bounds.max.x, 48.0);
                    assert_eq!(fill.path.bounds.min.y, -24.0);
                    assert_eq!(fill.path.bounds.max.y, 0.0);
                    // Text stays in the bitmap lane, with identical triangles.
                    actual.primitives.remove(0);
                    expected.primitives.remove(0);
                    assert_eq!(
                        crate::tessellate_scene(&actual),
                        crate::tessellate_scene(&expected)
                    );
                }
            }
        }
    }
}

#[test]
#[cfg(feature = "slug")]
fn tooltip_chrome_uses_the_effective_radius() {
    use mikui_vector::{PathCommand, Vec2};

    // Explicit expectations, independent of rounded_chrome/Card's clamp.
    // Exercise both choices of the shorter side, plus a square.
    for (width, height, limit) in [(48.0, 24.0, 12.0), (24.0, 48.0, 12.0), (20.0, 20.0, 10.0)] {
        for (requested, effective) in [(-2.0, 0.0), (0.0, 0.0), (6.0, 6.0), (100.0, limit)] {
            let mut theme = theme();
            theme.tokens.spacing.radius_compact = requested;
            let mut actual = scene();
            tooltip(
                &mut actual,
                Rect::new(Point::new(8.0, 8.0), Size::new(width, height)),
                "",
                &theme,
            );
            let Primitive::VectorPathWithBorder { fill, border, .. } = &actual.primitives[0] else {
                panic!("expected combined fill and inset border");
            };
            // These are the eight straight/arc tangent points in y-up space.
            // A fixed radius of 6 fails for negative, zero and oversized inputs.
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
            assert_eq!(fill.path.commands.len(), expected.len() + 1);
            for (command, point) in fill.path.commands.iter().zip(expected) {
                let to = match command {
                    PathCommand::MoveTo(to)
                    | PathCommand::LineTo(to)
                    | PathCommand::CubicTo { to, .. } => *to,
                    other => panic!("unexpected contour command: {other:?}"),
                };
                assert_eq!(
                    to, point,
                    "requested radius {requested}, effective {effective}, {width}x{height}"
                );
            }
            assert_eq!(fill.path.commands.last(), Some(&PathCommand::Close));
            assert!(border.commands.starts_with(&fill.path.commands));
        }
    }
}

#[test]
fn tooltip_transparency_keeps_the_text_and_no_shadow() {
    for (fill, stroke) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut theme = theme();
        if !fill {
            theme.tokens.card_fill = Color::TRANSPARENT;
        }
        if !stroke {
            theme.tokens.card_border = Color::TRANSPARENT;
        }
        let mut actual = scene();
        tooltip(&mut actual, bubble(), "", &theme);
        assert!(
            matches!(actual.primitives.last(), Some(Primitive::Text(text)) if text.content.is_empty())
        );
        assert!(!actual
            .primitives
            .iter()
            .any(|p| matches!(p, Primitive::Shadow(_))));
        #[cfg(feature = "slug")]
        {
            assert_eq!(actual.primitives.len(), 1 + usize::from(fill || stroke));
            if fill != stroke {
                assert!(matches!(actual.primitives[0], Primitive::VectorPath(_)));
            }
        }
        #[cfg(not(feature = "slug"))]
        {
            let mut expected = scene();
            legacy(&mut expected, bubble(), "", &theme);
            assert_eq!(actual.primitives, expected.primitives);
        }
    }
}

#[test]
fn tooltip_unsupported_geometry_keeps_the_original_quad_and_text() {
    for rect in [
        Rect::new(Point::new(8.0, 20.0), Size::new(0.0, 24.0)),
        Rect::new(Point::new(8.0, 20.0), Size::new(-1.0, 24.0)),
        Rect::new(Point::new(f32::INFINITY, 20.0), Size::new(48.0, 24.0)),
        Rect::new(Point::new(8.0, 20.0), Size::new(48.0, f32::INFINITY)),
    ] {
        let theme = theme();
        let mut actual = scene();
        tooltip(&mut actual, rect, "Save", &theme);
        let mut expected = scene();
        legacy(&mut expected, rect, "Save", &theme);
        assert_eq!(actual.primitives, expected.primitives);
    }
    for (radius, width) in [
        (f32::INFINITY, 1.0),
        (6.0, f32::INFINITY),
        (f32::NAN, 1.0),
        (6.0, f32::NAN),
    ] {
        let mut theme = theme();
        theme.tokens.spacing.radius_compact = radius;
        theme.tokens.spacing.stroke_width_hairline = width;
        let mut actual = scene();
        tooltip(&mut actual, bubble(), "Save", &theme);
        let Primitive::Quad(quad) = actual.primitives[0] else {
            panic!("quad fallback");
        };
        assert_eq!(quad.corner_radii.top_left.to_bits(), radius.to_bits());
        assert_eq!(quad.stroke.unwrap().width.to_bits(), width.to_bits());
        assert!(matches!(actual.primitives[1], Primitive::Text(_)));
    }
}

#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
#[path = "tooltip_gpu.rs"]
mod gpu;
