//! Independent pre-port panel/shadow/title/dialog oracle in both lanes.
use super::*;
use crate::theme::{DialogStyle, ShadowStyle, WgpuTheme};
use crate::types::{Insets, Stroke, Text};

fn scene() -> Scene {
    Scene::new(Size::new(64.0, 64.0))
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::new(Point::new(x, y), Size::new(width, height))
}

fn styles() -> Vec<PanelStyle> {
    let light = WgpuTheme::light().panel_style();
    let custom = PanelStyle {
        fill: Color::rgba(0.0, 0.0, 1.0, 0.6),
        stroke: Stroke {
            color: Color::rgba(1.0, 0.0, 0.0, 0.5),
            width: 2.0,
        },
        shadow: ShadowStyle {
            color: Color::rgba(0.2, 0.8, 0.1, 0.35),
            blur_radius: 4.0,
            spread: 1.0,
            offset_x: -2.0,
            offset_y: 3.0,
        },
        corner_radius: 6.0,
        padding: Insets {
            left: 3.0,
            top: 4.0,
            right: 5.0,
            bottom: 6.0,
        },
    };
    vec![
        light,
        WgpuTheme::dark().panel_style(),
        custom,
        PanelStyle {
            fill: Color::rgb(0.0, 0.0, 1.0),
            ..custom
        },
        PanelStyle {
            stroke: Stroke {
                color: Color::TRANSPARENT,
                width: 0.25,
            },
            ..custom
        },
        PanelStyle {
            fill: Color::TRANSPARENT,
            ..custom
        },
        PanelStyle {
            fill: Color::TRANSPARENT,
            stroke: Stroke {
                color: Color::TRANSPARENT,
                width: 0.0,
            },
            ..custom
        },
    ]
}

fn geometries() -> Vec<(&'static str, Rect)> {
    vec![
        ("ordinary", rect(8.0, 8.0, 48.0, 40.0)),
        ("tall", rect(8.0, 4.0, 24.0, 56.0)),
        ("tight", rect(8.0, 8.0, 12.0, 8.0)),
        ("subpixel", rect(8.25, 8.5, 47.5, 31.0)),
        ("offscreen", rect(-8.0, -4.0, 40.0, 32.0)),
        ("tiny-width", rect(8.0, 8.0, 0.001, 24.0)),
        ("tiny-height", rect(8.0, 8.0, 24.0, 0.001)),
        ("zero", rect(8.0, 8.0, 0.0, 24.0)),
        ("negative", rect(8.0, 8.0, 24.0, -1.0)),
    ]
}

fn title_style() -> TextStyle {
    TextStyle {
        color: Color::rgb(0.0, 1.0, 0.0),
        ..WgpuTheme::light().title_style()
    }
}

