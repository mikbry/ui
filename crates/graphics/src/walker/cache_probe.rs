//! #253: measure exact-position misses before widening the production cache.
//! See cache_probe.md for commands, scope, measurements and the decision.

use super::*;
use mikui_text::BitmapTextSystem;
use std::{cell::Cell, rc::Rc, time::Instant};

fn options<'a>(text: &'a dyn TextSystem, offsets: &'a HashMap<NodeId, f32>) -> WalkOptions<'a> {
    WalkOptions {
        viewport: Size::new(960.0, 1440.0),
        theme: WgpuTheme::light(),
        text_system: text,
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
    }
}

fn fixture(rows: usize) -> (AppTree, NodeId, Vec<NodeId>) {
    let mut tree = AppTree::new();
    let root = tree.root();
    let heading = tree.push_view(root, "bg-card h-8").unwrap();
    let mut ids = Vec::new();
    for index in 0..rows {
        let row = tree.push_view(root, "flex gap-2 h-10 bg-card").unwrap();
        let action = tree.actions_mut().register_local(|_| {});
        tree.push_button(
            row,
            format!("Track {index:02}"),
            ButtonVariant::Primary,
            "hover:bg-card hover:text-foreground",
            Some(action),
        )
        .unwrap();
        tree.push_text(row, "Ready", TextVariant::Body, "").unwrap();
        ids.push(row);
    }
    (tree, heading, ids)
}

fn checked_frame(
    tree: &AppTree,
    registry: &WgpuRendererRegistry,
    options: &WalkOptions<'_>,
    cache: &mut WalkCache,
    label: &str,
) -> (WalkOutput, WalkStats) {
    let (cached, stats) = walk_app_tree_cached(tree, registry, options, cache).unwrap();
    let (fresh, uncached) =
        walk_app_tree_inner(WalkTree::Read(tree), registry, options, None, false, None).unwrap();
    // Includes complete primitive payloads/order, hit identities/actions/clips,
    // layouts and scroll maps. Sampling input routing below is additional.
    assert_eq!(cached, fresh, "{label}");
    for hit in &fresh.hit_tests {
        for point in [hit.rect.center(), hit.rect.origin, Point::new(-1.0, -1.0)] {
            assert_eq!(
                crate::pointer::hit_test(&cached.hit_tests, point).map(|hit| (
                    hit.node,
                    hit.action,
                    hit.value_rect
                )),
                crate::pointer::hit_test(&fresh.hit_tests, point).map(|hit| (
                    hit.node,
                    hit.action,
                    hit.value_rect
                )),
                "{label}: input at {point:?}",
            );
        }
    }
    println!(
        "{label}: walked={} reused={} uncached={} primitives={} hits={} layouts={}",
        stats.walked,
        stats.reused,
        uncached.walked,
        cached.scene.primitives.len(),
        cached.hit_tests.len(),
        cached.layouts.len(),
    );
    (cached, stats)
}

/// A deliberately incomplete, TEST-ONLY counterfactual. The production walk
/// still misses. Checking the actual before/after keys avoids calling every
/// moved node a translation candidate when its size/revision/ambient changed.
/// This is only a trial: matching keys does NOT prove floating-point geometry
/// or input equality. The output comparison below deliberately exposes that.
fn translated(before: &CacheEntry, after: &CacheEntry) -> Option<CacheEntry> {
    let mut key = before.key;
    key.rect.origin = after.key.rect.origin;
    if key != after.key {
        return None;
    }
    let dx = after.key.rect.origin.x - before.key.rect.origin.x;
    let dy = after.key.rect.origin.y - before.key.rect.origin.y;
    if !dx.is_finite() || !dy.is_finite() {
        return None;
    }
    let move_point = |point: &mut Point| {
        point.x += dx;
        point.y += dy;
    };
    let mut primitives = before.primitives.clone();
    for primitive in &mut primitives {
        match primitive {
            Primitive::Quad(quad) => move_point(&mut quad.rect.origin),
            Primitive::Text(text) => move_point(&mut text.rect.origin),
            Primitive::PositionedText { origin, .. } => move_point(origin),
            // Clips, transforms, layers, vectors, shadows, images, etc. have
            // not been proven here. Never silently leave a variant unmoved.
            _ => return None,
        }
    }
    let mut hits = before.hits.clone();
    for hit in &mut hits {
        if hit.clip_rect.is_some() || hit.rounded_clip.is_some() || hit.value_rect.is_some() {
            return None;
        }
        move_point(&mut hit.rect.origin);
    }
    let mut layouts = before.layouts.clone();
    for layout in &mut layouts {
        move_point(&mut layout.rect.origin);
    }
    Some(CacheEntry {
        key,
        primitives,
        hits,
        layouts,
        marks: before.marks.clone(),
        texts: before.texts.clone(),
        asked: before.asked.clone(),
    })
}

