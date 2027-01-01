//! `Tabs` as the walker paints them.

use std::collections::HashMap;

use mikui_core::components::tabs::{self, Orientation, TabItem, Variant};
use mikui_core::components::{Mikui, Tabs, Text as CoreText};
use mikui_runtime::tree::Retired;
use mikui_runtime::{AppTree, Direction, NodeId};
use mikui_style::element::Paint;
use mikui_style::measured::shadcn_nova::{tabs as measured, tabs_trigger as trigger};
use mikui_text::BitmapTextSystem;

use super::tabs::{look, underline_rect};
use super::{
    preformatted, walk_app_tree, walk_app_tree_cached, WalkCache, WalkOptions, WalkOutput,
};
use crate::bridge::WgpuRendererRegistry;
use crate::scene::{Primitive, Quad};
use crate::theme::{srgb_over, WgpuTheme};
use crate::types::{Color, Point, Rect, Size};
use crate::BlendSpace;

#[derive(Clone, Copy, Default)]
struct Input {
    hovered: Option<NodeId>,
    focused: Option<NodeId>,
    dark: bool,
}

fn theme(dark: bool) -> WgpuTheme {
    if dark {
        WgpuTheme::dark()
    } else {
        WgpuTheme::light()
    }
}

fn with_options<R>(input: Input, walk: impl FnOnce(&WalkOptions<'_>) -> R) -> R {
    let text_system = BitmapTextSystem::new();
    let offsets = HashMap::new();
    walk(&WalkOptions {
        viewport: Size::new(800., 600.),
        theme: theme(input.dark),
        text_system: &text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &offsets,
        hovered_node: input.hovered,
        armed_node: None,
        focused_node: input.focused,
        root_backdrop: None,
        blend_space: BlendSpace::SrgbDirect,
    })
}

fn walk(tree: &AppTree, input: Input) -> WalkOutput {
    with_options(input, |options| {
        walk_app_tree(tree, &WgpuRendererRegistry::with_defaults(), options).expect("walk")
    })
}

fn cached(tree: &AppTree, input: Input, cache: &mut WalkCache) -> WalkOutput {
    with_options(input, |options| {
        let registry = WgpuRendererRegistry::with_defaults();
        walk_app_tree_cached(tree, &registry, options, cache)
            .expect("walk")
            .0
    })
}

fn three(variant: Variant, orientation: Orientation, off: bool) -> Tabs {
    Tabs::new()
        .variant(variant)
        .orientation(orientation)
        .item(TabItem::new("Alpha").content(CoreText::new("first")))
        .item(TabItem::new("Beta").content(CoreText::new("second")))
        .item(TabItem::new("Gamma").disabled(off))
}

fn tree(view: Tabs) -> AppTree {
    Mikui::new().child(view).into_parts().0
}

fn wrapper(tree: &AppTree) -> NodeId {
    tree.get(tree.root()).unwrap().children[0]
}

fn triggers(tree: &AppTree) -> Vec<NodeId> {
    tabs::read(tree, wrapper(tree)).unwrap().triggers
}

fn list(tree: &AppTree) -> NodeId {
    tabs::read(tree, wrapper(tree)).unwrap().list
}

fn rect(output: &WalkOutput, node: NodeId) -> Rect {
    let found = output.layouts.iter().find(|layout| layout.node == node);
    found.expect("laid out").rect
}

fn color(paint: Paint, dark: bool) -> Color {
    preformatted::color(paint, &theme(dark))
}

fn quads(output: &WalkOutput) -> impl Iterator<Item = &Quad> {
    output.scene.primitives.iter().filter_map(|p| match p {
        Primitive::Quad(quad) => Some(quad),
        _ => None,
    })
}

fn quad_at(output: &WalkOutput, rect: Rect) -> Option<&Quad> {
    quads(output).find(|quad| quad.rect == rect)
}

/// The fills that colour `point`, in paint order: what a quad's fill or stroke
/// covers there, and any shadow that no clip keeps away from it.
fn inked(output: &WalkOutput, point: Point) -> Vec<Color> {
    let inside = |r: Rect| {
        point.x > r.origin.x
            && point.y > r.origin.y
            && point.x < r.width_end()
            && point.y < r.height_end()
    };
    let mut clips: Vec<Rect> = Vec::new();
    let mut found = Vec::new();
    for primitive in &output.scene.primitives {
        match primitive {
            Primitive::PushClip(clip) => clips.push(*clip),
            Primitive::PopClip => {
                clips.pop();
            }
            Primitive::Quad(quad) if inside(quad.rect) => {
                if quad.fill.a > 0. {
                    found.push(quad.fill);
                }
                if let Some(stroke) = quad.stroke {
                    let hole = quad.rect.expand(-stroke.width);
                    if stroke.color.a > 0. && !inside(hole) {
                        found.push(stroke.color);
                    }
                }
            }
            // None here reaches further than this.
            Primitive::Shadow(shadow)
                if inside(shadow.rect.expand(8.)) && clips.iter().all(|&clip| inside(clip)) =>
            {
                found.push(shadow.color);
            }
            _ => {}
        }
    }
    found
}

#[test]
fn every_state_takes_the_generated_values() {
    for (variant, generated) in [
        (Variant::Default, trigger::Variant::Default),
        (Variant::Line, trigger::Variant::Line),
    ] {
        for bits in 0..16 {
            let [selected, hover, focus, disabled] = [1, 2, 4, 8].map(|bit| bits & bit != 0);
            let look = look(variant, selected, hover, focus, disabled);
            assert_eq!(look.fill, trigger::root_fill(generated, selected));
            assert_eq!(
                look.border,
                trigger::root_border_color(generated, selected, focus)
            );
            assert_eq!(
                look.shadows,
                trigger::root_shadows(generated, selected, focus)
            );
            assert_eq!(
                look.outline,
                focus.then(|| (
                    trigger::root_outline_color(true),
                    trigger::root_outline_width(true)
                ))
            );
            assert_eq!(
                look.text,
                trigger::root_text_color(selected, hover && !disabled)
            );
            assert_eq!(
                look.underline,
                trigger::underline_opacity(generated, selected)
            );
            assert_eq!(look.opacity, trigger::root_opacity(disabled));
        }
    }
}

#[test]
fn the_list_and_the_selected_trigger_are_painted_in_their_boxes() {
    for dark in [false, true] {
        let tree = tree(three(Variant::Default, Orientation::Horizontal, false));
        let out = walk(
            &tree,
            Input {
                dark,
                ..Default::default()
            },
        );
        let list_rect = rect(&out, list(&tree));
        let list_quad = quad_at(&out, list_rect).expect("list");
        let fill = color(measured::list_fill(measured::Variant::Default), dark);
        assert_eq!(list_quad.fill, fill);
        assert_eq!(list_rect.size.height, 32.);
        let selected = rect(&out, triggers(&tree)[0]);
        assert_eq!((selected.origin.y, selected.size.height), (3.5, 25.));
        let quad = quad_at(&out, selected).expect("selected");
        let generated = trigger::Variant::Default;
        assert_eq!(
            quad.fill,
            color(trigger::root_fill(generated, true), dark),
            "{dark}"
        );
        assert_eq!(quad.stroke.unwrap().width, trigger::ROOT_BORDER_WIDTH);
        assert!(quad_at(&out, rect(&out, triggers(&tree)[1])).is_none());
        assert_eq!(list_quad.stroke.unwrap().color.a, 0.);
        let inked = inked(&out, selected.center());
        if dark {
            // A clear fill: the shadows stay outside.
            assert_eq!(inked.len(), 2);
        } else {
            // An opaque fill covers them, corners included.
            assert_eq!(inked.last(), Some(&quad.fill));
            assert_eq!(quad.fill.a, 1.);
            let clips = |p: &Primitive| matches!(p, Primitive::PushClip(_));
            assert!(!out.scene.primitives.iter().any(clips));
        }
    }
}

/// The colour a label is painted in.
fn text_color(out: &WalkOutput, label: &str) -> Color {
    out.scene
        .primitives
        .iter()
        .find_map(|p| match p {
            Primitive::Text(text) if text.content == label => Some(text.style.color),
            _ => None,
        })
        .expect("painted")
}

#[test]
fn texts_take_the_measured_colour_and_hover_over_a_label() {
    let tree = tree(three(Variant::Default, Orientation::Horizontal, false));
    let rest = walk(&tree, Input::default());
    let under = color(measured::list_fill(measured::Variant::Default), false);
    let idle = color(trigger::root_text_color(false, false), false);
    assert_eq!(text_color(&rest, "Beta"), srgb_over(idle, under));
    let label = tree.get(triggers(&tree)[1]).unwrap().children[0];
    for hovered in [triggers(&tree)[1], label] {
        let out = walk(
            &tree,
            Input {
                hovered: Some(hovered),
                ..Default::default()
            },
        );
        let over = color(trigger::root_text_color(false, true), false);
        assert_eq!(text_color(&out, "Beta"), srgb_over(over, under));
    }
    #[cfg(native_shell)]
    {
        assert!(super::tabs::hovers(&tree, label));
        let off = self::tree(three(Variant::Default, Orientation::Horizontal, true));
        let disabled = triggers(&off)[2];
        assert!(!super::tabs::hovers(&off, disabled));
        assert!(!super::tabs::hovers(
            &off,
            off.get(disabled).unwrap().children[0]
        ));
        assert!(!super::tabs::hovers(&tree, list(&tree)));
    }
}

#[test]
fn a_focused_trigger_has_one_ring_and_is_not_tinted() {
    for dark in [false, true] {
        // Over the list: nothing on an idle tab, and the selected one's fill,
        // which in light is opaque over its shadows.
        for at in [1, 0] {
            let tree = tree(three(Variant::Default, Orientation::Horizontal, false));
            let node = triggers(&tree)[at];
            let out = walk(
                &tree,
                Input {
                    focused: Some(node),
                    dark,
                    ..Default::default()
                },
            );
            let own = rect(&out, node);
            let under = inked(&out, own.center());
            match (at, dark) {
                (1, _) => assert_eq!(under.len(), 1, "{dark}"),
                (_, true) => assert_eq!(under.len(), 2),
                _ => assert_eq!(under.last(), Some(&quad_at(&out, own).unwrap().fill)),
            }
            let ring: Vec<_> = quads(&out)
                .filter(|quad| quad.rect == own.expand(3.) || quad.rect == own.expand(1.))
                .collect();
            assert_eq!(ring.len(), 2, "shadow ring and outline");
            assert!(ring.iter().all(|quad| quad.fill.a == 0.));
            let border = quad_at(&out, own).unwrap().stroke.unwrap().color;
            let generated = trigger::root_border_color(trigger::Variant::Default, at == 0, true);
            assert_eq!(border.a > 0., color(generated, dark).a > 0.);
            // No second ring inside the box.
            assert!(
                quads(&out).all(|quad| quad.stroke.is_none() || quad.rect != own.expand(-1.)),
                "{dark} {at}"
            );
        }
    }
}

#[test]
fn the_underline_counts_from_the_padding_box() {
    let at = Rect::new(Point::new(10., 20.), Size::new(100., 30.));
    let line = |x, y, w, h| Rect::new(Point::new(x, y), Size::new(w, h));
    for rtl in [false, true] {
        assert_eq!(
            underline_rect(at, Orientation::Horizontal, rtl),
            line(11., 52., 98., 2.)
        );
    }
    assert_eq!(
        underline_rect(at, Orientation::Vertical, false),
        line(111., 21., 2., 28.)
    );
    assert_eq!(
        underline_rect(at, Orientation::Vertical, true),
        line(7., 21., 2., 28.)
    );
}

#[test]
fn only_the_selected_line_trigger_is_underlined() {
    for orientation in [Orientation::Horizontal, Orientation::Vertical] {
        for rtl in [false, true] {
            let mut tree = tree(three(Variant::Line, orientation, false));
            if rtl {
                let root = wrapper(&tree);
                assert!(tree.set_direction(root, Some(Direction::Rtl)));
            }
            let out = walk(&tree, Input::default());
            let fill = color(trigger::UNDERLINE_FILL, false);
            let lines: Vec<_> = quads(&out).filter(|quad| quad.fill == fill).collect();
            assert_eq!(lines.len(), 1);
            let selected = rect(&out, triggers(&tree)[0]);
            assert_eq!(lines[0].rect, underline_rect(selected, orientation, rtl));
            let list = rect(&out, list(&tree));
            assert!(quad_at(&out, list).is_none() && quad_at(&out, selected).is_none());
        }
    }
}

#[test]
fn a_disabled_trigger_is_faded_once_and_shows_its_ring() {
    let idle = color(trigger::root_text_color(false, false), false);
    let half = idle.multiply_alpha(trigger::root_opacity(true));
    // By itself, by its group, and both.
    for view in [
        three(Variant::Default, Orientation::Horizontal, true),
        three(Variant::Default, Orientation::Horizontal, false).disabled(true),
        three(Variant::Default, Orientation::Horizontal, true).disabled(true),
    ] {
        let tree = tree(view);
        let node = triggers(&tree)[2];
        let out = walk(
            &tree,
            Input {
                focused: Some(node),
                hovered: Some(node),
                ..Default::default()
            },
        );
        assert_eq!(text_color(&out, "Gamma"), half);
        let own = rect(&out, node);
        assert!(quad_at(&out, own.expand(1.)).is_some(), "outline");
        // The panel is as it is in an enabled group.
        let enabled = walk(
            &self::tree(three(Variant::Default, Orientation::Horizontal, false)),
            Input::default(),
        );
        assert_eq!(text_color(&out, "first"), text_color(&enabled, "first"));
    }
}

#[test]
fn a_linear_target_takes_translucent_paint_as_css_mixes_it() {
    let tree = tree(three(Variant::Default, Orientation::Horizontal, false));
    let input = Input {
        dark: true,
        ..Default::default()
    };
    let out = with_options(input, |options| {
        let options = WalkOptions {
            blend_space: BlendSpace::Linear,
            ..*options
        };
        walk_app_tree(&tree, &WgpuRendererRegistry::with_defaults(), &options).expect("walk")
    });
    let under = color(measured::list_fill(measured::Variant::Default), true);
    let fill = color(trigger::root_fill(trigger::Variant::Default, true), true);
    let painted = quad_at(&out, rect(&out, triggers(&tree)[0]))
        .expect("selected")
        .fill;
    assert_eq!(
        painted,
        crate::theme::css_neutral_fill(fill, under, BlendSpace::Linear)
    );
    assert_ne!(painted.a, fill.a);
}

/// Run `view` again over `tree`.
fn rerun(tree: &mut AppTree, view: Tabs) {
    let spare = self::tree(view);
    let (root, spare_root) = (tree.root(), spare.root());
    let mut retired = Retired::default();
    mikui_runtime::reconcile::reconcile(tree, root, spare, spare_root, &mut retired)
        .expect("applies");
}

#[test]
fn a_cached_walk_is_a_fresh_walk_after_each_change() {
    let view = |variant, off| three(variant, Orientation::Horizontal, off);
    let mut tree = tree(view(Variant::Default, false));
    let mut cache = WalkCache::new();
    let mut check = |tree: &AppTree, input: Input, after: &str| {
        let kept = cached(tree, input, &mut cache).scene.primitives;
        assert_eq!(kept, walk(tree, input).scene.primitives, "{after}");
    };
    let mut input = Input::default();
    check(&tree, input, "the start");
    let root = wrapper(&tree);
    tabs::select(&mut tree, root, 1);
    check(&tree, input, "a selection");
    input.focused = Some(triggers(&tree)[1]);
    check(&tree, input, "focus");
    input.focused = Some(triggers(&tree)[0]);
    check(&tree, input, "a focus move");
    input.hovered = Some(triggers(&tree)[0]);
    check(&tree, input, "hover");

    let revisions = |tree: &AppTree| {
        let ids = std::iter::once(list(tree)).chain(triggers(tree));
        ids.map(|id| tree.subtree_revision(id)).collect::<Vec<_>>()
    };
    let before = revisions(&tree);
    rerun(&mut tree, view(Variant::Default, true));
    assert_ne!(before[3], revisions(&tree)[3], "a disabled tab is revised");
    check(&tree, input, "a disabled tab");
    let before = revisions(&tree);
    rerun(&mut tree, view(Variant::Line, true));
    for (old, new) in before.iter().zip(revisions(&tree)) {
        assert_ne!(*old, new, "a variant revises the list and every trigger");
    }
    check(&tree, input, "a variant");
}

#[test]
fn a_focused_panel_has_no_ring() {
    let tree = tree(three(Variant::Default, Orientation::Horizontal, false));
    let wrapper = tree.get(tree.root()).unwrap().children[0];
    let panel = tabs::read(&tree, wrapper).unwrap().panels[0].unwrap();
    let focused = Input {
        focused: Some(panel),
        ..Default::default()
    };
    assert_eq!(
        format!("{:?}", walk(&tree, focused).scene.primitives),
        format!("{:?}", walk(&tree, Input::default()).scene.primitives)
    );
}

/// What `color` shows over `under` in an sRGB target.
fn seen(color: Color, under: Color) -> Color {
    srgb_over(color, under)
}

/// The same in a linear target.
#[cfg(feature = "slug")]
fn linear_over(color: Color, under: Color) -> Color {
    let mix = |color_v: f32, under_v: f32| {
        let (color_v, under_v) = (
            mikui_color::srgb_to_linear(color_v),
            mikui_color::srgb_to_linear(under_v),
        );
        mikui_color::linear_to_srgb(color.a * color_v + (1. - color.a) * under_v)
    };
    Color::rgba(
        mix(color.r, under.r),
        mix(color.g, under.g),
        mix(color.b, under.b),
        1.,
    )
}

fn close(found: Color, wanted: Color) {
    for (found, wanted) in [
        (found.r, wanted.r),
        (found.g, wanted.g),
        (found.b, wanted.b),
    ] {
        assert!((found - wanted).abs() < 1. / 255., "{found} for {wanted}");
    }
}

#[test]
fn a_disabled_selected_trigger_is_faded_with_its_fill_as_one() {
    let tree = tree(three(Variant::Default, Orientation::Horizontal, false).disabled(true));
    let out = walk(&tree, Input::default());
    let around = srgb_over(
        color(measured::list_fill(measured::Variant::Default), false),
        super::seed_ambient_background(&theme(false), None),
    );
    let fill = color(trigger::root_fill(trigger::Variant::Default, true), false);
    let text = color(trigger::root_text_color(true, false), false);
    let opacity = trigger::root_opacity(true);
    let faded = |color: Color| seen(seen(color, fill).with_alpha(opacity), around);
    let painted = seen(fill.with_alpha(opacity), around);
    close(seen(text_color(&out, "Alpha"), painted), faded(text));
}

#[cfg(feature = "slug")]
#[test]
fn a_faded_icon_keeps_the_place_css_gives_it_in_a_linear_target() {
    use mikui_vector::Document;
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8" fill="currentColor"><path d="M0 0h8v8H0z"/></svg>"#;
    let document: Document = mikui_svg::parse_svg(svg).expect("an icon");
    let tree = tree(
        Tabs::new()
            .item(TabItem::new("Alpha"))
            .item(TabItem::new("Beta").disabled(true).icon(document)),
    );
    let out = with_options(Input::default(), |options| {
        let options = WalkOptions {
            blend_space: BlendSpace::Linear,
            ..*options
        };
        walk_app_tree(&tree, &WgpuRendererRegistry::with_defaults(), &options).expect("walk")
    });
    let ink = out
        .scene
        .primitives
        .iter()
        .find_map(|primitive| match primitive {
            Primitive::VectorPath(path) => path.fill_color,
            _ => None,
        })
        .expect("the icon");
    let under = srgb_over(
        color(measured::list_fill(measured::Variant::Default), false),
        super::seed_ambient_background(&theme(false), None),
    );
    let text = color(trigger::root_text_color(false, false), false);
    let wanted = text.multiply_alpha(trigger::root_opacity(true));
    close(linear_over(ink, under), seen(wanted, under));
}

#[test]
fn a_disabled_underline_hides_the_ring_under_it() {
    let tree = tree(
        three(Variant::Line, Orientation::Horizontal, false)
            .default_selected(2)
            .disabled(true),
    );
    let node = triggers(&tree)[2];
    let out = walk(&tree, Input::default());
    let line = underline_rect(rect(&out, node), Orientation::Horizontal, false);
    let fill = quad_at(&out, line).expect("underlined").fill;
    assert_eq!(fill.a, 1.);
    let under = super::seed_ambient_background(&theme(false), None);
    let ink = color(trigger::UNDERLINE_FILL, false);
    close(
        fill,
        seen(ink.with_alpha(trigger::root_opacity(true)), under),
    );
}