// kind: panel, titled_panel, dialog, titled_dialog, solid glass. No production paint or
// rounded geometry helper is used to construct the old scene or layout.
fn legacy(scene: &mut Scene, bounds: Rect, style: PanelStyle, kind: usize) -> Rect {
    if matches!(kind, 2 | 3) {
        scene.quad(Quad {
            rect: rect(0.0, 0.0, 64.0, 64.0),
            fill: Color::rgba(0.4, 0.1, 0.7, 0.25),
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
    }
    scene.shadow(Shadow {
        rect: bounds,
        blur_radius: style.shadow.blur_radius,
        spread: style.shadow.spread,
        color: style.shadow.color,
        corner_radii: CornerRadii::all(style.corner_radius),
        offset_x: style.shadow.offset_x,
        offset_y: style.shadow.offset_y,
    });
    scene.quad(Quad {
        rect: bounds,
        fill: style.fill,
        corner_radii: CornerRadii::all(style.corner_radius),
        stroke: Some(style.stroke),
    });
    let content = rect(
        bounds.origin.x + style.padding.left,
        bounds.origin.y + style.padding.top,
        (bounds.size.width - style.padding.left - style.padding.right).max(0.0),
        (bounds.size.height - style.padding.top - style.padding.bottom).max(0.0),
    );
    if matches!(kind, 0 | 2 | 4) {
        return content;
    }
    let ts = title_style();
    scene.text(Text {
        rect: rect(
            content.origin.x,
            content.origin.y,
            content.size.width,
            ts.line_height_px,
        ),
        content: "Mode".into(),
        style: ts,
    });
    rect(
        content.origin.x,
        content.origin.y + ts.line_height_px + 4.0,
        content.size.width,
        (content.size.height - ts.line_height_px - 4.0).max(0.0),
    )
}

fn paint(scene: &mut Scene, bounds: Rect, style: PanelStyle, kind: usize) -> Rect {
    let dialog = DialogStyle {
        panel: style,
        backdrop: Color::rgba(0.4, 0.1, 0.7, 0.25),
    };
    match kind {
        0 => panel(scene, bounds, style),
        1 => titled_panel(scene, bounds, "Mode", style, title_style()),
        2 => super::super::dialog(scene, bounds, dialog),
        3 => super::super::titled_dialog(scene, bounds, "Mode", dialog, title_style()),
        4 => glass_panel(
            scene,
            bounds,
            GlassStyle {
                solid_fill: style.fill,
                stroke: style.stroke,
                shadow: style.shadow,
                corner_radius: style.corner_radius,
                padding: style.padding,
                tint: Color::TRANSPARENT,
                blur_radius: 8.0,
            },
            GlassMode::Solid,
        ),
        _ => unreachable!(),
    }
}

fn pair(bounds: Rect, style: PanelStyle, kind: usize) -> (Scene, Scene) {
    let (mut actual, mut old) = (scene(), scene());
    assert_eq!(
        paint(&mut actual, bounds, style, kind),
        legacy(&mut old, bounds, style, kind)
    );
    assert!(actual.animations.is_empty());
    (actual, old)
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

fn quad_bits(p: &Primitive) -> Vec<u32> {
    let Primitive::Quad(q) = p else {
        panic!("original Quad required")
    };
    let stroke = q.stroke.expect("authored stroke");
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
        stroke.color.r,
        stroke.color.g,
        stroke.color.b,
        stroke.color.a,
        stroke.width,
    ]
    .map(f32::to_bits)
    .to_vec()
}

#[test]
fn panel_chrome_retains_authored_shadow_title_layout_and_exact_bitmap_triangles() {
    for style in styles() {
        for (name, bounds) in geometries() {
            for kind in 0..5 {
                let (mut actual, mut old) = pair(bounds, style, kind);
                let chrome = 1 + usize::from(matches!(kind, 2 | 3));
                assert_eq!(
                    actual.primitives.len(),
                    old.primitives.len(),
                    "{name}/{kind}"
                );
                // Every non-chrome primitive, including authored halo colors and
                // asymmetric/directional shadows, must remain at its exact index.
                for (i, old_primitive) in old.primitives.iter().enumerate() {
                    if i != chrome {
                        assert_eq!(&actual.primitives[i], old_primitive);
                    }
                }
                #[cfg(not(feature = "slug"))]
                {
                    assert_eq!(actual.primitives, old.primitives);
                    assert_eq!(
                        quad_bits(&actual.primitives[chrome]),
                        quad_bits(&old.primitives[chrome])
                    );
                    assert_eq!(vertices(&actual), vertices(&old));
                }
                #[cfg(feature = "slug")]
                if matches!(name, "ordinary" | "tall" | "tight" | "offscreen")
                    && (style.fill.a > 0.0 || style.stroke.color.a > 0.0)
                {
                    assert_path(&actual.primitives[chrome], bounds, style);
                } else {
                    assert_eq!(
                        quad_bits(&actual.primitives[chrome]),
                        quad_bits(&old.primitives[chrome])
                    );
                }
                actual.primitives.remove(chrome);
                old.primitives.remove(chrome);
                assert_eq!(
                    vertices(&actual),
                    vertices(&old),
                    "remaining title/scrim triangles"
                );
            }
        }
    }
}

#[cfg(feature = "slug")]
fn assert_path(p: &Primitive, bounds: Rect, style: PanelStyle) {
    use mikui_vector2d::{FillRule, PathCommand, Vec2};
    let (placed, border) = match p {
        Primitive::VectorPathWithBorder {
            fill,
            border,
            border_color,
        } => {
            assert_eq!(fill.fill_color, Some(style.fill));
            assert_eq!(*border_color, style.stroke.color);
            (fill, Some(border))
        }
        Primitive::VectorPath(path) => {
            assert_eq!(
                path.fill_color,
                Some(if style.fill.a > 0.0 {
                    style.fill
                } else {
                    style.stroke.color
                })
            );
            (path, None)
        }
        other => panic!("rounded path required: {other:?}"),
    };
    assert_eq!(placed.origin_px, [bounds.origin.x, bounds.origin.y]);
    assert_eq!(placed.scale_px_per_unit, 1.0);
    assert_eq!(placed.stroke, None);
    assert_eq!(placed.stroke_color, placed.fill_color.unwrap());
    let w = bounds.size.width;
    let h = bounds.size.height;
    let r = style.corner_radius.max(0.0).min(w.min(h) / 2.0);
    let k = r * 0.552_284_8;
    let v = Vec2::new;
    // Explicit four cubic controls and tangent points, independent of Card.
    let outer = vec![
        PathCommand::MoveTo(v(r, 0.0)),
        PathCommand::LineTo(v(w - r, 0.0)),
        PathCommand::CubicTo {
            control1: v(w - r + k, 0.0),
            control2: v(w, -(r - k)),
            to: v(w, -r),
        },
        PathCommand::LineTo(v(w, -(h - r))),
        PathCommand::CubicTo {
            control1: v(w, -(h - r + k)),
            control2: v(w - r + k, -h),
            to: v(w - r, -h),
        },
        PathCommand::LineTo(v(r, -h)),
        PathCommand::CubicTo {
            control1: v(r - k, -h),
            control2: v(0.0, -(h - r + k)),
            to: v(0.0, -(h - r)),
        },
        PathCommand::LineTo(v(0.0, -r)),
        PathCommand::CubicTo {
            control1: v(0.0, -(r - k)),
            control2: v(r - k, 0.0),
            to: v(r, 0.0),
        },
        PathCommand::Close,
    ];
    assert_eq!(placed.path.fill, FillRule::NonZero);
    assert_eq!(placed.path.bounds.min, v(0.0, -h));
    assert_eq!(placed.path.bounds.max, v(w, 0.0));
    assert_eq!(&placed.path.commands[..10], outer);
    if style.stroke.color.a > 0.0 {
        let border = border.unwrap_or(&placed.path);
        assert_eq!(&border.commands[..10], outer);
        assert_eq!(border.commands.len(), 20);
        let inset = style.stroke.width.max(1.0).min(w.min(h) / 2.0);
        let ir = (r - inset)
            .max(0.0)
            .min((w - inset * 2.0).min(h - inset * 2.0).max(0.0) / 2.0);
        let iw = (w - inset * 2.0).max(0.0);
        let ih = (h - inset * 2.0).max(0.0);
        let ik = ir * 0.552_284_8;
        let q = |x: f32, y: f32| v(x + inset, y - inset);
        // Explicit reverse winding of the inner contour. The top and left
        // edges remain one pixel in when an authored stroke is subpixel.
        let inner = vec![
            PathCommand::MoveTo(q(ir, 0.0)),
            PathCommand::CubicTo {
                control1: q(ir - ik, 0.0),
                control2: q(0.0, -(ir - ik)),
                to: q(0.0, -ir),
            },
            PathCommand::LineTo(q(0.0, -(ih - ir))),
            PathCommand::CubicTo {
                control1: q(0.0, -(ih - ir + ik)),
                control2: q(ir - ik, -ih),
                to: q(ir, -ih),
            },
            PathCommand::LineTo(q(iw - ir, -ih)),
            PathCommand::CubicTo {
                control1: q(iw - ir + ik, -ih),
                control2: q(iw, -(ih - ir + ik)),
                to: q(iw, -(ih - ir)),
            },
            PathCommand::LineTo(q(iw, -ir)),
            PathCommand::CubicTo {
                control1: q(iw, -(ir - ik)),
                control2: q(iw - ir + ik, 0.0),
                to: q(iw - ir, 0.0),
            },
            PathCommand::LineTo(q(ir, 0.0)),
            PathCommand::Close,
        ];
        assert_eq!(&border.commands[10..], inner);
        assert_eq!(border.commands.last(), Some(&PathCommand::Close));
    } else {
        assert_eq!(placed.path.commands.len(), 10);
    }
}

#[test]
#[cfg(feature = "slug")]
fn panel_chrome_independent_radius_and_inset_clamps() {
    for bounds in [
        rect(8.0, 8.0, 48.0, 24.0),
        rect(8.0, 8.0, 24.0, 48.0),
        rect(8.0, 8.0, 8.0, 8.0),
    ] {
        for radius in [-2.0, 0.0, 6.0, 100.0] {
            for width in [-2.0, 0.0, 0.25, 2.0, 100.0] {
                let mut style = styles()[2];
                style.corner_radius = radius;
                style.stroke.width = width;
                let (actual, _) = pair(bounds, style, 0);
                assert_path(&actual.primitives[1], bounds, style);
            }
        }
    }
}

#[test]
fn panel_chrome_invalid_and_invisible_fallback_is_bit_exact() {
    let nan = f32::from_bits(0x7fc0_1234);
    let base = styles()[2];
    let mut cases = vec![];
    // Each fractional field independently retains its original bits and Quad.
    for bounds in [
        rect(8.25, 8.0, 48.0, 24.0),
        rect(8.0, 8.5, 48.0, 24.0),
        rect(8.0, 8.0, 47.5, 24.0),
        rect(8.0, 8.0, 48.0, 23.75),
    ] {
        cases.push((bounds, base));
    }
    for value in [0.0, -0.0, -1.0, f32::INFINITY, f32::NEG_INFINITY, nan] {
        cases.push((rect(8.0, 8.0, value, 24.0), base));
        cases.push((rect(8.0, 8.0, 24.0, value), base));
    }
    for value in [f32::INFINITY, f32::NEG_INFINITY, nan] {
        cases.push((rect(value, 8.0, 24.0, 24.0), base));
        cases.push((rect(8.0, value, 24.0, 24.0), base));
        cases.push((
            rect(8.0, 8.0, 24.0, 24.0),
            PanelStyle {
                corner_radius: value,
                ..base
            },
        ));
        cases.push((
            rect(8.0, 8.0, 24.0, 24.0),
            PanelStyle {
                stroke: Stroke {
                    width: value,
                    ..base.stroke
                },
                ..base
            },
        ));
    }
    for alpha in [0.0, -0.0, -0.5, 1.5, nan] {
        cases.push((
            rect(8.0, 8.0, 24.0, 24.0),
            PanelStyle {
                fill: Color::rgba(0.2, 0.4, 0.6, alpha),
                stroke: Stroke {
                    color: Color::TRANSPARENT,
                    ..base.stroke
                },
                ..base
            },
        ));
    }
    for color in [
        Color::rgba(0.1, 0.2, 0.3, nan),
        Color::rgba(nan, 0.2, 0.3, 0.5),
        Color::rgba(0.1, f32::INFINITY, 0.3, 0.5),
        Color::rgba(0.1, 0.2, f32::NEG_INFINITY, 0.5),
        Color::rgba(0.1, 0.2, 0.3, -0.5),
        Color::rgba(0.1, 0.2, 0.3, 1.5),
    ] {
        cases.push((
            rect(8.0, 8.0, 24.0, 24.0),
            PanelStyle {
                fill: color,
                ..base
            },
        ));
        cases.push((
            rect(8.0, 8.0, 24.0, 24.0),
            PanelStyle {
                stroke: Stroke {
                    color,
                    ..base.stroke
                },
                ..base
            },
        ));
    }
    for (bounds, style) in cases {
        let (mut actual, mut old) = (scene(), scene());
        panel(&mut actual, bounds, style);
        legacy(&mut old, bounds, style, 0);
        assert_eq!(actual.primitives.len(), 2);
        assert_eq!(
            quad_bits(&actual.primitives[1]),
            quad_bits(&old.primitives[1])
        );
        // Debug preserves NaN payloads poorly as an equality oracle; compare
        // the explicitly authored Shadow's fields through its original bits.
        let (Primitive::Shadow(a), Primitive::Shadow(b)) =
            (&actual.primitives[0], &old.primitives[0])
        else {
            panic!("shadow first")
        };
        assert_eq!(a.rect.origin.x.to_bits(), b.rect.origin.x.to_bits());
        assert_eq!(a.rect.origin.y.to_bits(), b.rect.origin.y.to_bits());
        assert_eq!(a.rect.size.width.to_bits(), b.rect.size.width.to_bits());
        assert_eq!(a.rect.size.height.to_bits(), b.rect.size.height.to_bits());
        assert_eq!(
            a.corner_radii.top_left.to_bits(),
            b.corner_radii.top_left.to_bits()
        );
    }
}

#[test]
fn panel_chrome_blur_keeps_analytic_border_over_backdrop() {
    for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
        let bounds = rect(8.0, 8.0, 48.0, 40.0);
        let style = theme.glass_panel_style();
        let border = Primitive::Quad(Quad {
            rect: bounds,
            fill: Color::TRANSPARENT,
            corner_radii: CornerRadii::all(style.corner_radius),
            stroke: Some(style.stroke),
        });
        let mut regular = scene();
        let mut halo = scene();
        glass_panel(&mut regular, bounds, style, GlassMode::Blur);
        glass_panel_with_exterior_halo(&mut halo, bounds, style, GlassMode::Blur);
        let [Primitive::Shadow(shadow), Primitive::Backdrop(backdrop), _] =
            regular.primitives.as_slice()
        else {
            panic!("expected shadow, backdrop and border");
        };
        assert_eq!(regular.primitives[2], border);
        assert_eq!(
            halo.primitives,
            [
                Primitive::BackdropWithShadow {
                    backdrop: *backdrop,
                    shadow: *shadow
                },
                border
            ]
        );
    }
}

#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
#[path = "panel_gpu.rs"]
mod gpu;
