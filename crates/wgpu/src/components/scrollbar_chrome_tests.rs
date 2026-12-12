//! Independent pre-port Quad oracle; no production rounded path builders.
use super::*;
use crate::theme::WgpuTheme;
use crate::types::{Color, Point, Primitive, Size};

fn scene() -> Scene {
    Scene::new(Size::new(64.0, 64.0))
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::new(Point::new(x, y), Size::new(width, height))
}

fn legacy(scene: &mut Scene, track: Rect, thumb: Rect, style: &ScrollbarStyle) {
    scene.quad(Quad {
        rect: track,
        fill: style.track_fill,
        corner_radii: CornerRadii::all(track.size.width * 0.5),
        stroke: None,
    });
    scene.quad(Quad {
        rect: thumb,
        fill: style.thumb_fill,
        corner_radii: CornerRadii::all(thumb.size.width * 0.5),
        stroke: None,
    });
}

fn pair(track: Rect, thumb: Rect, style: &ScrollbarStyle) -> (Scene, Scene) {
    let (mut actual, mut expected) = (scene(), scene());
    scrollbar(&mut actual, track, thumb, style);
    legacy(&mut expected, track, thumb, style);
    assert!(actual.animations.is_empty());
    (actual, expected)
}

fn styles() -> Vec<ScrollbarStyle> {
    let light = WgpuTheme::light().scrollbar();
    vec![
        light,
        WgpuTheme::dark().scrollbar(),
        ScrollbarStyle {
            track_fill: Color::rgb(0.0, 0.0, 1.0),
            thumb_fill: Color::rgb(0.0, 1.0, 0.0),
            ..light
        },
        ScrollbarStyle {
            track_fill: Color::rgba(0.0, 0.0, 1.0, 0.6),
            thumb_fill: Color::rgba(0.0, 1.0, 0.0, 0.6),
            ..light
        },
        ScrollbarStyle {
            thumb_fill: Color::TRANSPARENT,
            ..light
        },
        ScrollbarStyle {
            track_fill: Color::rgb(1.0, 0.0, 0.0),
            thumb_fill: Color::rgba(0.0, 1.0, 0.0, -0.5),
            ..light
        },
    ]
}

fn geometries() -> Vec<(&'static str, Rect, Rect)> {
    vec![
        (
            "top",
            rect(40.0, 8.0, 8.0, 48.0),
            rect(40.0, 8.0, 8.0, 16.0),
        ),
        (
            "middle",
            rect(40.0, 8.0, 8.0, 48.0),
            rect(40.0, 24.0, 8.0, 16.0),
        ),
        (
            "bottom",
            rect(40.0, 8.0, 8.0, 48.0),
            rect(40.0, 40.0, 8.0, 16.0),
        ),
        (
            "full",
            rect(40.0, 8.0, 8.0, 48.0),
            rect(40.0, 8.0, 8.0, 48.0),
        ),
        (
            "wide",
            rect(8.0, 8.0, 48.0, 24.0),
            rect(16.0, 12.0, 24.0, 8.0),
        ),
        (
            "different",
            rect(8.0, 8.0, 12.0, 48.0),
            rect(10.0, 20.0, 4.0, 16.0),
        ),
        (
            "tiny-track",
            rect(8.0, 8.0, 0.001, 24.0),
            rect(24.0, 8.0, 8.0, 16.0),
        ),
        (
            "tiny-thumb",
            rect(8.0, 8.0, 8.0, 48.0),
            rect(24.0, 8.0, 24.0, 0.001),
        ),
        (
            "zero-track",
            rect(8.0, 8.0, 0.0, 24.0),
            rect(24.0, 8.0, 8.0, 16.0),
        ),
        (
            "zero-thumb",
            rect(8.0, 8.0, 8.0, 48.0),
            rect(24.0, 8.0, 8.0, 0.0),
        ),
        (
            "negative-track",
            rect(8.0, 8.0, -1.0, 24.0),
            rect(24.0, 8.0, 8.0, 16.0),
        ),
        (
            "negative-thumb",
            rect(8.0, 8.0, 8.0, 48.0),
            rect(24.0, 8.0, 8.0, -1.0),
        ),
        (
            "subpixel",
            rect(40.25, 8.5, 7.5, 47.0),
            rect(41.25, 20.5, 5.5, 13.0),
        ),
        (
            "offscreen",
            rect(-4.0, -8.0, 12.0, 48.0),
            rect(-2.0, -4.0, 8.0, 20.0),
        ),
    ]
}

