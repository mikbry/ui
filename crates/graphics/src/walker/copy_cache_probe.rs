//! #253 copy-component replay. No admission, layout, text or renderer changes.
//! See copy_cache_probe.md for the deliberately bounded interpretation.

use super::*;
use mikui_text::BitmapTextSystem;
use std::{collections::HashSet, mem::size_of, rc::Rc, time::Instant};

#[derive(Clone, Debug, PartialEq)]
struct Shared {
    primitives: Rc<[Primitive]>,
    hits: Rc<[HitTestEntry]>,
    layouts: Rc<[NodeLayout]>,
}

impl Shared {
    fn capture(p: &[Primitive], h: &[HitTestEntry], l: &[NodeLayout]) -> Self {
        Self {
            primitives: Rc::from(p),
            hits: Rc::from(h),
            layouts: Rc::from(l),
        }
    }

    fn lengths(&self) -> [usize; 3] {
        [self.primitives.len(), self.hits.len(), self.layouts.len()]
    }
}

enum Op {
    Retain(HashSet<NodeId>),
    Remove(NodeId),
    Capture(NodeId, CacheKey, Shared),
    Hit(NodeId, CacheKey),
}

#[derive(Default)]
pub(super) struct Tape(Vec<Op>);

impl Tape {
    pub fn retain(&mut self, ids: Vec<NodeId>) {
        self.0.push(Op::Retain(ids.into_iter().collect()));
    }
    pub fn remove(&mut self, id: NodeId) {
        self.0.push(Op::Remove(id));
    }
    pub fn hit(&mut self, id: NodeId, key: CacheKey) {
        self.0.push(Op::Hit(id, key));
    }
    pub fn capture(&mut self, id: NodeId, entry: &CacheEntry) {
        self.0.push(Op::Capture(
            id,
            entry.key,
            Shared::capture(&entry.primitives, &entry.hits, &entry.layouts),
        ));
    }
}

