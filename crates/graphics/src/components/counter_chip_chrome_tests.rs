//! Pre-port scene oracle for CounterChip's chrome, payload, and placement (#281).
use super::*;
#[cfg(feature = "slug")]
use crate::scene::Primitive;
use crate::scene::Text;
use crate::theme::WgpuTheme;
use crate::types::{Color, Insets};

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::new(Point::new(x, y), Size::new(width, height))
}

fn style() -> CounterChipStyle {
    let text = TextStyle {
        font_size_px: 10.0,
        line_height_px: 12.0,
        ..WgpuTheme::default().body_style()
    };
    CounterChipStyle {
        chip_fill: Color::rgba(0.0, 0.0, 1.0, 0.6),
        chip_stroke: Color::rgba(1.0, 0.0, 0.0, 0.5),
        chip_stroke_width: 2.0,
        corner_radius: 8.0,
        padding: Insets::symmetric(4.0, 4.0),
        icon_tint: Color::rgb(0.0, 1.0, 0.0),
        count_style: text,
        tooltip_fill: Color::rgba(0.0, 1.0, 1.0, 0.6),
        tooltip_stroke: Color::rgba(1.0, 0.0, 0.0, 0.5),
        tooltip_stroke_width: 2.0,
        tooltip_corner_radius: 4.0,
        tooltip_padding: Insets::symmetric(4.0, 2.0),
        tooltip_text_style: text,
        tooltip_gap: 4.0,
    }
}

fn chip_quad(chip: Rect, style: &CounterChipStyle) -> Quad {
    Quad {
        rect: chip,
        fill: style.chip_fill,
        corner_radii: CornerRadii::all(style.corner_radius),
        stroke: Some(Stroke {
            color: style.chip_stroke,
            width: style.chip_stroke_width,
        }),
    }
}

fn bubble_quad(bubble: Rect, style: &CounterChipStyle) -> Quad {
    Quad {
        rect: bubble,
        fill: style.tooltip_fill,
        corner_radii: CornerRadii::all(style.tooltip_corner_radius),
        stroke: Some(Stroke {
            color: style.tooltip_stroke,
            width: style.tooltip_stroke_width,
        }),
    }
}

// Fixed geometry captured and checked before the port; deliberately does not
// call the component or its rounded-chrome helper to build the legacy scene.
fn legacy(viewport: Size, chip: Rect, bubble: Option<Rect>, style: &CounterChipStyle) -> Scene {
    let mut scene = Scene::new(viewport);
    scene.quad(chip_quad(chip, style));
    scene.icon(Icon {
        rect: rect(chip.origin.x + 4.0, chip.origin.y + 4.0, 12.0, 12.0),
        icon: IconId(1),
        tint: style.icon_tint,
    });
    scene.text(Text {
        rect: rect(chip.origin.x + 20.0, chip.origin.y + 4.0, 24.0, 12.0),
        content: "7".into(),
        style: style.count_style,
    });
    if let Some(bubble) = bubble {
        scene.quad(bubble_quad(bubble, style));
        scene.text(Text {
            rect: rect(
                bubble.origin.x + 4.0,
                bubble.origin.y + 2.0,
                if viewport.width == 12.0 { 4.0 } else { 5.5 },
                12.0,
            ),
            content: "i".into(),
            style: style.tooltip_text_style,
        });
    }
    scene
}

