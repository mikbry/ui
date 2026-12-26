//! What the render walk draws of a centered Drawer with its own breakpoint.
use std::collections::HashMap;

use mikui_core::components::{drawer::Edge, overlay, Button, Drawer, Mikui};
use mikui_graphics::bridge::WgpuRendererRegistry;
use mikui_graphics::theme::WgpuTheme;
use mikui_graphics::types::Size;
use mikui_graphics::walker::{walk_app_tree, WalkOptions};
use mikui_graphics::BlendSpace;
use mikui_runtime::{AppTree, NodeId, NodeKind};
use mikui_text::BitmapTextSystem;

fn close_button(tree: &AppTree) -> NodeId {
    tree.nodes()
        .find(|node| {
            mikui_runtime::tree_access_semantics(tree, node)
                .name
                .as_deref()
                == Some("Close")
                && matches!(node.kind, NodeKind::Button(_))
        })
        .expect("a close button")
        .id
}

/// Whether the open panel's close button can be hit in a window this wide.
fn close_is_drawn(breakpoint: f32, width: f32) -> bool {
    let mut recipe = mikui_style::drawer::drawer();
    recipe.geometry.breakpoint = breakpoint;
    let (mut tree, _) = Mikui::new()
        .child(
            Drawer::new(Button::new("Open"), "Title")
                .wide_side(Edge::Center)
                .recipe(recipe),
        )
        .into_parts();
    let root = tree.get(tree.root()).unwrap().children[0];
    let (trigger, _) = overlay::parts(&tree, root).unwrap();
    let view = overlay::Bounds {
        x: 0.0,
        y: 0.0,
        width,
        height: 820.0,
    };
    overlay::activate(&mut tree, trigger, view).unwrap();
    let offsets = HashMap::new();
    let text = BitmapTextSystem;
    let options = WalkOptions {
        viewport: Size::new(width, 820.0),
        theme: WgpuTheme::default(),
        text_system: &text,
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
    let painted = walk_app_tree(&tree, &WgpuRendererRegistry::with_defaults(), &options).unwrap();
    let close = close_button(&tree);
    painted
        .hit_tests
        .iter()
        .any(|hit| hit.node == close && hit.rect.size.width > 0.0 && hit.rect.size.height > 0.0)
}

#[test]
fn at_the_default_breakpoint_only_a_centered_panel_has_the_close_button() {
    assert!(!close_is_drawn(768.0, 767.0));
    assert!(close_is_drawn(768.0, 768.0));
}

#[test]
fn a_centered_panel_from_a_lower_breakpoint_has_the_close_button() {
    assert!(close_is_drawn(600.0, 700.0));
}

#[test]
fn a_bottom_panel_below_a_higher_breakpoint_has_no_close_button() {
    assert!(!close_is_drawn(1000.0, 800.0));
}
