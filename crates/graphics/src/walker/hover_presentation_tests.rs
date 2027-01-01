//! The shared hover colours, ring and "inside me" fill as the walker paints
//! them.

use std::collections::HashMap;

use mikui_core::components::{Attachment, Button, Mikui, Text as CoreText};
use mikui_runtime::{AppTree, ButtonVariant, NodeId, NodeKind};
use mikui_style::element::{
    Foreground, HoverFill, HoverForeground, HoverRing, Outline, Paint, Surface, GHOST_HOVER_FILL,
};
use mikui_text::BitmapTextSystem;

use super::{walk_app_tree, walk_app_tree_cached, WalkCache, WalkOptions, WalkOutput};
use crate::bridge::WgpuRendererRegistry;
use crate::scene::Primitive;
use crate::theme::WgpuTheme;
use crate::types::Size;
use crate::BlendSpace;

fn options<'a>(
    text_system: &'a BitmapTextSystem,
    offsets: &'a HashMap<NodeId, f32>,
    hovered: Option<NodeId>,
) -> WalkOptions<'a> {
    WalkOptions {
        viewport: Size::new(400., 600.),
        theme: WgpuTheme::default(),
        text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: offsets,
        hovered_node: hovered,
        armed_node: None,
        focused_node: None,
        root_backdrop: None,
        blend_space: BlendSpace::Linear,
    }
}

fn walk(tree: &AppTree, hovered: Option<NodeId>) -> WalkOutput {
    let (text_system, offsets) = (BitmapTextSystem::new(), HashMap::new());
    walk_app_tree(
        tree,
        &WgpuRendererRegistry::with_defaults(),
        &options(&text_system, &offsets, hovered),
    )
    .expect("walk")
}

fn button(tree: &AppTree, label: &str) -> NodeId {
    tree.nodes()
        .find(|node| matches!(&node.kind, NodeKind::Button(b) if b.label == label))
        .expect("a button")
        .id
}

fn ghost(disabled: bool) -> (Mikui, NodeId) {
    let mut core = Mikui::new().child(
        Button::new("Copy")
            .variant(ButtonVariant::Ghost)
            .disabled(disabled),
    );
    let id = button(core.tree(), "Copy");
    let tree = core.tree_mut();
    tree.set_presentation(id, Foreground(Paint::MutedForeground));
    tree.set_presentation(id, HoverForeground(Paint::Foreground));
    tree.set_presentation(id, HoverFill(GHOST_HOVER_FILL));
    (core, id)
}

fn label_color(output: &WalkOutput, content: &str) -> crate::types::Color {
    output
        .scene
        .primitives
        .iter()
        .find_map(|p| match p {
            Primitive::Text(text) if text.content == content => Some(text.style.color),
            _ => None,
        })
        .expect("the label")
}

fn fills(output: &WalkOutput) -> Vec<crate::types::Color> {
    output
        .scene
        .primitives
        .iter()
        .filter_map(|p| match p {
            Primitive::Quad(q) => Some(q.fill),
            _ => None,
        })
        .collect()
}

#[test]
fn a_hovered_button_takes_the_shared_colours_and_leaving_restores_them() {
    let (core, id) = ghost(false);
    let theme = WgpuTheme::default();
    let rest = walk(core.tree(), None);
    let hovered = walk(core.tree(), Some(id));
    assert_eq!(label_color(&rest, "Copy"), theme.tokens.muted_foreground);
    assert_eq!(label_color(&hovered, "Copy"), theme.tokens.body_foreground);
    assert_ne!(fills(&hovered), fills(&rest));
    assert_eq!(walk(core.tree(), None).scene, rest.scene);
}

#[test]
fn a_disabled_button_takes_no_shared_hover_colours() {
    let (core, id) = ghost(true);
    assert_eq!(
        walk(core.tree(), Some(id)).scene,
        walk(core.tree(), None).scene
    );
}

fn card(trigger: bool) -> (Mikui, NodeId) {
    let mut attachment = Attachment::new("report.pdf").action(Button::new("Remove"));
    if trigger {
        attachment = attachment.trigger(Button::new("Open"));
    }
    let core = Mikui::new().child(attachment);
    let action = button(core.tree(), "Remove");
    (core, action)
}

#[test]
fn a_card_with_a_trigger_answers_a_pointer_on_its_action() {
    let (core, action) = card(true);
    let rest = walk(core.tree(), None);
    assert_ne!(fills(&walk(core.tree(), Some(action)))[0], fills(&rest)[0]);
    let (core, action) = card(false);
    let rest = walk(core.tree(), None);
    assert_eq!(fills(&walk(core.tree(), Some(action)))[0], fills(&rest)[0]);
}

