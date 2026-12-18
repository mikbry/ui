//! Independent legacy scene/vertex oracle for only input-box and toast-row chrome.
use super::{label, text_field, text_field_editable, toast_stack};
use crate::text_edit::TextEditState;
use crate::theme::{InputStyle, ToastVariant, WgpuTheme};
use crate::toast_stack::{ToastId, ToastStack, ToastTarget};
use crate::types::{
    Color, CornerRadii, Insets, NodeTransform, PanelLayout, Point, Primitive, Quad, Rect, Scene,
    SelectionPass, Size, Stroke, TextAlign, TextStyle,
};
use mikui_text::{BitmapTextSystem, FontId};

#[path = "input_toast_legacy.rs"]
mod legacy;

// Inspect only authored input chrome, before text expansion. The fill-only
// vector primitive here is the transparent input's border ring.
pub(crate) fn input_fill(p: &Primitive) -> Option<Color> {
    match p {
        Primitive::Quad(q) => Some(q.fill),
        #[cfg(feature = "slug")]
        Primitive::VectorPathWithBorder { fill, .. } => fill.fill_color,
        #[cfg(feature = "slug")]
        Primitive::VectorPath(_) => Some(Color::TRANSPARENT),
        _ => None,
    }
}

pub(crate) fn input_stroke_color(p: &Primitive) -> Option<Color> {
    match p {
        Primitive::Quad(q) => q.stroke.map(|s| s.color),
        #[cfg(feature = "slug")]
        Primitive::VectorPathWithBorder { border_color, .. } => Some(*border_color),
        #[cfg(feature = "slug")]
        Primitive::VectorPath(path) => path.fill_color,
        _ => None,
    }
}

fn scene() -> Scene {
    Scene::new(Size::new(192.0, 192.0))
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::new(Point::new(x, y), Size::new(width, height))
}

fn input_style() -> InputStyle {
    InputStyle {
        fill: Color::rgb(0.0, 0.0, 1.0),
        stroke: Color::rgb(1.0, 0.0, 0.0),
        text_color: Color::rgb(0.0, 1.0, 0.0),
        selected_text_color: Color::rgb(1.0, 1.0, 0.0),
        selection_fill: Color::rgb(0.3, 0.0, 0.6),
        caret_color: Color::rgb(0.0, 1.0, 1.0),
        corner_radius: 6.0,
        stroke_width: 2.0,
        padding: Insets::all(4.0),
        ..WgpuTheme::light().input(true)
    }
}

fn states() -> Vec<TextEditState> {
    let plain = TextEditState::new("Wi é o");
    let mut selected = plain.clone();
    selected.move_home(false);
    selected.move_right(false);
    selected.move_right(true);
    selected.move_right(true);
    let mut all = plain.clone();
    all.select_all();
    let mut composing = plain.clone();
    composing.set_composing_with_cursor_range("IME", Some((0, 2)));
    let mut mixed = TextEditState::new("Wi 🙂 o");
    mixed.select_all();
    vec![
        plain,
        selected,
        all,
        composing,
        TextEditState::new(""),
        mixed,
    ]
}

fn input_pair(bounds: Rect, style: InputStyle, state: Option<&TextEditState>) -> (Scene, Scene) {
    let (mut actual, mut old) = (scene(), scene());
    if let Some(state) = state {
        let before = state.clone();
        let a = text_field_editable(
            &mut actual,
            bounds,
            state,
            style,
            &BitmapTextSystem::new(),
            FontId::BITMAP,
            true,
        );
        let b = legacy::text_field_editable(
            &mut old,
            bounds,
            state,
            style,
            &BitmapTextSystem::new(),
            FontId::BITMAP,
            true,
        );
        assert_eq!(a, b);
        assert_eq!(state, &before, "paint must not mutate editing state");
    } else {
        text_field(&mut actual, bounds, "42", style);
        legacy::text_field(&mut old, bounds, "42", style);
    }
    (actual, old)
}