fn snapshot(cache: &WalkCache, id: NodeId) -> CacheEntry {
    let entry = &cache.entries[&id];
    CacheEntry {
        key: entry.key,
        primitives: entry.primitives.clone(),
        hits: entry.hits.clone(),
        layouts: entry.layouts.clone(),
        marks: entry.marks.clone(),
        asked: entry.asked.clone(),
        texts: entry.texts.clone(),
    }
}

#[test]
fn translation_diagnostic_geometry_input_and_invalidation() {
    for count in [8, 32] {
        let (mut tree, heading, rows) = fixture(count);
        let registry = WgpuRendererRegistry::with_defaults();
        let text = BitmapTextSystem::new();
        let offsets = HashMap::new();
        let mut options = options(&text, &offsets);
        let mut cache = WalkCache::new();
        let nodes = 1 + 3 * count as u32;
        let (_, cold) = checked_frame(&tree, &registry, &options, &mut cache, "cold");
        assert_eq!((cold.walked, cold.reused), (nodes, 0));
        let (_, warm) = checked_frame(&tree, &registry, &options, &mut cache, "warm");
        assert_eq!((warm.walked, warm.reused), (0, 1 + count as u32));

        let button = tree.get(rows[0]).unwrap().children[0];
        tree.set_button_label(button, "Muted 00");
        let (_, edit) = checked_frame(&tree, &registry, &options, &mut cache, "label-edit");
        assert_eq!((edit.walked, edit.reused), (2, 1 + count as u32));

        for (label, class) in [("grow", "bg-card h-16"), ("shrink", "bg-card h-8")] {
            let before: Vec<_> = rows.iter().map(|&id| snapshot(&cache, id)).collect();
            tree.set_class(heading, class).unwrap();
            let (fresh, stats) = checked_frame(&tree, &registry, &options, &mut cache, label);
            assert_eq!((stats.walked, stats.reused), (nodes, 0));

            // Reassemble the entire trial output in paint order. The header
            // was actually dirty. Nothing here changes production eligibility.
            let mut replay = WalkOutput {
                caret_rect: None,
                caret_line: None,
                scene: Scene::new(options.viewport),
                hit_tests: Vec::new(),
                row_areas: Vec::new(),
                layouts: Vec::new(),
                scroll_offsets: HashMap::new(),
                scroll_content_lens: HashMap::new(),
                scroll_offsets_x: HashMap::new(),
                scroll_content_widths: HashMap::new(),
                scroll_viewports: HashMap::new(),
                select_lists: Vec::new(),
            };
            let header = &cache.entries[&heading];
            replay.scene.primitives.extend(header.primitives.clone());
            replay.hit_tests.extend(header.hits.clone());
            replay.layouts.extend(header.layouts.clone());
            let mut translated_primitives = 0;
            let mut exact_rows = 0;
            let mut different_hits = 0;
            for (&id, old) in rows.iter().zip(&before) {
                let new = &cache.entries[&id];
                assert_ne!(old.key.rect.origin, new.key.rect.origin);
                let entry = translated(old, new).expect("narrow candidate must translate");
                assert_eq!(entry.primitives, new.primitives);
                exact_rows += usize::from(entry.hits == new.hits);
                different_hits += entry
                    .hits
                    .iter()
                    .zip(&new.hits)
                    .filter(|(a, b)| a != b)
                    .count();
                assert_eq!(entry.layouts, new.layouts);
                translated_primitives += entry.primitives.len();
                replay.scene.primitives.extend(entry.primitives);
                replay.hit_tests.extend(entry.hits);
                replay.layouts.extend(entry.layouts);
            }
            assert_eq!(replay.scene, fresh.scene, "{label}: trial primitives");
            assert_eq!(replay.layouts, fresh.layouts, "{label}: trial layouts");
            // Compact buttons have synthetic touch-target strips. Adding a
            // delta after their fractional inset is not bit-equivalent to
            // recomputing that inset at the new origin (f32 association).
            assert_ne!(
                replay.hit_tests, fresh.hit_tests,
                "must retain the rejecting counterexample"
            );
            let rejected_rows = if label == "grow" { 1 } else { 2 };
            assert_eq!(different_hits, rejected_rows);
            assert_eq!(exact_rows, count - rejected_rows);
            assert_eq!(translated_primitives, 4 * count);
            println!("{label}: key_candidates={count} candidate_primitives={translated_primitives} exact_rows={exact_rows} different_hits={different_hits} hypothetical_walk_decisions_saved={}", 3 * count);
        }

        let previous = walk_app_tree(&tree, &registry, &options).unwrap();
        options.theme = WgpuTheme::dark();
        let (dark, stats) = checked_frame(&tree, &registry, &options, &mut cache, "theme");
        assert_eq!((stats.walked, stats.reused), (nodes, 0));
        assert_ne!(previous.scene, dark.scene);
        // Armed state lives outside tracked props and needs the epoch. The
        // probe changes hover in the same epoch flush to compare a full walk;
        // hover alone would evict only its own branch.
        options.hovered_node = Some(button);
        tree.mark_dirty();
        let (hovered, stats) =
            checked_frame(&tree, &registry, &options, &mut cache, "external-hover");
        assert_eq!((stats.walked, stats.reused), (nodes, 0));
        assert_ne!(dark.scene, hovered.scene);
        let (_, settled) = checked_frame(&tree, &registry, &options, &mut cache, "settled");
        assert_eq!((settled.walked, settled.reused), (0, 1 + count as u32));
    }
}

