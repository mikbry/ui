//! A composed Card as the walker paints it: the size of its plain texts and
//! the one line above its footer.

use std::collections::HashMap;

use mikui_core::components::{Card, CardContent, CardFooter, CardHeader, Mikui, Text};
use mikui_runtime::{AppTree, NodeId};
use mikui_text::BitmapTextSystem;

use super::{
    card_ambient_background, seed_ambient_background, walk_app_tree, WalkOptions, WalkOutput,
};
use crate::bridge::WgpuRendererRegistry;
use crate::theme::{srgb_over, stroke_for_blend_space, WgpuTheme};
use crate::types::{Color, Primitive, Size};
use crate::BlendSpace;

fn walk(tree: &AppTree, theme: WgpuTheme) -> WalkOutput {
    let text_system = BitmapTextSystem::new();
    let offsets = HashMap::new();
    let options = WalkOptions {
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
    };
    walk_app_tree(tree, &WgpuRendererRegistry::with_defaults(), &options).expect("walk")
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
