//! The corners of a Card's cover image, and of the images that are no cover.

use std::collections::HashMap;

use mikui_core::components::{
    AspectRatio, Avatar, Card, CardContent, Image, Item, ItemMedia, Mikui, Text, View,
};
use mikui_runtime::{AppTree, NodeId, NodeKind, TextVariant};
use mikui_style::measured::shadcn_nova::card::COVER_RADIUS;
use mikui_text::BitmapTextSystem;

use super::{walk_app_tree, walk_app_tree_cached, WalkCache, WalkOptions, WalkOutput};
use crate::bridge::WgpuRendererRegistry;
use crate::scene::Primitive;
use crate::theme::WgpuTheme;
use crate::types::{CornerRadii, Rect, Size};
use crate::BlendSpace;

/// One grey pixel.
const PIXEL: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x68, 0x68, 0x68, 0xf8,
    0x0f, 0x00, 0x05, 0x84, 0x02, 0x80, 0x8c, 0xcd, 0x66, 0x26, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

fn image(class: &str) -> Image {
    Image::from_encoded(PIXEL).expect("a PNG").class(class)
}

fn framed(class: &str) -> AspectRatio {
    AspectRatio::new().ratio(16, 9).image(image(class))
}

fn content() -> CardContent {
    CardContent::new().child(Text::new("plain"))
}

fn covered(cover: impl mikui_core::components::Component + 'static) -> Mikui {
    Mikui::new().child(Card::new().cover(cover).content(content()))
}

/// The corners a cover must have, from the measured values.
fn cover_radii() -> CornerRadii {
    use mikui_style::element::Radius;
    let px = |radius| match radius {
        Radius::Px(px) => px,
        Radius::Full => panic!("a measured cover is not fully round"),
    };
    CornerRadii {
        top_left: px(COVER_RADIUS.top_left),
        top_right: px(COVER_RADIUS.top_right),
        bottom_right: px(COVER_RADIUS.bottom_right),
        bottom_left: px(COVER_RADIUS.bottom_left),
    }
}

fn ordinary(theme: &WgpuTheme) -> CornerRadii {
    let radii = CornerRadii::all(theme.image().corner_radius);
    assert_ne!(radii, cover_radii(), "the two could not be told apart");
    radii
}

fn with_options<T>(theme: WgpuTheme, walk: impl FnOnce(&WalkOptions<'_>) -> T) -> T {
    let text_system = BitmapTextSystem::new();
    let offsets = HashMap::new();
    walk(&WalkOptions {
        viewport: Size::new(400., 600.),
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
        blend_space: BlendSpace::Linear,
    })
}

fn images(out: &WalkOutput) -> Vec<(Rect, CornerRadii)> {
    out.scene
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Image(placed) => Some((placed.rect, placed.corner_radii)),
            _ => None,
        })
        .collect()
}

fn painted(tree: &AppTree, theme: WgpuTheme) -> Vec<CornerRadii> {
    let registry = WgpuRendererRegistry::with_defaults();
    let out = with_options(theme, |options| walk_app_tree(tree, &registry, options));
    images(&out.expect("walk"))
        .into_iter()
        .map(|(_, radii)| radii)
        .collect()
}

#[test]
fn a_cover_image_is_square_below_bare_and_framed() {
    for (name, theme) in [("light", WgpuTheme::light()), ("dark", WgpuTheme::dark())] {
        for (kind, app) in [
            ("bare", covered(image(""))),
            ("framed", covered(framed(""))),
        ] {
            assert_eq!(painted(app.tree(), theme), [cover_radii()], "{kind} {name}");
        }
    }
}

