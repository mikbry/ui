# Host glass composition and full-resolution probe (#250)

For the subsequent isolated half-resolution comparison, reproducible quality
metrics, paired timing and threshold decision, see the
[downsample study](downsample-study.md).

For the bounded follow-up after #757, using the same controls and thresholds
with an exact full-resolution pane footprint, see the
[selective study](selective-study.md).

For bounded host-local routing through the actual embedded renderer, mixed UI,
grouped/intersecting panes and complete actual-pass timing, see the
[host region feasibility study](host-region-study.md).
Its pre-integration measurements are preserved separately from the
[PR #807 reconciled measurements](reconciliation.md) after main `241ac4a2`.

The subsequent [bounded 4K qualification](4k-qualification.md) adds an explicit
per-call opt-in on the measured Apple M4 Max / Metal adapter; defaults stay unchanged.

The subsequent [public source contract](source-contract.md) implements the
bounded snapshot entry point. This document and its timing data describe the
earlier #716 study; the old entry points retain the behavior measured here.

This is a bounded coverage and performance study of the shipped renderer at
`56047c18`, following [#708](https://github.com/mikbry/ui/pull/708) and
[#694](https://github.com/mikbry/ui/pull/694). It does not wire blur into
`EmbeddedRenderer`, expose a new public API, change attachment formats, or
implement a downsample tier. #250 remains open.

The [half-resolution policy](half-resolution-policy.md) documents the opt-in
large-radius tier and its public host fixture.

## Archived measurements

The report retains the written findings, aggregate statistics, validation
manifests and reproduction scripts. The host region summaries include a full
`first_use` record with GPU timestamp ticks for each case and algorithm.
The links below point to those exports and the original measurements in Git.

| Study | Archived files |
| --- | --- |
| Full-resolution baseline (#716) | [measurements.json](https://github.com/mikbry/ui/blob/676f17e102261e1521d766b30b42c7b12db9bfe4/docs/studies/embedded-glass-250/measurements.json) |
| Half-resolution experiment (#757) | [downsample-raw.json.gz](https://github.com/mikbry/ui/blob/ebf7fa6acc1fea1c1aeffb9cee30d3f72e02c5b4/docs/studies/embedded-glass-250/downsample-raw.json.gz) |
| Selective full-resolution experiment (#783) | [selective-raw.json.gz](https://github.com/mikbry/ui/blob/4313e136f168654e256a821249bb0e732dc00eb3/docs/studies/embedded-glass-250/selective-raw.json.gz) |
| Host region feasibility (#807) | [host-region-raw.json.gz](https://github.com/mikbry/ui/blob/cd9ddd6554d6740b3c62f0cbc31a16ed6bf583bc/docs/studies/embedded-glass-250/host-region-raw.json.gz), [full summary](https://github.com/mikbry/ui/blob/cd9ddd6554d6740b3c62f0cbc31a16ed6bf583bc/docs/studies/embedded-glass-250/host-region-summary.json) |
| Host region pre-integration archive (#807) | [historical-22d95593/host-region-raw.json.gz](https://github.com/mikbry/ui/blob/cd9ddd6554d6740b3c62f0cbc31a16ed6bf583bc/docs/studies/embedded-glass-250/historical-22d95593/host-region-raw.json.gz), [full summary](https://github.com/mikbry/ui/blob/cd9ddd6554d6740b3c62f0cbc31a16ed6bf583bc/docs/studies/embedded-glass-250/historical-22d95593/host-region-summary.json) |
| Host region reconciled run (#807) | [reconciled/host-region-raw.json.gz](https://github.com/mikbry/ui/blob/cd9ddd6554d6740b3c62f0cbc31a16ed6bf583bc/docs/studies/embedded-glass-250/reconciled/host-region-raw.json.gz), [full summary](https://github.com/mikbry/ui/blob/cd9ddd6554d6740b3c62f0cbc31a16ed6bf583bc/docs/studies/embedded-glass-250/reconciled/host-region-summary.json) |

## What shipped in the original study

- Placement: `components::glass_panel` emits shadow, backdrop, then a
  transparent fill quad carrying the stroke. The exterior-halo variant emits
  `BackdropWithShadow` then the stroke. The tint lives in the backdrop.
  `render_command` preserves these boundaries in scene order.
- Standalone dispatch flushes the preceding UI, samples the resolved
  intermediate, and composites into the live attachment. Under MSAA the
  result must survive the next resolve. Backdrop placement maps a logical
  rounded polygon into physical pixels with screen-space sampling UVs;
  transformed/exterior-halo placement has its own existing regressions.
- `EmbeddedRenderer` recognizes the backdrop boundary and preserves its
  shadow, but records no blur or tint draw for it. Contrary to the older
  #250 description and embedded module overview, the shipped Blur panel's
  interior can therefore be completely untinted. The new GPU test proves
  this using an opaque green tint over a red host clear: Blur leaves red,
  Solid paints green. It uses the real glass component and embedded renderer.
- `GlassMode::Solid` is the currently usable explicit host fallback.
  Choosing it is the caller's responsibility; no automatic capability or
  accessibility policy is introduced here.

## Bounded composition evidence

The new test-only [probe](../../../crates/wgpu/src/render/host_glass_probe.rs)
drives the existing private `BackdropBlur` directly. A host renders a red/blue
edge into a separate sampleable source, composites it into a destination
without `TEXTURE_BINDING`, and renders sharp foreground UI afterward, all in
one encoder and one rendering submission. A second frame changes the source
to green/blue. Readback checks a mixed seam, no stale red, untouched rounded
corners/outside pixels, and sharp foreground content.

The matrix covers RGBA8 linear UNORM and sRGB attachments at DPR 1 and 2.
Readback destinations include `COPY_SRC` only for the later oracle submission;
the rendering path never uses it. The timing destination has only
`RENDER_ATTACHMENT`, demonstrating validation without either
`TEXTURE_BINDING` or `COPY_SRC`.

This proves the internal borrowed-source composition seam. It does **not**
establish public embedded blur support: the blur module is private and the
test chooses the insertion point manually. A production source-view API must
define source freshness, extent, format/color interpretation, sample count,
source-to-destination mapping, resize behavior, and scene ordering. Reusing
one host snapshot for several panels would miss intervening UI unless the
host explicitly refreshes it. Missing source policy must remain explicit;
`render_into` cannot infer usage or color meaning from an arbitrary view.
Encoded-UNORM direct rendering is not covered by this linear composition
matrix. Passing encoded bytes to the linear blur is not a color-space fix.

## Timing method

Following #694, CPU encoding, GPU timestamps and submit/wait completion are
recorded independently. Test-only optional query state in `BackdropBlur`
writes query 0 at the actual horizontal render-pass beginning and query 1 at
the actual composite render-pass end. Normal builds have neither the field
nor timestamp instrumentation. Resolve and map occur after query completion
in a later submission and are outside the reported encoding/wait intervals.
Unsupported timestamp queries are a hard failure, never a successful skip.

Each release run records one first-use frame and 30 warm frames for each
case, using a fixed 8 px red/blue checkerboard source. The matrix is 1920×1080
and 3840×2160, radius 16 and 128 logical px at DPR 1, plus a quarter-area
radius-128 panel and an empty two-pass marker control. No control subtraction
is applied. Pipeline/scratch creation CPU time is recorded separately as
`setup_ms`; first-use GPU timings do not include that CPU setup. Source
upload, text, shadow, foreground UI, present and swapchain costs are excluded.
Every sample submits and waits, so this is not a pipelined frame-throughput
benchmark. Resources and source are reused within each case; the checkerboard
is synthetic, not a representative game scene.

The current algorithm always runs a full-screen horizontal pass and a
panel-limited vertical/tint pass, each with nine taps. Large radius changes
tap spacing, not tap count or scratch resolution. Similar radius timings
would not establish large-radius visual fidelity or justify a Kawase tier.
The quarter-area case still pays the full-screen first pass.

## Measured result (2026-12-12)

Three release runs on Apple M4 Max / Metal, timestamp period 1 ns. Entries
are the range across runs of each run's statistic, in milliseconds:

| Target | Radius / panel area | GPU warm median | GPU warm p95 |
| --- | --- | --- | --- |
| 1920×1080 | Empty control | 0.003–0.005 | 0.009–0.035 |
| 1920×1080 | 16 / full | 0.381–0.382 | 0.390–0.433 |
| 1920×1080 | 128 / full | 0.381–0.381 | 0.384–0.430 |
| 1920×1080 | 128 / quarter | 0.247–0.247 | 0.248–0.254 |
| 3840×2160 | Empty control | 0.003–0.010 | 0.004–0.123 |
| 3840×2160 | 16 / full | 1.447–1.454 | 1.474–1.530 |
| 3840×2160 | 128 / full | 0.739–1.449 | 1.496–1.497 |
| 3840×2160 | 128 / quarter | 0.492–0.904 | 0.537–0.973 |

For the full 4K radius-128 case, the first-use GPU interval was
1.469–1.542 ms; warm CPU encode p95 was 0.076–0.193 ms and submit/wait p95
was 1.764–2.839 ms. For radius 16 at 4K, one run's CPU encode p95 reached
2.732 ms and submit/wait p95 reached 11.700 ms despite GPU p95 below
1.531 ms. These are distinct clocks/intervals, not interchangeable frame
costs. CPU setup, cold values and every sample are in the JSON.

The 4K radius-128 warm median varies substantially even while its p95 stays
near 1.50 ms. GPU clocks, scheduler load and power state were not controlled;
these three short runs are a local baseline, not a universal device budget.
The approximately fourfold small-radius GPU increase from 1080p to 4K is
consistent with full-resolution work. The probe does not establish a
radius-specific performance cliff: the nine-tap algorithm has constant tap
count. It motivates measuring a future downsample candidate against this
baseline, without selecting a threshold or claiming a speedup.

## Reproduction

On macOS this probe chooses Metal; elsewhere it chooses Vulkan. Adapter
identity is printed. The supplied Linux validation environment uses
Lavapipe, which is coverage evidence rather than physical GPU timing.

```sh
cargo test --locked -p mikui-wgpu --features gpu-tests --lib render::backdrop:: -- --nocapture
cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests --lib render::backdrop:: -- --nocapture
for run in 1 2 3; do
  cargo test --release --locked -p mikui-wgpu --features gpu-tests --lib profile_full_resolution_host_glass -- --ignored --nocapture > "glass-$run.log" 2>&1
done
mkdir -p target/embedded-glass-250
python3 docs/studies/embedded-glass-250/summarize.py glass-1.log glass-2.log glass-3.log > target/embedded-glass-250/measurements.json
```

The [archived baseline](#archived-measurements) retains adapter metadata, all
raw samples, per-run cold values, warm medians and nearest-rank p95s. The
normalizer rejects incomplete matrices and old timing configurations.

## Validation record

The equipped macOS host preflight passed formatting, full workspace strict
all-target Clippy (including the no-default WGPU leg), strict rustdoc, tests
and build, with mutually exclusive backend showcases tested/built separately.
An additional recorded run passed the aggregate all-target build and all
three showcases' separate strict all-target Clippy checks. The aggregate
test log contains 3,192 passes, zero failures and nine existing ignored
tests across unit, integration and doc-test result blocks.
Python's separate default tests/build/strict Clippy passed too; its default
test targets enable no interpreter/parity tests, so no Python parity claim
is made.

The full focused backdrop set passed on Metal and Vulkan/Lavapipe in both
feature lanes: 14 tests passed in each of the four runs, with only the explicit
performance probe ignored. That set includes the new two composition/fallback tests plus the
existing placement, transform, shader, live-source, transparency, halo and
deferred MSAA resolve regressions. Three release Metal timing runs explicitly
executed the ignored performance test successfully; 744 recorded intervals
reproduce the saved JSON exactly.

Supplemental strict Clippy with `gpu-tests` enabled fails on existing code:
unused `build_ui_pipeline`, `build_image_pipeline` and
`build_shadow_pipeline` helpers in the non-test library build, and
`clippy::chunks_exact_to_as_chunks` diagnostics in existing GPU/capture test
files on Rust 1.100.1. No diagnostic points at the new probe. This result is
separate from the passed normal workspace strict Clippy; no warning allowance
or unrelated shared-renderer edit was added to force a pass.

SDK lookup initially emitted sandbox temporary-cache errors. Validation used
the equipped host setup with the stable toolchain, Command Line Tools SDK
and writable temporary/target directories. Remaining xcrun cache warnings
did not fail the completed preflight.

Reproduce the aggregate/isolated checks without backend feature unification:

```sh
cargo fmt --all -- --check
cargo test --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py
cargo build --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --all-targets
cargo clippy --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --all-targets -- -D warnings
cargo clippy --locked -p mikui-wgpu --no-default-features --all-targets -- -D warnings
for package in console-showcase web-showcase native-showcase mikui-py; do
  cargo test --locked -p "$package"
  cargo build --locked -p "$package" --all-targets
  cargo clippy --locked -p "$package" --all-targets -- -D warnings
done
# Supplemental feature-specific Clippy; see the existing failures above.
cargo clippy --locked -p mikui-wgpu --features gpu-tests --all-targets -- -D warnings
```

## Scope and next decision

#708 measured precision; it supplied no blur timing. This study retains the
shipped RGBA8 storage for timing and uses sRGB only as a coverage comparison.
It supplies no float/sRGB performance comparison or attachment migration
recommendation. Scratch storage is 8,294,400 bytes at 1080p and 33,177,600 bytes
at 4K (7.91/31.64 MiB), before the host's source/destination, MSAA, disabled
layers, transient attachments, or driver allocations. These are logical
texture sizes, not measured physical allocation totals.

No window, physical display presentation, browser canvas, HDR/float target,
Windows adapter or discrete physical GPU is exercised. Metal execution is
real Apple hardware but offscreen. Lavapipe is CPU software Vulkan. Existing
MSAA/transform/clip tests supply adjacent regression coverage; they do not
make the new source-view path a supported embedded contract.

The next implementation slice can be an explicit borrowed-source API plus
documented Solid fallback, after its source freshness/color/ordering contract
is agreed. A downsample tier needs representative physical GPU/frame timing
and quality comparisons at equal coverage before selecting a threshold.
Shared render/mod, app and walker files are untouched, avoiding the active
#690/#281 work.