fn vertices(s: &Scene) -> Vec<u8> {
    bytemuck::cast_slice(&crate::render::gui_vertices(
        &crate::tessellate_scene(s),
        192.0,
        192.0,
        None,
    ))
    .to_vec()
}

fn preserved(mut actual: Scene, mut old: Scene, indices: &[usize], vector: bool) {
    assert_eq!(actual.primitives.len(), old.primitives.len());
    assert_eq!(actual.animations, old.animations);
    if !cfg!(feature = "slug") || !vector {
        assert_eq!(actual.primitives, old.primitives);
        assert_eq!(
            vertices(&actual),
            vertices(&old),
            "exact legacy vertex bytes"
        );
    }
    for &i in indices.iter().rev() {
        #[cfg(feature = "slug")]
        if vector {
            assert!(
                matches!(
                    actual.primitives[i],
                    Primitive::VectorPathWithBorder { .. } | Primitive::VectorPath(_)
                ),
                "eligible chrome must reach Slug"
            );
        }
        actual.primitives.remove(i);
        old.primitives.remove(i);
    }
    assert_eq!(
        actual.primitives, old.primitives,
        "all non-chrome primitives, in order"
    );
    assert_eq!(
        vertices(&actual),
        vertices(&old),
        "text/selection/caret/underline vertices"
    );
}

#[test]
fn input_toast_chrome_input_matrix_keeps_editing_primitives_and_legacy_bytes() {
    let mut styles = vec![
        (input_style(), true),
        (
            InputStyle {
                fill: Color::TRANSPARENT,
                ..input_style()
            },
            true,
        ),
        (
            InputStyle {
                stroke: Color::rgba(1.0, 0.0, 0.0, 0.5),
                ..input_style()
            },
            true,
        ),
        (
            InputStyle {
                fill: Color::rgba(0.0, 0.0, 1.0, 0.6),
                ..input_style()
            },
            false,
        ),
        (
            InputStyle {
                stroke: Color::TRANSPARENT,
                ..input_style()
            },
            false,
        ),
        (
            InputStyle {
                stroke_width: 1.5,
                ..input_style()
            },
            false,
        ),
        (
            InputStyle {
                fill: Color::TRANSPARENT,
                stroke: Color::rgba(1.0, 0.0, 0.0, 0.5),
                ..input_style()
            },
            false,
        ),
    ];
    for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
        for active in [false, true] {
            // These cases assert preservation below; explicit eligibility is
            // covered by the synthetic styles, independent of palette values.
            styles.push((theme.input(active), false));
        }
    }
    for (si, (style, eligible)) in styles.into_iter().enumerate() {
        for (bounds, whole) in [
            (rect(8.0, 8.0, 120.0, 36.0), true),
            (rect(-8.0, -4.0, 40.0, 32.0), true),
            (rect(8.0, 8.0, 12.0, 8.0), true),
            (rect(8.25, 8.0, 120.0, 36.0), false),
            (rect(8.0, 8.5, 120.0, 36.0), false),
            (rect(8.0, 8.0, 119.5, 36.0), false),
            (rect(8.0, 8.0, 120.0, 35.5), false),
            (rect(8.0, 8.0, 0.001, 36.0), false),
            (rect(8.0, 8.0, 120.0, 0.0), false),
            (rect(8.0, 8.0, -1.0, 36.0), false),
        ] {
            for state in std::iter::once(None).chain(states().iter().map(Some)) {
                let (actual, old) = input_pair(bounds, style, state);
                // The exact unchanged tail is independent of palette policy.
                if si >= 7 && cfg!(feature = "slug") && whole {
                    assert_eq!(actual.primitives[1..], old.primitives[1..]);
                } else {
                    preserved(actual, old, &[0], eligible && whole);
                }
            }
        }
    }
}

fn stack() -> ToastStack {
    let mut stack = ToastStack::new();
    for (i, variant) in [
        ToastVariant::Info,
        ToastVariant::Success,
        ToastVariant::Warning,
        ToastVariant::Destructive,
    ]
    .into_iter()
    .enumerate()
    {
        let id = stack.push(variant, format!("Row {i}"));
        if i % 2 == 0 {
            stack.minimise(id);
        }
    }
    stack
}

