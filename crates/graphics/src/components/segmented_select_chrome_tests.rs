//! Independent pre-port Quad/Text and hit-region oracle for #281.
use super::*;
use crate::scene::Primitive;
use crate::theme::WgpuTheme;
use crate::types::Color;

fn legacy<T>(
    scene: &mut Scene,
    layout: &mut PanelLayout<T>,
    rect: Rect,
    labels: &[&str],
    selected: usize,
    style: &SegmentedStyle,
    to_target: impl Fn(usize) -> T,
) -> Vec<Rect> {
    if labels.is_empty() {
        return Vec::new();
    }

    scene.quad(Quad {
        rect,
        fill: style.track_fill,
        corner_radii: CornerRadii::all(style.track_corner_radius),
        stroke: Some(Stroke {
            color: style.track_stroke,
            width: style.track_stroke_width,
        }),
    });

    let count = labels.len();
    let segment_width = rect.size.width / count as f32;

    if selected < count {
        let inset = style.highlight_inset;
        let highlight_rect = Rect::new(
            Point::new(
                rect.origin.x + segment_width * selected as f32 + inset,
                rect.origin.y + inset,
            ),
            Size::new(
                (segment_width - inset * 2.0).max(0.0),
                (rect.size.height - inset * 2.0).max(0.0),
            ),
        );
        scene.quad(Quad {
            rect: highlight_rect,
            fill: style.highlight_fill,
            corner_radii: CornerRadii::all(style.segment_corner_radius),
            stroke: None,
        });
    }

    let label_height = style.label_style.line_height_px;
    let mut rects = Vec::with_capacity(count);
    for (index, label_text) in labels.iter().enumerate() {
        let segment_rect = Rect::new(
            Point::new(rect.origin.x + segment_width * index as f32, rect.origin.y),
            Size::new(segment_width, rect.size.height),
        );
        let label_color = if index == selected {
            style.label_active
        } else {
            style.label_idle
        };
        let label_rect = Rect::new(
            Point::new(
                segment_rect.origin.x,
                segment_rect.origin.y + (segment_rect.size.height - label_height) * 0.5,
            ),
            Size::new(segment_rect.size.width, label_height),
        );
        label(
            scene,
            label_rect,
            *label_text,
            TextStyle {
                align: TextAlign::Center,
                color: label_color,
                ..style.label_style
            },
        );
        layout.hit_regions.push(HitRegion {
            rect: segment_rect,
            target: to_target(index),
        });
        rects.push(segment_rect);
    }
    rects
}

fn scene() -> Scene {
    Scene::new(Size::new(64.0, 64.0))
}

fn rect(width: f32, height: f32) -> Rect {
    Rect::new(Point::new(8.0, 8.0), Size::new(width, height))
}

