//! A Card as the walker paints it: its surface and ring, the size of its plain
//! texts and the one line above its footer.

use std::collections::HashMap;

use mikui_core::components::{Card, CardContent, CardFooter, CardHeader, Mikui, Text, View};
use mikui_runtime::{AppTree, ColorRole, NodeId, NodeKind};
use mikui_style::measured::shadcn_nova::card::ROOT_SHADOWS;
use mikui_text::BitmapTextSystem;

use super::{
    card_ambient_background, color_role_fill, preformatted, seed_ambient_background, walk_app_tree,
    walk_app_tree_cached, WalkCache, WalkOptions, WalkOutput,
};
use crate::bridge::WgpuRendererRegistry;
use crate::scene::Primitive;
#[cfg(not(feature = "slug"))]
use crate::scene::{Quad, Stroke};
use crate::theme::{srgb_over, stroke_for_blend_space, WgpuTheme};
use crate::types::{Color, CornerRadii, Rect, Size};
use crate::BlendSpace;

fn options<'a>(
    text_system: &'a BitmapTextSystem,
    offsets: &'a HashMap<NodeId, f32>,
    theme: WgpuTheme,
    blend_space: BlendSpace,
) -> WalkOptions<'a> {
    WalkOptions {
        viewport: Size::new(400., 600.),
        theme,
        text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: offsets,
        hovered_node: None,
        armed_node: None,
        focused_node: None,
        root_backdrop: None,
        blend_space,
    }
}

fn walk_with(tree: &AppTree, theme: WgpuTheme, space: BlendSpace) -> WalkOutput {
    let text_system = BitmapTextSystem::new();
    let offsets = HashMap::new();
    let options = options(&text_system, &offsets, theme, space);
    walk_app_tree(tree, &WgpuRendererRegistry::with_defaults(), &options).expect("walk")
}

fn walk(tree: &AppTree, theme: WgpuTheme) -> WalkOutput {
    walk_with(tree, theme, BlendSpace::Linear)
}

fn painted_type(out: &WalkOutput, content: &str) -> (f32, f32) {
    out.scene
        .primitives
        .iter()
        .find_map(|primitive| match primitive {
            Primitive::Text(text) if text.content == content => {
                Some((text.style.font_size_px, text.style.line_height_px))
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("{content} is not painted"))
}

#[test]
fn plain_texts_of_a_composed_card_are_painted_at_14_on_20() {
    let app = Mikui::new().child(
        Card::new()
            .heading(CardHeader::new("Title", "About").action(Text::new("action")))
            .content(
                CardContent::new()
                    .child(Text::new("plain"))
                    .child(Text::new("own").class("text-xs")),
            ),
    );
    let out = walk(app.tree(), WgpuTheme::default());
    assert_eq!(painted_type(&out, "plain"), (14., 20.));
    assert_eq!(painted_type(&out, "action"), (14., 20.));
    assert_eq!(painted_type(&out, "own"), (12., 16.));
}

fn footer(tree: &AppTree) -> NodeId {
    tree.nodes()
        .find(|node| super::card_footer(node))
        .unwrap()
        .id
}

#[test]
fn a_cards_footer_paints_one_line_solved_over_its_own_fill() {
    let app = Mikui::new().child(
        Card::new()
            .content(CardContent::new().child(Text::new("plain")))
            .footer(CardFooter::new().child(Text::new("foot"))),
    );
    let theme = WgpuTheme::dark();
    let tree = app.tree();
    let id = footer(tree);
    // `bg-muted/50` over the card, itself over the page.
    let page = seed_ambient_background(&theme, None);
    let card = card_ambient_background(theme.tokens.card_fill, None, page, BlendSpace::Linear);
    let under = srgb_over(theme.tokens.muted.multiply_alpha(0.5), card);
    assert_ne!(under, card, "the footer has a fill of its own");
    let color = stroke_for_blend_space(
        theme.tokens.border,
        Color::TRANSPARENT,
        under,
        BlendSpace::Linear,
    );
    let width = theme.tokens.spacing.stroke_width_hairline;

    let out = walk(tree, theme);
    let rect = out.layouts.iter().find(|l| l.node == id).unwrap().rect;
    let lines: Vec<Color> = out
        .scene
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Quad(quad) if quad.rect.origin.y == rect.origin.y => {
                if quad.rect.size.height == width {
                    Some(quad.fill)
                } else {
                    quad.stroke.map(|stroke| stroke.color)
                }
            }
            _ => None,
        })
        .collect();
    assert_eq!(lines, [color]);
}

