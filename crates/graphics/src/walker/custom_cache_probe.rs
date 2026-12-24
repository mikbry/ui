//! Bounded exact-position Separator diagnostic for #253. See custom_cache_probe.md.
//! Every admission/counter hook is cfg(test); no production opt-in is added.

use super::*;
use mikui_text::BitmapTextSystem;
use std::{cell::Cell, collections::HashSet, rc::Rc, time::Instant};

// Closed fixture: only the actual built-in SeparatorRenderer may be admitted.
// Track actual splices of roots containing it, rather than calling every
// matching revision an eligible hit. This bookkeeping is included in timings.
pub(super) struct Probe {
    pub roots: HashSet<NodeId>,
    pub eligible_hits: u32,
    pub builtin: bool,
}

fn trial(roots: impl IntoIterator<Item = NodeId>) -> WalkCache {
    WalkCache {
        custom_probe: Some(Probe {
            roots: roots.into_iter().collect(),
            eligible_hits: 0,
            builtin: true,
        }),
        ..WalkCache::new()
    }
}

fn retained(cache: &WalkCache) -> (usize, usize, usize, usize) {
    (
        cache.entries.len(),
        cache.entries.values().map(|e| e.primitives.len()).sum(),
        cache.entries.values().map(|e| e.hits.len()).sum(),
        cache.entries.values().map(|e| e.layouts.len()).sum(),
    )
}