#[derive(Default, Debug, PartialEq)]
struct Flat {
    primitives: Vec<Primitive>,
    hits: Vec<HitTestEntry>,
    layouts: Vec<NodeLayout>,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
struct Counts {
    capture: [usize; 3],
    splice: [usize; 3],
    // Explicit payload/output backing allocations, NOT process allocator calls.
    // HashMap buckets, nested payloads, and realloc relocation bytes are excluded.
    backing_alloc: usize,
    output_grow: usize,
    handles: usize,
}

fn add(a: &mut [usize; 3], b: [usize; 3]) {
    for (a, b) in a.iter_mut().zip(b) {
        *a += b;
    }
}

fn append<T: Clone>(out: &mut Vec<T>, src: &[T], counts: &mut Counts) {
    let capacity = out.capacity();
    out.extend_from_slice(src);
    counts.output_grow += usize::from(capacity != out.capacity());
}

impl Flat {
    fn capture(src: &Shared, counts: &mut Counts) -> Self {
        add(&mut counts.capture, src.lengths());
        counts.backing_alloc += src.lengths().into_iter().filter(|n| *n != 0).count();
        Self {
            primitives: src.primitives.to_vec(),
            hits: src.hits.to_vec(),
            layouts: src.layouts.to_vec(),
        }
    }
    fn append(&mut self, src: &Self, counts: &mut Counts) {
        add(
            &mut counts.splice,
            [src.primitives.len(), src.hits.len(), src.layouts.len()],
        );
        append(&mut self.primitives, &src.primitives, counts);
        append(&mut self.hits, &src.hits, counts);
        append(&mut self.layouts, &src.layouts, counts);
    }
    fn append_shared(&mut self, src: &Shared, counts: &mut Counts) {
        add(&mut counts.splice, src.lengths());
        append(&mut self.primitives, &src.primitives, counts);
        append(&mut self.hits, &src.hits, counts);
        append(&mut self.layouts, &src.layouts, counts);
    }
}

type Source = HashMap<NodeId, (CacheKey, Shared)>;
type FlatCache = HashMap<NodeId, (CacheKey, Flat)>;

fn source(cache: &WalkCache) -> Source {
    cache
        .entries
        .iter()
        .map(|(id, e)| {
            (
                *id,
                (e.key, Shared::capture(&e.primitives, &e.hits, &e.layouts)),
            )
        })
        .collect()
}

// Give each lane independent top-level buffers. Keeping src's Rc buffers in
// the shared lane would defer replacement frees and bias mutation timings.
fn shared_cache(src: &Source) -> Source {
    src.iter()
        .map(|(id, (key, data))| {
            (
                *id,
                (
                    *key,
                    Shared::capture(&data.primitives, &data.hits, &data.layouts),
                ),
            )
        })
        .collect()
}

fn flat_cache(src: &Source) -> FlatCache {
    src.iter()
        .map(|(id, (key, data))| (*id, (*key, Flat::capture(data, &mut Counts::default()))))
        .collect()
}

fn replay_flat(tape: &Tape, cache: &mut FlatCache) -> (Flat, Counts) {
    let mut out = Flat::default();
    let mut counts = Counts::default();
    for op in &tape.0 {
        match op {
            Op::Retain(ids) => cache.retain(|id, _| ids.contains(id)),
            Op::Remove(id) => {
                cache.remove(id);
            }
            Op::Capture(id, key, src) => {
                cache.insert(*id, (*key, Flat::capture(src, &mut counts)));
            }
            Op::Hit(id, key) => {
                let (cached_key, data) = &cache[id];
                assert_eq!(key, cached_key);
                out.append(data, &mut counts);
            }
        }
    }
    (out, counts)
}

struct Deferred {
    chunks: Vec<Shared>,
    counts: Counts,
}

impl Deferred {
    fn flatten(&self) -> (Flat, Counts) {
        let mut out = Flat::default();
        let mut counts = self.counts;
        for chunk in &self.chunks {
            out.append_shared(chunk, &mut counts);
        }
        (out, counts)
    }
}

fn replay_shared(tape: &Tape, cache: &mut Source) -> Deferred {
    let mut chunks = Vec::new();
    let mut counts = Counts::default();
    for op in &tape.0 {
        match op {
            Op::Retain(ids) => cache.retain(|id, _| ids.contains(id)),
            Op::Remove(id) => {
                cache.remove(id);
            }
            Op::Capture(id, key, src) => {
                add(&mut counts.capture, src.lengths());
                // Rc::from(slice) allocates its header even for an empty slice.
                counts.backing_alloc += 3;
                cache.insert(
                    *id,
                    (
                        *key,
                        Shared::capture(&src.primitives, &src.hits, &src.layouts),
                    ),
                );
            }
            Op::Hit(id, key) => {
                let (cached_key, data) = &cache[id];
                assert_eq!(key, cached_key);
                let capacity = chunks.capacity();
                chunks.push(data.clone());
                counts.output_grow += usize::from(capacity != chunks.capacity());
                counts.handles += 3;
            }
        }
    }
    Deferred { chunks, counts }
}

fn assert_caches(flat: &FlatCache, shared: &Source, actual: &WalkCache) {
    assert_eq!(flat.len(), actual.entries.len());
    assert_eq!(shared.len(), actual.entries.len());
    for (id, e) in &actual.entries {
        assert_eq!(flat[id].0, e.key);
        assert_eq!(shared[id].0, e.key);
        assert_eq!(flat[id].1.primitives, e.primitives);
        assert_eq!(flat[id].1.hits, e.hits);
        assert_eq!(flat[id].1.layouts, e.layouts);
        assert_eq!(&*shared[id].1.primitives, e.primitives);
        assert_eq!(&*shared[id].1.hits, e.hits);
        assert_eq!(&*shared[id].1.layouts, e.layouts);
    }
}

fn assert_input(a: &WalkOutput, b: &WalkOutput) {
    assert_eq!(a, b);
    for hit in &b.hit_tests {
        for point in [hit.rect.origin, hit.rect.center(), Point::new(-1.0, -1.0)] {
            assert_eq!(
                crate::pointer::hit_test(&a.hit_tests, point).map(|h| (
                    h.node,
                    h.action,
                    h.rect,
                    h.value_rect
                )),
                crate::pointer::hit_test(&b.hit_tests, point).map(|h| (
                    h.node,
                    h.action,
                    h.rect,
                    h.value_rect
                ))
            );
        }
    }
}

struct Fixture {
    tree: AppTree,
    rows: Vec<NodeId>,
    buttons: Vec<NodeId>,
    area: Option<NodeId>,
}

fn fixture(count: usize, clipped: bool) -> Fixture {
    let mut tree = AppTree::new();
    let root = tree.root();
    let area = clipped.then(|| tree.push_scroll_area(root, "w-80 h-24").unwrap());
    let parent = area
        .map(|outer| tree.push_scroll_area(outer, "w-72 h-32").unwrap())
        .unwrap_or(root);
    let mut rows = Vec::new();
    let mut buttons = Vec::new();
    for i in 0..count {
        let row = tree.push_view(parent, "flex h-8 gap-2 bg-card").unwrap();
        let action = tree.actions_mut().register_local(|_| {});
        buttons.push(
            tree.push_button(
                row,
                format!("Track {i:02}"),
                ButtonVariant::Primary,
                "hover:bg-accent focus:bg-accent",
                Some(action),
            )
            .unwrap(),
        );
        tree.push_text(row, "Ready", TextVariant::Body, "").unwrap();
        rows.push(row);
    }
    Fixture {
        tree,
        rows,
        buttons,
        area,
    }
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

fn record(
    tree: &AppTree,
    registry: &WgpuRendererRegistry,
    opts: &WalkOptions<'_>,
    cache: &mut WalkCache,
) -> (Source, Tape, WalkOutput, WalkStats) {
    let before = source(cache);
    cache.copy_probe = Some(Tape::default());
    let (out, stats) = walk_app_tree_cached(tree, registry, opts, cache).unwrap();
    let tape = cache.copy_probe.take().unwrap();
    assert_eq!(
        tape.0.iter().filter(|op| matches!(op, Op::Hit(..))).count(),
        stats.reused as usize
    );
    let fresh = walk_app_tree(tree, registry, opts).unwrap();
    assert_input(&out, &fresh);
    (before, tape, out, stats)
}

fn check(src: &Source, tape: &Tape, cache: &WalkCache) -> Deferred {
    let mut flat = flat_cache(src);
    let mut shared = shared_cache(src);
    let (out, counts) = replay_flat(tape, &mut flat);
    let deferred = replay_shared(tape, &mut shared);
    let (materialized, shared_counts) = deferred.flatten();
    assert_eq!(out, materialized);
    assert_eq!(counts.capture, shared_counts.capture);
    assert_eq!(counts.splice, shared_counts.splice);
    assert_eq!(deferred.counts.splice, [0; 3]);
    assert_caches(&flat, &shared, cache);
    deferred
}

#[test]
fn replay_preserves_exact_cache_payloads_mutations_and_owned_frames() {
    for count in [8, 32] {
        let mut f = fixture(count, false);
        let text = BitmapTextSystem::new();
        let offsets = HashMap::new();
        let mut opts = options(&text, &offsets);
        let registry = WgpuRendererRegistry::with_defaults();
        let mut cache = WalkCache::new();
        let mut retained = Vec::new();
        for frame in 0..10 {
            match frame {
                2 => {
                    f.tree.set_button_label(f.buttons[0], "Muted 00");
                }
                3 => {
                    let action = f.tree.actions_mut().register_local(|_| {});
                    f.tree.set_button_props(
                        f.buttons[1],
                        "Track 01",
                        ButtonVariant::Primary,
                        Some(action),
                    );
                }
                4 => {
                    f.tree
                        .set_class(f.rows[0], "flex h-8 bg-accent text-accent-foreground")
                        .unwrap();
                }
                5 => opts.theme = WgpuTheme::dark(),
                6 => {
                    // A hover change with an epoch flush, as a full-miss frame.
                    opts.hovered_node = Some(f.buttons[0]);
                    f.tree.mark_dirty();
                }
                7 => opts.blend_space = BlendSpace::SrgbDirect,
                8 => {
                    f.tree.remove_node(f.rows[0]).unwrap();
                }
                9 => {
                    f.tree.push_view(f.tree.root(), "h-8 bg-card").unwrap();
                }
                _ => {}
            }
            let (src, tape, _, stats) = record(&f.tree, &registry, &opts, &mut cache);
            if frame == 0 || (5..=7).contains(&frame) {
                assert_eq!(stats.reused, 0);
            }
            if frame == 1 {
                assert_eq!((stats.walked, stats.reused), (0, count as u32));
            }
            let deferred = check(&src, &tape, &cache);
            let snapshot = deferred.flatten().0;
            retained.push((deferred, snapshot));
        }
        drop(cache);
        drop(f);
        for (frame, snapshot) in retained {
            assert_eq!(frame.flatten().0, snapshot); // Survives eviction/tree destruction.
            let mut edited = frame.flatten().0;
            edited.primitives.clear();
            edited.hits.clear();
            edited.layouts.clear();
            assert_eq!(frame.flatten().0, snapshot); // Consumer cannot mutate shared backing.
        }
    }
}

#[test]
fn clipped_hits_require_materialization_and_external_fallback_remains_live() {
    for fallback in [false, true] {
        let mut f = fixture(8, true);
        let state = Rc::new(std::cell::Cell::new(false));
        let parent = f.tree.push_view(f.tree.root(), "h-8").unwrap();
        let leaf = f
            .tree
            .push_custom(parent, "copy-probe-external", serde_json::json!({}), "")
            .unwrap();
        let mut registry = WgpuRendererRegistry::with_defaults();
        struct External(Rc<std::cell::Cell<bool>>);
        impl crate::WgpuRenderable for External {
            fn type_name(&self) -> &str {
                "copy-probe-external"
            }
            fn render(
                &self,
                _: &mikui_runtime::Node,
                _: &serde_json::Value,
                ctx: &mut WgpuRenderCtx<'_>,
            ) -> Result<WgpuRenderOutcome, MikuiError> {
                ctx.scene.quad(Quad {
                    rect: Rect::new(
                        Point::new(ctx.content_x, ctx.cursor_y),
                        Size::new(20.0, 20.0),
                    ),
                    fill: if self.0.get() {
                        Color::rgb(1.0, 0.0, 0.0)
                    } else {
                        Color::rgb(0.0, 0.0, 1.0)
                    },
                    corner_radii: CornerRadii::all(0.0),
                    stroke: None,
                });
                Ok(WgpuRenderOutcome::RecurseChildren)
            }
        }
        if fallback {
            registry.set_fallback(External(state.clone()));
        } else {
            registry.register(External(state.clone()));
        }
        let text = BitmapTextSystem::new();
        let mut cache = WalkCache::new();
        let mut previous = None;
        for (i, offset) in [0.0, 0.0, 16.0, 16.0].into_iter().enumerate() {
            state.set(i % 2 == 1); // No dirty epoch: Custom + ancestors must keep walking.
            let offsets = HashMap::from([(f.area.unwrap(), offset)]);
            let opts = options(&text, &offsets);
            let (src, tape, out, stats) = record(&f.tree, &registry, &opts, &mut cache);
            check(&src, &tape, &cache);
            assert!(!cache.entries.contains_key(&parent));
            assert!(!cache.entries.contains_key(&leaf));
            assert_eq!(out.scroll_offsets.len(), 2);
            assert!(out.hit_tests.iter().any(|h| h
                .rounded_clip
                .as_ref()
                .is_some_and(|chain| chain.len() == 2)));
            assert!(out
                .hit_tests
                .iter()
                .any(|h| h.clip_rect.is_some() && h.rounded_clip.is_some()));
            if i % 2 == 1 {
                assert!(stats.reused > 0);
                assert_ne!(previous.as_ref().unwrap(), &out.scene);
                // Cached hits precede the enclosing scroll area's postfilter.
                assert!(cache
                    .entries
                    .values()
                    .flat_map(|e| &e.hits)
                    .any(|h| h.clip_rect.is_none()));
            }
            previous = Some(out.scene);
        }
    }
}

#[test]
fn real_font_payloads_and_nested_transform_markers_are_immutable() {
    let mut f = fixture(8, false);
    f.tree.set_rotation(f.rows[0], 0.125);
    f.tree.set_opacity(f.rows[0], 0.7);
    let mut text = mikui_text::CompositeTextSystem::new();
    let font = text
        .register_sfnt_face(
            Arc::from(&include_bytes!("../../../text/tests/fixtures/lato/Lato-Regular.ttf")[..]),
            0,
        )
        .unwrap();
    let offsets = HashMap::new();
    let mut opts = options(&text, &offsets);
    opts.slug_font_id = Some(font);
    let registry = WgpuRendererRegistry::with_defaults();
    let mut cache = WalkCache::new();
    for frame in 0..3 {
        if frame == 2 {
            f.tree.set_button_label(f.buttons[0], "Muted 00");
        }
        let (src, tape, out, _) = record(&f.tree, &registry, &opts, &mut cache);
        check(&src, &tape, &cache);
        assert!(out
            .scene
            .primitives
            .iter()
            .any(|p| matches!(p, Primitive::PushTransform(_))));
    }
}

#[test]
#[ignore = "manual release copy-component profile; no simultaneous builds/tests"]
fn profile_copy_component() {
    println!(
        "element_bytes primitive={} hit={} layout={} shared_chunk={}",
        size_of::<Primitive>(),
        size_of::<HitTestEntry>(),
        size_of::<NodeLayout>(),
        size_of::<Shared>()
    );
    for count in [8, 32] {
        for scenario in [
            "warm",
            "label-action",
            "paint",
            "clipped-edit",
            "font-action",
        ] {
            let mut f = fixture(count, scenario == "clipped-edit");
            let text = BitmapTextSystem::new();
            let offsets = HashMap::new();
            let mut real = mikui_text::CompositeTextSystem::new();
            let font = real
                .register_sfnt_face(
                    Arc::from(
                        &include_bytes!("../../../text/tests/fixtures/lato/Lato-Regular.ttf")[..],
                    ),
                    0,
                )
                .unwrap();
            let mut opts = options(
                if scenario == "font-action" {
                    &real
                } else {
                    &text
                },
                &offsets,
            );
            if scenario == "font-action" {
                opts.slug_font_id = Some(font);
            }
            let registry = WgpuRendererRegistry::with_defaults();
            let mut cache = WalkCache::new();
            walk_app_tree_cached(&f.tree, &registry, &opts, &mut cache).unwrap();
            let stable_layouts = walk_app_tree(&f.tree, &registry, &opts).unwrap().layouts;
            let actions = [
                f.tree.actions_mut().register_local(|_| {}),
                f.tree.actions_mut().register_local(|_| {}),
            ];
            let mut times = [Vec::new(), Vec::new(), Vec::new()];
            for sample in 0..321 {
                let index = sample % count;
                let toggle = (sample / count) % 2;
                match scenario {
                    "font-action" => {
                        f.tree.set_button_props(
                            f.buttons[index],
                            &format!("Track {index:02}"),
                            ButtonVariant::Primary,
                            Some(actions[toggle]),
                        );
                    }
                    "label-action" | "clipped-edit" => {
                        f.tree.set_button_props(
                            f.buttons[index],
                            if toggle == 0 { "Muted 00" } else { "Track 00" },
                            ButtonVariant::Primary,
                            Some(actions[toggle]),
                        );
                    }
                    "paint" => {
                        f.tree
                            .set_class(
                                f.rows[index],
                                if toggle == 0 {
                                    "flex h-8 gap-2 bg-accent"
                                } else {
                                    "flex h-8 gap-2 bg-card"
                                },
                            )
                            .unwrap();
                    }
                    _ => {}
                }
                let (src, tape, out, stats) = record(&f.tree, &registry, &opts, &mut cache);
                check(&src, &tape, &cache);
                assert_eq!(out.layouts, stable_layouts, "{scenario}: stable geometry");
                let expected_walked = match scenario {
                    "warm" => 0,
                    "paint" => 3,
                    _ => 2,
                } + 2 * u32::from(f.area.is_some());
                assert_eq!(stats.walked, expected_walked);
                assert_eq!(
                    stats.reused,
                    if scenario == "paint" {
                        count as u32 - 1
                    } else {
                        count as u32
                    }
                );
                let mut last_counts = [Counts::default(); 3];
                // Replay only copies/captures, not layout, dispatch, or the Custom trial.
                // Setup, recording, full walk equality, and drops are outside time.
                for lane in (0..3).map(|i| (i + sample) % 3) {
                    let mut flat = flat_cache(&src);
                    let mut shared = shared_cache(&src);
                    let start = Instant::now();
                    match lane {
                        0 => {
                            let result = replay_flat(std::hint::black_box(&tape), &mut flat);
                            let elapsed = start.elapsed().as_secs_f64() * 1e6;
                            last_counts[lane] = result.1;
                            if sample >= 20 {
                                times[lane].push(elapsed);
                            }
                            std::hint::black_box(result);
                        }
                        1 => {
                            let result = replay_shared(std::hint::black_box(&tape), &mut shared);
                            let elapsed = start.elapsed().as_secs_f64() * 1e6;
                            last_counts[lane] = result.counts;
                            if sample >= 20 {
                                times[lane].push(elapsed);
                            }
                            std::hint::black_box(result);
                        }
                        _ => {
                            let deferred = replay_shared(std::hint::black_box(&tape), &mut shared);
                            let result = deferred.flatten();
                            let elapsed = start.elapsed().as_secs_f64() * 1e6;
                            last_counts[lane] = result.1;
                            if sample >= 20 {
                                times[lane].push(elapsed);
                            }
                            std::hint::black_box((result, deferred));
                        }
                    }
                    std::hint::black_box((&flat, &shared));
                }
                if sample == 320 {
                    for t in &mut times {
                        t.sort_by(f64::total_cmp);
                    }
                    let retained = source(&cache);
                    let mut elements = [0; 3];
                    for (_, payload) in retained.values() {
                        add(&mut elements, payload.lengths());
                    }
                    println!("rows={count} scenario={scenario} samples=301 walked={} reused={} output={:?} retained_entries={} retained_elements={elements:?} vec={:?} shared={:?} flatten={:?} vec_us={:.3}/{:.3} shared_us={:.3}/{:.3} flatten_us={:.3}/{:.3}", stats.walked, stats.reused,
                        [out.scene.primitives.len(), out.hit_tests.len(), out.layouts.len()], retained.len(),
                        last_counts[0], last_counts[1], last_counts[2], times[0][150], times[0][285], times[1][150], times[1][285], times[2][150], times[2][285]);
                }
            }
        }
    }
}
