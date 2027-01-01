//! What the walker paints for every state of the Switch, against the generated
//! module. No value is typed here.

use mikui_core::components::{Label, Mikui, Switch, SwitchSize, View};
use mikui_core::layout::Direction;
use mikui_runtime::NodeId;
use mikui_style::measured::shadcn_nova::switch as measured;
use mikui_style::recipe::Color as Recipe;
use mikui_text::BitmapTextSystem;

use super::BlendSpace;
use crate::bridge::WgpuRendererRegistry;
use crate::scene::Primitive;
use crate::theme::{recipe_color, WgpuTheme};
use crate::types::{Color, Rect, Size};
use crate::walker::{
    walk_app_tree, walk_app_tree_cached_with_capabilities, WalkCache, WalkOptions, WalkOutput,
};

#[derive(Clone, Copy, Debug)]
struct Case {
    size: SwitchSize,
    checked: bool,
    disabled: bool,
    invalid: bool,
    focused: bool,
    rtl: bool,
    dark: bool,
}

fn cases() -> impl Iterator<Item = Case> {
    (0..128u32).map(|bits| {
        let bit = |i: u32| bits & (1 << i) != 0;
        Case {
            size: if bit(0) {
                SwitchSize::Sm
            } else {
                SwitchSize::Default
            },
            checked: bit(1),
            disabled: bit(2),
            invalid: bit(3),
            focused: bit(4),
            rtl: bit(5),
            dark: bit(6),
        }
    })
}

fn theme(dark: bool) -> WgpuTheme {
    if dark {
        WgpuTheme::dark()
    } else {
        WgpuTheme::light()
    }
}

fn walk(
    app: &Mikui,
    theme: WgpuTheme,
    focused: Option<NodeId>,
    space: BlendSpace,
    layers: bool,
    backdrop: Option<Color>,
) -> WalkOutput {
    let text_system = BitmapTextSystem::new();
    let registry = WgpuRendererRegistry::with_defaults();
    let options = WalkOptions {
        viewport: Size::new(320.0, 240.0),
        theme,
        text_system: &text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &Default::default(),
        hovered_node: None,
        armed_node: None,
        focused_node: focused,
        root_backdrop: backdrop,
        blend_space: space,
    };
    if layers {
        walk_app_tree_cached_with_capabilities(
            app.tree(),
            &registry,
            &options,
            &mut WalkCache::default(),
            true,
        )
        .unwrap()
        .0
    } else {
        walk_app_tree(app.tree(), &registry, &options).unwrap()
    }
}

/// One painted shape: its box, fill and border.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shape {
    rect: Rect,
    fill: Color,
    border: Option<Color>,
}

