//! A Popover's body is painted as a Card. This is its own surface and what a
//! child solves over it.

use std::collections::HashMap;
use std::f32::consts::TAU;

use mikui_core::components::popover::{Parts, Popover, Popovers};
use mikui_core::components::{Button, Mikui};
use mikui_text::BitmapTextSystem;

use super::{
    card_ambient_background, seed_ambient_background, walk_app_tree_windowed_with_presentation,
    WalkOptions,
};
use crate::bridge::WgpuRendererRegistry;
use crate::components::disabled_dim;
use crate::scene::{Primitive, Shadow};
use crate::theme::{
    card_shadow_for_blend_space, elevation_shadow_color, stroke_for_blend_space, ShadowStyle,
    WgpuTheme,
};
use crate::types::{Color, CornerRadii, Point, Rect, Size};
use crate::{BlendSpace, ButtonSize, ButtonVariant};

#[test]
fn a_popovers_body_keeps_its_surface_shadow_and_clip() {
    for (name, theme, dark) in [
        ("light", WgpuTheme::light(), false),
        ("dark", WgpuTheme::dark(), true),
    ] {
        for space in [BlendSpace::Linear, BlendSpace::SrgbDirect] {
            check(&format!("{name} {space:?}"), theme, dark, space);
        }
    }
}

fn check(case: &str, theme: WgpuTheme, dark: bool, space: BlendSpace) {
    let mut app =
        Mikui::new().child(Popover::new("open", "Title").child(Button::new("off").disabled(true)));
    let tree = app.tree_mut();
    let parts = tree
        .nodes()
        .find_map(|node| Parts::for_trigger(tree, node.id))
        .unwrap();
    let mut popovers = Popovers::default();
    popovers.open(tree, parts);

    let text_system = BitmapTextSystem::new();
    let offsets = HashMap::new();
    let viewport = Size::new(400., 600.);
    let options = WalkOptions {
        viewport,
        theme,
        text_system: &text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &offsets,
        hovered_node: None,
        armed_node: None,
        focused_node: None,
        root_backdrop: None,
        blend_space: space,
    };
    let (out, _) = walk_app_tree_windowed_with_presentation(
        tree,
        &WgpuRendererRegistry::with_defaults(),
        &options,
        Rect::new(Point::new(0., 0.), viewport),
        Some(&popovers),
        None,
        None,
    )
    .expect("walk");
    let rect = out
        .layouts
        .iter()
        .find(|layout| layout.node == parts.body)
        .expect("the body is laid out")
        .rect;

    let page = seed_ambient_background(&theme, None);
    let shadow_color = elevation_shadow_color(theme.tokens.surface, 0.1);
    let css = |blur_radius, spread| ShadowStyle {
        color: shadow_color,
        blur_radius,
        spread,
        offset_x: 0.0,
        offset_y: 1.0,
    };
    let layers = card_shadow_for_blend_space([css(3.0, 0.0), css(2.0, -1.0)], page, space);
    let ambient = card_ambient_background(theme.tokens.card_fill, Some(layers), page, space);
    let border =
        stroke_for_blend_space(theme.tokens.card_border, Color::TRANSPARENT, ambient, space);
    let width = theme.tokens.spacing.stroke_width_hairline;

    let primitives = &out.scene.primitives;
    let start = primitives
        .iter()
        .position(|p| *p == Primitive::PushClip(rect))
        .unwrap_or_else(|| panic!("{case}: the body is not clipped to its rect"));
    assert_eq!(primitives.last(), Some(&Primitive::PopClip), "{case}");

    // The painter widens a black CSS shadow's ramp; the dark theme's white
    // overlay keeps its own numbers.
    let shadows = layers.map(|layer| {
        let (blur_radius, spread) = if dark {
            (layer.blur_radius, layer.spread)
        } else {
            let ramp = layer.blur_radius / 2.0 * TAU.sqrt();
            (ramp / 0.7, layer.spread - ramp / 2.0)
        };
        Primitive::Shadow(Shadow {
            rect,
            blur_radius,
            spread,
            color: layer.color,
            corner_radii: CornerRadii::all(14.0),
            offset_x: 0.0,
            offset_y: 1.0,
        })
    });
    assert_eq!(primitives[start + 1..start + 3], shadows, "{case}");
    assert_surface(
        case,
        &primitives[start + 3..],
        rect,
        theme.tokens.card_fill,
        border,
        width,
    );

    // A disabled Button is dimmed toward what the body paints under it.
    let button = theme.button_style(ButtonVariant::Default, ButtonSize::Default);
    let dimmed = disabled_dim(button.idle_fill, ambient, ambient, space);
    assert!(
        primitives
            .iter()
            .any(|p| matches!(p, Primitive::Quad(quad) if quad.fill == dimmed)),
        "{case}: the disabled Button is not dimmed over {ambient:?}"
    );
}

#[cfg(feature = "slug")]
fn assert_surface(
    case: &str,
    primitives: &[Primitive],
    rect: Rect,
    fill: Color,
    border: Color,
    width: f32,
) {
    use mikui_vector::PathCommand;

    let [Primitive::VectorPath(under), Primitive::VectorPath(line), Primitive::Text(_), ..] =
        primitives
    else {
        panic!("{case}: the surface is a fill path and a border path");
    };
    for (path, color) in [(under, fill), (line, border)] {
        assert_eq!(path.fill_color, Some(color), "{case}");
        assert_eq!(path.stroke, None, "{case}");
        assert_eq!(path.origin_px, [rect.origin.x, rect.origin.y], "{case}");
        assert_eq!(path.scale_px_per_unit, 1.0, "{case}");
        let bounds = path.path.bounds;
        assert_eq!(
            (bounds.max.x - bounds.min.x, bounds.max.y - bounds.min.y),
            (rect.size.width, rect.size.height),
            "{case}"
        );
    }
    // Each contour starts where its top corner arc ends.
    let starts = |path: &mikui_vector::VectorPath| {
        path.commands
            .iter()
            .filter_map(|command| match command {
                PathCommand::MoveTo(point) => Some((point.x, point.y)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(starts(&under.path), [(14.0, 0.0)], "{case}");
    assert_eq!(starts(&line.path), [(14.0, 0.0), (14.0, -width)], "{case}");
}

#[cfg(not(feature = "slug"))]
fn assert_surface(
    case: &str,
    primitives: &[Primitive],
    rect: Rect,
    fill: Color,
    border: Color,
    width: f32,
) {
    let surface = Primitive::Quad(crate::scene::Quad {
        rect,
        fill,
        corner_radii: CornerRadii::all(14.0),
        stroke: Some(crate::scene::Stroke {
            color: border,
            width,
        }),
    });
    assert_eq!(primitives.first(), Some(&surface), "{case}");
}
