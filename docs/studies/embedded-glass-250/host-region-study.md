# Host-local exact region feasibility (#250 after #783)

**Integration provenance:** the measurements and completed-validation totals
below belong to pre-integration PR #807 head `22d95593`, not the resolved
merge with main `241ac4a2` (including #806). The original evidence is indexed in
[historical-22d95593](historical-22d95593/README.md).
[Reconciliation status](reconciliation.md) and its
[source/evidence manifest](reconciliation-validation.json) record the current
tree separately. Heavy integration gates are pending the documented shared
gate; no reconciled timing or opacity result is claimed yet. Available reviewer
evidence also covers only `22d95593`; the reconciled tree needs a fresh Miky round.

This experiment drives `EmbeddedRenderer::render_into_with_backdrop`, including
its command planner, shadow lane, text preparation, clips and UI pass splits.
It reuses the shipped `BackdropBlur`, shaders, composite polygon, clip masks
and #783 horizontal sampling-footprint helper. The candidate flag and all
instrumentation exist only under `cfg(all(test, feature = "gpu-tests"))`.
The public baseline is `7fcf28bd`; the current format contract is unchanged.
The independent #795 precision harness is untouched.

## Decision and measured Metal result

**Keep production routing unchanged.** Exact production-seam feasibility is
established, but the predeclared candidate envelope fails the complete mixed-UI
gate: 59/78 eligible run/case comparisons pass, and 19 fail. Eighteen failures
are ordinary or odd-sized 1080p mixed scenes: GPU median ratios are 0.830–0.877
and p95 ratios 0.844–0.891, above the required maximum of 0.8. The remaining
failure is run 2, 1080p/DPR 1/radius 64/single partial pane: median ratio 0.786
passes, but p95 ratio 0.810 fails. These are smaller improvements than required,
not worse GPU latency than the baseline. All measured 4K partial-pane comparisons
pass (36/36), including mixed fallback panes, both scales and both source/radius
pairs. No final tail is discarded.

Three release processes on Apple M4 Max / Metal retain 19,998 complete UI
intervals. Each entry below is the range across runs of that run's warm
statistic, in milliseconds. “Grouped” means three nested-clipped intersecting
panes with intervening UI; “mixed” includes a rotated exterior-halo pane that
keeps the original full pass. Consecutive command grouping is covered by the
separate exactness matrix. Each single partial pane is 42% of target width
by 44% of target height (18.48% area before clipping); `quarter` is the fixture
label. Its horizontal footprint at 4K is approximately 20–21% after the halo.

| Physical target | DPR / physical radius / layout | Full GPU median | Region GPU median | Full GPU p95 | Region GPU p95 |
| --- | --- | --- | --- | --- | --- |
| 1920×1080 | 1 / 64 / quarter | 0.586–0.586 | 0.459–0.461 | 0.592–0.621 | 0.466–0.503 |
| 1920×1080 | 1 / 64 / grouped | 1.711–1.714 | 1.334–1.336 | 1.749–1.756 | 1.369–1.379 |
| 1920×1080 | 1 / 64 / mixed | 1.715–1.718 | 1.464–1.469 | 1.749–1.780 | 1.501–1.516 |
| 1921×1081 | 1 / 64 / mixed | 1.734–1.738 | 1.481–1.486 | 1.765–1.777 | 1.516–1.547 |
| 3840×2160 | 1 / 64 / quarter | 1.363–1.367 | 0.869–0.872 | 1.372–1.377 | 0.876–0.878 |
| 3840×2160 | 1 / 64 / grouped | 3.926–3.930 | 2.438–2.441 | 3.947–3.950 | 2.455–2.464 |
| 3840×2160 | 1 / 64 / mixed | 3.923–3.931 | 2.936–2.939 | 3.943–3.950 | 2.954–2.961 |
| 3840×2160 | 4 / 128 / mixed | 3.803–3.823 | 2.826–2.841 | 3.875–3.904 | 2.926–2.949 |

The 4K mixed case improves GPU median/p95 by about 25%; the 1080p mixed case
remains below the 20% gate. Full-screen and 640×360 controls keep the old
route and establish no structural saving. They are excluded from eligibility,
not removed from the raw data. Exact odd geometry does not itself justify an
optimization: the 1921×1081 mixed case still fails the performance gate.

CPU is a different result. At 4K/DPR 1/radius 64/mixed, full/region CPU encode
p95 ranges are 1.636–1.788 / 1.646–1.760 ms, and submit/wait p95 ranges are
4.871–4.997 / 3.873–3.997 ms. In run 3 specifically, CPU encode p95 worsens
from 1.659 to 1.732 ms despite the GPU gain. No CPU improvement or host-frame
p95 guarantee follows from the GPU result. Constructor setup for this case
is 187.391–201.212 / 3.926–4.199 ms; full is constructed first for this case
and benefits the subsequent candidate through pipeline caching. First-call
CPU encode is also order dependent (114.724–120.441 / 2.799–3.024 ms), including
lazy blur setup. These are retained measurements, not cold-compilation claims.

The [archived raw records](https://github.com/mikbry/ui/blob/cd9ddd6554d6740b3c62f0cbc31a16ed6bf583bc/docs/studies/embedded-glass-250/host-region-raw.json.gz) retain every clock, actual pass tick,
selected draw count and scoped allocation counter. The
[archived summary](https://github.com/mikbry/ui/blob/cd9ddd6554d6740b3c62f0cbc31a16ed6bf583bc/docs/studies/embedded-glass-250/host-region-summary.json)
includes all cases, controls, cold values,
per-pass statistics and failed ratios. Timing uses RGBA8 UNORM with the current
linear contract. Power, frequency, thermals and scheduler load are uncontrolled;
software Vulkan supplies portability evidence, not a physical GPU budget.

## Narrow next step

Run an independent **4K-only host-frame trial** using the existing
`host-embed-wgpu` scene before exposing a production opt-in. Start with exactly
3840×2160, RGBA8 linear source/output, DPR 1/4,
physical radius 64/128, and horizontal footprints no larger than the tested
approximately 21% of the target. Include the same three-pane mixed fallback
scene plus the actual host's background work and frame scheduling. Keep all
other dimensions, formats, scales, coverage and shapes on the current route.
Predeclare CPU encode and whole-host-frame median/p95 budgets alongside the
unchanged 20% GPU gate, and repeat with more than one pane count and proximity
to the footprint bound. The actual-pass instrumentation here is reusable for
that trial. This prevents a post-hoc 4K subset from becoming a broad public
policy without checking CPU tails and host scheduling. #250 remains open.

## Bounded candidate and fallback

The host-local flag defaults off. When enabled in the experiment, it admits
matching source/output formats, physical dimensions within 1920–3841 by
1080–2161, and exactly equal x/y ratios of 1 or 4. Each draw must have finite,
visible, positive axis-aligned bounds, no affine or independent-axis coverage,
and physical radius within 16–128. The horizontal footprint, including the
vertical kernel halo and bilinear guard, must cover less than half the target.
All other draws retain the original full-resolution horizontal pass.

This is an experimental envelope, not a proposed automatic threshold. Full
coverage, exterior-halo/rotated coverage, incompatible source formats, small
or out-of-range dimensions, nonuniform/unsupported scale, invalid and invisible
bounds keep the old route. The public snapshot validation still rejects host
MSAA inputs, mismatched extents and unsupported texture configurations before
recording. `GlassMode::Solid` and legacy skip behavior remain the host's current
fallbacks. No host texture is retained or copied by the blur renderer.

Scratch extent, viewport, kernel, UVs and clear/store stay full resolution.
Each overlapping pane samples the same immutable host source; preceding UI on
the destination is never recursively sampled. No approximation, format change,
region union, cached host snapshot or alternate rendering implementation is used.

## Exactness and scene coverage

Each adapter/feature lane executes 167 whole-image comparisons against the
ordinary public snapshot route. The matrix includes 1920×1080, 1921×1081,
640×360 and 3841×2161, a return to 1920×1080 after resizing, DPR 1/4,
opaque-scene and premultiplied-alpha sources, fractional/partly-offscreen
bounds, full coverage, Solid and empty scenes. Consecutive backdrops exercise
grouped command ranges; three intersecting panes exercise nested rectangular
and rounded clips. Mixed scenes include two eligible panes and a rotated
exterior-halo pane that must retain the full route. Additional cases exclude
unsupported scale, out-of-range dimensions and cross-format sources.
The draw counters verify actual dispatch, alongside exact whole-image output.

The mixed UI has inventory rows, translucent fills, shadows, labels and buttons
between panes. The Slug lane registers the licensed Abel fixture and uses real
Slug glyph and button geometry. The bitmap lane uses the existing text fallback.
These are deterministic generated UI/host fixtures, not a captured game,
photograph, presented window or live host-frame throughput benchmark.

## Measurement boundary

Three independent release processes alternate full/candidate order per frame.
Each of 33 cases retains one first-use and 100 warm samples per algorithm.
Constructor setup and scene build are separate CPU clocks. CPU encode covers
the complete public entry-point call, including lazy scratch/pipeline creation
on first use. Submit/wait includes encoder finish, submission and completion.
Source upload, output initialization, query resolve/readback and presentation
are excluded. Queue staging/upload copies outside the render passes are not
GPU-timestamped; CPU encode includes their enqueue work. Destinations require
only `RENDER_ATTACHMENT` during timing.

Every actual UI, horizontal and composite pass records beginning/end timestamps.
The GPU interval is the minimum beginning to maximum end across those passes,
so independent passes may overlap or execute out of recording order without
falling outside the measurement. Raw per-pass ticks and per-pass warm statistics
are preserved; their durations must not be added to the GPU envelope. Empty
controls use two markers. No control subtraction or tail trimming is applied.
An initial marker-only trial could miss independent blur work and was superseded
before the final measurements; its local logs are excluded from these artifacts.

The decision gate remains at least 20% lower warm GPU median **and p95** in
every proposed eligible case and run. Nearest-rank p95 uses the 95th of 100
warm values. A successful collection test does not imply a passing gate.

Memory records separate retained scratch, host source/output, per-call triangle,
shadow, Slug draw and blur transient buffers, and visible Slug geometry. They
are logical sizes, not measured physical residency or a complete memory total.
Clip uniforms, pipelines, sampler, image/driver allocations and in-flight
resource overlap are excluded. Both routes retain the same full-size scratch:
8,294,400 bytes at 1080p and 33,177,600 bytes at 4K. Source plus output require
twice those bytes. Selective shading establishes no allocation reduction.

## Reproduction and validation

Use compatible scoped native/Linux caches, at most two Cargo jobs, no incremental
compilation or dev/test debug info. Serialize heavy checks when free space is
below 40 GiB. The local run used the shared validation lock for all heavy work.
No existing cache or unrelated file was deleted for this task.

```sh
export CARGO_TARGET_DIR="$PWD/target/host-region/native"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export DEVELOPER_DIR=/Library/Developer/CommandLineTools
export SDKROOT=/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk

cargo test --locked -p mikui-wgpu --features gpu-tests --lib render::backdrop:: -- --nocapture --test-threads=1
cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests --lib render::backdrop:: -- --nocapture --test-threads=1
cargo test --release --locked -p mikui-wgpu --features gpu-tests --lib compare_host_region_quality -- --ignored --nocapture --test-threads=1 > metal-quality-slug.log 2>&1
cargo test --release --locked -p mikui-wgpu --no-default-features --features gpu-tests --lib compare_host_region_quality -- --ignored --nocapture --test-threads=1 > metal-quality-bitmap.log 2>&1
for run in 1 2 3; do
  cargo test --release --locked -p mikui-wgpu --features gpu-tests --lib profile_host_region_seam -- --ignored --nocapture --test-threads=1 > "metal-timing-$run.log" 2>&1
done
```

On Linux, use a separate compatible target cache, the exact Vulkan Lavapipe ICD
and `VK_LAYER_KHRONOS_validation`. Run the full GPU library suite and explicit
quality experiment in both feature lanes; software timings are not hardware
performance evidence. The [validation manifest](host-region-validation.json)
records all effective commands, exit codes, test totals and source/log hashes.
Its commands normalize source/cache paths and retain no private checkout refs.

```sh
python3 docs/studies/embedded-glass-250/summarize-host-region.py --output target/host-region-reproduced metal-quality-slug.log metal-quality-bitmap.log lavapipe.log metal-timing-1.log metal-timing-2.log metal-timing-3.log
mkdir -p target/embedded-glass-250
git show cd9ddd6554d6740b3c62f0cbc31a16ed6bf583bc:docs/studies/embedded-glass-250/host-region-raw.json.gz > target/embedded-glass-250/host-region-raw.json.gz
python3 docs/studies/embedded-glass-250/summarize-host-region.py --from-raw target/embedded-glass-250/host-region-raw.json.gz --self-test --output target/host-region-reproduced
cargo fmt --all -- --check
git diff --check
```

The normalizer checks complete ordered matrices, paired algorithm/frame order,
actual pass counts, per-pass ticks and the GPU envelope, unchanged memory
accounting, exact output and actual selected draw counts. Its self-check rejects 18 tested corruptions of completeness, identity,
exactness, dispatch, clocks, pass counts and accounting. Raw/summary artifacts
regenerate byte-for-byte, and prior #757/#783 artifacts also reproduce unchanged.


## Completed validation

All 64 normal locked gates pass, with showcase/backend features separated:

- Aggregate workspace: 3,403 passing tests, 13 existing ignored; all-target
  build, strict all-target Clippy and strict rustdoc pass.
- Isolated console/web/native showcases and Python: tests, all-target builds
  and strict all-target Clippy pass. Default Python has no interpreter/parity
  tests enabled, so this is not a Python parity result.
- No-default WGPU: 1,316 passing tests, six existing ignored; all-target build
  and strict all-target Clippy pass.
- Compatible all-feature core/runtime/text/web/console/vector2d/vector2d-wgpu
  suites pass tests, all-target builds and strict all-target Clippy. Separate
  C console/web and bridge web/console/WGPU/WGPU+Slug/no-backend suites pass.
  WGPU all-feature test compilation and all-target build pass.
- Metal and final Lavapipe focused backdrop suites pass in both text lanes:
  23 tests and seven explicit ignored experiments per invocation. Both final
  adapter/feature quality lanes pass 167 cases each: 668 exact comparisons,
  zero mismatched bytes. These include the scaled-coordinate overflow guard.
- Lavapipe full GPU library suites pass: 1,378 bitmap tests (10 ignored) and
  1,510 Slug tests (12 ignored), plus one nested child test in each lane. These
  full suites preceded the final test-only bounds guard; final focused/quality
  suites rerun both lanes afterward. Validation layers are enabled.

Supplemental strict all-target Clippy with `gpu-tests` retains baseline failures:
unused pipeline helpers and constant-size chunk iteration in existing
renderer/capture/GPU-test code. The final diagnostics contribute no site in the
new probe or hooks. Every reported source line was checked against public
baseline `7fcf28bd`; the manifest records that provenance. An initial assertion
style diagnostic in the new probe was corrected and its earlier runs marked
superseded. No unrelated code or lint allowance was added to force a pass.

The raw/summary round trip and 18 corruption checks pass. Both prior study
artifacts reproduce byte-for-byte; formatting and whitespace checks pass.
No commit, push or public issue/PR mutation was performed.