struct ExternalLeaf(Rc<Cell<bool>>);

impl crate::WgpuRenderable for ExternalLeaf {
    fn type_name(&self) -> &str {
        "cache-probe-external"
    }

    fn render(
        &self,
        _node: &mikui_runtime::Node,
        _props: &serde_json::Value,
        ctx: &mut WgpuRenderCtx<'_>,
    ) -> Result<WgpuRenderOutcome, MikuiError> {
        ctx.scene.primitives.push(Primitive::Quad(Quad {
            rect: Rect::new(
                Point::new(ctx.content_x, ctx.cursor_y),
                Size::new(24.0, 24.0),
            ),
            fill: if self.0.get() {
                Color::rgb(1.0, 1.0, 1.0)
            } else {
                Color::rgb(0.0, 0.0, 0.0)
            },
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        }));
        Ok(WgpuRenderOutcome::ChildrenHandled)
    }
}

#[test]
fn external_custom_leaf_and_ancestors_stay_uncached() {
    let mut tree = AppTree::new();
    let parent = tree.push_view(tree.root(), "").unwrap();
    let leaf = tree
        .push_custom(parent, "cache-probe-external", serde_json::json!({}), "")
        .unwrap();
    tree.push_text(tree.root(), "Static sibling", TextVariant::Body, "")
        .unwrap();
    let state = Rc::new(Cell::new(false));
    let mut registry = WgpuRendererRegistry::with_defaults();
    registry.register(ExternalLeaf(state.clone()));
    let text = BitmapTextSystem::new();
    let offsets = HashMap::new();
    let options = options(&text, &offsets);
    let mut cache = WalkCache::new();
    let (before, _) = checked_frame(&tree, &registry, &options, &mut cache, "custom-cold");
    let revision = tree.subtree_revision(parent);
    state.set(true); // No tree mutation and no mark_dirty: Custom must repaint.
    let (after, stats) = checked_frame(&tree, &registry, &options, &mut cache, "custom-state");
    assert_eq!(revision, tree.subtree_revision(parent));
    assert_eq!((stats.walked, stats.reused), (2, 1));
    assert_ne!(before.scene, after.scene);
    assert!(!cache.entries.contains_key(&parent));
    assert!(!cache.entries.contains_key(&leaf));
}

