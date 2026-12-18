# Cached-slice copying diagnostic (#253)

Decision, 2026-12-12: **retain the production representation**. Deferred sharing
saves 0.958–1.291 µs at 8 rows and 3.292–3.750 µs at 32 rows in this component
replay. Flattening removes that advantage: 8-row medians are equal or up to
0.125 µs slower; 32-row medians save only 0.125–0.333 µs. No useful host-budget
improvement is demonstrated.

This completes the remaining **measurement** scope of
[#253](https://github.com/mikbry/ui/issues/253), following the translation rejection
in [#739](https://github.com/mikbry/ui/pull/739) and the bounded Custom admission
result in [#761](https://github.com/mikbry/ui/pull/761). It does not remeasure their
walk/layout/admission timings. All new hooks and representations are private
`cfg(test)` code. Production `CacheEntry`, `WalkOutput`, `Scene`, cache keys and
admission remain unchanged. TextSystem and renderer sources are unchanged.

## What the experiment measures

The production hit path uses `extend(iter().cloned())` for primitives and hits,
and `extend(iter().copied())` for layouts. It does **not** make three temporary
`Vec::clone()` allocations per hit. Destination vectors grow when needed.
Capture, however, makes three `to_vec()` copies per admitted subtree, including
nested ancestors. Existing text runs, images and other Arc-backed primitive
payloads already share their backing data when the primitive is cloned.

The recorder observes actual `WalkCache` decisions, exact keys, ordered hits,
captures, global flush/pruning and Custom rejection. Every recorded frame is
compared against a fresh uncached walk, including the complete scene, paint
order, hit payload/order/clips, layouts and all scroll maps. Pointer queries at
hit origins/centers and outside the scene additionally compare node, action,
rect and value rect. Every measured mutation asserts identical full layouts to
the primed frame. No geometry translation, tolerance or widened admission is
used.

Three component replays consume the **same recorded operations**:

1. `vec`: existing `to_vec` captures and flat `extend_from_slice` hit copies.
2. `shared`: capture into three immutable `Rc<[T]>` slices; append one owning
   triple of slice handles per hit, with no hit-element copies.
3. `flatten`: perform the shared replay, then copy chunks back into the three
   flat vectors that current consumers require.

Each lane starts from independently allocated top-level cache buffers prepared
outside timing. Recording snapshots do not retain the shared lane's slice
allocations or defer its replacement frees. Nested Arc payloads preserve their
normal clone semantics. Capture copies are charged in all lanes; independently
captured child/parent entries are not magically deduplicated. `shared` is an
optimistic deferred-consumer experiment, not a compatible replacement for the
current scene/input/layout APIs. `flatten` exposes that boundary's cost.

This is a **copy-component replay**, not an alternative full walker. Fresh
painting, complete layout/measurement, registry dispatch, full scene assembly,
scroll postprocessing, GPU preparation and rendering are outside its timers.
Replay includes key checks, map maintenance, replacement drops, slice capture,
output growth and element/handle copies. It starts with empty hit-output vectors
and excludes freshly painted spans; growth counts therefore describe the replay,
not the complete production frame. Deferred chunks preserve order separately
for primitives, hits and layouts; they are not a renderer-ready command stream.
No end-to-end frame saving is inferred by subtracting component times.

## Fixtures and correctness boundary

The 1920×1080 logical viewport contains either 8 HUD rows or 32 inspector rows.
Each 32px background View has an actionable Button and a status Text; there are
24/96 ordinary nodes, excluding Root. Timed scenarios are warm, one rotating
same-width bitmap label/action edit, one rotating background-paint edit, a
label/action edit under two nested rounded ScrollAreas, and a real Lato font
with a rotating action-only edit. The latter preserves actual font geometry.
All rows fit in the unscrolled viewport; clipped fixtures retain the whole tree
and do not pretend to be a virtualized list. Default and no-default-feature
builds exercise both existing chrome/primitive lanes. Font layout itself is not
timed.

The three normal tests cover cold capture and warm reuse, label/action/ambient
changes, theme and blend invalidation, explicit external-hover epoch invalidation,
remove/add/pruning, real-font output and transform/opacity marker ordering.
Stateful registered and fallback Custom renderers change without a tree revision
or `mark_dirty()`; both they and their ancestors remain uncached, while static
siblings reuse. Nested scrolling changes and settles, preserving exact final
rounded clips and scroll metadata. Both replay caches must equal **every**
actual production cache entry, not just selected roots. Every replay's flat hit
payload sequence exactly equals the flattened shared sequence.

A scroll ancestor filters and annotates hits **after** child-cache splicing.
Raw cached hits and final clipped hits are intentionally different. Shared
immutable hits cannot be modified in place; a future integrated representation
would need materialization or another proven clip-composition design. The probe
keeps the existing postfilter and validates complete production output against
the reference; it does not claim that deferred chunks alone implement clipping.

Retained experimental frames survive cache replacement, theme/epoch eviction,
node removal and tree/cache destruction. Mutating a consumer's materialized
vectors leaves every retained immutable snapshot unchanged. This establishes
local slice ownership; it does not establish a new cross-thread API (`Rc` is
intentionally the single-thread candidate), GPU lifetime or renderer integration.

## Reproduction and counter definitions

Run from the repository root, sequentially:

```sh
python3 crates/graphics/src/walker/copy_cache_probe.py focused
python3 crates/graphics/src/walker/copy_cache_probe.py profile
python3 crates/graphics/src/walker/copy_cache_probe.py validate
```

The standard-library runner fixes **one** `target/` directory, `CARGO_BUILD_JOBS=2`,
`CARGO_INCREMENTAL=0`, and debug information to `0` for dev, test and release.
All dependency-resolving commands use `--locked`. The profile mode builds both
release feature lanes first, then runs three fresh sequential test processes per
lane with no concurrent validation. It records ten scenarios per process, each
with 20 discarded warm-ups and 301 measured triplets. Lane order rotates each
sample. Sorted indices 150 and 285 are p50/p95. Output/cache setup, tree mutation,
reference walks, assertions and final result destruction are outside time;
replaced cache values are destroyed inside the replay operation, as usual.
No timing assertion or CI performance threshold is added.

Raw Cargo logs and exact argument arrays/exit codes/durations are retained in
ignored `target/issue253-copy/`. The tracked
[results](copy_cache_probe-results.txt) retain every per-process timing/counter
line with no machine-specific filesystem paths.

`capture` and `splice` are exact element clone/copy counts in
`[primitives, hits, layouts]` order. `handles` counts top-level Rc slice-handle
clones; internal Arc handles are part of primitive/hit cloning. `backing_alloc`
counts explicit new payload backing allocations: nonempty `Vec::to_vec` buffers
or each `Rc::from(slice)` allocation, including empty-slice headers. `output_grow`
counts observed output-vector capacity changes, including initial allocation;
these are allocation/reallocation **requests**, not OS allocator traces. Chunk
vector growth is included in shared lanes. HashMap buckets, nested owned
primitive allocations and realloc relocation bytes are not counted. Nested
payload clone time is included. These scoped counters must not be presented as
whole-walk allocator counts or memcpy byte counts. Printed allocation counters
are for the final recorded sample (mutation at row zero), not pooled samples.

Retained element counts include duplicated child/ancestor entries; they exclude
capacity slack, map storage, object headers and nested payload bytes. Element
sizes allow a slot-byte calculation, not resident memory or GPU accounting.
Sharing hits removes output element clones only until flattening; it does not
remove capture copies or the existing whole-tree layout pass.

## Measured result and budget decision

Machine: Mac Studio Mac16,9, Apple M4 Max, 14 CPU cores, 36 GiB memory;
macOS 15.7.3 (24G419), aarch64; Homebrew rustc/Cargo 1.100.1, optimized release,
debug information and incremental compilation disabled. Base source:
`8034e855b12de34fce635e12c265ebb471ac0154`. No other validation ran during the
six captures; background machine load was uncontrolled.

All six processes passed: 19,260 recorded frames (including warm-up), each
with complete cached/fresh output equality, stable layouts, equal replay hit
sequences and full replay/production cache equality. There are 18,060 measured
triplets after warm-up, or 54,180 measured component intervals. These are short
hot-cache observations, not confidence bounds or sustained-load acceptance.

Times below are µs. Each cell is the min–max of **three per-process** p50/p95
values, not pooled percentiles. `shared` excludes flat-consumer materialization;
`flatten` includes it. The raw per-process values remain in the adjacent results.

| Lane | Rows | Scenario | Vec p50 | Shared p50 | Flatten p50 | Vec p95 | Shared p95 | Flatten p95 |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| default | 8 | warm | 1.459–1.500 | 0.416–0.417 | 1.500–1.542 | 1.917–3.916 | 0.542–0.708 | 2.000–4.000 |
| default | 8 | label-action | 2.000–2.208 | 0.916–0.917 | 2.042–2.208 | 2.667–5.417 | 1.416–2.459 | 3.000–5.417 |
| default | 8 | paint | 2.000–2.208 | 1.042–1.084 | 2.042–2.250 | 2.458–5.500 | 1.375–3.042 | 2.500–5.708 |
| default | 8 | clipped-edit | 2.000–2.125 | 0.917–1.000 | 2.042–2.250 | 2.375–5.500 | 1.167–2.708 | 2.625–5.875 |
| default | 8 | font-action | 1.958–2.167 | 0.875–0.959 | 1.958–2.250 | 2.208–6.167 | 1.000–2.625 | 2.291–6.833 |
| default | 32 | warm | 5.125–5.333 | 1.667–1.708 | 4.834–5.166 | 5.375–13.417 | 1.792–5.916 | 5.333–15.792 |
| default | 32 | label-action | 5.750–5.792 | 2.166–2.209 | 5.500–5.542 | 6.250–7.292 | 2.417–2.625 | 6.084–6.833 |
| default | 32 | paint | 5.792–6.000 | 2.333–2.416 | 5.583–5.750 | 6.208–8.667 | 2.542–3.792 | 5.917–9.208 |
| default | 32 | clipped-edit | 5.708–5.875 | 2.208–2.250 | 5.541–5.625 | 6.167–6.917 | 2.458–2.833 | 5.875–6.625 |
| default | 32 | font-action | 5.875–6.000 | 2.208–2.250 | 5.666–5.708 | 6.209–9.041 | 2.458–3.750 | 6.000–8.500 |
| bitmap | 8 | warm | 1.417–1.459 | 0.417–0.417 | 1.458–1.500 | 1.583–3.875 | 0.500–1.250 | 1.667–4.167 |
| bitmap | 8 | label-action | 1.959–2.042 | 0.916–0.958 | 2.042–2.125 | 2.334–3.625 | 1.250–1.625 | 2.375–2.959 |
| bitmap | 8 | paint | 2.042–2.042 | 1.042–1.083 | 2.125–2.125 | 2.375–5.375 | 1.250–2.958 | 2.500–5.667 |
| bitmap | 8 | clipped-edit | 1.959–2.042 | 0.917–0.959 | 2.042–2.167 | 2.250–5.292 | 1.084–2.667 | 2.375–5.500 |
| bitmap | 8 | font-action | 2.000–2.000 | 0.917–0.917 | 2.083–2.083 | 2.458–4.917 | 1.166–2.458 | 2.709–5.167 |
| bitmap | 32 | warm | 5.084–5.125 | 1.708–1.750 | 4.792–4.917 | 5.584–12.459 | 1.959–4.875 | 5.583–13.541 |
| bitmap | 32 | label-action | 5.709–5.833 | 2.250–2.333 | 5.500–5.583 | 6.709–15.250 | 3.041–6.708 | 6.667–15.333 |
| bitmap | 32 | paint | 5.750–5.833 | 2.417–2.458 | 5.542–5.666 | 6.333–15.041 | 2.750–7.083 | 6.333–15.667 |
| bitmap | 32 | clipped-edit | 5.625–5.750 | 2.250–2.333 | 5.416–5.625 | 6.292–15.000 | 2.541–6.625 | 6.375–15.000 |
| bitmap | 32 | font-action | 5.625–5.833 | 2.250–2.333 | 5.333–5.667 | 6.167–15.625 | 2.500–6.791 | 6.042–15.250 |

The copy/handle counts below are identical across feature lanes; scoped backing
allocation requests are in the final row-zero mutation sample. Label/action,
clipped-edit and real-font action cases have the same raw cache-copy counts,
even though the clipped final output has fewer hits and additional clip/chrome
primitives. `flatten` restores every omitted splice copy, uses the shared
capture allocations, and adds chunk-vector growth to the Vec growth count.

| Rows | Scenario | Capture P/H/L (both) | Vec splice P/H/L | Capture backing allocations Vec/shared | Output growth Vec/shared/flatten | Shared handles |
| ---: | --- | --- | --- | ---: | --- | ---: |
| 8 | warm | 0/0/0 | 32/24/24 | 0/0 | 12/2/14 | 24 |
| 8 | label/action, clipped, font | 6/6/4 | 29/21/22 | 6/6 | 12/2/14 | 24 |
| 8 | paint | 7/6/5 | 28/21/21 | 8/9 | 12/2/14 | 21 |
| 32 | warm | 0/0/0 | 128/96/96 | 0/0 | 18/4/22 | 96 |
| 32 | label/action, clipped, font | 6/6/4 | 125/93/94 | 6/6 | 18/4/22 | 96 |
| 32 | paint | 7/6/5 | 124/93/93 | 8/9 | 18/4/22 | 93 |

A default-build primitive occupies 128 bytes, versus 120 bytes in the bitmap
build; hits occupy 104 bytes, layouts 24 bytes, a shared chunk handle triple
48 bytes. The 32-row warm splice therefore clones/copies 28,672 / 27,648
slot-bytes before counting payload internals or vector-growth relocation.
Both representations retain 96 entries containing 224 primitives, 192 hits
and 160 layouts: 52,480 / 50,688 slot-bytes. Eight rows retain 24 entries and
56/48/40 elements: 13,120 / 12,672 slot-bytes. Independent ancestor captures
remain duplicated. Rc adds reference-count headers; keeping old frames alive
can also extend old payload lifetimes. No memory-residency reduction is proven.

In [#230](https://github.com/mikbry/ui/issues/230)'s **1 ms CPU** budget terms,
the best deferred median difference here, 3.750 µs, is 0.375% of that budget.
The largest flatten-compatible median difference is 0.333 µs, or 0.0333%.
These are scale comparisons, not predicted frame savings. The actual
[host baseline](../../../../docs/reports/embedded-budget-230/README.md) and
[stage attribution](../../../../docs/reports/embedded-budget-230/stage-attribution/README.md)
build immediate scenes without AppTree/WalkCache; this change cannot fix or
attribute their observed CPU tails. Higher-power local hardware, CPU-only
fixtures, excluded consumer integration, variable p95s and overlapping harness
work preclude representative macOS/Windows acceptance or a general speedup.
There is no GPU timing, upload-byte, 0.5 ms GPU-budget or 64 MB GPU-memory result.

**Keep Vec storage and exact-position conservative cache admission.** The
experimental slice removes local hit copies only while consumers defer flat
materialization, keeps capture copies, requires owned output segments and a
correct clipping boundary, and does not demonstrate a meaningful #230 budget
return. The result is bounded to these fixtures; larger primitive-heavy trees
or a future naturally segmented consumer would need their own evidence. No
new production representation, public purity contract or renderer branch is
introduced, and #253 is not declared closed.

## Source identity

SHA-256 of the measured Rust probe, recorder, lockfile and reproduction runner:

```text
a670f489472a64f90d73615eb443938bcec50b44c21a6a5cd4292feceeefa934  Cargo.lock
9c0af4ec303bc21df28e80151a680c46090dd99f4cf845128c4054ff4e09f673  crates/graphics/src/walker.rs
4e6ff0c2da39ce642927286828e9bb9dd686a1a6182c8f6d010f3b498108f120  crates/graphics/src/walker/copy_cache_probe.rs
d814baac95023110bffe8bcca464e1ab07bd735c5c2cd7d5a012461a2dbbe51f  crates/graphics/src/walker/copy_cache_probe.py
```

## Validation

All 65 required matrix commands passed, including locked workspace tests,
all-target build and strict Clippy, separated showcases and feature suites.
Both focused lanes and all six release captures passed. Supplemental strict
GPU-feature Clippy retains the existing renderer diagnostics; details and every
command/exit code are in the [validation record](copy_cache_probe-validation.md).
GPU acceptance was compile-only on this Metal host.
