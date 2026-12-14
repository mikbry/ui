# Large-radius host backdrop downsample study (#250 after #716 and #734)

This compares an isolated half-resolution candidate with the shipped
full-resolution path at public baseline `1d05d747`. It uses #734's immutable
host-snapshot semantics. The candidate is compiled only inside the
`gpu-tests` test module: it is not a production tier or a new public option.
The existing render/backdrop API, default intermediate format, theme and host
HUD paths are unchanged. #250 remains open.

The subsequent [selective full-resolution study](selective-study.md) evaluates
one different option against these same controls and thresholds. The original
half-resolution implementation and saved measurements remain available.

## Measured result and threshold decision (2026-12-12)

**Keep the full-resolution production path.** The candidate improves large
viewport GPU timings, but no tested radius/size threshold satisfies the
quality limits across content and coverage. Radius alone also does not
produce a monotonic quality improvement. This is measured evidence against
promoting this particular reduction filter/kernel combination, not a
rejection of all downsample algorithms. The study advances public
[#250](https://github.com/mikbry/ui/issues/250) after
[#716](https://github.com/mikbry/ui/pull/716) and
[#734](https://github.com/mikbry/ui/pull/734) without changing their API.

Quality acceptance counts, combining both large extents (1080p/4K),
four contents and three layouts, requiring every applicable region to pass:

| Physical radius | Metal passing / 24 | Lavapipe passing / 24 |
| --- | --- | --- |
| 16 | 8 | 8 |
| 32 | 11 | 10 |
| 64 | 15 | 15 |
| 128 | 10 | 10 |

Both feature lanes produce identical quality metrics within each adapter. The borderline
4K/full-pane alpha-source case at radius 32 has covered/interior RGBA p99 of
4 bytes on Metal and 5 on Lavapipe, crossing the declared limit. Its covered
MAE is 0.569 versus 0.579 bytes. This is additional evidence against treating
a local threshold with little margin as portable. Both adapters reject an
automatic threshold for this candidate.

At radius 128 on Metal, worst errors across the six large-extent/layout cases per
content are below. Errors are linear premultiplied byte differences relative
to the full-resolution reference; maximum 77 means 77/255 in one channel.

| Content | Covered MAE | Pane-edge p99 | Covered max | Alpha max | Passing cases / 6 |
| --- | --- | --- | --- | --- | --- |
| scene | 0.634 | 21 | 36 | 0 | 4 |
| grid | 12.808 | 77 | 77 | 0 | 0 |
| alpha | 0.282 | 3 | 7 | 7 | 6 |
| edge | 0.402 | 8 | 23 | 0 | 0 |

Outside-coverage mismatch count is zero throughout the quality matrix. The
semantic checks additionally preserve a nonzero host clear outside panes.
The low average errors on scene/edge content would conceal local errors if
pane boundaries and maxima were not reported separately. Periodic-grid
results expose the sparse reference kernel's phase dependence: wider tap
spacing can repeatedly hit the same checker phase. Filtering/reconstruction
changes that response, so a larger radius does not guarantee closer output.
A dense or perceptual reference and alternative reduction filters would be
separate experiments, rather than a silent change to this comparison.

Three release runs on Apple M4 Max / Metal, timestamp period 1 ns. Entries
below are the range across runs of each run's warm statistic, in milliseconds,
for the generated scene source. Both algorithms use identical coverage:

| Physical target | Radius / layout | Full GPU median | Half GPU median | Full GPU p95 | Half GPU p95 |
| --- | --- | --- | --- | --- | --- |
| 640×360 | 128 / full | 0.068–0.068 | 0.057–0.058 | 0.077–0.079 | 0.060–0.146 |
| 640×360 | 128 / quarter | 0.052–0.053 | 0.056–0.057 | 0.060–0.061 | 0.057–0.187 |
| 1920×1080 | 16 / full | 0.381–0.382 | 0.158–0.159 | 0.388–0.434 | 0.160–0.197 |
| 1920×1080 | 128 / full | 0.381–0.382 | 0.159–0.159 | 0.390–0.440 | 0.160–0.169 |
| 1920×1080 | 128 / quarter | 0.249–0.250 | 0.139–0.141 | 0.257–0.298 | 0.146–0.161 |
| 1920×1080 | 128 / overlap | 0.491–0.494 | 0.274–0.276 | 0.536–0.571 | 0.281–0.344 |
| 3840×2160 | 16 / full | 1.445–1.452 | 0.507–0.512 | 1.495–1.534 | 0.518–0.707 |
| 3840×2160 | 128 / full | 1.446–1.449 | 0.507–0.511 | 1.503–1.541 | 0.516–0.590 |
| 3840×2160 | 128 / quarter | 0.495–0.910 | 0.237–0.436 | 0.911–0.993 | 0.438–0.502 |
| 3840×2160 | 128 / overlap | 0.919–0.956 | 0.447–0.450 | 1.836–1.852 | 0.864–0.870 |

At full 4K/radius 128, GPU warm median falls by about 65% (1.446–1.449 ms to
0.507–0.511 ms), and p95 also improves. In that case the reference/candidate
CPU encode p95 ranges are 0.032–0.056 / 0.031–0.073 ms, while submit/wait p95
ranges are 1.708–1.966 / 0.839–1.038 ms. CPU setup is separately
107–122 / 128–142 ms, excluding source/output allocation, and is not included
in those frame intervals. First-use GPU values and every raw interval are
retained in the artifacts.

The 640×360 full-pane median gain is below the chosen 20% limit; the quarter
pane's median is slower. At 4K all 72 content/radius/layout/run comparisons
meet the GPU timing limit. At 1080p, 67/72 do; three failures are radius-128
alpha cases whose p95 ratios are 0.842, 1.053 and 0.892 despite median ratios
around 0.42–0.57. The other two failures are radius-16 alpha tails. Thus the
all-run performance gate does not independently justify a blanket 1080p
threshold either. Empty controls, alpha sources, paired ratios, CPU times
and all first-use values are included in the full JSON.

As in #716, 4K quarter-pane warm medians vary by nearly twofold across runs;
overlap medians are roughly half their p95s within each run. Alternating
algorithms reduces ordering bias but does not control GPU frequency or scheduling. The fixed tap count
explains the similar radius-16 and radius-128 reference timings. The result
supports investigating large-*dimension* savings, not a demonstrated
radius-specific performance cliff or a portable frame budget.

A successful experiment test means the complete matrix was collected and
coverage checks passed. It does **not** mean every compatibility/timing limit
passed; the JSON includes explicit per-region and per-case decision flags.

## Candidate and reference

The reference calls the existing private `BackdropBlur::composite`, the same
implementation used by `EmbeddedRenderer::render_into_with_backdrop`. It
runs one full-frame horizontal pass and a pane-limited vertical/tint pass.
Both use the shipped nine-tap kernel. The source is independent of the
destination, and every pane samples the same source.

The [test-only candidate](../../../crates/wgpu/src/render/downsample_study.rs)
uses four passes per pane:

1. Reduce the full source to `ceil(width/2) × ceil(height/2)` with bilinear
   sampling. At even extents this is a 2×2 box average. Odd extents use full
   normalized UV mapping, not a crop or a padded extent treated as the source.
2. Run the existing horizontal nine-tap shader at that resolution.
3. Run matching vertical taps into another reduced texture.
4. Bilinearly reconstruct into the original full-resolution rounded polygon,
   apply the same premultiplied tint-over equation and rounded clip test,
   and replace covered destination pixels with blending disabled.

The [additional WGSL](../../../crates/wgpu/src/render/backdrop_reduced.wgsl)
is appended to the shipped shader, sharing its weights, UV conventions and
clip functions. Normalized tap offsets still derive from the original
physical extent and physical blur radius. In particular, halving sigma would
also change the shipped kernel's *index-based* weights; this experiment
preserves those weights as well as tap positions. This is a single reduction
level, not a dual-Kawase pyramid or a dense Gaussian reference.

All scratch textures retain the output format. The quantitative comparison
uses RGBA8 linear UNORM; it adds no float/sRGB format recommendation. The
candidate adds quantization and filtering stages, even though its format is
unchanged. Its three reduced textures require 6,220,804 logical bytes at
1080p and 24,883,204 at 4K (including the shared helper's unused 1×1 scratch),
versus 8,294,400 and 33,177,600 for the reference. These are resource sizes for
each algorithm, not measured allocation/residency. The comparison harness
retains both algorithms; source/output, transient buffers, pipelines, driver
overhead and in-flight allocations are additional.

## Quality method and decision limits

The exact same deterministic source bytes, physical radius, tint, pane
geometry and destination initialization are used for each pair. The matrix
has 192 cases per adapter/feature-lane run:

- Physical extents: 127×73 (odd-size stress), 640×360, 1920×1080, 3840×2160.
- Logical radii at DPR 1: 16, 32, 64, 128 px.
- Source content: a generated sky/ground scene with silhouettes, a light disk
  and one-pixel HUD-like strokes; an 8 px red/blue grid; the generated scene
  with spatially varying premultiplied alpha, including transparent pixels;
  and a hard color edge with one-pixel horizontal/vertical impulses.
- Coverage: full target with rounded corners; an inset quarter-area pane;
  and two ordered, overlapping quarter-area panes with different tints.

These are reproducible scene-like and adversarial fixtures, not a game-frame
capture, a photograph or a perceptual user study. The full-resolution
nine-tap result is a **compatibility reference**, not an ideal blur oracle.
Its sparse, radius-dependent sampling can alias periodic input; differences
from it are not automatically proof that the candidate looks worse.

Readbacks report linear premultiplied RGBA byte MAE, RMSE, nearest-rank p99
absolute error and maximum error. Alpha is also reported independently.
The coverage oracle uses the reference's actual rasterized polygon with an
opaque marker, independent of source colors. Regions are all covered pixels,
a four-physical-pixel cardinal-neighbor band inside the pane/ownership boundary (including
rounded corners and screen edges), the remaining interior, and the exact
intersection of overlapping panes. Regions are not whole-frame averages
that dilute errors with uncovered pixels. Pixels outside coverage must match
exactly. Region metrics count channels; alpha metrics count pixels.

The chosen engineering acceptance limits are MAE ≤ 1 byte, p99 ≤ 4 bytes,
maximum ≤ 16 bytes **in every applicable region**, with exact outside
coverage. They are explicit compatibility tolerances, not perceptual JNDs.
They were specified before collecting the full-size quality results. A
radius/size threshold would require all tested content and layouts at that
radius and larger to satisfy these limits, plus the timing limit below.

A separate ordinary GPU regression checks constant premultiplied source
colors against an independent linear tint-over/color-transfer oracle;
source freshness across frames; two ordered panes sampling the original
snapshot; untouched nonzero host pixels outside rounded panes; exact rounded
clip coverage; sharp subsequent foreground UI; DPR 1/2 physical equivalence;
and even/odd extents with linear and sRGB targets. Existing #734 API tests
retain the broader format/validation/resize/shadow/ordering contract.

## Timing method

Three independent release processes record one first-use and 30 warm samples
per algorithm/case. At 1080p and 4K the matrix covers both scene and alpha
sources, all four radii and all three layouts, plus an empty marker control
per extent. A small 640×360 radius-128 scene case supplies full/quarter and
empty crossover controls. This is 53 paired cases, 3,286 intervals per run.
Algorithm order alternates each frame. Resources are reused within a case;
new resources/pipelines are constructed for each case. Driver/process caches
are not reset, so first-use is not a cold device/driver measurement.

GPU query 0 is written at the first actual pass beginning and query 1 at the
last actual composite end. For overlap this spans **both** panes and all
intervening passes; it is not the final pane alone or a sum with gaps omitted.
Only test builds gain configurable endpoint indices in the existing timing
hook. The empty control uses two empty passes, without control subtraction.

CPU encode time, GPU pass time, submit/wait completion and CPU pipeline/scratch
setup are separate measurements. Setup excludes source/output allocation;
the candidate setup also constructs the reusable baseline helper pipelines.
Source generation/upload and destination clear complete before measurement.
Encoder finishing/submission and waiting are included in submit/wait, while
query resolution/readback happen in a later submission, outside all reported
intervals. Each sample submits and waits. These are offscreen pass costs,
not pipelined frame throughput, present latency or a complete host frame.
Timing destinations have only `RENDER_ATTACHMENT`, with no sampling or copy
usage. The quality oracle uses a separate `COPY_SRC` readback submission.

The performance acceptance limit is at least 20% lower warm GPU median **and**
p95 for every applicable run/content/layout at a proposed threshold. CPU
encoding and completion are reported separately and are not GPU speedup
proxies. Nearest-rank p95s use 30 warm samples; paired GPU ratios are retained
alongside ratios of per-algorithm statistics.

## Reproduction and artifacts

The test selects exact Metal on macOS and exact Vulkan elsewhere, prints the
adapter identity, and fails on unavailable adapters or timestamps. Pin the
Vulkan ICD to Lavapipe when reproducing software coverage. Do not compare
Lavapipe CPU rasterization timings with Apple hardware budgets.

```sh
cargo test --locked -p mikui-wgpu --features gpu-tests --lib render::backdrop:: -- --nocapture --test-threads=1
cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests --lib render::backdrop:: -- --nocapture --test-threads=1
cargo test --release --locked -p mikui-wgpu --features gpu-tests --lib compare_downsample_quality -- --ignored --nocapture --test-threads=1 > quality.log 2>&1
for run in 1 2 3; do
  cargo test --release --locked -p mikui-wgpu --features gpu-tests --lib profile_downsample_host_glass -- --ignored --nocapture --test-threads=1 > "timing-$run.log" 2>&1
done
python3 docs/studies/embedded-glass-250/summarize-downsample.py --output target/downsample-reproduced quality.log timing-1.log timing-2.log timing-3.log
```

The [normalizer](summarize-downsample.py) rejects incomplete/duplicate matrices,
missing/duplicate frames, unsuccessful experiments, changed quality limits,
incorrect alternating order, invalid GPU intervals and incorrect scratch
accounting. It preserves all samples in [the archived raw artifact](https://github.com/mikbry/ui/blob/ebf7fa6acc1fea1c1aeffb9cee30d3f72e02c5b4/docs/studies/embedded-glass-250/downsample-raw.json.gz)
and produces [downsample-summary.json](downsample-summary.json) with region metrics, cold/warm timing summaries and
explicit decision flags. The summary records the SHA-256 of the decompressed
raw JSON. No build paths or nonpublic refs are needed to reproduce this study.
The saved artifacts contain 768 quality cases (192 per adapter/feature-lane
combination) and 9,858 Metal timing intervals. The
[validation manifest](downsample-validation.json) records commands, result
totals, source/log hashes and the separate pre-existing Clippy failures.

Regenerate the summary from the archived raw measurements without GPU access:

```sh
mkdir -p target/embedded-glass-250
git show ebf7fa6acc1fea1c1aeffb9cee30d3f72e02c5b4:docs/studies/embedded-glass-250/downsample-raw.json.gz > target/embedded-glass-250/downsample-raw.json.gz
python3 docs/studies/embedded-glass-250/summarize-downsample.py --from-raw target/embedded-glass-250/downsample-raw.json.gz --output target/downsample-reproduced
```

Local verification reproduced both artifacts byte-for-byte from the raw gzip,
checked its decompressed SHA-256, and rejected deliberately missing/duplicate
frames and quality cases, inverted timestamps, incorrect phase/scratch values,
changed limits, incorrect quality pass labels and outside-coverage changes.

## Platform limits

Metal is real Apple hardware but offscreen. Lavapipe is CPU software Vulkan;
it supplies portability/validation evidence, not physical GPU timing.
Frequency, scheduler load, thermal state and power were not controlled.
The generated inputs, one reduction level, one storage format and sparse
reference do not establish an optimum blur kernel or an automatic threshold
for arbitrary games, GPUs or pane sizes. No live window/presentation, discrete
GPU, Windows, mobile, HDR/float, host MSAA blur output, browser timing or
end-to-end application frame budget is measured by this candidate study.
Existing MSAA/transform/halo tests cover production regressions; the candidate
itself is bounded to single-sample, axis-aligned snapshot panes and rounded
clipping, and is not promoted into those other paths.

## Local validation

The equipped macOS host used stable Rust 1.100.1 and the Command Line Tools
SDK, two build jobs, disabled incremental compilation, writable temporary and
target directories, and the shared preflight lock. GPU profiling was serialized
with that lock. The completed normal gates passed:

- Workspace tests: 3,283 passes, zero failures, ten existing ignored tests;
  all-target build and strict all-target Clippy. The mutually exclusive console,
  web and native showcases and macOS Python were excluded from the aggregate.
- Separate console/web/native showcase tests, all-target builds and strict
  all-target Clippy. Native showcase's canonical fixture test passed.
- Separate default Python tests, all-target build and strict all-target Clippy.
  The default test configuration runs no interpreter/parity cases; no Python
  parity claim is made.
- No-default WGPU tests: 1,273 passes, zero failures, four existing ignored
  tests; all-target build and strict all-target Clippy.
- Exact Apple M4 Max / Metal focused backdrop suite in both Slug and bitmap
  lanes: 20 tests passed per run, with only the three explicit experiments
  ignored. This includes the new candidate semantics and the existing public
  snapshot, format, freshness, ordering, placement, halo and MSAA regressions.
- WGPU wasm builds with Slug enabled and disabled.
- Exact Vulkan / Lavapipe focused backdrop suite with the validation-layer
  environment enabled in
  both Slug and bitmap lanes: 20 tests passed per run, with only the three
  explicit experiments ignored. Adapter: llvmpipe LLVM 15.0.6, Mesa 22.3.6.
- The complete 192-case release quality comparison passed collection and
  exact outside-coverage checks on Metal and Lavapipe in each feature lane, separately
  from the failed per-case compatibility decision flags. No software Vulkan
  timing is used to infer hardware performance.

Supplemental strict all-target Clippy with `gpu-tests` enabled fails on the
same pre-existing unused pipeline helpers and constant-size chunk diagnostics
recorded by #716/#734: four non-test-library diagnostics in both lanes, plus
18 library-test diagnostics with Slug and ten without. No diagnostic points
at the candidate or its shader/probe code. No lint allowance or unrelated
renderer/capture change was added to force this supplemental gate to pass.
The ordinary workspace and no-default strict Clippy gates above passed.

The full workspace checks can be reproduced with the aggregate/isolated
commands in the [original validation record](README.md#validation-record),
including `--all-targets` for each separate build/Clippy invocation. The
focused checks and experiment commands are listed above.