fn single_toast(variant: ToastVariant, minimised: bool) -> ToastStack {
    let mut stack = ToastStack::new();
    let id = stack.push(variant, "Wi é 🙂 o: a long toast message");
    if minimised {
        stack.minimise(id);
    }
    stack
}

#[test]
fn input_toast_chrome_every_variant_and_row_height_preserves_text_and_hits() {
    for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
        for variant in [
            ToastVariant::Info,
            ToastVariant::Success,
            ToastVariant::Warning,
            ToastVariant::Destructive,
        ] {
            for minimised in [false, true] {
                for bounds in [
                    rect(8.0, 8.0, 176.0, 184.0),
                    rect(8.25, 8.5, 175.5, 183.5),
                    rect(8.0, 8.0, 176.0, 28.0),
                    rect(8.0, 8.0, 66.0, 184.0),
                ] {
                    let stack = single_toast(variant, minimised);
                    let (actual, old, indices) = toast_pair(bounds, &stack, &theme);
                    // Dark Info uses a partially transparent surface and must
                    // retain the Quad just like other partial fills.
                    let opaque = theme.toast_style(variant).fill.a == 1.0;
                    preserved(actual, old, &indices, bounds.origin.x == 8.0 && opaque);
                }
            }
        }
    }
}

fn toast_pair(bounds: Rect, stack: &ToastStack, theme: &WgpuTheme) -> (Scene, Scene, Vec<usize>) {
    let before = format!("{stack:?}");
    let (mut actual, mut old) = (scene(), scene());
    let (mut a, mut b) = (PanelLayout::default(), PanelLayout::default());
    let rows = toast_stack(&mut actual, &mut a, bounds, stack, theme, |t| t);
    assert_eq!(
        rows,
        legacy::toast_stack(&mut old, &mut b, bounds, stack, theme, |t| t)
    );
    assert_eq!(
        format!("{stack:?}"),
        before,
        "render leaves lifecycle untouched"
    );
    assert_eq!(a.hit_regions.len(), rows.len() * 3);
    assert_eq!(a.hit_regions.len(), b.hit_regions.len());
    for (a, b) in a.hit_regions.iter().zip(&b.hit_regions) {
        assert_eq!(a.rect, b.rect);
        assert_eq!(a.target, b.target);
    }
    for y in 0..192 {
        for x in 0..192 {
            let p = Point::new(x as f32 + 0.5, y as f32 + 0.5);
            assert_eq!(a.hit(p).map(|h| h.target), b.hit(p).map(|h| h.target));
        }
    }
    for hit in &a.hit_regions {
        let p = Point::new(hit.rect.origin.x + 1.0, hit.rect.origin.y + 1.0);
        assert_eq!(
            a.hit(p).unwrap().target,
            hit.target,
            "button precedence over row body"
        );
        let mut next = stack.clone();
        assert!(next.apply(hit.target));
    }
    let chrome = old
        .primitives
        .iter()
        .enumerate()
        .filter_map(|(i, p)| matches!(p, Primitive::Quad(_)).then_some(i))
        .collect();
    (actual, old, chrome)
}

#[test]
fn input_toast_chrome_toast_rows_preserve_shadows_messages_state_and_hit_routing() {
    for mut theme in [WgpuTheme::light(), WgpuTheme::dark()] {
        for fill in [
            Color::rgb(0.0, 0.0, 1.0),
            Color::rgba(0.0, 0.0, 1.0, 0.6),
            Color::TRANSPARENT,
        ] {
            theme.tokens.surface = fill;
            theme.tokens.success = fill;
            theme.tokens.warning = fill;
            theme.tokens.destructive = fill;
            for bounds in [
                rect(8.0, 8.0, 176.0, 184.0),
                rect(8.0, 8.0, 176.0, 56.0),
                rect(8.25, 8.0, 175.5, 184.0),
                rect(8.0, 8.0, 66.0, 184.0),
            ] {
                let (actual, old, indices) = toast_pair(bounds, &stack(), &theme);
                preserved(
                    actual,
                    old,
                    &indices,
                    fill.a == 1.0 && bounds.origin.x == 8.0,
                );
            }
        }
    }
}