fn card_node(tree: &AppTree) -> NodeId {
    tree.nodes()
        .find(|node| matches!(node.kind, NodeKind::Card(_)))
        .unwrap()
        .id
}

// Two lines each: a shorter box would clamp the radius.
fn bare() -> Mikui {
    Mikui::new().child(
        Card::new()
            .child(Text::new("plain"))
            .child(Text::new("more")),
    )
}

fn composed() -> Mikui {
    let content = CardContent::new()
        .child(Text::new("plain"))
        .child(Text::new("more"));
    Mikui::new().child(Card::new().content(content))
}

fn walk_in(tree: &AppTree, theme: WgpuTheme, space: BlendSpace) -> (WalkOutput, Rect) {
    let out = walk_with(tree, theme, space);
    let id = card_node(tree);
    let rect = out.layouts.iter().find(|l| l.node == id).unwrap().rect;
    (out, rect)
}

/// The measured radius and ring width.
fn measures() -> (f32, f32) {
    (mikui_style::card().radius, ROOT_SHADOWS[0].spread)
}

/// The surface of a Card with no shadow: its fill on its box and its ring
/// just outside it, nothing else before its text.
fn assert_surface(case: &str, primitives: &[Primitive], rect: Rect, fill: Color, ring: Color) {
    let (radius, width) = measures();
    let outer = rect.expand(width);
    let end = primitives
        .iter()
        .position(|p| matches!(p, Primitive::Text(_)))
        .unwrap_or_else(|| panic!("{case}: no text"));
    let painted: Vec<_> = primitives[..end]
        .iter()
        .filter(|p| !matches!(p, Primitive::PushClipRounded(..)))
        .collect();

    #[cfg(feature = "slug")]
    {
        let [Primitive::VectorPath(ground), Primitive::VectorPath(band)] = painted[..] else {
            panic!("{case}: a fill path and a ring path, got {painted:?}");
        };
        for (path, color, at, radius) in [
            (ground, fill, rect, radius),
            (band, ring, outer, radius + width),
        ] {
            assert_eq!(path.fill_color, Some(color), "{case}");
            assert_eq!(path.stroke, None, "{case}");
            assert_eq!(path.origin_px, [at.origin.x, at.origin.y], "{case}");
            let bounds = path.path.bounds;
            assert_eq!(
                (bounds.max.x - bounds.min.x, bounds.max.y - bounds.min.y),
                (at.size.width, at.size.height),
                "{case}"
            );
            assert_eq!(starts(&path.path)[0], (radius, 0.0), "{case}");
        }
        // The fill has no hole; the ring's hole is the Card's box.
        assert_eq!(starts(&ground.path).len(), 1, "{case}");
        assert_eq!(
            starts(&band.path),
            [(radius + width, 0.0), (radius + width, -width)],
            "{case}"
        );
    }

    #[cfg(not(feature = "slug"))]
    {
        let ground = Primitive::Quad(Quad {
            rect,
            fill,
            corner_radii: CornerRadii::all(radius),
            stroke: None,
        });
        let band = Primitive::Quad(Quad {
            rect: outer,
            fill: Color::TRANSPARENT,
            corner_radii: CornerRadii::all(radius + width),
            stroke: Some(Stroke { color: ring, width }),
        });
        assert_eq!(painted, [&ground, &band], "{case}");
    }
}

#[cfg(feature = "slug")]
fn starts(path: &mikui_vector::VectorPath) -> Vec<(f32, f32)> {
    path.commands
        .iter()
        .filter_map(|command| match command {
            mikui_vector::PathCommand::MoveTo(point) => Some((point.x, point.y)),
            _ => None,
        })
        .collect()
}

fn ring_over(page: Color, theme: &WgpuTheme, space: BlendSpace) -> Color {
    let ink = preformatted::color(ROOT_SHADOWS[0].color, theme);
    stroke_for_blend_space(ink, Color::TRANSPARENT, page, space)
}

