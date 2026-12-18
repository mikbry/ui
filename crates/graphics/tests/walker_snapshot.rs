//! The native host must consume the render walk, including its scroll adjustment.
use std::collections::HashMap;

use mikui_a11y::compute_accessibility_tree;
use mikui_a11y::native::{HostActions, NativeNodeId, NativeProjection};
use mikui_graphics::bridge::WgpuRendererRegistry;
use mikui_graphics::theme::WgpuTheme;
use mikui_graphics::types::Size;
use mikui_graphics::walker::{walk_app_tree, walk_app_tree_with_snapshot, WalkOptions};
use mikui_graphics::BlendSpace;
use mikui_runtime::{AppTree, ButtonVariant, TextVariant};
use mikui_text::BitmapTextSystem;

#[test]
fn snapshot_matches_painted_scrolled_bounds_and_explicit_focus_on_same_root() {
    let mut tree = AppTree::new();
    let scroll = tree.push_scroll_area(tree.root(), "h-32 w-64").unwrap();
    tree.push_text(scroll, "Before", TextVariant::Body, "h-16")
        .unwrap();
    let action = tree.actions_mut().register_local(|_| {});
    let first = tree
        .push_button(scroll, "First", ButtonVariant::Primary, "", Some(action))
        .unwrap();
    let second = tree
        .push_button(scroll, "Second", ButtonVariant::Primary, "", Some(action))
        .unwrap();
    for row in 0..16 {
        tree.push_text(scroll, format!("After {row}"), TextVariant::Body, "py-2")
            .unwrap();
    }
    let registry = WgpuRendererRegistry::with_defaults();
    let text = BitmapTextSystem;
    let offsets = HashMap::new();
    let mut options = WalkOptions {
        viewport: Size::new(400.0, 240.0),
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
        focused_node: Some(second),
        root_backdrop: None,
        blend_space: BlendSpace::Linear,
    };
    let (_, at_start) = walk_app_tree_with_snapshot(&tree, &registry, &options).unwrap();
    let scrolled_offsets = HashMap::from([(scroll, 48.0)]);
    options.scroll_offsets = &scrolled_offsets;
    let (paint, snapshot) = walk_app_tree_with_snapshot(&tree, &registry, &options).unwrap();
    // Opting in preserves the entire scene, hit tests and existing output.
    assert_eq!(paint, walk_app_tree(&tree, &registry, &options).unwrap());
    assert_eq!(paint.scroll_offsets[&scroll], 48.0);
    let bounds = snapshot.layout.get(second).unwrap();
    assert_eq!(
        at_start.layout.get(second).unwrap().origin.y - bounds.origin.y,
        48.0
    );
    let hit = paint
        .hit_tests
        .iter()
        .find(|hit| hit.node == second)
        .unwrap();
    assert_eq!(hit.rect.origin.x, bounds.origin.x);
    assert_eq!(hit.rect.origin.y, bounds.origin.y);
    assert_eq!(hit.rect.size.width, bounds.size.width);
    assert_eq!(hit.rect.size.height, bounds.size.height);
    assert!(
        hit.clip_rect.is_some(),
        "real scroll clipping is a separate render concern"
    );
    let access = compute_accessibility_tree(&tree, &snapshot.layout);
    assert!(access.get(first).unwrap().focus_order < access.get(second).unwrap().focus_order);
    let mut projection = NativeProjection::default();
    let native = projection
        .update(&access, "same-root walk", snapshot.focused_node, |_| {
            HostActions::default()
        })
        .unwrap()
        .clone();
    let focused = native.get(native.focus).unwrap();
    assert_eq!(focused.source, Some(second));
    assert_eq!(focused.bounds, Some(bounds));
    assert!(focused.actions.is_empty());
    // Retention is owned: a later layout/focus publication cannot mutate this one.
    options.focused_node = None;
    let (_, next) = walk_app_tree_with_snapshot(&tree, &registry, &options).unwrap();
    let next_access = compute_accessibility_tree(&tree, &next.layout);
    assert_eq!(
        projection
            .update(&next_access, "next", next.focused_node, |_| {
                HostActions::default()
            })
            .unwrap()
            .focus,
        NativeNodeId::WINDOW
    );
    assert_eq!(native.get(native.focus).unwrap().source, Some(second));
}
