//! Independent pre-port quad oracle; runs in both Slug and bitmap builds.
use super::*;
use crate::theme::WgpuTheme;
use crate::types::Color;
#[cfg(feature = "slug")]
use crate::types::Primitive;

fn rect() -> Rect {
    Rect::new(Point::new(8.0, 20.25), Size::new(48.0, 24.0))
}

fn scene() -> Scene {
    Scene::new(Size::new(64.0, 64.0))
}

// Keep this independent of emit_rounded_chrome and toggle's thumb calculation:
// inside the border, centred, then moved by the measured share of the thumb.
fn legacy(checked: bool, style: &ToggleStyle) -> Scene {
    legacy_at(rect(), checked, style)
}

fn legacy_thumb(rect: Rect, checked: bool, style: &ToggleStyle) -> Rect {
    let size = style.thumb_size;
    let travel = mikui_style::measured::shadcn_nova::switch::thumb_translation(false, checked).x;
    Rect::new(
        Point::new(
            rect.origin.x + style.track_stroke_width + travel.fraction * size + travel.px,
            rect.origin.y + (rect.size.height - size) * 0.5,
        ),
        Size::new(size, size),
    )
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
    scene.quad(Quad {
        rect: legacy_thumb(rect, checked, style),
        fill: if checked {
            style.on_thumb_fill
        } else {
            style.off_thumb_fill
        },
        corner_radii: CornerRadii::all(style.thumb_size * 0.5),
        stroke: None,
    });
    scene
}

fn hit(rect: Rect, style: &ToggleStyle) -> Rect {
    let out = style.hit_outset;
    Rect::new(
        Point::new(rect.origin.x - out.left, rect.origin.y - out.top),
        Size::new(
            rect.size.width + out.left + out.right,
            rect.size.height + out.top + out.bottom,
        ),
    )
}

fn style() -> ToggleStyle {
    let mut style = WgpuTheme::default().toggle();
    style.off_fill = Color::rgb(0.0, 0.0, 1.0);
    style.on_fill = Color::rgb(0.0, 1.0, 0.0);
    style.track_stroke = Color::rgba(1.0, 0.0, 0.0, 0.5);
    style.track_stroke_width = 3.0;
    style.off_thumb_fill = Color::rgb(1.0, 1.0, 1.0);
    style.on_thumb_fill = Color::rgb(1.0, 1.0, 1.0);
    style.thumb_size = 18.0;
    style
}

#[test]
fn toggle_chrome_preserves_regions_and_legacy_geometry() {
    for checked in [false, true] {
        for thumb_size in [2.0, 12.0, 18.0, 30.0] {
            for stroke_width in [0.0, 0.25, 2.0, 48.0] {
                let mut style = style();
                style.thumb_size = thumb_size;
                style.track_stroke_width = stroke_width;
                let mut actual = scene();
                let regions = toggle(&mut actual, rect(), checked, &style);
                let legacy = legacy(checked, &style);
                // The track paints before the thumb, as the authored quad.
                assert_eq!(actual.primitives[0], legacy.primitives[0]);
                assert_eq!(regions.track_rect, rect());
                assert_eq!(regions.thumb_rect, legacy_thumb(rect(), checked, &style));
                assert_eq!(regions.hit_rect, hit(rect(), &style));
                assert_eq!(regions.label_rect, None);
                assert_eq!(actual.primitives.len(), 2);
                #[cfg(not(feature = "slug"))]
                {
                    assert_eq!(actual.primitives, legacy.primitives);
                    assert_eq!(
                        crate::tessellate_scene(&actual),
                        crate::tessellate_scene(&legacy)
                    );
                }
                #[cfg(feature = "slug")]
                {
                    use mikui_vector::{Affine2, Bounds, FillRule, PathCommand, Vec2};
                    let Primitive::Quad(expected) = &legacy.primitives[1] else {
                        unreachable!()
                    };
                    let Primitive::VectorPath(thumb) = &actual.primitives[1] else {
                        panic!("expected a filled path: {:?}", actual.primitives[1]);
                    };
                    assert_eq!(
                        thumb.origin_px,
                        [expected.rect.origin.x, expected.rect.origin.y]
                    );
                    assert_eq!(thumb.scale_px_per_unit, 1.0);
                    assert_eq!(thumb.fill_color, Some(expected.fill));
                    assert_eq!(thumb.stroke, None);
                    assert_eq!(
                        thumb.path.bounds,
                        Bounds::new(Vec2::new(0.0, -thumb_size), Vec2::new(thumb_size, 0.0))
                    );
                    assert_eq!(thumb.path.transform, Affine2::IDENTITY);
                    assert_eq!(thumb.path.fill, FillRule::NonZero);
                    assert_eq!(
                        thumb
                            .path
                            .commands
                            .iter()
                            .filter(|c| matches!(c, PathCommand::CubicTo { .. }))
                            .count(),
                        4
                    );
                }
            }
        }
    }
}

#[test]
fn toggle_chrome_handles_transparent_track_and_collapsed_thumb() {
    let mut style = style();
    style.on_fill = Color::TRANSPARENT;
    style.track_stroke = Color::TRANSPARENT;
    style.thumb_size = 0.0;
    let mut actual = scene();
    let regions = toggle(&mut actual, rect(), true, &style);
    assert_eq!(regions.thumb_rect, legacy_thumb(rect(), true, &style));
    assert_eq!(regions.hit_rect, hit(rect(), &style));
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
            let mut style = theme.toggle();
            // A visible border; the measured one is transparent at rest.
            style.track_stroke = style.invalid_stroke;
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
                assert_eq!(regions.hit_rect, hit(bounds, &style));
                assert_eq!(regions.thumb_rect, legacy_thumb(bounds, checked, &style));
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

/// The measured border is transparent at rest: a whole-pixel track is then one
/// filled path, at the box the quad has.
#[cfg(feature = "slug")]
#[test]
fn toggle_whole_pixel_track_without_a_border_is_a_filled_path() {
    let style = WgpuTheme::default().toggle();
    let bounds = Rect::new(Point::new(8.0, 20.0), Size::new(24.0, 14.0));
    let mut actual = scene();
    toggle(&mut actual, bounds, false, &style);
    let Primitive::VectorPath(track) = &actual.primitives[0] else {
        panic!("expected a filled path: {:?}", actual.primitives[0]);
    };
    assert_eq!(track.origin_px, [8.0, 20.0]);
    assert_eq!(track.fill_color, Some(style.off_fill));
}

#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
#[path = "toggle_gpu.rs"]
mod gpu;
