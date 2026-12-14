# Bounded host HUD stage attribution for #230

This experiment follows [#745](https://github.com/mikbry/ui/pull/745)'s 1080p
Metal baseline, whose warm UI CPU p95s were 1.538 ms and 1.455 ms against the
1 ms target. It uses [#266](https://github.com/mikbry/ui/pull/266)'s pass timestamp
hook and the existing renderer counters. The only Rust addition is the host's
[test-only profile module](../../../../examples/host-embed-wgpu/src/profile.rs).
The live host, renderer, gameplay, field-guide #203, and #253 walker caching
are unchanged. This host builds immediate scenes without an AppTree/WalkCache.

A [disposable CPU preparation follow-up](cpu-preparation/README.md) summarizes
five uninstrumented anchor/probe pairs per text lane on actual Metal at a later
revision. Its disjoint sidecars, full validation and host-load visibility
limitation are separate from this stage experiment; production hooks are
unchanged.

**Local result:** preparation / encode dominates the measured CPU time. In
this short Slug capture, warm CPU p95 was 0.505 / 0.479 ms before / after the
mutation, and the 0.367 ms mutation frame caused no Slug geometry upload.
Bitmap warm CPU p95 was 1.628 / 1.169 ms and its mutation frame was 1.017 ms.
Both cold CPU samples exceeded 1 ms. The bitmap capture also contained three
HUD GPU samples above 0.5 ms. This does not reproduce or resolve #745's Slug
CPU tail miss and does not establish #230 acceptance.

## Platform and bounded sequence

Captured on 2026-12-12 at approximately 20:45 UTC on the same local platform
as #745: Mac Studio (Mac16,9), Apple M4 Max, 14 CPU cores, 36 GiB unified
memory; macOS 15.7.3 (24G419), `aarch64-apple-darwin`, Homebrew Rust/Cargo
1.100.1, wgpu 30.0.1. Both headers report hardware Metal `Apple M4 Max`,
timestamp period 1 ns, 1920×1080 target and logical scene, single-sampled
`Bgra8UnormSrgb`. CPU adapters are rejected; real timestamp-query support is
required. No mocked timing values or software GPU samples are included.

One fresh test process per text lane, Slug followed by bitmap, with no other
builds/tests during either measured interval. The fixed QuitConfirm scene
includes the base HUD, active toast, pause menu, confirmation dialog and world
labels. Scene time stays at zero. Slug uses Lato Medium / default hinting;
bitmap uses the built-in face, so the lanes are different text geometries,
not an isolated renderer-algorithm comparison.

| Frames | Phase | Input |
| --- | --- | --- |
| 0 | cold | Fresh renderer caches; Cancel selected in the quit dialog |
| 1–60 | warm_before | Identical viewport and scene primitives to frame 0 |
| 61 | mutation | Existing host navigation receives one Down: Cancel → Quit |
| 62–121 | warm_after | Identical viewport and scene primitives to frame 61 |

The test asserts exact primitive equality on every unchanged frame, inequality
at frame 61, the expected selection, and a persistent QuitConfirm overlay.
The action only changes selection; it never activates Quit. Host maintenance
uses the same frozen clock every frame. Initial toast setup, font registration,
renderer/pipeline construction and target/query allocation precede frame 0.
Cold means first rendered frame, not whole-process startup or a cold driver.

## Reproduce and inspect

From the repository root, build each lane before capturing it. Keep other
builds/tests outside the capture interval. These environment settings apply
to all build, test and Clippy lanes in [validation](validation.md).

```sh
set -e
out=target/embedded-budget-230/stage-attribution
mkdir -p "$out"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
cargo test --release --locked -p host-embed-wgpu profile_embedded_hud_stages --no-run
WGPU_BACKEND=metal cargo test --release --locked -p host-embed-wgpu \
  profile_embedded_hud_stages -- --ignored --nocapture --test-threads=1 \
  > "$out/slug.log" 2>&1
cargo test --release --locked -p host-embed-wgpu --no-default-features \
  profile_embedded_hud_stages --no-run
WGPU_BACKEND=metal cargo test --release --locked -p host-embed-wgpu \
  --no-default-features profile_embedded_hud_stages -- --ignored --nocapture --test-threads=1 \
  > "$out/bitmap.log" 2>&1
python3 docs/reports/embedded-budget-230/stage-attribution/summarize.py > "$out/summary.json"
```

Both original invocations passed with 122 frames per lane.
[Replay the original captures](../../measurement-history.md#replay-the-hud-captures)
to compare the output with the published JSON. The standard-library
[summarizer](summarize.py) reads the full logs above by default or accepts
two explicit paths. It checks ordered frames/phases, stage sums, finite
timings, advancing raw ticks, raw/rounded GPU agreement, byte sums and
cold-only Slug geometry uploads.

Warm p95 uses nearest rank 57 of 60; cold and mutation
are individual observations, not distributions. Six decimal places retain the
timer output; they do not imply nanosecond measurement accuracy. A zero host
update sample is below effective timer resolution.

## CPU stage measurements

| Interval | Boundary |
| --- | --- |
| `cpu_update_ms` | Host maintenance, frozen-time tooltip/toast update, cube projection; frame 61 also dispatches Down |
| `cpu_build_ms` | `build_hud_scene`, including retained world-label placement |
| `cpu_encode_ms` | Entire `EmbeddedRenderer::render_into_timed`: text expansion, tessellation, packing, buffer/bind-group creation, pass recording and cleanup |
| `ui_cpu_ms` | Update + build + encode, summed before rounding; compare to the 1 ms target |
| `slug_prepare_ms` | Existing nested Slug adapter preparation timer; unavailable in bitmap |
| `cpu_encode_other_ms` | Encode minus nested Slug preparation; an aggregate residual |
| `cpu_render_ms` | Encoder creation, clear, inclusive UI encode, finish and submission; overlaps encode |

GPU completion waits, subsequent query resolution/map, input comparisons and
logging occur outside these CPU intervals. The surface-free test has no
acquisition or presentation. Each frame waits for completion and resolves its
queries in a later submission, preserving #266's stale-query fix and pairing
same-frame CPU, bytes and GPU results. Serialization affects scheduling versus
a live game loop; this is a bounded fixture measurement.

Times below are milliseconds. Warm cells show **median / p95 / max**. The
individual stage percentiles are not additive.

| Lane | Stage | Cold | Warm before | Mutation | Warm after |
| --- | --- | ---: | ---: | ---: | ---: |
| Slug | Host update | 0.000500 | 0.000042 / 0.000208 / 0.000500 | 0.000333 | 0.000042 / 0.000125 / 0.000208 |
| | Scene build | 0.058458 | 0.003020 / 0.006458 / 0.010667 | 0.002500 | 0.002792 / 0.005458 / 0.006041 |
| | Preparation + encode | 3.511708 | 0.386500 / 0.498125 / 0.552584 | 0.364000 | 0.385270 / 0.472500 / 0.540334 |
| | Slug preparation (nested) | 2.724751 | 0.194602 / 0.264330 / 0.272213 | 0.187834 | 0.198375 / 0.244455 / 0.278127 |
| | Encode residual | 0.786957 | 0.193124 / 0.256874 / 0.283666 | 0.176166 | 0.189395 / 0.224748 / 0.262207 |
| | UI CPU total | 3.570666 | 0.390041 / 0.504542 / 0.563626 | 0.366833 | 0.388041 / 0.478583 / 0.545335 |
| Bitmap | Host update | 0.000625 | 0.000166 / 0.000458 / 0.000625 | 0.000542 | 0.000042 / 0.000125 / 0.000167 |
| | Scene build | 0.034667 | 0.004792 / 0.007416 / 0.009666 | 0.002458 | 0.002771 / 0.004208 / 0.005375 |
| | Preparation + encode | 2.064875 | 1.189729 / 1.620667 / 2.219417 | 1.013958 | 1.063604 / 1.166166 / 1.218500 |
| | UI CPU total | 2.100167 | 1.193771 / 1.628042 / 2.227042 | 1.016958 | 1.065959 / 1.168833 / 1.222666 |

All 120 warm Slug totals were below 1 ms in this run; bitmap exceeded 1 ms
in 59/60 before and 56/60 after frames. The controlled selection mutation did
not create an observed Slug CPU spike or a geometry cache miss. This one
mutation preserves the glyph set and does not test new text/path churn.

Slug preparation remains positive despite zero warm geometry uploads. It is
about half the median encode interval here; the remaining aggregate includes
text expansion and triangle/shadow work as well as pass encoding. Isolated
tessellation, packing, buffer-creation and pass-only CPU timings are
**unavailable** with the existing hooks and are marked so in both headers.
The residual cannot identify their separate contributions or diagnose #745's
earlier tails. No optimization or retained-scene reuse was added. Further
geometry reuse remains [#303](https://github.com/mikbry/ui/issues/303)'s scope.

## Actual Metal GPU measurements

Only the HUD pass has timestamp writes. Raw begin/end ticks are retained for
all 244 frames and strictly advance, including cold/mutation rows. Durations
use `(end - begin) × period_ns / 1e6`. The clear is outside the HUD interval.
Cube-pass, whole-frame GPU and compositor rows are **unavailable** in this
offscreen fixture; they are not reported as zero or inferred from the HUD.

| Lane | Cold ms (raw ticks) | Warm before median / p95 / max ms | Mutation ms (raw ticks) | Warm after median / p95 / max ms |
| --- | ---: | ---: | ---: | ---: |
| Slug | 0.319959 (319,959) | 0.117521 / 0.310750 / 0.313417 | 0.115459 (115,459) | 0.118896 / 0.128458 / 0.165792 |
| Bitmap | 0.516084 (516,084) | 0.283896 / 0.477125 / 0.537708 | 0.283041 (283,041) | 0.284979 / 0.294917 / 0.366625 |

Slug had no measured HUD pass above 0.5 ms. Bitmap exceeded it on the cold
frame and two warm-before frames. All GPU rows are actual Metal measurements,
not CPU elapsed time or marker-pass approximations.

## Allocation, payload and memory are different quantities

The existing counters report newly initialized triangle, analytic shadow and
transient Slug draw buffer sizes on every frame. Triangle/shadow init payloads
equal these buffer sizes in this fixture: their helpers call
`create_buffer_init` with the packed vertex contents. `geometry_upload_bytes`
is the sum of those two payloads and the existing Slug curve/band/index upload
counter. These are source-accounted initialization/write payload bytes, not
measured driver transfers or total GPU bus traffic. Slug instance/paint and
viewport draw buffers are in allocation accounting, outside geometry payload.

| Counter (bytes) | Slug cold | Slug warm before | Slug mutation / warm after | Bitmap every frame |
| --- | ---: | ---: | ---: | ---: |
| Triangle buffer allocation / init payload | 91,872 | 91,872 | 91,872 | 3,598,848 |
| Shadow buffer allocation / init payload | 1,224 | 1,224 | 1,224 | 1,224 |
| Transient Slug draw allocation | 22,256 | 22,256 | 22,272 | 0 (disabled) |
| Total transient buffer allocation | 115,352 | 115,352 | 115,368 | 3,600,072 |
| Slug geometry upload | 100,348 | 0 | 0 | 0 (disabled) |
| Total geometry init/upload payload | 193,444 | 93,096 | 93,096 | 3,600,072 |
| Referenced Slug resident arena capacity | 458,752 | 458,752 | 458,752 | 0 (disabled) |
| Frame-accounted UI memory | 574,104 | 574,104 | 574,120 | 3,600,072 |

The selection change increases transient Slug draw allocation by 16 bytes;
the actual primitive comparison detects the mutation even where byte totals
stay constant. Slug cache allocation remains 458,752 bytes, used payload
100,348 bytes, CPU path storage 21,436 bytes throughout. Cache allocation and
referenced arena capacity describe the same arenas here; do not add them.
Arena allocation traffic is unavailable; capacity is not a per-frame
allocation count. No CPU heap-allocation or driver-allocation trace was taken.

Peak listed UI memory is 574,120 bytes in Slug and 3,600,072 bytes in bitmap,
below 64,000,000 bytes for these resources on this Mac. The host target adds
8,294,400 bytes separately. Image/clip-mask/disabled-layer resources, pipeline
and driver allocations, full device residency and overlapping in-flight
frames are outside this sum. These are not complete memory-ceiling proofs.

## Scope and source identity

This is local Apple Silicon evidence. Windows, representative 8 GB hardware,
surface acquisition/presentation, compositor behavior, live interaction and
visual acceptance remain open. The short Slug run's better p95 is not a
measured optimization, a sustained-load guarantee, or grounds to close #230.
The #745 and current fixtures/revisions differ; their timing difference is
not a controlled regression comparison.

Source before local changes: `ebf7fa6acc1fea1c1aeffb9cee30d3f72e02c5b4`.
Capture-source hashes and validation outcomes are in [validation](validation.md).

## Slug draw buffer follow-up, 2026-12-14

On the Mac Studio described above (M4 Max, 36 GiB, macOS 15.7.3), the first
five locked Slug runs at `e9ad8168` had a warm median of 1.058 ms UI CPU,
including 0.557 ms in Slug preparation. Geometry uploads were already zero
after frame 0. Temporary timers around the two buffer initializations and
bind group creation showed 28 separate viewport allocations per frame before
the selection change and 29 afterward. Their combined viewport initialization
time alone had a warm median of 0.231 ms in that diagnostic run.

The adapter now puts the 16-byte viewport at the start of each immutable
instance buffer when the binding limit permits. This removes one buffer
creation per draw here. Gradient batches also write directly into the mapped
buffer. This HUD had no gradient words, so it measures the viewport change.

For the comparison, build the default Slug stage test as above on each
revision. Run the two optimized test executables in five pairs, alternating
which runs first, starting with the baseline. Each process runs only
`profile_embedded_hud_stages --ignored --nocapture --test-threads=1` on
Metal at 1920×1080 with the same frozen scene and frame 61 mutation. The
table uses the uninstrumented executables. Cold and mutation columns are
medians of five frames each. Warm columns pool both unchanged phases across
the five runs (600 frames per build, nearest-rank p95). Times are in ms.

| Stage | Cold | Warm median | Warm p95 | Mutation |
| --- | ---: | ---: | ---: | ---: |
| UI CPU, baseline | 1.870 | 1.436 | 2.678 | 1.436 |
| UI CPU, shared buffer | 1.402 | 1.059 | 1.978 | 1.241 |
| Slug preparation, baseline | 0.906 | 0.912 | 1.764 | 0.923 |
| Slug preparation, shared buffer | 0.679 | 0.573 | 1.047 | 0.774 |
| HUD GPU, baseline | 0.273 | 0.265 | 0.295 | 0.248 |
| HUD GPU, shared buffer | 0.276 | 0.265 | 0.297 | 0.265 |

Warm median preparation fell in all five pairs. Other builds were active on
this machine. Timing varied substantially, including a 54.885 ms optimized
CPU outlier. Warm UI CPU exceeded 1 ms in 450 baseline and 341 optimized
frames. The largest optimized HUD GPU sample was 0.385 ms.

All logged byte counters matched frame for frame. Slug draw allocation was
26,096 bytes before selection and 26,112 afterward. The 458,752-byte arena
received 113,292 bytes on the cold frame. Total geometry initialization and
upload was 201,108 bytes cold and 87,816 thereafter. Peak frame-accounted UI
memory was 572,728 bytes for the timed fixture.

A separate disposable build added Metal readback after timing for frames 0,
1, 61 and 62. All 12 full 1080p BGRA comparisons matched byte for byte
across revisions, covering the original clear, a transparent clear, and a
transparent clear with the HUD clipped to a 690×400 rectangle at (612, 330)
with radius 52. Each scene changed at frame 61 and was stable within each
selection. All frame byte counters matched across revisions, including the
clipped case (574,360 bytes peak). The 64×64 regression also compares
overlapping translucent glyphs submitted out of order with shared and
separate viewport bindings. Run it with
`cargo test --locked -p mikui-wgpu --features slug,gpu-tests --test slug_draw_gpu`.

The CPU goal remains open, as do complete residency, sustained live workload
and representative 8 GB macOS and Windows measurements.

## Sharing Slug draw storage across commands, 2026-12-14

We compared landed viewport packing at `cba3d02f` (#1086) with the shared
draw buffer change described here applied to that revision. Both builds
include the bitmap triangle cache from #1080.

The embedded renderer repacks placements each frame. Solid runs from one
arena generation share immutable storage up to 64 KiB of glyph records
and the device binding limit. Each command keeps its own instance range,
scissor, mask and position in painter order. Coverage-only border records
use rebased indices and never become draw instances. Gradients, transient
geometry and unmasked stroke batches keep their separate preparations.
A larger individual run still follows the original binding rules. Slug
preparation time includes finalizing the shared buffer and bind group.

### Paired 1080p Metal runs

We built both locked release test executables per revision as above on
the Mac Studio (M4 Max, 36 GiB, macOS 15.7.3, Homebrew Rust 1.100.1).
Each of five rounds ran a Slug pair then a bitmap pair, starting with the
baseline in odd rounds and reversing order in even rounds. Each fresh
process ran the 122-frame QuitConfirm sequence on a 1920×1080 Metal
target. Other builds were active on this machine.

Times are in milliseconds. Cold and mutation columns cover five frames
each. Warm columns pool 600 unchanged frames across both selections per
build and lane. Nearest-rank p95 is the 570th warm sample and the maximum
of the five cold samples. The stage validator checked all 2,440 frames,
including the GPU timestamps and byte sums. These runs used the original
fixture without extra timers or pixel readback.

| Stage | Cold median | Cold p95 | Warm median | Warm p95 | Mutation median |
| --- | ---: | ---: | ---: | ---: | ---: |
| Slug UI CPU, baseline | 1.741 | 4.121 | 1.056 | 1.472 | 1.097 |
| Slug UI CPU, shared | 1.690 | 2.204 | 0.557 | 0.915 | 0.637 |
| Slug preparation, baseline | 0.763 | 1.819 | 0.576 | 0.800 | 0.614 |
| Slug preparation, shared | 0.797 | 1.269 | 0.074 | 0.167 | 0.108 |
| Slug HUD GPU, baseline | 0.258 | 0.272 | 0.264 | 0.297 | 0.265 |
| Slug HUD GPU, shared | 0.270 | 0.420 | 0.263 | 0.296 | 0.265 |
| Bitmap UI CPU, baseline | 1.488 | 1.689 | 0.123 | 0.202 | 2.289 |
| Bitmap UI CPU, shared build | 1.503 | 2.922 | 0.119 | 0.203 | 1.953 |
| Bitmap HUD GPU, baseline | 0.325 | 0.530 | 0.287 | 0.296 | 0.289 |
| Bitmap HUD GPU, shared build | 0.323 | 0.530 | 0.287 | 0.295 | 0.286 |

Warm Slug preparation and UI CPU medians fell in all five pairs. Warm
Slug CPU exceeded 1 ms in 360 baseline frames and 22 shared frames, with
maxima of 68.178 and 3.201 ms. Both builds exceeded 1 ms on every cold
frame in both lanes, every bitmap mutation and one warm bitmap frame.
One cold bitmap GPU frame per build exceeded 0.5 ms. All other measured
HUD passes stayed within that GPU budget. The bitmap lane does not use
the changed Slug path.

### Three-overlay cross-check

We also ran `tests::profile_embedded_hud_geometry` with the same four
executables in three alternating pairs per lane. This fixture starts a
new renderer for each overlay, measures scene build plus UI encode and
leaves selection unchanged. The [geometry validator](../summarize.py)
checked 2,196 frames. Each cell gives **baseline → shared build** in ms
for three cold or 180 warm frames per overlay, build and lane. GPU p95
uses the HUD pass timestamps.

| Lane and overlay | Cold CPU median | Warm CPU p95 | Cold GPU median | Warm GPU p95 |
| --- | ---: | ---: | ---: | ---: |
| Slug Open | 1.525 → 1.278 | 5.454 → 2.320 | 0.187 → 0.183 | 0.207 → 0.211 |
| Slug Settings | 1.374 → 1.139 | 7.439 → 1.952 | 0.182 → 0.203 | 0.209 → 0.206 |
| Slug QuitConfirm | 2.218 → 1.157 | 3.806 → 1.661 | 0.257 → 0.266 | 0.294 → 0.292 |
| Bitmap Open | 1.404 → 1.316 | 0.215 → 0.241 | 0.251 → 0.256 | 0.236 → 0.236 |
| Bitmap Settings | 2.028 → 3.003 | 0.190 → 0.318 | 0.264 → 0.259 | 0.261 → 0.263 |
| Bitmap QuitConfirm | 3.082 → 1.513 | 0.273 → 0.886 | 0.307 → 0.305 | 0.298 → 0.301 |

All three Slug warm CPU p95s still exceeded 1 ms in this cross-check.
The shared build exceeded 1 ms in 64 of 540 warm Slug frames and 11 of
540 warm bitmap frames. Every cold CPU sample missed on both builds.
All GPU samples met 0.5 ms. Builds were concurrent with this capture too.
The CPU tails varied even for unchanged bitmap code, so these two
experiments cannot establish a sustained budget.

### Work repeated on unchanged frames

We added temporary CPU timers in disposable copies of both revisions
and ran one more process per build and lane. The table shows medians
and nearest-rank p95 of per-frame totals in milliseconds over the 120
unchanged Slug frames. Logging between calls and concurrent builds can
affect these timings. Compare operation counts directly and use the
uninstrumented runs above for the budget.

| Operation | Baseline median | Baseline p95 | Shared median | Shared p95 |
| --- | ---: | ---: | ---: | ---: |
| Triangle tessellation | 0.024 | 0.045 | 0.027 | 0.046 |
| Triangle vertex packing | 0.020 | 0.041 | 0.030 | 0.042 |
| Triangle buffer initialization | 0.057 | 0.219 | 0.136 | 0.633 |
| Slug placement packing (`Batch::pack`) | 0.015 | 0.033 | 0.016 | 0.030 |
| Slug draw buffer creation through unmap | 0.278 | 0.658 | 0.031 | 0.117 |
| Slug draw bind group creation | 0.069 | 0.212 | 0.009 | 0.014 |

Both Slug builds packed 28 runs before the selection change and 29
afterward. The baseline created one draw buffer and bind group per run.
The shared build created one of each per frame. Both still tessellated
and packed eight or nine triangle runs and initialized three nonempty
triangle buffers per frame. Bitmap replay skipped all three triangle
operations on every unchanged frame. [#303](https://github.com/mikbry/ui/issues/303)
tracks geometry reuse separately.

### Allocation and upload accounting

In the stage fixture, Slug draw allocations fell from 26,096 bytes before
selection and 26,112 afterward to 25,664 in both phases. Removing 27 or 28
viewport headers accounts for the difference. Fresh buffers totaled 113,480 bytes
per shared frame. Only draw allocation and its two enclosing totals
changed. The 458,752-byte Slug arena received 113,292 bytes cold and zero
thereafter. Total geometry initialization and upload stayed at 201,108
bytes cold and 87,816 afterward.

Every bitmap byte counter matched across revisions. Cold and mutation
frames initialized 3,851,400 bytes each. Warm frames reused 3,850,176
triangle bytes and initialized only 1,224 shadow bytes.

Peak frame-accounted Slug memory fell from 572,728 to 572,280 bytes in
the stage fixture. In the three-overlay profile, Settings had the highest
Slug total (574,656 → 574,256 bytes). Bitmap peaked at 3,851,448 bytes on
QuitConfirm in both builds and both profiles. These totals count each
referenced allocation once, including the 48-byte empty mask.
They exclude the 8,294,400-byte host target,
pipeline and driver allocations, padding and other frames in flight.
The 64 MB total residency ceiling remains unverified.

Separate readback builds compared frames 0, 1, 61 and 62 on both revisions
using the original, transparent and rounded-clip variants above. All 24
full-frame BGRA comparisons matched byte for byte between revisions
within each text lane. The focused Metal tests exercise interleaved
triangles, border coverage, masks, binding and staging limits, and
out-of-order submission. Both text lanes passed all nine host 4× MSAA
resolve cases and all 16 retained resize, DPI and UI scale cases.
Representative 8 GB macOS and Windows measurements and sustained live
workloads remain open under #230.