fn vertices(scene: &Scene) -> Vec<u8> {
    bytemuck::cast_slice(&crate::render::gui_vertices(
        &crate::tessellate_scene(scene),
        64.0,
        64.0,
        None,
    ))
    .to_vec()
}

// Primitive's float equality cannot distinguish signed zero and rejects NaNs.
// Compare every authored Quad field by bits for the exact fallback contract.
fn assert_quad_bits(actual: &Primitive, expected: &Primitive) {
    let fields = |primitive: &Primitive| {
        let Primitive::Quad(q) = primitive else {
            panic!("original Quad required")
        };
        assert_eq!(q.stroke, None);
        [
            q.rect.origin.x,
            q.rect.origin.y,
            q.rect.size.width,
            q.rect.size.height,
            q.fill.r,
            q.fill.g,
            q.fill.b,
            q.fill.a,
            q.corner_radii.top_left,
            q.corner_radii.top_right,
            q.corner_radii.bottom_right,
            q.corner_radii.bottom_left,
        ]
        .map(f32::to_bits)
    };
    assert_eq!(fields(actual), fields(expected));
}

#[test]
fn scrollbar_exact_bitmap_or_independently_routed_track_and_thumb() {
    for style in styles() {
        for (name, track, thumb) in geometries() {
            let (actual, expected) = pair(track, thumb, &style);
            assert_eq!(actual.primitives.len(), 2, "{name}");
            #[cfg(not(feature = "slug"))]
            {
                assert_eq!(actual.primitives, expected.primitives, "{name}");
                for (p, old) in actual.primitives.iter().zip(&expected.primitives) {
                    assert_quad_bits(p, old);
                }
                assert_eq!(vertices(&actual), vertices(&expected), "{name}");
            }
            #[cfg(feature = "slug")]
            for (p, old) in actual.primitives.iter().zip(&expected.primitives) {
                let Primitive::Quad(q) = old else {
                    panic!("oracle Quad")
                };
                if q.fill.a > 0.0 && q.rect.size.width > 0.0 && q.rect.size.height > 0.0 {
                    assert_path(p, q);
                } else {
                    assert_eq!(p, old, "invisible/unsupported {name}");
                    assert_quad_bits(p, old);
                }
            }
        }
    }
}

#[cfg(feature = "slug")]
fn assert_path(primitive: &Primitive, quad: &Quad) {
    use mikui_vector2d::{Affine2, Bounds, FillRule, PathCommand as C, Vec2 as V};
    let Primitive::VectorPath(path) = primitive else {
        panic!("visible supported path: {primitive:?}")
    };
    let w = quad.rect.size.width;
    let h = quad.rect.size.height;
    let r = w.min(h) * 0.5;
    let k = r * 0.552_284_8;
    assert_eq!(path.origin_px, [quad.rect.origin.x, quad.rect.origin.y]);
    assert_eq!(path.scale_px_per_unit, 1.0);
    assert_eq!(path.fill_color, Some(quad.fill));
    assert_eq!(path.stroke_color, quad.fill);
    assert_eq!(path.stroke, None);
    assert_eq!(path.path.transform, Affine2::IDENTITY);
    assert_eq!(path.path.fill, FillRule::NonZero);
    assert_eq!(
        path.path.bounds,
        Bounds::new(V::new(0.0, -h), V::new(w, 0.0))
    );
    // All four arcs, separate tangent endpoints even for very short sides.
    assert_eq!(
        path.path.commands,
        vec![
            C::MoveTo(V::new(r, 0.0)),
            C::LineTo(V::new(w - r, 0.0)),
            C::CubicTo {
                control1: V::new(w - r + k, 0.0),
                control2: V::new(w, -(r - k)),
                to: V::new(w, -r)
            },
            C::LineTo(V::new(w, -(h - r))),
            C::CubicTo {
                control1: V::new(w, -(h - r + k)),
                control2: V::new(w - r + k, -h),
                to: V::new(w - r, -h)
            },
            C::LineTo(V::new(r, -h)),
            C::CubicTo {
                control1: V::new(r - k, -h),
                control2: V::new(0.0, -(h - r + k)),
                to: V::new(0.0, -(h - r))
            },
            C::LineTo(V::new(0.0, -r)),
            C::CubicTo {
                control1: V::new(0.0, -(r - k)),
                control2: V::new(r - k, 0.0),
                to: V::new(r, 0.0)
            },
            C::Close,
        ]
    );
}

