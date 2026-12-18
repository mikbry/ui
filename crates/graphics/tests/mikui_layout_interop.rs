//! Proves issue #63's acceptance criterion "wgpu walker can consume
//! computed rects instead of owning permanent layout logic". Issue #287
//! did the real swap this test originally only proved *compatible*: the
//! walker's `walk_app_tree` now calls `mikui_layout::compute_layout` itself,
//! via the same `mikui_graphics::walker::WgpuLeafMeasure` this test builds below
//! (promoted from this file's own one-off `WgpuTextMeasure` sketch once
//! that was proven compatible — see `walker.rs`'s "Layout model" docs and
//! `mikui-layout`'s crate-level "Status" section). This test now exists to
//! guard the conversion from `mikui_layout`'s own rects into
//! `mikui_graphics::types::Rect` — the exact type `WalkOutput::layouts` uses —
//! independently of the full walk, using the walker's real measurer rather
//! than a parallel copy that could drift from it.

use mikui_core::components::{Button, Mikui as CoreMikui, Text as CoreText, View};
use mikui_core::error::MikuiError;
use mikui_core::headless::{ButtonVariant, TextVariant};
use mikui_graphics::theme::WgpuTheme;
use mikui_graphics::types::{Point as WgpuPoint, Rect as WgpuRect, Size as WgpuSize};
use mikui_graphics::walker::WgpuLeafMeasure;
use mikui_graphics::{
    hit_test, walk_app_tree, BlendSpace, CornerRadii, Insets, Primitive, Quad, WalkOptions,
    WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable, WgpuRendererRegistry,
};
use mikui_layout::{compute_layout, Point as LayoutPoint, Rect as LayoutRect, Size as LayoutSize};
use mikui_runtime::{AppTree, Node, NodeId};
use mikui_text::BitmapTextSystem;

fn layout_point_to_wgpu(p: LayoutPoint) -> WgpuPoint {
    WgpuPoint { x: p.x, y: p.y }
}

fn layout_size_to_wgpu(s: LayoutSize) -> WgpuSize {
    WgpuSize {
        width: s.width,
        height: s.height,
    }
}

fn layout_rect_to_wgpu(r: LayoutRect) -> WgpuRect {
    WgpuRect {
        origin: layout_point_to_wgpu(r.origin),
        size: layout_size_to_wgpu(r.size),
    }
}

#[test]
fn registered_custom_container_lays_out_and_hits_its_painted_descendant() {
    struct Frame;

    impl WgpuRenderable for Frame {
        fn type_name(&self) -> &str {
            "frame"
        }

        fn container_insets(&self, _node: &Node, _props: &serde_json::Value) -> Option<Insets> {
            Some(Insets {
                left: 6.0,
                top: 18.0,
                right: 10.0,
                bottom: 12.0,
            })
        }

        fn render(
            &self,
            _node: &Node,
            _props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            ctx.scene.quad(Quad {
                rect: WgpuRect::new(
                    WgpuPoint::new(ctx.content_x, ctx.cursor_y),
                    ctx.resolved_size.expect("container border-box size"),
                ),
                fill: ctx.theme.tokens.surface,
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            });
            Ok(WgpuRenderOutcome::RecurseChildren)
        }
    }

    let mut tree = AppTree::new();
    let row = tree.push_view(tree.root(), "flex gap-2 px-4 py-2").unwrap();
    let frame = tree
        .push_custom(row, "frame", serde_json::Value::Null, "p-1")
        .unwrap();
    let content = tree.push_view(frame, "w-40").unwrap();
    let button = tree
        .push_button(content, "Open", ButtonVariant::Primary, "", None)
        .unwrap();
    let sibling = tree.push_view(row, "w-12 h-8").unwrap();
    let mut registry = WgpuRendererRegistry::with_defaults();
    registry.register(Frame);
    let out = walk_app_tree(
        &tree,
        &registry,
        &WalkOptions {
            viewport: WgpuSize::new(480.0, 320.0),
            theme: WgpuTheme::default(),
            text_system: &BitmapTextSystem::new(),
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &Default::default(),
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        },
    )
    .expect("walk custom container");

    let rect = |id| {
        out.layouts
            .iter()
            .find(|layout| layout.node == id)
            .unwrap()
            .rect
    };
    let button_rect = rect(button);
    assert_eq!(rect(frame).origin, WgpuPoint::new(16.0, 8.0));
    assert_eq!(
        rect(frame).size,
        WgpuSize::new(184.0, button_rect.size.height + 38.0)
    );
    assert_eq!(rect(content).origin, WgpuPoint::new(26.0, 30.0));
    assert_eq!(rect(content).size.width, 160.0);
    assert_eq!(button_rect.origin, rect(content).origin);
    assert!(button_rect.size.width > 0.0 && button_rect.size.height > 0.0);
    assert_eq!(rect(sibling).origin.x, 208.0);

    let quads: Vec<_> = out
        .scene
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Quad(quad) => Some(quad.rect),
            _ => None,
        })
        .collect();
    assert_eq!(quads, vec![rect(frame), button_rect]);
    let hit = hit_test(&out.hit_tests, button_rect.center()).expect("painted button is hittable");
    assert_eq!(hit.node, button);
    assert_eq!(hit.rect, button_rect);
    assert!(hit_test(&out.hit_tests, WgpuPoint::new(button_rect.center().x, 12.0)).is_none());
}

