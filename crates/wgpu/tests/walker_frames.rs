//! Same-walk geometry; no OS adapter or physical accessibility claim.
use mikui_runtime::{AppTree, ButtonVariant, NodeId, TextVariant};
use mikui_text::BitmapTextSystem;
use mikui_wgpu::types::{Point, Rect, Size};
use mikui_wgpu::walker::frames::FrameError;
use mikui_wgpu::walker::{walk_app_tree_with_snapshot, WalkOptions, WalkOutput, WalkSnapshot};
use mikui_wgpu::{bridge::WgpuRendererRegistry, theme::WgpuTheme, BlendSpace};
use std::collections::HashMap;

fn walk(tree: &AppTree, offsets: &HashMap<NodeId, f32>) -> (WalkOutput, WalkSnapshot) {
    walk_app_tree_with_snapshot(
        tree,
        &WgpuRendererRegistry::with_defaults(),
        &WalkOptions {
            viewport: Size::new(400.0, 240.0),
            theme: WgpuTheme::default(),
            text_system: &BitmapTextSystem,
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
            blend_space: BlendSpace::Linear,
        },
    )
    .unwrap()
}
fn rect(s: &WalkSnapshot, id: NodeId) -> Rect {
    let r = s.layout.get(id).unwrap();
    Rect::new(
        Point::new(r.origin.x, r.origin.y),
        Size::new(r.size.width, r.size.height),
    )
}
fn scale(r: Rect, pivot: Point, factor: f32) -> Rect {
    let x = pivot.x + (r.origin.x - pivot.x) * factor;
    let y = pivot.y + (r.origin.y - pivot.y) * factor;
    let far_x = pivot.x + (r.width_end() - pivot.x) * factor;
    let far_y = pivot.y + (r.height_end() - pivot.y) * factor;
    Rect::new(
        Point::new(x.min(far_x), y.min(far_y)),
        Size::new((far_x - x).abs(), (far_y - y).abs()),
    )
}
#[test]
fn nested_scroll_and_scale_clip_in_the_scope_where_each_viewport_is_pushed() {
    let mut tree = AppTree::new();
    let outer = tree.push_scroll_area(tree.root(), "w-64 h-32").unwrap();
    tree.push_text(outer, "spacer", TextVariant::Body, "h-8")
        .unwrap();
    let inner = tree.push_scroll_area(outer, "w-48 h-32 shrink-0").unwrap();
    tree.push_text(inner, "spacer", TextVariant::Body, "h-8")
        .unwrap();
    let button = tree
        .push_button(inner, "clipped", ButtonVariant::Primary, "w-40 h-16", None)
        .unwrap();
    for row in 0..24 {
        tree.push_text(inner, format!("tail {row}"), TextVariant::Body, "py-2")
            .unwrap();
        tree.push_text(outer, format!("tail {row}"), TextVariant::Body, "py-2")
            .unwrap();
    }
    tree.set_scale(tree.root(), 0.9);
    tree.set_scale(outer, 0.8);
    tree.set_scale(inner, 1.2);
    tree.set_scale(button, -1.5);
    let offsets = HashMap::from([(outer, 8.0), (inner, 20.0)]);
    let (paint, snapshot) = walk(&tree, &offsets);
    assert_eq!(paint.scroll_offsets[&outer], 8.0);
    assert_eq!(paint.scroll_offsets[&inner], 20.0);
    // Independently apply the nested transforms from the innermost scope out.
    let root_pivot = Point::new(200.0, 120.0);
    let outer_map = |r| {
        scale(
            scale(r, rect(&snapshot, outer).center(), 0.8),
            root_pivot,
            0.9,
        )
    };
    let inner_map = |r| outer_map(scale(r, rect(&snapshot, inner).center(), 1.2));
    let transformed = inner_map(scale(
        rect(&snapshot, button),
        rect(&snapshot, button).center(),
        -1.5,
    ));
    let expected = transformed
        .intersect(inner_map(paint.scroll_viewports[&inner].rect))
        .intersect(outer_map(paint.scroll_viewports[&outer].rect))
        .intersect(Rect::new(Point::new(0.0, 0.0), snapshot.frames.viewport()));
    let actual = snapshot.frames.get(button).unwrap_or_else(|e| panic!("{e:?}; expected={expected:?}; transformed={transformed:?}; outer={:?}; inner={:?}; button={:?}; clips={:?}", rect(&snapshot, outer), rect(&snapshot, inner), rect(&snapshot, button), paint.scroll_viewports));
    for (a, b) in [
        (actual.origin.x, expected.origin.x),
        (actual.origin.y, expected.origin.y),
        (actual.size.width, expected.size.width),
        (actual.size.height, expected.size.height),
    ] {
        assert!((a - b).abs() < 0.001, "{actual:?} != {expected:?}");
    }
    assert!(actual.size.height < transformed.size.height);
    tree.set_scale(button, 0.0);
    assert_eq!(
        walk(&tree, &offsets).1.frames.get(button),
        Err(FrameError::FullyClipped)
    );
    assert_eq!(
        snapshot.frames.get(button),
        Ok(actual),
        "retained frames are owned"
    );
}
#[test]
fn omission_offscreen_rotation_opacity_and_generation_fail_closed() {
    let mut tree = AppTree::new();
    let scroll = tree.push_scroll_area(tree.root(), "w-64 h-32").unwrap();
    let gone = tree
        .push_button(scroll, "gone", ButtonVariant::Primary, "h-8", None)
        .unwrap();
    for row in 0..24 {
        tree.push_text(scroll, format!("spacer {row}"), TextVariant::Body, "py-2")
            .unwrap();
    }
    let offscreen = tree
        .push_button(scroll, "later", ButtonVariant::Primary, "h-8", None)
        .unwrap();
    let hidden = tree
        .push_button(scroll, "hidden", ButtonVariant::Primary, "hidden", None)
        .unwrap();
    let (_, start) = walk(&tree, &HashMap::new());
    assert_eq!(start.frames.get(offscreen), Err(FrameError::FullyClipped));
    assert_eq!(start.frames.get(hidden), Err(FrameError::MissingLayout));
    let offsets = HashMap::from([(scroll, 96.0)]);
    assert_eq!(
        walk(&tree, &offsets).1.frames.get(gone),
        Err(FrameError::FullyClipped)
    );
    tree.set_rotation(scroll, 0.3);
    assert_eq!(
        walk(&tree, &HashMap::new()).1.frames.get(gone),
        Err(FrameError::UnsupportedRotation)
    );
    tree.set_rotation(scroll, 0.0);
    tree.set_opacity(scroll, 0.0);
    assert_eq!(
        walk(&tree, &HashMap::new()).1.frames.get(gone),
        Err(FrameError::Invisible)
    );
    tree.set_opacity(scroll, 1.0);
    tree.remove_node(gone).unwrap();
    let reused = tree
        .push_button(scroll, "new", ButtonVariant::Primary, "", None)
        .unwrap();
    assert_ne!(gone, reused);
    assert_eq!(
        walk(&tree, &HashMap::new()).1.frames.get(gone),
        Err(FrameError::MissingLayout)
    );
    assert!(
        start.frames.get(gone).is_ok(),
        "old snapshot is retained, not current authority"
    );
    tree.get_mut(scroll).unwrap().transform.scale = f32::NAN;
    assert_eq!(
        walk(&tree, &HashMap::new()).1.frames.get(reused),
        Err(FrameError::InvalidGeometry)
    );
}

#[test]
fn scene_viewport_and_unsupported_renderer_are_not_raw_layout_fallbacks() {
    let mut tree = AppTree::new();
    let source = tree
        .push_button(tree.root(), "outside", ButtonVariant::Primary, "", None)
        .unwrap();
    tree.set_scale(tree.root(), 2.0);
    let (_, snapshot) = walk(&tree, &HashMap::new());
    assert!(snapshot.layout.get(source).is_some());
    assert_eq!(snapshot.frames.get(source), Err(FrameError::FullyClipped));
    tree.set_scale(tree.root(), 1.0);
    let custom = tree
        .push_custom(
            tree.root(),
            "toggle",
            serde_json::json!({"checked": false}),
            "",
        )
        .unwrap();
    assert_eq!(
        walk(&tree, &HashMap::new()).1.frames.get(custom),
        Err(FrameError::UnsupportedRenderer)
    );
    tree.set_rotation(tree.root(), std::f32::consts::FRAC_PI_2);
    assert_eq!(
        walk(&tree, &HashMap::new()).1.frames.get(source),
        Err(FrameError::UnsupportedRotation)
    );
}
