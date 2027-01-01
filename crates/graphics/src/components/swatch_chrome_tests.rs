//! Independent pre-port quad oracle, shared by bitmap and Slug checks.
use super::*;
use crate::scene::Primitive;
use crate::types::{Point, Size};

fn rect() -> Rect {
    Rect::new(Point::new(8.25, 16.25), Size::new(48.0, 32.0))
}

fn scene() -> Scene {
    Scene::new(Size::new(64.0, 64.0))
}

fn style() -> SwatchStyle {
    SwatchStyle {
        corner_radius: 8.0,
        stroke: Color::rgba(1.0, 0.0, 0.0, 0.5),
        stroke_width: 2.0,
    }
}

fn fill() -> Color {
    Color::rgba(0.0, 0.0, 1.0, 0.6)
}

// Deliberately independent of the rounded-chrome helper.
#[cfg(any(not(feature = "slug"), feature = "gpu-tests"))]
fn legacy(rect: Rect, fill: Color, style: SwatchStyle) -> Scene {
    let mut scene = scene();
    scene.quad(Quad {
        rect,
        fill,
        corner_radii: CornerRadii::all(style.corner_radius),
        stroke: Some(Stroke {
            color: style.stroke,
            width: style.stroke_width,
        }),
    });
    scene
}

#[test]
fn swatch_chrome_preserves_bitmap_and_uses_local_inset_paths() {
    for size in [
        Size::new(14.0, 14.0),
        Size::new(48.0, 32.0),
        Size::new(1.0, 3.0),
    ] {
        for radius in [-1.0, 0.0, 3.0, 100.0] {
            for stroke_width in [0.0, 0.25, 2.0, 100.0] {
                let rect = Rect::new(Point::new(8.25, 16.25), size);
                let style = SwatchStyle {
                    corner_radius: radius,
                    stroke_width,
                    ..style()
                };
                let mut actual = scene();
                swatch(&mut actual, rect, fill(), style);
                assert_eq!(actual.primitives.len(), 1);
                #[cfg(not(feature = "slug"))]
                {
                    let expected = legacy(rect, fill(), style);
                    assert_eq!(actual.primitives, expected.primitives);
                    assert_eq!(
                        crate::tessellate_scene(&actual),
                        crate::tessellate_scene(&expected)
                    );
                }
                #[cfg(feature = "slug")]
                {
                    use super::super::card::{rounded_rect_border_path, rounded_rect_path};
                    use mikui_vector::{Affine2, Bounds, FillRule, Vec2};
                    let Primitive::VectorPathWithBorder {
                        fill: placed,
                        border,
                        border_color,
                    } = &actual.primitives[0]
                    else {
                        panic!("expected combined fill and inset border");
                    };
                    let radius = radius.max(0.0).min(size.width.min(size.height) * 0.5);
                    let inset = stroke_width.max(1.0).min(size.width.min(size.height) * 0.5);
                    assert_eq!(
                        placed.path,
                        rounded_rect_path(size.width, size.height, radius)
                    );
                    assert_eq!(
                        *border,
                        rounded_rect_border_path(size.width, size.height, radius, inset)
                    );
                    assert_eq!(placed.origin_px, [8.25, 16.25]);
                    assert_eq!(placed.scale_px_per_unit, 1.0);
                    assert_eq!(placed.fill_color, Some(fill()));
                    assert_eq!(placed.stroke, None);
                    assert_eq!(*border_color, style.stroke);
                    for path in [placed.path.as_ref(), border.as_ref()] {
                        assert_eq!(
                            path.bounds,
                            Bounds::new(Vec2::new(0.0, -size.height), Vec2::new(size.width, 0.0))
                        );
                        assert_eq!(path.transform, Affine2::IDENTITY);
                        assert_eq!(path.fill, FillRule::NonZero);
                    }
                }
            }
        }
    }
}

#[test]
fn swatch_chrome_transparent_fill_border_and_degenerate_rects() {
    for fill in [fill(), Color::TRANSPARENT] {
        for stroke in [style().stroke, Color::TRANSPARENT] {
            let style = SwatchStyle { stroke, ..style() };
            let mut actual = scene();
            swatch(&mut actual, rect(), fill, style);
            #[cfg(not(feature = "slug"))]
            assert_eq!(actual.primitives, legacy(rect(), fill, style).primitives);
            #[cfg(feature = "slug")]
            match (fill.a > 0.0, stroke.a > 0.0) {
                (true, true) => assert!(matches!(
                    actual.primitives.as_slice(),
                    [Primitive::VectorPathWithBorder { .. }]
                )),
                (false, false) => assert!(actual.primitives.is_empty()),
                _ => {
                    let [Primitive::VectorPath(path)] = actual.primitives.as_slice() else {
                        panic!("expected fill or border only")
                    };
                    assert_eq!(
                        path.fill_color,
                        Some(if fill.a > 0.0 { fill } else { stroke })
                    );
                    assert_eq!(path.stroke, None);
                }
            }
        }
    }
    for size in [
        Size::new(0.0, 14.0),
        Size::new(14.0, 0.0),
        Size::new(-1.0, 14.0),
        Size::new(f32::NAN, 14.0),
        Size::new(14.0, f32::INFINITY),
    ] {
        let rect = Rect::new(Point::new(8.25, 16.25), size);
        let mut actual = scene();
        swatch(&mut actual, rect, fill(), style());
        #[cfg(feature = "slug")]
        assert!(actual.primitives.is_empty());
        #[cfg(not(feature = "slug"))]
        assert_eq!(actual.primitives.len(), 1);
    }
}

#[test]
fn swatch_chrome_preserves_surrounding_paint_order() {
    let mut actual = scene();
    let marker = Quad {
        rect: rect(),
        fill: Color::rgb(0.0, 1.0, 0.0),
        corner_radii: CornerRadii::all(0.0),
        stroke: None,
    };
    actual.quad(marker);
    swatch(&mut actual, rect(), fill(), style());
    actual.quad(marker);
    assert_eq!(actual.primitives.len(), 3);
    assert_eq!(actual.primitives[0], Primitive::Quad(marker));
    assert_eq!(actual.primitives[2], Primitive::Quad(marker));
}

#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
#[path = "swatch_gpu.rs"]
mod gpu;