fn pair(rect: Rect, labels: &[&str], selected: usize, style: &SegmentedStyle) -> (Scene, Scene) {
    let (mut actual, mut expected) = (scene(), scene());
    let (mut layout, mut old_layout) = (PanelLayout::default(), PanelLayout::default());
    let rects = segmented_select(
        &mut actual,
        &mut layout,
        rect,
        labels,
        selected,
        style,
        |i| i,
    );
    let old_rects = legacy(
        &mut expected,
        &mut old_layout,
        rect,
        labels,
        selected,
        style,
        |i| i,
    );
    assert_eq!(rects, old_rects);
    assert_eq!(layout.hit_regions.len(), labels.len());
    for (a, b) in layout.hit_regions.iter().zip(&old_layout.hit_regions) {
        assert_eq!((a.rect, a.target), (b.rect, b.target));
    }
    (actual, expected)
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

#[test]
fn segmented_chrome_preserves_selection_labels_hits_and_bitmap_bytes() {
    for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
        for radius in [-2.0, 0.0, 6.0, 100.0] {
            for stroke in [-1.0, 0.0, 0.25, 2.0, 48.0] {
                for inset in [-2.0, 0.0, 3.0, 12.0] {
                    let style = SegmentedStyle {
                        track_corner_radius: radius,
                        segment_corner_radius: radius,
                        track_stroke_width: stroke,
                        highlight_inset: inset,
                        ..theme.segmented_select()
                    };
                    for bounds in [rect(48.0, 24.0), rect(24.0, 48.0), rect(4.0, 4.0)] {
                        for labels in [&[][..], &["Mg"][..], &["A", "B", "C"][..]] {
                            for selected in [0, labels.len().saturating_sub(1), labels.len()] {
                                let (mut actual, mut expected) =
                                    pair(bounds, labels, selected, &style);
                                #[cfg(not(feature = "slug"))]
                                {
                                    assert_eq!(actual.primitives, expected.primitives);
                                    assert_eq!(vertices(&actual), vertices(&expected));
                                }
                                actual
                                    .primitives
                                    .retain(|p| matches!(p, Primitive::Text(_)));
                                expected
                                    .primitives
                                    .retain(|p| matches!(p, Primitive::Text(_)));
                                assert_eq!(actual.primitives, expected.primitives);
                                assert_eq!(vertices(&actual), vertices(&expected));
                                assert_eq!(actual.primitives.len(), labels.len());
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(feature = "slug")]
fn assert_contour(path: &crate::scene::PlacedVectorPath, width: f32, height: f32, radius: f32) {
    use mikui_vector::{PathCommand, Vec2};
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
    for (command, (x, y)) in path.path.commands.iter().zip(points) {
        let to = match command {
            PathCommand::MoveTo(to) | PathCommand::LineTo(to) | PathCommand::CubicTo { to, .. } => {
                *to
            }
            other => panic!("unexpected contour: {other:?}"),
        };
        assert_eq!(to, Vec2::new(x, y));
    }
    assert_eq!(path.path.commands[9], PathCommand::Close);
    assert_eq!(path.scale_px_per_unit, 1.0);
}

#[test]
#[cfg(feature = "slug")]
fn segmented_chrome_has_independent_track_and_selected_radius_inset_and_paints() {
    for (bounds, count, track_limit, selected_width, selected_height, selected_limit) in [
        (rect(48.0, 24.0), 3, 12.0, 10.0, 18.0, 5.0),
        (rect(48.0, 24.0), 1, 12.0, 42.0, 18.0, 9.0),
        (rect(24.0, 48.0), 1, 12.0, 18.0, 42.0, 9.0),
        (rect(8.0, 8.0), 1, 4.0, 2.0, 2.0, 1.0),
    ] {
        for (track_requested, selected_requested, track_r, selected_r) in [
            (-2.0, 6.0, 0.0, 6.0_f32.min(selected_limit)),
            (6.0, -2.0, 6.0_f32.min(track_limit), 0.0),
            (0.0, 100.0, 0.0, selected_limit),
            (100.0, 0.0, track_limit, 0.0),
            (6.0, 100.0, 6.0_f32.min(track_limit), selected_limit),
            (100.0, 6.0, track_limit, 6.0_f32.min(selected_limit)),
        ] {
            for stroke_width in [0.0, 0.25, 2.0, 48.0] {
                let style = SegmentedStyle {
                    track_corner_radius: track_requested,
                    segment_corner_radius: selected_requested,
                    track_stroke_width: stroke_width,
                    ..WgpuTheme::light().segmented_select()
                };
                let labels = vec![""; count];
                let (actual, _) = pair(bounds, &labels, count - 1, &style);
                let Primitive::VectorPathWithBorder {
                    fill,
                    border,
                    border_color,
                } = &actual.primitives[0]
                else {
                    panic!("track must keep its fill and inset border together")
                };
                assert_contour(fill, bounds.size.width, bounds.size.height, track_r);
                assert_eq!(fill.origin_px, [8.0, 8.0]);
                assert_eq!(fill.fill_color, Some(style.track_fill));
                assert_eq!(*border_color, style.track_stroke);
                assert_eq!(&border.commands[..10], &fill.path.commands[..10]);
                let inset = stroke_width.max(1.0).min(track_limit);
                // The inner contour remains degenerate when the inset consumes it.
                let mikui_vector::PathCommand::MoveTo(to) = border.commands[10] else {
                    panic!("inner contour")
                };
                assert_eq!(to.y, -inset);
                assert_eq!(border.commands.len(), 20);
                let Primitive::VectorPath(highlight) = &actual.primitives[1] else {
                    panic!("highlight path")
                };
                assert_contour(highlight, selected_width, selected_height, selected_r);
                assert_eq!(
                    highlight.origin_px,
                    [
                        8.0 + bounds.size.width / count as f32 * (count - 1) as f32 + 3.0,
                        11.0
                    ]
                );
                assert_eq!(highlight.fill_color, Some(style.highlight_fill));
                assert_eq!(highlight.stroke, None);
            }
        }
    }
}

#[test]
fn segmented_chrome_fallbacks_and_muted_tracks_retain_the_original_quads() {
    let base = WgpuTheme::dark().segmented_select();
    for bounds in [
        rect(0.0, 24.0),
        rect(-1.0, 24.0),
        rect(48.0, 0.0),
        rect(48.0, -1.0),
        Rect::new(Point::new(f32::INFINITY, 8.0), Size::new(48.0, 24.0)),
        rect(48.0, f32::INFINITY),
    ] {
        let (actual, expected) = pair(bounds, &["A"], 1, &base);
        assert_eq!(actual.primitives, expected.primitives);
    }
    for bounds in [rect(4.0, 4.0), rect(6.0, 24.0), rect(48.0, 6.0)] {
        let (actual, expected) = pair(bounds, &["A"], 0, &base);
        assert_eq!(
            actual.primitives[1], expected.primitives[1],
            "consumed highlight stays a Quad"
        );
    }
    for (radius, width) in [(f32::INFINITY, 1.0), (6.0, f32::INFINITY)] {
        let style = SegmentedStyle {
            track_corner_radius: radius,
            track_stroke_width: width,
            ..base
        };
        let (actual, expected) = pair(rect(48.0, 24.0), &["A"], 1, &style);
        assert_eq!(actual.primitives, expected.primitives);
    }
    for selected in [0, 1, 2, 3] {
        let mut muted = scene();
        let mut layout = PanelLayout::default();
        // A filled track with no stroke, and a deeper highlight.
        let theme = WgpuTheme::light();
        let style = SegmentedStyle {
            track_fill: theme.tokens.muted,
            track_stroke: Color::TRANSPARENT,
            track_stroke_width: 0.0,
            highlight_inset: 3.0,
            ..theme.segmented_select()
        };
        segmented_select_quads(
            &mut muted,
            &mut layout,
            rect(48.0, 24.0),
            &["A", "B", "C"],
            selected,
            &style,
            |i| i,
        );
        let mut expected = scene();
        legacy(
            &mut expected,
            &mut PanelLayout::default(),
            rect(48.0, 24.0),
            &["A", "B", "C"],
            selected,
            &style,
            |i| i,
        );
        assert_eq!(muted.primitives, expected.primitives);
        assert_eq!(vertices(&muted), vertices(&expected));
    }
}

#[test]
fn segmented_chrome_transparency_omits_only_invisible_paints() {
    let style = SegmentedStyle {
        track_fill: Color::TRANSPARENT,
        track_stroke: Color::TRANSPARENT,
        highlight_fill: Color::TRANSPARENT,
        ..WgpuTheme::light().segmented_select()
    };
    let (actual, expected) = pair(rect(48.0, 24.0), &["A", "B", "C"], 1, &style);
    #[cfg(feature = "slug")]
    assert_eq!(&actual.primitives[..], &expected.primitives[2..]);
    #[cfg(not(feature = "slug"))]
    assert_eq!(actual.primitives, expected.primitives);
}

#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
#[path = "segmented_select_gpu.rs"]
mod gpu;

#[test]
#[cfg(feature = "slug")]
fn segmented_highlight_uses_the_original_inset_even_outside_or_consumed_by_track() {
    for (inset, x, y, width, height) in [
        (-2.0, 38.0, 6.0, 20.0, 28.0),
        (0.0, 40.0, 8.0, 16.0, 24.0),
        (3.0, 43.0, 11.0, 10.0, 18.0),
        (12.0, 52.0, 20.0, 0.0, 0.0),
    ] {
        let style = SegmentedStyle {
            highlight_inset: inset,
            ..WgpuTheme::light().segmented_select()
        };
        let (actual, expected) = pair(rect(48.0, 24.0), &["A", "B", "C"], 2, &style);
        if width == 0.0 {
            assert_eq!(actual.primitives[1], expected.primitives[1]);
        } else {
            let Primitive::VectorPath(path) = &actual.primitives[1] else {
                panic!("highlight path")
            };
            assert_eq!(path.origin_px, [x, y]);
            assert_eq!(
                (path.path.bounds.max.x, -path.path.bounds.min.y),
                (width, height)
            );
        }
    }
}

#[test]
fn segmented_nonfinite_style_retains_each_unsupported_quad_independently() {
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut style = WgpuTheme::light().segmented_select();
        style.track_corner_radius = value;
        style.segment_corner_radius = value;
        let (actual, expected) = pair(rect(48.0, 24.0), &["A"], 0, &style);
        for (a, b) in actual.primitives.iter().zip(&expected.primitives).take(2) {
            let (Primitive::Quad(a), Primitive::Quad(b)) = (a, b) else {
                panic!("unsupported chrome retains Quad")
            };
            assert_eq!(
                a.corner_radii.top_left.to_bits(),
                b.corner_radii.top_left.to_bits()
            );
            assert_eq!((a.rect, a.fill, a.stroke), (b.rect, b.fill, b.stroke));
        }
        style.track_corner_radius = 6.0;
        style.track_stroke_width = value;
        let (actual, _) = pair(rect(48.0, 24.0), &["A"], 0, &style);
        let Primitive::Quad(track) = &actual.primitives[0] else {
            panic!("unsupported stroke")
        };
        assert_eq!(track.stroke.unwrap().width.to_bits(), value.to_bits());
    }
}
