# Exact-position Custom cache diagnostic (#253)

Decision, 2026-12-12: defer a production purity opt-in; retain this reproducible
diagnostic. Small exact-hit gains come with larger invalidated-frame capture costs and
extra retained copies; useful net host benefit is not demonstrated.

This bounded probe evaluates the existing `SeparatorRenderer` without changing
production cache admission. It follows [#739](https://github.com/mikbry/ui/pull/739)
and [#745](https://github.com/mikbry/ui/pull/745). The former rejects naive
translation on exact hit geometry; that diagnostic remains unchanged. The latter
measures a 1080p host CPU budget miss, but its immediate scenes never use an
AppTree/WalkCache. It cannot attribute that miss to Custom cache restrictions.

## Candidate and boundary

Separator is the next independent pure candidate: its existing renderer reads
props (orientation, dimensions, optional explicit x/y), resolved size/position,
and `theme.tokens.border`. It emits one Quad, no hits, and returns
`ChildrenHandled`. Its cursor advance has no effect on sibling layout in the
current walker, which installs each node's precomputed geometry. It reads no
external component state, clock, hover, other tree nodes, or registry handlers.
The renderer, layout implementation, core Text, Tooltip and shared DOM code are
unchanged.

`custom_cache_probe.rs` is a private `cfg(test)` walker child module. Its
per-cache trial switch is absent from production; `WalkCache::new()` retains
the baseline policy even in tests. It admits only leaf separators backed by
the actual built-in Rust renderer type. A test-only registry marker uses
`TypeId` at registration, rather than trusting the replaceable `"separator"`
name or admitting a fallback. Changing that marker flushes trial entries,
including ancestors. There is no public purity method, Cargo feature, global
switch, translation or shared/zero-copy scene representation.

Both baseline and trial execute the current whole-tree layout and exact cache
key, pruning, capture and clone/splice paths. The trial suppresses Custom
poisoning only for this candidate; every stateful/unrecognized Custom and every
ScrollArea still poisons its ancestors. Nonleaf separators retain the old
conservative behavior. The counter records actual splices of fixture roots
containing a separator (either the separator or its row), not speculative key
matches. It counts roots, not all descendants saved; its HashSet lookup is
included in trial timings. This is diagnostic admission, not a general purity
contract or a proposed type-name allowlist.

## Workload and correctness

The viewport is 1920×1080 logical pixels. A 32px header precedes 8 or 32 rows,
each 32px high, with a background View, an actionable Button and a separator.
At rest all rows fit. Text is deterministic BitmapTextSystem in both Slug
(default) and no-default-feature lanes; Buttons exercise each lane's existing
chrome primitives. A leaf-only profile removes row wrappers and Buttons,
retaining the header and 8/32 standalone separators. It isolates the cheap
renderer from the larger opportunity of also caching its containing View.
This CPU fixture does not render a GPU frame or reproduce the #745 host.

Every checked frame compares complete baseline/trial/fresh `WalkOutput` values:
primitive payload and paint order, hit nodes/actions/rects/radii/clips,
layout records and all scroll maps. Pointer queries additionally compare the
returned node, action, rect and value-rect at hit centers/origins and outside
the scene. Assertions use exact equality, with no epsilon.

The four normal tests cover:

- Cold and warm admission, exact-position grow/shrink misses, tracked props
  that move paint while preserving layouts, size/orientation changes, class
  and inherited colors, theme/viewport/blend invalidation, transforms, and
  removal/recycled identities. Action edits must refresh cached row hits.
- Hover, armed and focus changes with the existing explicit `mark_dirty()`
  epoch contract. Every trial subtree misses on these invalidated frames.
- Nested scroll clipping, repeated cache hits behind both clips, changed
  scroll offsets and resized clip geometry, with nonempty scroll metadata.
- Stateful registered Custom handlers and unknown-type fallback handlers
  changing both paint and hit payload without tree revisions/`mark_dirty()`.
  Their ancestors remain uncached while eligible siblings can hit. A warmed
  separator registry replacement stays live; pure leaf flow and skipped
  children/nonleaf behavior stay unchanged.

| Row frame | Baseline walked/reused (8 / 32 rows) | Trial walked/reused (8 / 32 rows) | Eligible hits (8 / 32) |
| --- | --- | --- | --- |
| Cold | 25/0 / 97/0 | 25/0 / 97/0 | 0 / 0 |
| Warm | 16/9 / 64/33 | 0/9 / 0/33 | 8 / 32 |
| Same-size separator paint prop | 16/9 / 64/33 | 2/9 / 2/33 | 7 / 31 |
| Action/label edit | 17/8 / 65/32 | 2/9 / 2/33 | 8 / 32 |
| Header grow or shrink | 25/0 / 97/0 | 25/0 / 97/0 | 0 / 0 |
| Theme/viewport/external epoch | 25/0 / 97/0 | 25/0 / 97/0 | 0 / 0 |

Initial row outputs contain 33/129 primitives, 24/96 hits and 25/97 layout
records for 8/32 rows. Nested clipping has 9 eligible warm hits: eight ordinary
rows and one clipped row, while both scroll ancestors still walk. Standalone
leaf flow has one eligible hit with unchanged output and layouts; a nonleaf
separator still walks and never starts rendering its skipped Button child.

## Reproduction and CPU method

All captures and validation use two Cargo jobs, debug information off and
incremental compilation off:

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
cargo test --locked -p mikui-graphics --lib walker::custom_cache_probe -- --nocapture --test-threads=1
cargo test --locked -p mikui-graphics --no-default-features --lib walker::custom_cache_probe -- --nocapture --test-threads=1
cargo test --locked --release -p mikui-graphics --lib walker::custom_cache_probe --no-run
cargo test --locked --release -p mikui-graphics --lib walker::custom_cache_probe::profile_exact_separator -- --ignored --nocapture --test-threads=1
# Repeat the release commands with --no-default-features for the bitmap lane.
```

Run profiles without simultaneous builds/tests. Each process runs 12 scenarios
(8/32 separators × leaf-warm/cold/row-warm/props/grow-shrink/external-dirty).
Each primes both caches, discards 20 triplets and records 301 triplets,
rotating baseline/trial/fresh order. Each call includes full layout, painting,
allocation and cache maintenance; mutations, cache reset for cold samples,
output equality checks and destruction are outside the timed interval. The
first result is retained while the others run. Sorted indices 150 and 285
are p50/p95. Cold here means empty WalkCache, not a cold process or GPU.
Counters/equality are gates; timing has no CI threshold.

Machine: Mac Studio Mac16,9, Apple M4 Max, 14 CPU cores, 36 GiB memory;
macOS 15.7.3 (24G419), aarch64; Homebrew rustc/Cargo 1.100.1, optimized release.
Background load is uncontrolled. This is stronger hardware than the #230
acceptance target; there is no Windows/GPU/memory-residency acceptance claim.

## Measurements and decision

Three sequential processes per feature lane passed all 23,112 triplet output
comparisons (69,336 walk calls) across both lanes, including warm-up. There are
21,672 measured triplets after discarding warm-up. The [raw counter/timing
lines](custom_cache_probe-results.txt) preserve all six runs without build-log
paths. Values below are microseconds: each cell is the min–max of three
per-process p50 or p95 values, **not** pooled percentiles or confidence bounds.

| Lane | Rows | Scenario | Baseline p50 | Trial p50 | Fresh p50 | Baseline p95 | Trial p95 |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: |
| default | 8 | leaf-warm | 2.375–2.458 | 2.125–2.167 | 2.167–2.250 | 2.625–3.084 | 2.292–2.709 |
| default | 8 | cold | 20.375–20.916 | 21.750–22.250 | 18.042–18.417 | 22.375–22.708 | 23.416–23.958 |
| default | 8 | warm | 18.125–18.209 | 17.125–17.250 | 17.917–18.083 | 19.625–20.459 | 19.042–19.625 |
| default | 8 | props | 20.083–20.292 | 19.708–19.958 | 20.000–20.208 | 21.250–21.917 | 20.959–22.250 |
| default | 8 | grow-shrink | 22.084–22.416 | 25.250–25.500 | 20.208–20.417 | 23.333–24.125 | 26.250–27.333 |
| default | 8 | external-dirty | 22.083–22.542 | 25.709–26.167 | 19.583–19.959 | 23.125–25.500 | 26.875–29.291 |
| default | 32 | leaf-warm | 5.959–6.250 | 5.166–5.291 | 5.375–5.625 | 6.292–6.542 | 5.458–5.666 |
| default | 32 | cold | 71.375–73.167 | 76.125–77.375 | 64.333–65.625 | 77.542–85.417 | 82.250–90.417 |
| default | 32 | warm | 64.333–66.791 | 61.459–63.833 | 64.292–66.875 | 68.166–72.542 | 64.000–68.500 |
| default | 32 | props | 68.833–69.500 | 65.959–66.583 | 67.917–68.625 | 73.375–79.125 | 70.125–75.291 |
| default | 32 | grow-shrink | 76.500–78.250 | 87.834–89.000 | 69.666–70.500 | 82.292–85.916 | 92.792–96.916 |
| default | 32 | external-dirty | 73.875–76.416 | 89.000–92.042 | 65.833–68.041 | 77.708–83.042 | 92.542–99.625 |
| bitmap | 8 | leaf-warm | 2.250–2.375 | 2.042–2.125 | 2.084–2.166 | 2.458–2.583 | 2.250–2.375 |
| bitmap | 8 | cold | 20.125–20.625 | 21.667–22.167 | 18.125–18.375 | 22.250–23.333 | 23.584–25.875 |
| bitmap | 8 | warm | 17.792–18.166 | 16.666–17.041 | 17.917–18.250 | 19.625–20.667 | 18.416–19.709 |
| bitmap | 8 | props | 20.042–20.334 | 19.542–19.791 | 19.834–20.208 | 20.750–22.125 | 20.250–21.792 |
| bitmap | 8 | grow-shrink | 22.291–22.791 | 25.084–25.667 | 20.208–20.708 | 24.833–26.291 | 27.041–31.542 |
| bitmap | 8 | external-dirty | 21.917–23.625 | 25.625–27.500 | 19.583–20.959 | 22.875–27.500 | 26.875–32.750 |
| bitmap | 32 | leaf-warm | 6.167–6.334 | 5.250–5.459 | 5.583–5.709 | 6.583–7.042 | 5.542–6.125 |
| bitmap | 32 | cold | 70.375–71.959 | 75.000–76.792 | 63.625–64.833 | 74.250–76.792 | 79.000–81.500 |
| bitmap | 32 | warm | 64.875–65.542 | 61.209–62.083 | 64.667–65.209 | 68.583–71.917 | 64.917–68.500 |
| bitmap | 32 | props | 68.416–71.041 | 65.667–68.083 | 68.291–70.708 | 71.875–74.958 | 69.542–72.709 |
| bitmap | 32 | grow-shrink | 74.542–76.083 | 85.375–86.416 | 68.041–69.167 | 80.250–82.500 | 89.708–92.209 |
| bitmap | 32 | external-dirty | 75.083–75.791 | 89.791–90.500 | 66.958–67.125 | 79.250–82.292 | 93.292–96.666 |

The warm gain is real in these samples. For 32 rows, the per-run median saving
is 2.833–3.666 µs with defaults and 3.459–3.875 µs without defaults. Leaf-only
32-separator savings are 0.793–0.959 µs with defaults: most of the row gain
comes from the larger ancestor reuse opportunity. Even 64 fewer walk decisions
do not remove whole-tree layout or output copying.

The cost is also repeatable. At 32 rows, external epoch invalidation makes the
trial median 15.125–15.626 µs slower with defaults; grow/shrink costs
10.750–11.334 µs extra. Cold capture adds 4.000–4.750 µs. A simple illustrative
mix using paired per-run medians needs about 81–84% warm-shaped rebuilds just
to balance external-dirty capture cost (no interactions between samples assumed).
This is not a prediction for a real host; its actual mutation mix is unknown.
In particular, [WgpuApp::update_frame](../app.rs) already skips walking a clean
tree. The direct walker's warm benchmark does not represent a per-frame saving
on those clean host frames; the relevant mix is the host's actual rebuilds.
At 8 rows even same-size prop edits save less than 0.5 µs with defaults and
trial p95 sometimes loses. No representative host trace identifies separator
paint as a material part of the missed #745 CPU budget.

Retained cache cost grows even though output size is identical. The initial
32-row baseline stores 33 entries, 65 primitive elements, 96 hit elements and
33 layout elements. The trial stores 97 entries, 225 primitive elements,
192 hit elements and 161 layout elements, because both ancestors and
individual children are captured. These are counts of retained vector elements,
not byte/allocation or GPU-residency measurements. The leaf-only baseline
stores just its header (1 entry), versus 33 trial entries for 32 separators.
No alternate representation was introduced to mask this cost.

Accordingly, keep the production Custom fallback. Exact primitives/input,
paint order, clipping, data/epoch invalidation and layout equivalence hold for
this bounded candidate, but a useful **net** production benefit is not
established. Do not introduce a purity API for a sub-microsecond standalone
renderer saving with larger dirty-frame costs and extra retained copies.
A future slice needs a real retained AppTree workload with measured hit/miss
frequency and a more costly independent pure renderer; it must retain the
same equivalence and default-fallback checks. No change to #739's rejection,
#281 Tooltip work, core Text, shared DOM or the immediate host is needed here.

## Validation

[Exact commands and outcomes](custom_cache_probe-validation.md): full locked
workspace tests/build/strict Clippy, separated showcases/Python and all listed
feature checks passed. The one supplemental all-features GPU Clippy failure is
in unchanged renderer code and is recorded explicitly. All six release profiles
and both focused release correctness runs passed. Every Cargo invocation used
two jobs, no debug information and no incremental compilation. Production cache
policy, renderer code, dependencies and the lockfile are unchanged.