fn options<'a>(text: &'a dyn TextSystem, offsets: &'a HashMap<NodeId, f32>) -> WalkOptions<'a> {
    WalkOptions {
        viewport: Size::new(1920.0, 1080.0),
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

struct Fixture {
    tree: AppTree,
    header: NodeId,
    rows: Vec<NodeId>,
    separators: Vec<NodeId>,
    buttons: Vec<NodeId>,
}

fn fixture(count: usize) -> Fixture {
    let mut tree = AppTree::new();
    let root = tree.root();
    let header = tree.push_view(root, "bg-card h-8").unwrap();
    let mut rows = Vec::new();
    let mut separators = Vec::new();
    let mut buttons = Vec::new();
    for index in 0..count {
        let row = tree.push_view(root, "flex h-8 gap-2 bg-card").unwrap();
        let action = tree.actions_mut().register_local(|_| {});
        buttons.push(
            tree.push_button(
                row,
                format!("Track {index:02}"),
                ButtonVariant::Primary,
                "hover:bg-accent active:bg-card focus:bg-accent",
                Some(action),
            )
            .unwrap(),
        );
        separators.push(
            tree.push_custom(
                row,
                "separator",
                serde_json::json!({"width":100,"height":1}),
                "",
            )
            .unwrap(),
        );
        rows.push(row);
    }
    Fixture {
        tree,
        header,
        rows,
        separators,
        buttons,
    }
}

fn assert_input_equal(a: &WalkOutput, b: &WalkOutput) {
    assert_eq!(a, b); // Complete primitive order/payload, hits/clips, layouts, scroll maps.
    for hit in &b.hit_tests {
        for point in [hit.rect.origin, hit.rect.center(), Point::new(-1.0, -1.0)] {
            assert_eq!(
                crate::pointer::hit_test(&a.hit_tests, point).map(|h| (
                    h.node,
                    h.action,
                    h.value_rect
                )),
                crate::pointer::hit_test(&b.hit_tests, point).map(|h| (
                    h.node,
                    h.action,
                    h.value_rect
                ))
            );
        }
    }
}

fn checked(
    tree: &AppTree,
    registry: &WgpuRendererRegistry,
    options: &WalkOptions<'_>,
    baseline: &mut WalkCache,
    candidate: &mut WalkCache,
    label: &str,
) -> (WalkOutput, WalkStats, WalkStats, u32) {
    let (a, base) = walk_app_tree_cached(tree, registry, options, baseline).unwrap();
    let (b, probe) = walk_app_tree_cached(tree, registry, options, candidate).unwrap();
    let fresh = walk_app_tree(tree, registry, options).unwrap();
    assert_input_equal(&a, &fresh);
    assert_input_equal(&b, &fresh);
    let hits = candidate.custom_probe.as_ref().unwrap().eligible_hits;
    println!(
        "{label}: baseline={}/{} trial={}/{} eligible_hits={hits} primitives={} hits={} layouts={}",
        base.walked,
        base.reused,
        probe.walked,
        probe.reused,
        b.scene.primitives.len(),
        b.hit_tests.len(),
        b.layouts.len()
    );
    (b, base, probe, hits)
}

#[test]
fn exact_separator_outputs_hits_paint_and_data_invalidation() {
    for count in [8, 32] {
        let mut f = fixture(count);
        let registry = WgpuRendererRegistry::with_defaults();
        let text = BitmapTextSystem::new();
        let offsets = HashMap::new();
        let mut opts = options(&text, &offsets);
        let mut baseline = WalkCache::new();
        let mut candidate = trial(f.rows.iter().chain(&f.separators).copied());
        let nodes = 1 + 3 * count as u32;
        let (_, base, probe, hits) = checked(
            &f.tree,
            &registry,
            &opts,
            &mut baseline,
            &mut candidate,
            "cold",
        );
        assert_eq!((base.walked, probe.walked, hits), (nodes, nodes, 0));
        let (warm, base, probe, hits) = checked(
            &f.tree,
            &registry,
            &opts,
            &mut baseline,
            &mut candidate,
            "warm",
        );
        assert_eq!(
            (base.walked, base.reused),
            (2 * count as u32, 1 + count as u32)
        );
        assert_eq!(
            (probe.walked, probe.reused, hits),
            (0, 1 + count as u32, count as u32)
        );
        assert!(f.rows.iter().all(|id| !baseline.entries.contains_key(id)));
        assert!(f
            .separators
            .iter()
            .all(|id| candidate.entries.contains_key(id)));

        // Same layout dimensions but different painted origin: tracked props
        // must invalidate both the leaf and its cached ancestor.
        f.tree.set_custom_props(
            f.separators[0],
            &serde_json::json!({"width":100,"height":1,"x":17.25}),
        );
        let (paint, _, probe, hits) = checked(
            &f.tree,
            &registry,
            &opts,
            &mut baseline,
            &mut candidate,
            "paint-props",
        );
        assert_eq!(paint.layouts, warm.layouts);
        assert_ne!(paint.scene, warm.scene);
        assert_eq!((probe.walked, hits), (2, count as u32 - 1));

        // Hit identity/action payload must be refreshed even at unchanged size.
        let action = f.tree.actions_mut().register_local(|_| {});
        f.tree.set_button_props(
            f.buttons[0],
            "Muted 00",
            ButtonVariant::Primary,
            Some(action),
        );
        let (input, _, _, _) = checked(
            &f.tree,
            &registry,
            &opts,
            &mut baseline,
            &mut candidate,
            "action-edit",
        );
        assert!(input.hit_tests.iter().any(|hit| hit.action == Some(action)));
        assert!(!warm.hit_tests.iter().any(|hit| hit.action == Some(action)));

        for (label, class) in [("grow", "h-16 bg-card"), ("shrink", "h-8 bg-card")] {
            f.tree.set_class(f.header, class).unwrap();
            let (_, _, probe, hits) = checked(
                &f.tree,
                &registry,
                &opts,
                &mut baseline,
                &mut candidate,
                label,
            );
            assert_eq!((probe.walked, probe.reused, hits), (nodes, 0, 0));
        }
        f.tree.set_custom_props(
            f.separators[0],
            &serde_json::json!({"orientation":"vertical","width":3,"height":24}),
        );
        checked(
            &f.tree,
            &registry,
            &opts,
            &mut baseline,
            &mut candidate,
            "size-orientation",
        );
        f.tree
            .set_class(f.rows[0], "flex h-8 gap-2 bg-accent text-accent-foreground")
            .unwrap();
        checked(
            &f.tree,
            &registry,
            &opts,
            &mut baseline,
            &mut candidate,
            "ambient",
        );
        f.tree.set_rotation(f.rows[0], 0.125);
        f.tree.set_opacity(f.rows[0], 0.7);
        checked(
            &f.tree,
            &registry,
            &opts,
            &mut baseline,
            &mut candidate,
            "transform",
        );
        let (_, _, probe, hits) = checked(
            &f.tree,
            &registry,
            &opts,
            &mut baseline,
            &mut candidate,
            "transform-warm",
        );
        assert_eq!((probe.walked, hits), (0, count as u32));

        opts.theme = WgpuTheme::dark();
        let (dark, _, probe, hits) = checked(
            &f.tree,
            &registry,
            &opts,
            &mut baseline,
            &mut candidate,
            "theme",
        );
        assert_eq!((probe.walked, hits), (nodes, 0));
        assert_ne!(dark.scene, input.scene);
        opts.viewport.width = 1600.0;
        let (_, _, probe, hits) = checked(
            &f.tree,
            &registry,
            &opts,
            &mut baseline,
            &mut candidate,
            "viewport",
        );
        assert_eq!((probe.walked, hits), (nodes, 0));
        opts.blend_space = BlendSpace::SrgbDirect;
        checked(
            &f.tree,
            &registry,
            &opts,
            &mut baseline,
            &mut candidate,
            "blend",
        );
        // Armed and focus follow the explicit epoch contract. The epoch flush
        // covers the hover change of the same frames too.
        for state in 0..3 {
            opts.hovered_node = Some(f.buttons[0]);
            opts.armed_node = (state == 1).then_some(f.buttons[0]);
            opts.focused_node = (state == 2).then_some(f.buttons[0]);
            f.tree.mark_dirty();
            let (_, _, probe, hits) = checked(
                &f.tree,
                &registry,
                &opts,
                &mut baseline,
                &mut candidate,
                "external-state",
            );
            assert_eq!((probe.walked, hits), (nodes, 0));
        }
        let removed = f.separators[0];
        f.tree.remove_node(removed).unwrap();
        let new = f
            .tree
            .push_custom(f.rows[0], "separator", serde_json::json!({}), "")
            .unwrap();
        assert_ne!(removed, new);
        checked(
            &f.tree,
            &registry,
            &opts,
            &mut baseline,
            &mut candidate,
            "remove-add",
        );
        assert!(!candidate.entries.contains_key(&removed));
    }
}

#[test]
fn exact_separator_reuse_preserves_nested_clips_and_scroll_maps() {
    let mut f = fixture(8);
    let root = f.tree.root();
    let outer = f.tree.push_scroll_area(root, "w-80 h-24").unwrap();
    let inner = f.tree.push_scroll_area(outer, "w-64 h-32").unwrap();
    let row = f.tree.push_view(inner, "h-64 bg-card").unwrap();
    let separator = f
        .tree
        .push_custom(
            row,
            "separator",
            serde_json::json!({"width":120,"height":1}),
            "",
        )
        .unwrap();
    let action = f.tree.actions_mut().register_local(|_| {});
    let button = f
        .tree
        .push_button(row, "Clipped", ButtonVariant::Primary, "", Some(action))
        .unwrap();
    let registry = WgpuRendererRegistry::with_defaults();
    let text = BitmapTextSystem::new();
    let mut baseline = WalkCache::new();
    let mut candidate = trial(f.rows.iter().copied().chain([row, separator]));
    for (frame, offset) in [0.0, 0.0, 16.0, 16.0, 0.0].into_iter().enumerate() {
        let offsets = HashMap::from([(outer, offset), (inner, offset)]);
        let opts = options(&text, &offsets);
        let (out, _, probe, eligible) = checked(
            &f.tree,
            &registry,
            &opts,
            &mut baseline,
            &mut candidate,
            "nested-clip",
        );
        if frame == 1 || frame == 3 {
            assert_eq!((probe.walked, eligible), (2, 9)); // Both scroll ancestors walk; clipped row hits.
        }
        assert_eq!(out.scroll_offsets.len(), 2);
        assert_eq!(out.scroll_viewports.len(), 2);
        assert!(out.hit_tests.iter().any(|hit| hit.node == button
            && hit.clip_rect.is_some()
            && hit.rounded_clip.is_some()));
    }
    f.tree.set_class(outer, "w-72 h-32").unwrap();
    let offsets = HashMap::new();
    checked(
        &f.tree,
        &registry,
        &options(&text, &offsets),
        &mut baseline,
        &mut candidate,
        "clip-resize",
    );
}

#[test]
fn leaf_flow_and_nonleaf_custom_behavior_are_unchanged() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let leaf = tree
        .push_custom(
            root,
            "separator",
            serde_json::json!({"x":12.25,"y":19.5}),
            "w-40 h-2",
        )
        .unwrap();
    let action = tree.actions_mut().register_local(|_| {});
    let button = tree
        .push_button(root, "After leaf", ButtonVariant::Primary, "", Some(action))
        .unwrap();
    let nonleaf = tree
        .push_custom(root, "separator", serde_json::json!({}), "")
        .unwrap();
    let hidden = tree
        .push_button(
            nonleaf,
            "Not rendered",
            ButtonVariant::Primary,
            "",
            Some(action),
        )
        .unwrap();
    let registry = WgpuRendererRegistry::with_defaults();
    let text = BitmapTextSystem::new();
    let offsets = HashMap::new();
    let opts = options(&text, &offsets);
    let mut baseline = WalkCache::new();
    let mut candidate = trial([leaf, nonleaf]);
    let (cold, _, _, _) = checked(
        &tree,
        &registry,
        &opts,
        &mut baseline,
        &mut candidate,
        "leaf-cold",
    );
    let (warm, _, probe, eligible) = checked(
        &tree,
        &registry,
        &opts,
        &mut baseline,
        &mut candidate,
        "leaf-warm",
    );
    assert_eq!(cold, warm);
    assert_eq!((probe.walked, eligible), (1, 1));
    assert!(warm.hit_tests.iter().any(|hit| hit.node == button));
    assert!(!warm.hit_tests.iter().any(|hit| hit.node == hidden));
    assert!(!candidate.entries.contains_key(&nonleaf));
    assert!(!baseline.entries.contains_key(&leaf));
}

// Deliberately unsafe for caching: state and hit payload are not in the tree.
struct External {
    name: &'static str,
    state: Rc<Cell<bool>>,
    action: mikui_runtime::ActionId,
}

impl crate::WgpuRenderable for External {
    fn type_name(&self) -> &str {
        self.name
    }
    fn render(
        &self,
        node: &mikui_runtime::Node,
        _: &serde_json::Value,
        ctx: &mut WgpuRenderCtx<'_>,
    ) -> Result<WgpuRenderOutcome, MikuiError> {
        let on = self.state.get();
        let rect = Rect::new(
            Point::new(ctx.content_x, ctx.cursor_y),
            Size::new(if on { 30.0 } else { 20.0 }, 20.0),
        );
        ctx.scene.quad(Quad {
            rect,
            fill: if on {
                Color::rgb(1.0, 0.0, 0.0)
            } else {
                Color::rgb(0.0, 0.0, 1.0)
            },
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
        ctx.hits.push(HitTestEntry {
            node: node.id,
            rect,
            disabled: false,
            action: on.then_some(self.action),
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        });
        Ok(WgpuRenderOutcome::RecurseChildren)
    }
}

#[test]
fn stateful_registered_fallback_and_replaced_separator_stay_live() {
    for mode in ["registered", "fallback", "replacement"] {
        let mut f = fixture(1);
        let parent = f.tree.push_view(f.tree.root(), "").unwrap();
        let leaf = f
            .tree
            .push_custom(parent, "external-probe", serde_json::json!({}), "")
            .unwrap();
        let child = f
            .tree
            .push_custom(leaf, "separator", serde_json::json!({}), "")
            .unwrap();
        let state = Rc::new(Cell::new(false));
        let action = f.tree.actions_mut().register_local(|_| {});
        let mut registry = WgpuRendererRegistry::with_defaults();
        let mut baseline = WalkCache::new();
        let mut candidate = trial(f.rows.iter().copied().chain([child]));
        let text = BitmapTextSystem::new();
        let offsets = HashMap::new();
        let opts = options(&text, &offsets);
        if mode == "replacement" {
            // Warm pure ancestor entries before replacing the registered type.
            registry.set_fallback(External {
                name: "external-probe",
                state: state.clone(),
                action,
            });
            checked(
                &f.tree,
                &registry,
                &opts,
                &mut baseline,
                &mut candidate,
                "before-replacement",
            );
        }
        let renderer = External {
            name: if mode == "replacement" {
                "separator"
            } else {
                "external-probe"
            },
            state: state.clone(),
            action,
        };
        if mode == "fallback" {
            registry.set_fallback(renderer);
        } else {
            registry.register(renderer);
        }
        let (before, _, _, _) = checked(
            &f.tree,
            &registry,
            &opts,
            &mut baseline,
            &mut candidate,
            mode,
        );
        let revision = f.tree.subtree_revision(parent);
        state.set(true); // No mark_dirty: impure Custom and ancestors must walk.
        let (after, _, _, _) = checked(
            &f.tree,
            &registry,
            &opts,
            &mut baseline,
            &mut candidate,
            "external-toggle",
        );
        assert_eq!(revision, f.tree.subtree_revision(parent));
        assert_eq!(before.layouts, after.layouts);
        assert_ne!(before.scene, after.scene);
        assert_ne!(before.hit_tests, after.hit_tests);
        for cache in [&baseline, &candidate] {
            assert!(!cache.entries.contains_key(&parent));
            assert!(!cache.entries.contains_key(&leaf));
        }
    }
}

#[test]
#[ignore = "manual release CPU profile, run without concurrent validation"]
fn profile_exact_separator() {
    for count in [8, 32] {
        for scenario in [
            "leaf-warm",
            "cold",
            "warm",
            "props",
            "grow-shrink",
            "external-dirty",
        ] {
            let mut f = fixture(count);
            if scenario == "leaf-warm" {
                for row in f.rows.drain(..) {
                    f.tree.remove_node(row).unwrap();
                }
                f.separators.clear();
                f.buttons.clear();
                for _ in 0..count {
                    f.separators.push(
                        f.tree
                            .push_custom(
                                f.tree.root(),
                                "separator",
                                serde_json::json!({"width":100,"height":24}),
                                "",
                            )
                            .unwrap(),
                    );
                }
            }
            let registry = WgpuRendererRegistry::with_defaults();
            let text = BitmapTextSystem::new();
            let offsets = HashMap::new();
            let opts = options(&text, &offsets);
            let mut baseline = WalkCache::new();
            let mut candidate = trial(f.rows.iter().chain(&f.separators).copied());
            walk_app_tree_cached(&f.tree, &registry, &opts, &mut baseline).unwrap();
            walk_app_tree_cached(&f.tree, &registry, &opts, &mut candidate).unwrap();
            let mut times = [Vec::new(), Vec::new(), Vec::new()];
            let mut counts = [(0, 0); 3];
            let mut eligible = 0;
            for sample in 0..321 {
                match scenario {
                    "cold" => {
                        baseline = WalkCache::new();
                        candidate = trial(f.rows.iter().chain(&f.separators).copied());
                    }
                    "props" => {
                        f.tree.set_custom_props(f.separators[0], &serde_json::json!({"width":100,"height":1,"x":if sample % 2 == 0 { 13.25 } else { 17.25 }}));
                    }
                    "grow-shrink" => {
                        f.tree
                            .set_class(
                                f.header,
                                if sample % 2 == 0 {
                                    "h-16 bg-card"
                                } else {
                                    "h-8 bg-card"
                                },
                            )
                            .unwrap();
                    }
                    "external-dirty" => f.tree.mark_dirty(),
                    _ => {}
                }
                let mut outputs = Vec::new();
                // Rotate all three orders; each includes full layout, pruning,
                // capture/splice and allocation. Drops/equality are outside time.
                for lane in (0..3).map(|i| (i + sample) % 3) {
                    let start = Instant::now();
                    let (out, stats) = walk_app_tree_inner(
                        WalkTree::Read(&f.tree),
                        &registry,
                        &opts,
                        match lane {
                            0 => Some(&mut baseline),
                            1 => Some(&mut candidate),
                            _ => None,
                        },
                        false,
                        None,
                    )
                    .unwrap();
                    let us = start.elapsed().as_secs_f64() * 1e6;
                    counts[lane] = (stats.walked, stats.reused);
                    if sample >= 20 {
                        times[lane].push(us);
                    }
                    outputs.push(out);
                }
                assert_eq!(outputs[0], outputs[1]);
                assert_eq!(outputs[0], outputs[2]);
                eligible += candidate.custom_probe.as_ref().unwrap().eligible_hits;
            }
            let expected_hits = match scenario {
                "warm" | "leaf-warm" => count as u32,
                "props" => count as u32 - 1,
                _ => 0,
            };
            assert_eq!(eligible, 321 * expected_hits);
            let expected_trial = match scenario {
                "warm" | "leaf-warm" => (0, 1 + count as u32),
                "props" => (2, 1 + count as u32),
                _ => (1 + 3 * count as u32, 0),
            };
            assert_eq!(counts[1], expected_trial);
            println!("retained rows={count} scenario={scenario} baseline={:?} trial={:?} (entries/primitives/hits/layouts; element counts, not bytes)", retained(&baseline), retained(&candidate));
            for t in &mut times {
                t.sort_by(f64::total_cmp);
            }
            println!("rows={count} scenario={scenario} samples=301 eligible_hits={eligible} baseline={:?} trial={:?} fresh={:?} baseline_us={:.3}/{:.3} trial_us={:.3}/{:.3} fresh_us={:.3}/{:.3}",
                counts[0], counts[1], counts[2], times[0][150], times[0][285], times[1][150], times[1][285], times[2][150], times[2][285]);
        }
    }
}