fn scope(s: &mut Scene, kind: usize) {
    match kind {
        0 => s.push_clip(rect(12.25, 12.25, 80.5, 50.5)),
        1 => s.push_clip_rounded(rect(8.0, 8.0, 120.0, 80.0), CornerRadii::all(12.0)),
        2 => s.push_selection_pass(rect(10.5, 10.5, 40.0, 24.0), SelectionPass::Selected),
        3 => s.push_clip(rect(160.0, 160.0, 0.0, 0.0)),
        4 => s.push_transform(NodeTransform {
            pivot: Point::new(64.0, 32.0),
            rotation: 0.2,
            scale: 1.25,
            opacity: 0.5,
        }),
        5 => s.push_layer_with_opacity(rect(0.0, 0.0, 192.0, 192.0), 0.5),
        _ => unreachable!(),
    }
}

fn close(s: &mut Scene, kind: usize) {
    match kind {
        4 => s.pop_transform(),
        5 => s.pop_layer(),
        _ => s.pop_clip(),
    }
}

#[test]
fn input_toast_chrome_active_scopes_fall_back_but_balanced_scopes_do_not_disable_slug() {
    for kind in 0..6 {
        for closed in [false, true] {
            let (mut actual, mut old) = (scene(), scene());
            for s in [&mut actual, &mut old] {
                scope(s, kind);
                // A balanced nested scope must not hide an active ancestor.
                s.push_clip(rect(0.0, 0.0, 192.0, 192.0));
                s.pop_clip();
                if closed {
                    close(s, kind);
                }
            }
            let index = actual.primitives.len();
            text_field(
                &mut actual,
                rect(8.0, 8.0, 120.0, 36.0),
                "42",
                input_style(),
            );
            legacy::text_field(&mut old, rect(8.0, 8.0, 120.0, 36.0), "42", input_style());
            preserved(actual, old, &[index], closed);
        }
    }
}

#[test]
fn input_toast_chrome_radius_and_minimum_or_collapsed_insets_have_independent_geometry() {
    for (radius, effective) in [(-2.0, 0.0), (0.0, 0.0), (6.0, 6.0), (100.0, 12.0)] {
        for (width, inset) in [
            (-2.0, 1.0),
            (0.0, 1.0),
            (0.25, 1.0),
            (2.0, 2.0),
            (100.0, 12.0),
        ] {
            let style = InputStyle {
                corner_radius: radius,
                stroke_width: width,
                ..input_style()
            };
            let (actual, old) = input_pair(rect(8.0, 8.0, 48.0, 24.0), style, None);
            #[cfg(feature = "slug")]
            {
                use mikui_vector2d::{PathCommand, Vec2};
                let Primitive::VectorPathWithBorder {
                    fill,
                    border,
                    border_color,
                } = &actual.primitives[0]
                else {
                    panic!("bordered path")
                };
                assert_eq!(fill.origin_px, [8.0, 8.0]);
                assert_eq!(fill.scale_px_per_unit, 1.0);
                assert_eq!(fill.fill_color, Some(style.fill));
                assert_eq!(*border_color, style.stroke);
                let ends = [
                    (effective, 0.0),
                    (48.0 - effective, 0.0),
                    (48.0, -effective),
                    (48.0, -(24.0 - effective)),
                    (48.0 - effective, -24.0),
                    (effective, -24.0),
                    (0.0, -(24.0 - effective)),
                    (0.0, -effective),
                    (effective, 0.0),
                ];
                for (command, (x, y)) in fill.path.commands.iter().zip(ends) {
                    let to = match command {
                        PathCommand::MoveTo(p)
                        | PathCommand::LineTo(p)
                        | PathCommand::CubicTo { to: p, .. } => *p,
                        _ => panic!("tangent"),
                    };
                    assert_eq!(to, Vec2::new(x, y));
                }
                assert_eq!(fill.path.commands.last(), Some(&PathCommand::Close));
                assert!(border.commands.starts_with(&fill.path.commands));
                let inner_radius = (effective - inset).max(0.0);
                let inner = [
                    (inset + inner_radius, -inset),
                    (inset, -inset - inner_radius),
                    (inset, -24.0 + inset + inner_radius),
                    (inset + inner_radius, -24.0 + inset),
                    (48.0 - inset - inner_radius, -24.0 + inset),
                    (48.0 - inset, -24.0 + inset + inner_radius),
                    (48.0 - inset, -inset - inner_radius),
                    (48.0 - inset - inner_radius, -inset),
                    (inset + inner_radius, -inset),
                ];
                let hole = &border.commands[fill.path.commands.len()..];
                assert_eq!(hole.len(), 10);
                for (command, (x, y)) in hole.iter().zip(inner) {
                    let to = match command {
                        PathCommand::MoveTo(p)
                        | PathCommand::LineTo(p)
                        | PathCommand::CubicTo { to: p, .. } => *p,
                        _ => panic!("inner tangent"),
                    };
                    assert_eq!(to, Vec2::new(x, y), "independent inset {width}");
                }
                assert_eq!(hole.last(), Some(&PathCommand::Close));
            }
            #[cfg(not(feature = "slug"))]
            let _ = (effective, inset);
            preserved(actual, old, &[0], true);
        }
    }
}