#[test]
fn narrow_translation_rejects_unproven_entries() {
    let (tree, _, rows) = fixture(1);
    let registry = WgpuRendererRegistry::with_defaults();
    let text = BitmapTextSystem::new();
    let offsets = HashMap::new();
    let options = options(&text, &offsets);
    let mut cache = WalkCache::new();
    walk_app_tree_cached(&tree, &registry, &options, &mut cache).unwrap();
    let old = snapshot(&cache, rows[0]);
    for field in 0..6 {
        let mut new = snapshot(&cache, rows[0]);
        match field {
            0 => new.key.subtree_revision += 1,
            1 => new.key.rect.size.width += 1.0,
            2 => new.key.foreground.r += 0.25,
            3 => new.key.background.r += 0.25,
            4 => new.key.blend_space = BlendSpace::SrgbDirect,
            _ => new.key.supports_disabled_layers = !new.key.supports_disabled_layers,
        }
        assert_ne!(old.key, new.key);
        assert!(translated(&old, &new).is_none());
    }
    let mut clipped = snapshot(&cache, rows[0]);
    clipped.hits[0].clip_rect = Some(clipped.key.rect);
    assert!(translated(&clipped, &clipped).is_none());
    let mut transformed = snapshot(&cache, rows[0]);
    transformed.primitives.push(Primitive::PopTransform);
    assert!(translated(&transformed, &transformed).is_none());
}

/// Timings are descriptive; equality/counters above are the CI gates. This
/// profiles REAL cached/uncached calls, both including full-tree layout, never
/// the offline translator (which has no production eligibility/invalidation).
#[test]
#[ignore = "manual release-mode CPU profile"]
fn profile_translation_workload() {
    for count in [8, 32] {
        for scenario in ["warm", "label-edit", "grow-shrink"] {
            let (mut tree, heading, rows) = fixture(count);
            let button = tree.get(rows[0]).unwrap().children[0];
            let registry = WgpuRendererRegistry::with_defaults();
            let text = BitmapTextSystem::new();
            let offsets = HashMap::new();
            let options = options(&text, &offsets);
            let mut cache = WalkCache::new();
            walk_app_tree_cached(&tree, &registry, &options, &mut cache).unwrap();
            let mut cached_us = Vec::new();
            let mut uncached_us = Vec::new();
            for sample in 0..121 {
                match scenario {
                    "label-edit" => {
                        tree.set_button_label(
                            button,
                            if sample % 2 == 0 {
                                "Muted 00"
                            } else {
                                "Track 00"
                            },
                        );
                    }
                    "grow-shrink" => {
                        tree.set_class(
                            heading,
                            if sample % 2 == 0 {
                                "bg-card h-16"
                            } else {
                                "bg-card h-8"
                            },
                        )
                        .unwrap();
                    }
                    _ => {}
                }
                let mut run_cached = || {
                    let start = Instant::now();
                    let (out, _) =
                        walk_app_tree_cached(&tree, &registry, &options, &mut cache).unwrap();
                    (out, start.elapsed().as_secs_f64() * 1e6)
                };
                let run_uncached = || {
                    let start = Instant::now();
                    let out = walk_app_tree(&tree, &registry, &options).unwrap();
                    (out, start.elapsed().as_secs_f64() * 1e6)
                };
                // Alternate order; discard 20 warm-up pairs. Output comparison
                // and destruction are outside both timed intervals.
                let ((cached, a), (fresh, b)) = if sample % 2 == 0 {
                    (run_cached(), run_uncached())
                } else {
                    let fresh = run_uncached();
                    (run_cached(), fresh)
                };
                assert_eq!(cached, fresh);
                if sample >= 20 {
                    cached_us.push(a);
                    uncached_us.push(b);
                }
            }
            cached_us.sort_by(f64::total_cmp);
            uncached_us.sort_by(f64::total_cmp);
            println!("rows={count} {scenario}: samples=101 cached_us_p50={:.3} p95={:.3} uncached_us_p50={:.3} p95={:.3}", cached_us[50], cached_us[95], uncached_us[50], uncached_us[95]);
        }
    }
}
