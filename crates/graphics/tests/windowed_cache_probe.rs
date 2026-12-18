//! Deterministic #253 probe; run with:
//! `cargo test --locked -p mikui-graphics --test windowed_cache_probe -- --nocapture`
//! Counts cache decisions, not elapsed time or layout work. The root is excluded
//! by WalkStats, and one reused subtree may contain several nodes.
//! Both logical sizes must produce the same exact counts: warm walks 1/reuses 5,
//! a label edit walks 3/reuses 4, versus 11 walked with caching disabled.

use std::{cell::Cell, collections::HashMap, num::NonZeroU32, rc::Rc};

use mikui_core::components::{Button, Mikui, ScrollArea};
use mikui_graphics::{
    walk_app_tree_windowed, BlendSpace, Size, WalkCache, WalkOptions, WgpuRendererRegistry,
    WgpuTheme,
};
use mikui_runtime::{AppTree, NodeId};
use mikui_text::BitmapTextSystem;

fn frame(
    tree: &mut AppTree,
    area: NodeId,
    offset: f32,
    cache: &mut WalkCache,
    label: &str,
    expected: (usize, u32, u32, u32),
) {
    let text = BitmapTextSystem::new();
    let registry = WgpuRendererRegistry::with_defaults();
    let offsets = HashMap::from([(area, offset)]);
    let options = WalkOptions {
        viewport: Size::new(320.0, 120.0),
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
    let (cached, stats) = walk_app_tree_windowed(tree, &registry, &options, Some(cache)).unwrap();
    // Use the same mounted identities so full WalkOutput equality includes
    // layouts, hit order/clips and scroll metadata, as well as primitives.
    let mounted = tree.mounted_windowed_rows(area).to_vec();
    let (fresh, fresh_stats) = walk_app_tree_windowed(tree, &registry, &options, None).unwrap();
    assert_eq!(tree.mounted_windowed_rows(area), mounted);
    assert_eq!(cached, fresh, "{label}: cached/uncached output");
    assert_eq!(fresh_stats.reused, 0);
    println!(
        "{label}: mounted={} walked={} reused={} uncached_walked={}",
        mounted.len(),
        stats.walked,
        stats.reused,
        fresh_stats.walked
    );
    assert_eq!(
        (
            mounted.len(),
            stats.walked,
            stats.reused,
            fresh_stats.walked
        ),
        expected,
        "{label}: (mounted, walked, reused, uncached_walked)"
    );
}

#[test]
fn windowed_cache_decisions_are_bounded_and_match_uncached_output() {
    for count in [100, 10_000] {
        let built = Rc::new(Cell::new(0));
        let counter = Rc::clone(&built);
        let mut app = Mikui::new().child(
            ScrollArea::windowed(count, NonZeroU32::new(40).unwrap(), move |index| {
                counter.set(counter.get() + 1);
                Button::new(format!("Row {index}"))
            })
            .class("w-80 h-24"),
        );
        let tree = app.tree_mut();
        let area = tree.get(tree.root()).unwrap().children[0];
        let mut cache = WalkCache::new();
        println!("logical_rows={count}");
        frame(tree, area, 0.0, &mut cache, "cold", (5, 11, 0, 11));
        frame(tree, area, 0.0, &mut cache, "warm", (5, 1, 5, 11));

        let row = tree.mounted_windowed_rows(area)[1].1;
        let button = tree.get(row).unwrap().children[0];
        assert!(tree.set_button_label(button, "Edited"));
        // Only the area, dirty row wrapper and its button need walking.
        frame(tree, area, 0.0, &mut cache, "edit", (5, 3, 4, 11));
        frame(tree, area, 0.0, &mut cache, "settled", (5, 1, 5, 11));

        let before = tree.mounted_windowed_rows(area).to_vec();
        // Identity survives overlap, but absolute positions change: zero hits
        // is the correct outcome for this position-exact cache.
        frame(tree, area, 40.0, &mut cache, "overlap", (6, 13, 0, 13));
        for &(index, id) in &before {
            if let Some(&(_, current)) = tree
                .mounted_windowed_rows(area)
                .iter()
                .find(|&&(i, _)| i == index)
            {
                assert_eq!(current, id);
            }
        }
        frame(tree, area, f32::MAX, &mut cache, "end", (5, 11, 0, 11));
        assert!(tree.get(button).is_none(), "edited row must be evicted");
        assert!(tree.set_windowed_count(area, 2));
        frame(tree, area, f32::MAX, &mut cache, "shrink", (2, 5, 0, 5));
        assert!(tree.set_windowed_count(area, count));
        // The surviving two rows keep their exact positions and remain reusable.
        frame(tree, area, 0.0, &mut cache, "regrow", (5, 7, 2, 11));
        frame(tree, area, 0.0, &mut cache, "regrow-warm", (5, 1, 5, 11));
        assert_eq!(built.get(), 16, "row construction must stay bounded");
        println!("constructed={}", built.get());
    }
}