#[test]
fn mikui_layout_rects_convert_cleanly_into_wgpu_types_and_cover_every_visible_node() {
    let core = CoreMikui::new().child(
        View::new()
            .class("flex items-center justify-between px-4 h-16")
            .child(CoreText::new("miklabs/ui").variant(TextVariant::Heading2))
            .child(Button::new("GitHub").variant(ButtonVariant::Ghost)),
    );

    let text_system = BitmapTextSystem::new();
    let theme = WgpuTheme::default();
    let measure = WgpuLeafMeasure {
        theme: &theme,
        text_system: &text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        viewport_width: 800.0,
    };
    let result = compute_layout(core.tree(), LayoutSize::new(800.0, 600.0), &measure);

    // Every non-root node the builder created got a rect — three: the row
    // View, the heading Text, and the GitHub Button.
    assert_eq!(result.len(), 3);

    for (_, rect) in result.iter() {
        let wgpu_rect = layout_rect_to_wgpu(rect);
        assert!(wgpu_rect.size.width >= 0.0 && wgpu_rect.size.height >= 0.0);
        assert!(wgpu_rect.origin.x >= 0.0 && wgpu_rect.origin.y >= 0.0);
    }
}

#[test]
fn justify_around_and_justify_evenly_distributions_convert_cleanly_through_the_wgpu_layout_path() {
    // #295: mikui-layout's flex engine now implements `justify-around` and
    // `justify-evenly` main-axis distribution, not just `justify-between`.
    // Proves the new distribution reaches real geometry through the same
    // `mikui_runtime::AppTree` + `WgpuLeafMeasure` + `compute_layout` path
    // the test above covers — i.e. it survives conversion into
    // `mikui_graphics::types::Rect` too, not just `mikui-layout`'s own unit
    // tests against its native `Rect`.
    fn build_row(justify_class: &str) -> (AppTree, NodeId, [NodeId; 3]) {
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree
            .push_view(root, format!("flex {justify_class}"))
            .unwrap();
        let one = tree
            .push_button(row, "One", ButtonVariant::Ghost, "", None)
            .unwrap();
        let two = tree
            .push_button(row, "Two", ButtonVariant::Ghost, "", None)
            .unwrap();
        let three = tree
            .push_button(row, "Three", ButtonVariant::Ghost, "", None)
            .unwrap();
        (tree, row, [one, two, three])
    }

    let text_system = BitmapTextSystem::new();
    let theme = WgpuTheme::default();
    let measure = WgpuLeafMeasure {
        theme: &theme,
        text_system: &text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        viewport_width: 800.0,
    };

    for (justify_class, evenly) in [("justify-around", false), ("justify-evenly", true)] {
        let (tree, row, buttons) = build_row(justify_class);
        let result = compute_layout(&tree, LayoutSize::new(800.0, 600.0), &measure);

        let row_rect = layout_rect_to_wgpu(result.get(row).unwrap());
        let rects: Vec<WgpuRect> = buttons
            .iter()
            .map(|&id| layout_rect_to_wgpu(result.get(id).unwrap()))
            .collect();

        // Left-to-right order, no overlap.
        assert!(rects[0].origin.x < rects[1].origin.x);
        assert!(rects[1].origin.x < rects[2].origin.x);

        let leading = rects[0].origin.x - row_rect.origin.x;
        let gap1 = rects[1].origin.x - (rects[0].origin.x + rects[0].size.width);
        let gap2 = rects[2].origin.x - (rects[1].origin.x + rects[1].size.width);
        let trailing =
            (row_rect.origin.x + row_rect.size.width) - (rects[2].origin.x + rects[2].size.width);

        assert!(
            (gap1 - gap2).abs() < 0.01,
            "{justify_class}: the two between-gaps must be equal, got {gap1} vs {gap2}"
        );
        assert!(
            (leading - trailing).abs() < 0.01,
            "{justify_class}: leading and trailing edge space must be equal, got {leading} vs {trailing}"
        );
        if evenly {
            // space-evenly: every gap, including the two edges, is equal.
            assert!(
                (leading - gap1).abs() < 0.01,
                "{justify_class}: edge and between gaps must match, got {leading} vs {gap1}"
            );
        } else {
            // space-around: the gap between children is exactly twice the
            // edge gap (each child contributes equal space on both sides).
            assert!(
                (gap1 - 2.0 * leading).abs() < 0.01,
                "{justify_class}: between-gap must be twice the edge gap, got {gap1} vs {leading}"
            );
        }
    }
}