#[test]
fn a_hovered_card_changes_its_fill_and_keeps_its_ring() {
    let app = Mikui::new().child(
        Card::new()
            .class("hover:bg-accent")
            .child(Text::new("plain"))
            .child(Text::new("more")),
    );
    let tree = app.tree();
    let theme = WgpuTheme::default();
    let text_system = BitmapTextSystem::new();
    let offsets = HashMap::new();
    let mut options = options(&text_system, &offsets, theme, BlendSpace::Linear);
    options.hovered_node = Some(card_node(tree));
    let out = walk_app_tree(tree, &WgpuRendererRegistry::with_defaults(), &options).expect("walk");
    let id = card_node(tree);
    let rect = out.layouts.iter().find(|l| l.node == id).unwrap().rect;
    let hover = color_role_fill(ColorRole::Accent, &theme);
    assert_ne!(hover, theme.tokens.card_fill);
    let ring = ring_over(
        seed_ambient_background(&theme, None),
        &theme,
        BlendSpace::Linear,
    );
    assert_surface("hovered", &out.scene.primitives, rect, hover, ring);
}

#[test]
fn a_bare_and_a_composed_card_paint_the_same_surface() {
    for (name, theme) in [("light", WgpuTheme::light()), ("dark", WgpuTheme::dark())] {
        for space in [BlendSpace::Linear, BlendSpace::SrgbDirect] {
            let page = seed_ambient_background(&theme, None);
            let ring = ring_over(page, &theme, space);
            for (kind, app) in [("bare", bare()), ("composed", composed())] {
                let case = format!("{kind} {name} {space:?}");
                let (out, rect) = walk_in(app.tree(), theme, space);
                assert_surface(
                    &case,
                    &out.scene.primitives,
                    rect,
                    theme.tokens.card_fill,
                    ring,
                );
                let hit = &out.hit_tests[0];
                assert_eq!(hit.corner_radii, CornerRadii::all(measures().0), "{case}");
            }
        }
    }
}

#[test]
fn only_a_composed_card_clips_its_children() {
    let clip = |app: Mikui| {
        walk(app.tree(), WgpuTheme::default())
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::PushClipRounded(_, radii) => Some(*radii),
                _ => None,
            })
    };
    assert_eq!(clip(composed()), Some(CornerRadii::all(measures().0)));
    assert_eq!(clip(bare()), None);
}

#[test]
fn a_themes_card_shadow_is_on_every_card() {
    let mut theme = WgpuTheme::default();
    for layer in &mut theme.tokens.card_shadow {
        layer.color = Color::rgba(0.0, 0.0, 0.0, 0.1);
        layer.blur_radius = 3.0;
    }
    for app in [bare(), composed()] {
        let out = walk(app.tree(), theme);
        let shadows = out
            .scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Shadow(_)))
            .count();
        assert_eq!(shadows, 2);
    }
}

/// The first walk fills the cache; the second replays the Card from it.
#[test]
fn a_card_replayed_from_the_walk_cache_keeps_its_ring() {
    let app = Mikui::new().child(
        View::new().child(Card::new().content(CardContent::new().child(Text::new("plain")))),
    );
    let tree = app.tree();
    let text_system = BitmapTextSystem::new();
    let offsets = HashMap::new();
    let options = options(
        &text_system,
        &offsets,
        WgpuTheme::default(),
        BlendSpace::Linear,
    );
    let registry = WgpuRendererRegistry::with_defaults();
    let mut cache = WalkCache::new();
    let (first, _) = walk_app_tree_cached(tree, &registry, &options, &mut cache).unwrap();
    let (second, stats) = walk_app_tree_cached(tree, &registry, &options, &mut cache).unwrap();
    assert_eq!(stats.walked, 0, "the Card was walked again");
    assert_eq!(second.scene.primitives, first.scene.primitives);

    let id = card_node(tree);
    let rect = second.layouts.iter().find(|l| l.node == id).unwrap().rect;
    assert!(
        second.scene.primitives.iter().any(|p| is_ring(p, rect)),
        "no ring after the replay"
    );
}

fn is_ring(primitive: &Primitive, card: Rect) -> bool {
    let outer = card.expand(measures().1);
    match primitive {
        Primitive::Quad(quad) => quad.rect == outer && quad.stroke.is_some(),
        #[cfg(feature = "slug")]
        Primitive::VectorPath(path) => path.origin_px == [outer.origin.x, outer.origin.y],
        _ => false,
    }
}
