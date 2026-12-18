//! Independent pre-port quad oracle; runs in both Slug and bitmap builds.
use super::*;
use crate::theme::WgpuTheme;
use crate::types::{Color, Primitive};

fn rect() -> Rect {
    Rect::new(Point::new(8.0, 20.25), Size::new(48.0, 24.0))
}

fn scene() -> Scene {
    Scene::new(Size::new(64.0, 64.0))
}

// Keep this independent of emit_rounded_chrome and toggle's thumb calculation.
fn legacy(checked: bool, style: &ToggleStyle) -> Scene {
    legacy_at(rect(), checked, style)
}

fn legacy_at(rect: Rect, checked: bool, style: &ToggleStyle) -> Scene {
    let mut scene = scene();
    scene.quad(Quad {
        rect,
        fill: if checked {
            style.on_fill
        } else {
            style.off_fill
        },
        corner_radii: CornerRadii::all(rect.size.height * 0.5),
        stroke: Some(Stroke {
            color: style.track_stroke,
            width: style.track_stroke_width,
        }),
    });
    let diameter = (rect.size.height - 2.0 * style.thumb_inset).max(0.0);
    scene.quad(Quad {
        rect: Rect::new(
            Point::new(
                if checked {
                    rect.width_end() - diameter - style.thumb_inset
                } else {
                    rect.origin.x + style.thumb_inset
                },
                rect.origin.y + style.thumb_inset,
            ),
            Size::new(diameter, diameter),
        ),
        fill: style.thumb_fill,
        corner_radii: CornerRadii::all(diameter * 0.5),
        stroke: Some(Stroke {
            color: style.thumb_stroke,
            width: 1.0,
        }),
    });
    scene
}

fn style() -> ToggleStyle {
    let mut style = WgpuTheme::default().toggle();
    style.off_fill = Color::rgb(0.0, 0.0, 1.0);
    style.on_fill = Color::rgb(0.0, 1.0, 0.0);
    style.track_stroke = Color::rgba(1.0, 0.0, 0.0, 0.5);
    style.track_stroke_width = 0.25;
    style.thumb_fill = Color::rgb(1.0, 1.0, 1.0);
    style.thumb_stroke = Color::rgb(1.0, 0.0, 0.0);
    style.thumb_inset = 3.0;
    style
}

#[test]
fn toggle_chrome_preserves_regions_and_legacy_geometry() {
    for checked in [false, true] {
        for inset in [0.0, 3.0, 10.0, 11.5] {
            for stroke_width in [0.0, 0.25, 2.0, 48.0] {
                let mut style = style();
                style.thumb_inset = inset;
                style.track_stroke_width = stroke_width;
                let mut actual = scene();
                let regions = toggle(&mut actual, rect(), checked, &style);
                let legacy = legacy(checked, &style);
                assert_eq!(actual.primitives[0], legacy.primitives[0]);
                let Primitive::Quad(thumb) = &legacy.primitives[1] else {
                    unreachable!()
                };
                assert_eq!(regions.track_rect, rect());
                assert_eq!(regions.thumb_rect, thumb.rect);
                assert_eq!(regions.hit_rect, rect().expand(style.hit_padding));
                assert_eq!(regions.label_rect, None);
                #[cfg(not(feature = "slug"))]
                {
                    assert_eq!(actual.primitives, legacy.primitives);
                    assert_eq!(
                        crate::tessellate_scene(&actual),
                        crate::tessellate_scene(&legacy)
                    );
                }
                #[cfg(feature = "slug")]
                for (actual, expected) in actual.primitives.iter().zip(&legacy.primitives).skip(1) {
                    use mikui_vector2d::{Affine2, Bounds, FillRule, PathCommand, Vec2};
                    let Primitive::Quad(expected) = expected else {
                        unreachable!()
                    };
                    let Primitive::VectorPathWithBorder {
                        fill,
                        border,
                        border_color,
                    } = actual
                    else {
                        panic!("expected combined fill and inset border: {actual:?}");
                    };
                    assert_eq!(
                        fill.origin_px,
                        [expected.rect.origin.x, expected.rect.origin.y]
                    );
                    assert_eq!(fill.scale_px_per_unit, 1.0);
                    assert_eq!(fill.fill_color, Some(expected.fill));
                    assert_eq!(fill.stroke, None);
                    assert_eq!(*border_color, expected.stroke.unwrap().color);
                    let bounds = Bounds::new(
                        Vec2::new(0.0, -expected.rect.size.height),
                        Vec2::new(expected.rect.size.width, 0.0),
                    );
                    for path in [fill.path.as_ref(), border] {
                        assert_eq!(path.bounds, bounds);
                        assert_eq!(path.transform, Affine2::IDENTITY);
                        assert_eq!(path.fill, FillRule::NonZero);
                    }
                    assert_eq!(
                        fill.path
                            .commands
                            .iter()
                            .filter(|c| matches!(c, PathCommand::CubicTo { .. }))
                            .count(),
                        4
                    );
                    assert!(border.commands.starts_with(&fill.path.commands));
                    let inset = expected
                        .stroke
                        .unwrap()
                        .width
                        .max(1.0)
                        .min(expected.rect.size.width.min(expected.rect.size.height) * 0.5);
                    let inner_points: Vec<_> = border.commands[fill.path.commands.len()..]
                        .iter()
                        .filter_map(|command| match command {
                            PathCommand::MoveTo(p)
                            | PathCommand::LineTo(p)
                            | PathCommand::CubicTo { to: p, .. } => Some(*p),
                            _ => None,
                        })
                        .collect();
                    let x_min = inner_points
                        .iter()
                        .map(|p| p.x)
                        .fold(f32::INFINITY, f32::min);
                    let x_max = inner_points
                        .iter()
                        .map(|p| p.x)
                        .fold(f32::NEG_INFINITY, f32::max);
                    let y_min = inner_points
                        .iter()
                        .map(|p| p.y)
                        .fold(f32::INFINITY, f32::min);
                    let y_max = inner_points
                        .iter()
                        .map(|p| p.y)
                        .fold(f32::NEG_INFINITY, f32::max);
                    assert_eq!([x_min, x_max], [inset, expected.rect.size.width - inset]);
                    assert_eq!([y_min, y_max], [-expected.rect.size.height + inset, -inset]);
                    // The inner contour remains present when it collapses to zero area.
                    assert_eq!(
                        border
                            .commands
                            .iter()
                            .filter(|c| matches!(c, PathCommand::Close))
                            .count(),
                        2
                    );
                }
                assert_eq!(actual.primitives.len(), 2);
            }
        }
    }
}