#[test]
fn a_hovered_element_draws_its_ring() {
    let mut core = Mikui::new().child(CoreText::new("thumb"));
    let tree = core.tree_mut();
    let thumb = tree.push_view(tree.root(), "w-4 h-4").unwrap();
    tree.set_presentation(
        thumb,
        Surface {
            fill: Paint::Background,
            radius: 8.,
            stroke: None,
        },
    );
    tree.set_presentation(
        thumb,
        HoverRing(Outline {
            color: Paint::Primary,
            width: 3.,
        }),
    );
    let rest = walk(core.tree(), None);
    let hovered = walk(core.tree(), Some(thumb));
    assert_eq!(
        hovered.scene.primitives.len(),
        rest.scene.primitives.len() + 1
    );
    assert_eq!(walk(core.tree(), None).scene, rest.scene);
}

#[test]
fn a_cached_walk_paints_hover_as_a_fresh_one_does() {
    for (core, id) in [ghost(false), card(true)] {
        let (text_system, offsets) = (BitmapTextSystem::new(), HashMap::new());
        let registry = WgpuRendererRegistry::with_defaults();
        let mut cache = WalkCache::new();
        for hovered in [None, Some(id), None, Some(id)] {
            let (cached, _) = walk_app_tree_cached(
                core.tree(),
                &registry,
                &options(&text_system, &offsets, hovered),
                &mut cache,
            )
            .expect("walk");
            assert_eq!(cached.scene, walk(core.tree(), hovered).scene);
        }
    }
}

/// The button of [`ghost`], with and without a class of its own.
fn classed(class: &str, shared: bool) -> (Mikui, NodeId) {
    let mut core = Mikui::new().child(
        Button::new("Copy")
            .variant(ButtonVariant::Ghost)
            .class(class),
    );
    let id = button(core.tree(), "Copy");
    if shared {
        let tree = core.tree_mut();
        tree.set_presentation(id, Foreground(Paint::MutedForeground));
        tree.set_presentation(id, HoverForeground(Paint::Foreground));
        tree.set_presentation(id, HoverFill(GHOST_HOVER_FILL));
    }
    (core, id)
}

#[test]
fn a_hover_colour_of_the_controls_own_class_wins_over_the_shared_one() {
    let class = "hover:bg-card hover:text-accent-foreground";
    let ((shared, a), (plain, b)) = (classed(class, true), classed(class, false));
    let (own, other) = (walk(plain.tree(), Some(b)), walk(shared.tree(), Some(a)));
    assert_eq!(other.scene, own.scene);
    let (without, id) = classed("", true);
    assert_ne!(walk(without.tree(), Some(id)).scene, own.scene);
}

#[test]
fn a_transparent_theme_colour_does_not_take_a_buttons_border() {
    let mut core = Mikui::new().child(Button::new("Copy").variant(ButtonVariant::Outline));
    let id = button(core.tree(), "Copy");
    let (text_system, offsets) = (BitmapTextSystem::new(), HashMap::new());
    let mut options = options(&text_system, &offsets, None);
    options.theme.tokens.muted.a = 0.0;
    let registry = WgpuRendererRegistry::with_defaults();
    let plain = walk_app_tree(core.tree(), &registry, &options).expect("walk");
    core.tree_mut()
        .set_presentation(id, HoverFill(Paint::Muted));
    let shared = walk_app_tree(core.tree(), &registry, &options).expect("walk");
    assert_eq!(shared.scene, plain.scene);
    core.tree_mut().set_presentation(id, HoverFill::NONE);
    let never = walk_app_tree(core.tree(), &registry, &options).expect("walk");
    assert_ne!(never.scene, plain.scene);
}

#[test]
fn a_hover_fill_of_a_transparent_theme_colour_paints_nothing() {
    let (core, id) = ghost(false);
    let mut core = core;
    core.tree_mut()
        .set_presentation(id, HoverFill(Paint::Muted));
    let (text_system, offsets) = (BitmapTextSystem::new(), HashMap::new());
    let mut options = options(&text_system, &offsets, Some(id));
    // Coloured, so not blended as a grey.
    options.theme.tokens.muted = crate::types::Color::rgba(0.9, 0.1, 0.1, 0.0);
    let output = walk_app_tree(
        core.tree(),
        &WgpuRendererRegistry::with_defaults(),
        &options,
    )
    .expect("walk");
    assert!(fills(&output).iter().all(|fill| fill.a == 0.0));
}