fn assert_scene(actual: &Scene, expected: &Scene) {
    #[cfg(not(feature = "slug"))]
    {
        assert_eq!(actual.primitives, expected.primitives);
        // Compare the actual vertex bytes, including AA metadata and paint.
        let vertices =
            |scene| crate::render::gui_vertices(&crate::tessellate_scene(scene), 64.0, 64.0, None);
        assert_eq!(
            bytemuck::cast_slice::<_, u8>(&vertices(actual)),
            bytemuck::cast_slice::<_, u8>(&vertices(expected))
        );
    }
    #[cfg(feature = "slug")]
    {
        use super::super::card::{rounded_rect_border_path, rounded_rect_path};
        use mikui_vector::{Affine2, Bounds, FillRule, Vec2};
        let mut actual = actual.primitives.iter();
        for expected in &expected.primitives {
            let Primitive::Quad(quad) = expected else {
                assert_eq!(actual.next(), Some(expected), "payload and paint order");
                continue;
            };
            let width = quad.rect.size.width;
            let height = quad.rect.size.height;
            let half = width.min(height) * 0.5;
            let radius = quad.corner_radii.top_left.max(0.0).min(half);
            let stroke = quad.stroke.unwrap();
            let border =
                rounded_rect_border_path(width, height, radius, stroke.width.max(1.0).min(half));
            let fill = rounded_rect_path(width, height, radius);
            let (placed, path) = match (quad.fill.a > 0.0, stroke.color.a > 0.0) {
                (true, true) => {
                    let Some(Primitive::VectorPathWithBorder {
                        fill: placed,
                        border: actual_border,
                        border_color,
                    }) = actual.next()
                    else {
                        panic!("expected combined fill and inset border")
                    };
                    assert_eq!(*actual_border, border);
                    assert_eq!(*border_color, stroke.color);
                    (placed, fill)
                }
                (false, false) => continue,
                (has_fill, _) => {
                    let Some(Primitive::VectorPath(placed)) = actual.next() else {
                        panic!("expected fill or border only")
                    };
                    (placed, if has_fill { fill } else { border })
                }
            };
            assert_eq!(placed.path, path);
            assert_eq!(
                placed.path.bounds,
                Bounds::new(Vec2::new(0.0, -height), Vec2::new(width, 0.0))
            );
            assert_eq!(placed.path.fill, FillRule::NonZero);
            assert_eq!(placed.path.transform, Affine2::IDENTITY);
            assert_eq!(placed.origin_px, [quad.rect.origin.x, quad.rect.origin.y]);
            assert_eq!(placed.scale_px_per_unit, 1.0);
            assert_eq!(placed.stroke, None);
            assert_eq!(
                placed.fill_color,
                Some(if quad.fill.a > 0.0 {
                    quad.fill
                } else {
                    stroke.color
                })
            );
        }
        assert!(actual.next().is_none());
    }
}

#[test]
fn counter_chip_chrome_preserves_payload_input_and_viewport_placement() {
    // Above, flipped below, clamped left/right, then a short/narrow resize.
    for (viewport, chip, bubble) in [
        (
            Size::new(64.0, 64.0),
            rect(8.25, 32.25, 48.0, 20.0),
            rect(25.5, 12.25, 13.5, 16.0),
        ),
        (
            Size::new(64.0, 64.0),
            rect(8.25, 0.0, 48.0, 20.0),
            rect(25.5, 24.0, 13.5, 16.0),
        ),
        (
            Size::new(64.0, 64.0),
            rect(-20.0, 32.25, 48.0, 20.0),
            rect(0.0, 12.25, 13.5, 16.0),
        ),
        (
            Size::new(64.0, 64.0),
            rect(40.0, 32.25, 48.0, 20.0),
            rect(50.5, 12.25, 13.5, 16.0),
        ),
        (
            Size::new(12.0, 12.0),
            rect(8.25, 0.0, 48.0, 20.0),
            rect(0.0, 0.0, 12.0, 12.0),
        ),
    ] {
        for (hovered, focused) in [(false, false), (true, false), (false, true), (true, true)] {
            for tooltip in ["", "i"] {
                let mut actual = Scene::new(viewport);
                let style = style();
                let regions = counter_chip(
                    &mut actual,
                    chip,
                    IconId(1),
                    7,
                    tooltip,
                    hovered,
                    focused,
                    &style,
                );
                let bubble = ((hovered || focused) && !tooltip.is_empty()).then_some(bubble);
                assert_eq!(
                    regions,
                    CounterChipRegions {
                        chip_rect: chip,
                        icon_rect: rect(chip.origin.x + 4.0, chip.origin.y + 4.0, 12.0, 12.0),
                        tooltip_rect: bubble,
                    }
                );
                assert_scene(&actual, &legacy(viewport, chip, bubble, &style));
            }
        }
    }
}

#[test]
fn counter_chip_chrome_clamps_radii_inset_strokes_and_preserves_transparency() {
    let viewport = Size::new(64.0, 64.0);
    let chip = rect(8.25, 32.25, 48.0, 20.0);
    let bubble = rect(25.5, 12.25, 13.5, 16.0);
    for radius in [-1.0, 0.0, 4.0, 100.0] {
        for width in [0.0, 0.25, 2.0, 100.0] {
            for (fill, stroke) in [(true, true), (true, false), (false, true), (false, false)] {
                let mut style = style();
                style.corner_radius = radius;
                style.tooltip_corner_radius = radius;
                style.chip_stroke_width = width;
                style.tooltip_stroke_width = width;
                if !fill {
                    style.chip_fill = Color::TRANSPARENT;
                    style.tooltip_fill = Color::TRANSPARENT;
                }
                if !stroke {
                    style.chip_stroke = Color::TRANSPARENT;
                    style.tooltip_stroke = Color::TRANSPARENT;
                }
                let mut actual = Scene::new(viewport);
                counter_chip(&mut actual, chip, IconId(1), 7, "i", true, false, &style);
                assert_scene(&actual, &legacy(viewport, chip, Some(bubble), &style));
            }
        }
    }
}

#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
#[path = "counter_chip_gpu.rs"]
mod gpu;