#[test]
fn scrollbar_invalid_endpoint_retains_original_quad_without_suppressing_its_sibling() {
    let good = rect(24.0, 8.0, 8.0, 32.0);
    let style = styles()[2];
    for invalid in [
        rect(8.0, 8.0, f32::NAN, 24.0),
        rect(8.0, 8.0, f32::from_bits(0x7fc0_0042), 24.0),
        rect(8.0, -0.0, -0.0, 24.0),
        rect(8.0, 8.0, 8.0, f32::INFINITY),
        rect(8.0, 8.0, f32::NEG_INFINITY, 24.0),
        rect(f32::NAN, 8.0, 8.0, 24.0),
        rect(8.0, f32::INFINITY, 8.0, 24.0),
        rect(8.0, 8.0, 0.0, 0.0),
        rect(8.0, 8.0, 8.0, -1.0),
    ] {
        for (track, thumb, index) in [(invalid, good, 0), (good, invalid, 1)] {
            let (actual, expected) = pair(track, thumb, &style);
            assert_eq!(actual.primitives.len(), 2);
            assert_quad_bits(&actual.primitives[index], &expected.primitives[index]);
            #[cfg(not(feature = "slug"))]
            assert_quad_bits(
                &actual.primitives[1 - index],
                &expected.primitives[1 - index],
            );
            assert_eq!(
                format!("{:?}", actual.primitives[index]),
                format!("{:?}", expected.primitives[index])
            );
            #[cfg(feature = "slug")]
            {
                let Primitive::Quad(q) = &expected.primitives[1 - index] else {
                    panic!("oracle")
                };
                assert_path(&actual.primitives[1 - index], q);
            }
            #[cfg(not(feature = "slug"))]
            assert_eq!(
                format!("{:?}", actual.primitives),
                format!("{:?}", expected.primitives)
            );
        }
    }
}

#[test]
fn scrollbar_authored_invisible_paints_keep_exact_quads_and_vertices() {
    for alpha in [0.0, -0.0, -0.5, f32::NAN, f32::from_bits(0x7fc0_0042)] {
        let style = ScrollbarStyle {
            track_fill: Color::rgba(0.9, 0.3, 0.1, alpha),
            thumb_fill: Color::rgba(0.1, 0.4, 0.9, alpha),
            ..WgpuTheme::light().scrollbar()
        };
        let (actual, expected) = pair(
            rect(8.0, 8.0, 8.0, 48.0),
            rect(8.0, 16.0, 8.0, 24.0),
            &style,
        );
        assert_eq!(
            format!("{:?}", actual.primitives),
            format!("{:?}", expected.primitives)
        );
        for (p, old) in actual.primitives.iter().zip(&expected.primitives) {
            assert_quad_bits(p, old);
        }
        assert_eq!(vertices(&actual), vertices(&expected));
    }
}

#[test]
fn scrollbar_scroll_area_caller_keeps_state_regions_and_paint_order() {
    use crate::components::{scroll_area, scroll_area_regions};
    use crate::scroll::ScrollState;
    for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
        let style = theme.scrollbar();
        for height in [12.0, 24.0, 48.0] {
            let viewport = rect(8.0, 8.0, 48.0, height);
            for content in [height, height + 1.0, 200.0, 10000.0] {
                for offset in [-1.0, 0.0, 12.0, 10000.0] {
                    let mut state = ScrollState::new(content, height);
                    state.scroll_to(offset);
                    let before = format!("{state:?}");
                    let expected_regions =
                        scroll_area_regions(viewport, 8.0, 7.0, &state, style.min_thumb_len);
                    let mut actual = scene();
                    let regions = scroll_area(&mut actual, viewport, 8.0, 7.0, &state, &style);
                    assert_eq!(regions, expected_regions);
                    assert_eq!(regions.viewport_rect, viewport);
                    assert_eq!(
                        format!("{state:?}"),
                        before,
                        "paint cannot change scroll state"
                    );
                    let mut old = scene();
                    legacy(&mut old, regions.track_rect, regions.thumb_rect, &style);
                    assert_eq!(
                        actual.primitives[0], old.primitives[0],
                        "transparent track retains exact geometry/order"
                    );
                    #[cfg(feature = "slug")]
                    {
                        let Primitive::Quad(q) = &old.primitives[1] else {
                            panic!("oracle")
                        };
                        assert_path(&actual.primitives[1], q);
                    }
                    #[cfg(not(feature = "slug"))]
                    {
                        assert_eq!(actual.primitives, old.primitives);
                        assert_eq!(vertices(&actual), vertices(&old));
                    }
                }
            }
        }
    }
}

#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
#[path = "scrollbar_gpu.rs"]
mod gpu;