#[test]
fn input_toast_chrome_invalid_authored_values_keep_quad_bits() {
    for (bounds, style) in [
        (rect(f32::NAN, 8.0, 48.0, 24.0), input_style()),
        (rect(8.0, 8.0, f32::INFINITY, 24.0), input_style()),
        (
            rect(8.0, 8.0, 48.0, 24.0),
            InputStyle {
                corner_radius: f32::NAN,
                ..input_style()
            },
        ),
        (
            rect(8.0, 8.0, 48.0, 24.0),
            InputStyle {
                stroke_width: f32::INFINITY,
                ..input_style()
            },
        ),
        (
            rect(8.0, 8.0, 48.0, 24.0),
            InputStyle {
                fill: Color::rgba(f32::NAN, 0.0, 1.0, 1.0),
                ..input_style()
            },
        ),
        (
            rect(8.0, 8.0, 48.0, 24.0),
            InputStyle {
                stroke: Color::rgba(1.0, f32::INFINITY, 0.0, 1.0),
                ..input_style()
            },
        ),
        (
            rect(8.0, 8.0, 48.0, 24.0),
            InputStyle {
                fill: Color::rgba(0.0, 0.0, 1.0, -0.5),
                ..input_style()
            },
        ),
        (
            rect(8.0, 8.0, 48.0, 24.0),
            InputStyle {
                stroke: Color::rgba(1.0, 0.0, 0.0, 1.5),
                ..input_style()
            },
        ),
    ] {
        let (actual, old) = input_pair(bounds, style, None);
        let bits = |s: &Scene| {
            let Primitive::Quad(q) = s.primitives[0] else {
                panic!("authored Quad")
            };
            let stroke = q.stroke.unwrap();
            [
                q.rect.origin.x,
                q.rect.origin.y,
                q.rect.size.width,
                q.rect.size.height,
                q.corner_radii.top_left,
                q.fill.r,
                q.fill.g,
                q.fill.b,
                q.fill.a,
                stroke.color.r,
                stroke.color.g,
                stroke.color.b,
                stroke.color.a,
                stroke.width,
            ]
            .map(f32::to_bits)
        };
        assert_eq!(bits(&actual), bits(&old));
    }
}

#[cfg(all(feature = "gpu-tests", not(target_arch = "wasm32")))]
#[path = "input_toast_gpu.rs"]
mod gpu;