#[test]
fn toggle_chrome_handles_transparent_track_and_collapsed_thumb() {
    let mut style = style();
    style.on_fill = Color::TRANSPARENT;
    style.track_stroke = Color::TRANSPARENT;
    style.thumb_inset = 12.0;
    let mut actual = scene();
    let regions = toggle(&mut actual, rect(), true, &style);
    assert_eq!(
        regions.thumb_rect,
        Rect::new(Point::new(44.0, 32.25), Size::new(0.0, 0.0))
    );
    assert_eq!(regions.hit_rect, rect().expand(style.hit_padding));
    #[cfg(feature = "slug")]
    assert_eq!(
        actual.primitives,
        vec![legacy(true, &style).primitives[0].clone()]
    );
    #[cfg(not(feature = "slug"))]
    assert_eq!(actual.primitives, legacy(true, &style).primitives);
}

#[test]
fn toggle_whole_pixel_track_preserves_authored_paint_and_fallbacks() {
    for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
        for checked in [false, true] {
            let style = theme.toggle();
            let whole = Rect::new(Point::new(8.0, 20.0), Size::new(48.0, 24.0));
            let mut invisible = style;
            invisible.on_fill = Color::TRANSPARENT;
            invisible.off_fill = Color::TRANSPARENT;
            invisible.track_stroke = Color::TRANSPARENT;
            for (bounds, style, eligible) in [
                (whole, style, true),
                (rect(), style, false),
                (whole, invisible, false),
                (Rect::new(whole.origin, Size::new(0.5, 24.0)), style, false),
            ] {
                let mut actual = scene();
                let regions = toggle(&mut actual, bounds, checked, &style);
                let old = legacy_at(bounds, checked, &style);
                assert_eq!(regions.track_rect, bounds);
                assert_eq!(regions.hit_rect, bounds.expand(style.hit_padding));
                let Primitive::Quad(thumb) = old.primitives[1] else {
                    unreachable!()
                };
                assert_eq!(regions.thumb_rect, thumb.rect);
                if cfg!(feature = "slug") && eligible {
                    #[cfg(feature = "slug")]
                    {
                        let Primitive::VectorPathWithBorder {
                            fill, border_color, ..
                        } = &actual.primitives[0]
                        else {
                            panic!("expected combined track paint before the thumb");
                        };
                        let Primitive::Quad(track) = old.primitives[0] else {
                            unreachable!()
                        };
                        assert_eq!(fill.origin_px, [bounds.origin.x, bounds.origin.y]);
                        assert_eq!(fill.fill_color, Some(track.fill));
                        assert_eq!(*border_color, style.track_stroke);
                    }
                } else {
                    assert_eq!(actual.primitives[0], old.primitives[0]);
                }
                #[cfg(not(feature = "slug"))]
                assert_eq!(actual.primitives, old.primitives);
            }
        }
    }
}

#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
#[path = "toggle_gpu.rs"]
mod gpu;