#[test]
fn an_image_that_is_no_cover_keeps_its_corners() {
    let theme = WgpuTheme::default();
    let card = |card: Card| Mikui::new().child(card);
    // The cover is a text, so the cover rule is live in these Cards.
    let below = || Card::new().cover(Text::new("cover"));
    let cases = [
        ("content", card(below().content(content().child(image(""))))),
        (
            "framed in the content",
            card(below().content(content().child(framed("")))),
        ),
        ("second child", card(below().child(image("")))),
        ("framed second child", card(below().child(framed("")))),
        (
            "item",
            card(
                below()
                    .content(content().child(Item::new("Item").media(ItemMedia::Image(image(""))))),
            ),
        ),
        ("bare card", card(Card::new().child(image("")))),
        (
            "beside the content of a ratio",
            covered(
                AspectRatio::new()
                    .ratio(16, 9)
                    .child(Text::new("beside"))
                    .child(image("")),
            ),
        ),
        (
            "inside a plain view cover",
            covered(View::new().child(image(""))),
        ),
    ];
    for (case, app) in cases {
        assert_eq!(painted(app.tree(), theme), [ordinary(&theme)], "{case}");
    }
}

#[test]
fn an_avatar_in_a_covered_card_stays_round() {
    let avatar = || Avatar::new("A").image(image(""));
    let inside = Mikui::new().child(
        Card::new()
            .cover(Text::new("cover"))
            .content(content().child(avatar())),
    );
    let alone = Mikui::new().child(avatar());
    let theme = WgpuTheme::default();
    let expected = painted(alone.tree(), theme);
    assert_eq!(expected.len(), 1);
    assert_eq!(painted(inside.tree(), theme), expected);
}

#[test]
fn a_callers_rounding_wins_on_a_cover() {
    let theme = WgpuTheme::default();
    for class in ["rounded-lg", "rounded-full"] {
        for (kind, app) in [
            ("bare", covered(image(class))),
            ("framed", covered(framed(class))),
        ] {
            assert_eq!(
                painted(app.tree(), theme),
                [ordinary(&theme)],
                "{kind} {class}"
            );
        }
    }
}

fn card_node(tree: &AppTree) -> NodeId {
    tree.nodes()
        .find(|node| matches!(node.kind, NodeKind::Card(_)))
        .unwrap()
        .id
}

fn cached(tree: &AppTree, cache: &mut WalkCache) -> (Rect, CornerRadii) {
    let registry = WgpuRendererRegistry::with_defaults();
    let (out, _) = with_options(WgpuTheme::default(), |options| {
        walk_app_tree_cached(tree, &registry, options, cache)
    })
    .expect("walk");
    let [image] = images(&out)[..] else {
        panic!("one image");
    };
    image
}

/// Each change leaves the image's box and revision alone, so only the cache
/// rule can give it its new corners.
#[test]
fn a_cached_walk_follows_the_cards_class_and_child_order() {
    let ordinary = ordinary(&WgpuTheme::default());
    for (kind, mut app) in [
        ("bare", covered(image(""))),
        ("framed", covered(framed(""))),
    ] {
        let tree = app.tree_mut();
        let card = card_node(tree);
        let class = tree.get(card).unwrap().class.raw().to_owned();
        let without = class.replace("card-has-cover", "");
        let mut cache = WalkCache::new();
        let (rect, radii) = cached(tree, &mut cache);
        assert_eq!(radii, cover_radii(), "{kind}");

        tree.set_class(card, &without).unwrap();
        assert_eq!(
            cached(tree, &mut cache),
            (rect, ordinary),
            "{kind} class gone"
        );
        tree.set_class(card, &class).unwrap();
        assert_eq!(
            cached(tree, &mut cache),
            (rect, cover_radii()),
            "{kind} class back"
        );

        // A hidden sibling takes no room.
        let order = tree.get(card).unwrap().children.clone();
        let hidden = tree
            .push_text(card, "hidden", TextVariant::Body, "hidden")
            .unwrap();
        let mut first = vec![hidden];
        first.extend(&order);
        assert!(tree.reorder_children(card, &first));
        assert_eq!(cached(tree, &mut cache), (rect, ordinary), "{kind} second");
        tree.remove_node(hidden);
        assert_eq!(
            cached(tree, &mut cache),
            (rect, cover_radii()),
            "{kind} first"
        );
    }
}