fn shape(primitive: &Primitive) -> Option<Shape> {
    #[cfg(feature = "slug")]
    let placed = |path: &crate::scene::PlacedVectorPath| {
        let bounds = path.path.bounds;
        Rect::new(
            crate::types::Point::new(path.origin_px[0], path.origin_px[1]),
            Size::new(bounds.max.x - bounds.min.x, bounds.max.y - bounds.min.y),
        )
    };
    match primitive {
        Primitive::Quad(quad) => Some(Shape {
            rect: quad.rect,
            fill: quad.fill,
            border: quad.stroke.map(|stroke| stroke.color),
        }),
        #[cfg(feature = "slug")]
        Primitive::VectorPath(path) => Some(Shape {
            rect: placed(path),
            fill: path.fill_color?,
            border: None,
        }),
        #[cfg(feature = "slug")]
        Primitive::VectorPathWithBorder {
            fill, border_color, ..
        } => Some(Shape {
            rect: placed(fill),
            fill: fill.fill_color?,
            border: Some(*border_color),
        }),
        _ => None,
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

fn assert_rect(found: Rect, expected: [f32; 4], at: &str) {
    let found = [
        found.origin.x,
        found.origin.y,
        found.size.width,
        found.size.height,
    ];
    assert!(
        found.iter().zip(expected).all(|(a, b)| close(*a, b)),
        "{at}: {found:?}, expected {expected:?}"
    );
}

// CSS compositing, on the encoded channels.
fn over(top: Color, bottom: Color) -> Color {
    let mix = |t: f32, b: f32| t * top.a + b * (1.0 - top.a);
    Color::rgba(
        mix(top.r, bottom.r),
        mix(top.g, bottom.g),
        mix(top.b, bottom.b),
        1.0,
    )
}

/// What a `space` target shows of `paint` over an opaque `under`.
fn shown(paint: Color, under: Color, space: BlendSpace) -> Color {
    match space {
        BlendSpace::SrgbDirect => over(paint, under),
        BlendSpace::Linear => {
            let [p, u] = [paint, under].map(Color::to_linear_rgba);
            let mix = |i: usize| {
                let v: f32 = p[i] * paint.a + u[i] * (1.0 - paint.a);
                if v <= 0.003_130_8 {
                    v * 12.92
                } else {
                    1.055 * v.powf(1.0 / 2.4) - 0.055
                }
            };
            Color::rgba(mix(0), mix(1), mix(2), 1.0)
        }
    }
}

fn assert_color(found: Color, expected: Color, tolerance: f32, at: &str) {
    let off = [
        found.r - expected.r,
        found.g - expected.g,
        found.b - expected.b,
    ]
    .into_iter()
    .fold(0.0_f32, |worst, d| worst.max(d.abs()))
        * 255.0;
    assert!(
        off <= tolerance,
        "{at}: {found:?}, expected {expected:?}, {off} of 255 apart"
    );
}

fn check(case: Case, space: BlendSpace, layers: bool) {
    let at = format!("{case:?} {space:?} layers={layers}");
    let theme = theme(case.dark);
    let color = |paint: mikui_style::element::Paint| {
        let mikui_style::element::Paint::Themed { light, dark } = paint else {
            panic!("{at}: {paint:?}");
        };
        let recipe: Recipe = if case.dark { dark } else { light };
        recipe_color(recipe, &theme.tokens)
    };
    let size = match case.size {
        SwitchSize::Default => measured::Size::Default,
        SwitchSize::Sm => measured::Size::Sm,
    };
    let width = measured::root_width(size);
    let height = measured::root_height(size);
    let thumb = measured::thumb_width(size);
    let border = measured::ROOT_BORDER_WIDTH;

    let app = Mikui::new().child(
        View::new()
            .direction(if case.rtl {
                Direction::Rtl
            } else {
                Direction::Ltr
            })
            .class("flex p-4")
            .child(
                Switch::new()
                    .aria_label("Name")
                    .size(case.size)
                    .checked(case.checked)
                    .disabled(case.disabled)
                    .invalid(case.invalid),
            ),
    );
    let tree = app.tree();
    let id = tree
        .get(tree.get(tree.root()).unwrap().children[0])
        .unwrap()
        .children[0];
    let output = walk(&app, theme, case.focused.then_some(id), space, layers, None);

    // The accessibility box is the node's box.
    let node = output.layouts.iter().find(|l| l.node == id).unwrap().rect;
    let [x, y] = [node.origin.x, node.origin.y];
    assert!(
        (node.size.width - width).abs() <= 0.5 && (node.size.height - height).abs() <= 0.5,
        "{at}: node {node:?}"
    );

    // Hit area: the measured insets are from inside the border.
    let inset = measured::HIT_AREA_INSET;
    let hit = output.hit_tests.iter().find(|h| h.node == id).unwrap();
    assert_eq!(hit.disabled, case.disabled, "{at}");
    assert_rect(
        hit.rect,
        [
            x + inset.left + border,
            y + inset.top + border,
            width - inset.left - inset.right - 2.0 * border,
            height - inset.top - inset.bottom - 2.0 * border,
        ],
        &format!("{at} hit"),
    );

    let primitives = &output.scene.primitives;
    let focused = case.focused && !case.disabled;
    let ringed = case.invalid || focused;
    // Over an opaque backdrop a linear target takes the colours themselves.
    let use_layer = case.disabled && space == BlendSpace::SrgbDirect;
    let layer: Vec<_> = primitives
        .iter()
        .filter_map(|p| match p {
            Primitive::PushLayer(marker) => Some(*marker),
            _ => None,
        })
        .collect();
    assert_eq!(layer.len(), usize::from(use_layer), "{at}: layers");
    let spread = measured::root_shadows(true, false)[0].spread;
    if let [marker] = layer[..] {
        assert_eq!(marker.opacity, measured::root_opacity(true), "{at}");
        // Everything inside the layer, the ring included.
        assert!(
            marker.rect.origin.x <= x - spread
                && marker.rect.origin.y <= y - spread
                && marker.rect.width_end() >= x + width + spread
                && marker.rect.height_end() >= y + height + spread,
            "{at}: {marker:?}"
        );
        assert!(matches!(primitives.first(), Some(Primitive::PushLayer(_))));
        assert!(matches!(primitives.last(), Some(Primitive::PopLayer)));
    }

    let shapes: Vec<_> = primitives.iter().filter_map(shape).collect();
    assert_eq!(shapes.len(), 2 + usize::from(ringed), "{at}: {shapes:?}");

    let translation = measured::thumb_translation(case.rtl, case.checked);
    let start = if case.rtl {
        x + width - border - thumb
    } else {
        x + border
    };
    assert_rect(
        shapes[0].rect,
        [x, y, width, height],
        &format!("{at} track"),
    );
    assert_rect(
        shapes[1].rect,
        [
            start + translation.x.fraction * thumb + translation.x.px,
            y + (height - thumb) / 2.0 + translation.y.fraction * thumb + translation.y.px,
            thumb,
            thumb,
        ],
        &format!("{at} thumb"),
    );
    // The thumb ends one border from the side it travels to.
    let far = case.checked != case.rtl;
    let edge = if far {
        x + width - shapes[1].rect.width_end()
    } else {
        shapes[1].rect.origin.x - x
    };
    assert!(close(edge, border), "{at}: thumb {edge} from its side");
    if ringed {
        assert_rect(
            shapes[2].rect,
            [
                x - spread,
                y - spread,
                width + 2.0 * spread,
                height + 2.0 * spread,
            ],
            &format!("{at} ring"),
        );
        assert_eq!(shapes[2].fill.a, 0.0, "{at}: the ring is a stroke");
    }

    // What CSS shows, composited on the page.
    let page = theme.tokens.surface.with_alpha(1.0);
    let opacity = if case.disabled {
        measured::root_opacity(true)
    } else {
        1.0
    };
    // The layer applies the group opacity itself.
    let in_shapes = if use_layer { 1.0 } else { opacity };
    let group = |css: Color| {
        let mut css = css;
        css.a = in_shapes;
        over(css, page)
    };
    let track = over(color(measured::root_fill(case.checked)), page);
    let border_color = color(measured::root_border_color(case.invalid, focused));
    let thumb_color = over(color(measured::thumb_fill(case.checked)), track);
    let ring = ringed.then(|| color(measured::root_shadows(case.invalid, focused)[0].color));

    assert_color(
        shown(shapes[0].fill, page, space),
        group(track),
        1.0,
        &format!("{at} track fill"),
    );
    // Opaque, or the track would show through it.
    assert_eq!(shapes[1].fill.a, 1.0, "{at}: thumb alpha");
    assert_color(
        shapes[1].fill,
        group(thumb_color),
        1.0,
        &format!("{at} thumb fill"),
    );
    if border_color.a > 0.0 {
        let found = shapes[0].border.expect("border");
        assert_color(
            shown(found, shown(shapes[0].fill, page, space), space),
            group(over(border_color, track)),
            1.0,
            &format!("{at} border"),
        );
    } else {
        assert!(
            shapes[0].border.is_none_or(|border| border.a == 0.0),
            "{at}: {shapes:?}"
        );
    }
    if let Some(ring) = ring {
        let found = shapes[2].border.expect("ring stroke");
        assert_color(
            shown(found, page, space),
            group(over(ring, page)),
            1.0,
            &format!("{at} ring"),
        );
    }
}

#[test]
fn every_state_paints_the_measured_switch() {
    for case in cases() {
        // The browser canvas's default, a layer-capable native window, and
        // the canvas's direct mode.
        check(case, BlendSpace::Linear, false);
        check(case, BlendSpace::Linear, true);
        check(case, BlendSpace::SrgbDirect, false);
    }
}

#[test]
fn over_an_unknown_backdrop_a_disabled_switch_keeps_its_alpha() {
    let app = Mikui::new().child(Switch::new().disabled(true).checked(true));
    let theme = theme(false);
    let output = walk(
        &app,
        theme,
        None,
        BlendSpace::Linear,
        false,
        Some(Color::TRANSPARENT),
    );
    let shapes: Vec<_> = output.scene.primitives.iter().filter_map(shape).collect();
    let opacity = measured::root_opacity(true);
    for shape in &shapes {
        assert!(close(shape.fill.a, opacity), "{shapes:?}");
    }
}

#[test]
fn a_switch_in_a_row_is_centred_on_its_label_in_both_directions() {
    for size in [SwitchSize::Default, SwitchSize::Sm] {
        for direction in [Direction::Ltr, Direction::Rtl] {
            let app = Mikui::new().child(
                View::new()
                    .direction(direction)
                    .class("flex items-center gap-2")
                    .child(Switch::new().id("airplane").size(size))
                    .child(Label::new("Airplane Mode").for_id("airplane")),
            );
            let tree = app.tree();
            let row = tree
                .get(tree.get(tree.root()).unwrap().children[0])
                .unwrap();
            let output = walk(&app, theme(false), None, BlendSpace::Linear, false, None);
            let rect = |id| output.layouts.iter().find(|l| l.node == id).unwrap().rect;
            let [switch, label] = [rect(row.children[0]), rect(row.children[1])];
            let centre = |r: Rect| r.origin.y + r.size.height / 2.0;
            assert!(
                (centre(switch) - centre(label)).abs() <= 0.5,
                "{size:?} {direction:?}: {switch:?} {label:?}"
            );
            let apart = match direction {
                Direction::Ltr => label.origin.x - switch.width_end(),
                Direction::Rtl => switch.origin.x - label.width_end(),
            };
            assert!(apart > 0.0, "{size:?} {direction:?}: {switch:?} {label:?}");
            // The painted track is in the node's box.
            let track = output.scene.primitives.iter().find_map(shape).unwrap();
            assert!(
                (track.rect.origin.x - switch.origin.x).abs() <= 0.5
                    && (centre(track.rect) - centre(switch)).abs() <= 0.5,
                "{track:?} {switch:?}"
            );
        }
    }
}

#[test]
fn an_own_label_follows_the_track_and_is_reached_by_a_press() {
    for size in [SwitchSize::Default, SwitchSize::Sm] {
        for direction in [Direction::Ltr, Direction::Rtl] {
            let app = Mikui::new().child(
                View::new()
                    .direction(direction)
                    .child(Switch::new().size(size).label("Airplane Mode")),
            );
            let tree = app.tree();
            let id = tree
                .get(tree.get(tree.root()).unwrap().children[0])
                .unwrap()
                .children[0];
            let output = walk(&app, theme(false), None, BlendSpace::Linear, false, None);
            let node = output.layouts.iter().find(|l| l.node == id).unwrap().rect;
            let track = output.scene.primitives.iter().find_map(shape).unwrap().rect;
            let text = output
                .scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Text(text) => Some(text.rect),
                    _ => None,
                })
                .unwrap();
            let centre = |r: Rect| r.origin.y + r.size.height / 2.0;
            assert!(close(centre(track), centre(text)), "{track:?} {text:?}");
            // At the end of a stretched box from right to left.
            match direction {
                Direction::Ltr => {
                    assert!(text.origin.x >= track.width_end());
                    assert!(close(track.origin.x, node.origin.x));
                }
                Direction::Rtl => {
                    assert!(text.width_end() <= track.origin.x);
                    assert!(
                        (track.width_end() - node.width_end()).abs() <= 0.5,
                        "{track:?} {node:?}"
                    );
                }
            }
            let hit = output.hit_tests.iter().find(|h| h.node == id).unwrap().rect;
            assert!(
                hit.origin.x <= text.origin.x && hit.width_end() >= text.width_end(),
                "{hit:?} {text:?}"
            );
        }
    }
}
