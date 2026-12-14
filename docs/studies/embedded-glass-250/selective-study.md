# Selective exact full-resolution host blur (#250 after #734 and #757)

This test-only experiment preserves the shipped full-resolution nine-tap
kernel and limits horizontal shading to the final pane's sampling footprint.
It uses the existing paired blur-tier benchmark, including its original
fixtures, coverage oracle, thresholds, empty controls and timing intervals.
The public baseline is [`83c10ee0`](https://github.com/mikbry/ui/commit/83c10ee0).
No production routing, public API, format or threshold changes are proposed.
The independent #464 canvas color study is outside this experiment.

The candidate matches all 768 quality cases exactly. Partial-pane warm GPU
medians improve substantially, but full-screen controls and six partial-pane
p95 comparisons fail the original performance gate. Keep this option
test-only and retain production routing and thresholds.

## Why this option

The [#757 measurements](downsample-study.md) were inspected before choosing
this technique. At radius 128 the half-resolution candidate's worst covered
error on the periodic grid was 77 bytes, with covered MAE 12.808 bytes and no
passing large grid cases. Scene and hard-edge failures also reached maxima
of 36 and 23 bytes. All outside-coverage counts were zero: the problem was
the filtered signal inside the panes, rather than geometry leakage.

The compatibility reference has nine widely spaced taps per axis. In
particular, increasing radius changes the phase response to the 8 px grid;
lowpass reduction and wider reconstruction cannot be assumed to reproduce
that sparse response. Instead of tuning another approximation against the
same fixtures, this bounded option selectively computes the exact separable
result where it can be consumed. It retains all source frequencies and
requires no scene-content classifier, readback or exact/approximate blend.

## Candidate and unchanged controls

`selective-full-resolution-halo-v1` reuses `BackdropBlur::composite` and both
shipped shaders. A private hook exists only under `cfg(all(test,
feature = "gpu-tests"))`; it defaults off for every baseline and other test.
The candidate enables that hook on its own full-size `BackdropBlur`.
The horizontal pass keeps its full-size viewport and scratch texture and
adds a scissor rectangle:

- x: pane's physical bounding interval, extended by two pixels;
- y: pane's physical bounding interval, extended by `4 * max(sigma/4, 1) + 2`
  pixels, where `sigma = max(radius * DPR / 2, 0.0001)`;
- each bound is rounded outward and clamped to the target.

Vertical taps can only consume horizontal results within that y halo. The
two-pixel guard covers bilinear support, fractional bounds and UV roundoff.
Horizontal taps still read the entire immutable host source: the x bound
restricts output work, not the source footprint. The final vertical/tint pass,
rounded polygon, clip mask, clamp-to-edge sampling, quantization and physical
UVs are unchanged. Each overlapping pane independently reads the original
snapshot and clears/writes its scratch before compositing. The full scratch
clear/store is retained; no allocation or bandwidth reduction is assumed.

At radius 128 the quarter pane's horizontal scissor shades 647,808 pixels at
1080p (31.24% of the target), and 2,331,888 at 4K (28.11%). Full-screen panes
retain the full horizontal pass, supplying a same-work control. Both
algorithms retain one full-size four-byte scratch: 8,294,400 logical bytes at
1080p and 33,177,600 at 4K. These are texture sizes, not measured residency;
source, output, transient buffers and driver overhead are additional.

The original half-resolution implementation and experiment entry points are
retained. Shared harness functions now accept the candidate identity. The
normalizer accepts the new identity and checks its full-size scratch
accounting; original artifact names and default behavior remain unchanged.
The original raw and summary files regenerate byte-for-byte.

The original quality matrix remains 192 cases per adapter/feature lane:
127×73, 640×360, 1920×1080 and 3840×2160; radii 16/32/64/128 at DPR 1;
scene/grid/premultiplied-alpha/edge sources; full/quarter/ordered-overlap
layouts. Every covered, four-pixel pane-edge, interior, overlap and alpha
region must have MAE ≤ 1 byte, p99 ≤ 4 and max ≤ 16, with exact outside
coverage. These are compatibility tolerances, not perceptual limits.

Timing retains the original 53 paired cases, one first-use plus 30 warm
samples, alternating algorithm order, separate setup/encode/submit-wait/GPU
measurements, and exact first-actual-pass to last-composite timestamp span
across both panes. It includes all original 1080p/4K scene and alpha cases,
all radii/layouts, empty markers and 640×360 crossover controls. Destinations
have only `RENDER_ATTACHMENT` usage. Source upload, destination initialization
and query readback are outside the measured interval. The original timing
limit requires at least 20% lower warm GPU median **and p95**, for every
applicable run/content/layout at a proposed threshold, without subtracting
controls. Passing a collection test does not imply passing that decision.

## Measured quality (2026-12-12)

All 768 cases pass the original limits, with **zero byte error**, rather
than merely remaining within tolerance. MAE, RMSE, p99 and max are zero in
every covered, edge, interior, overlap and alpha region; outside-coverage
mismatches are zero. The result holds independently on Apple M4 Max / Metal
and llvmpipe LLVM 15.0.6 / Mesa 22.3.6 / Vulkan, with Slug enabled and disabled.

| Adapter | Feature lane | Quality cases | Passing | Worst byte error |
| --- | --- | --- | --- | --- |
| Metal | Slug | 192 | 192 | 0 |
| Metal | bitmap | 192 | 192 | 0 |
| Lavapipe | Slug | 192 | 192 | 0 |
| Lavapipe | bitmap | 192 | 192 | 0 |

Both adapters also pass the focused backdrop suite in both lanes: 22 tests,
zero failures, five explicit experiments ignored per invocation. These retain
the original half-resolution semantics and #734 production regressions and
add two selective regressions. One reuses the independent tint/alpha,
sRGB/linear, nonzero outside-host pixels, rounded clipping, source freshness,
ordered panes, sharp foreground and DPR 1/2 checks. The other requires exact
whole-image agreement for 72 additional fractional/screen-edge pane cases
per adapter/lane, covering all four sources, DPR 1/1.5/2, odd/even extents,
physical radii 17/65/129 and offscreen pane origins. It also checks that
quarter panes restrict horizontal work and full panes retain the full-target
control. These additional cases do not replace any original quality cases.

## Measured Metal timing and decision

Three independent release processes retain 9,858 timestamp intervals on Apple
M4 Max / Metal (timestamp period 1 ns). The table shows the range across runs
of each run's warm statistic, in milliseconds, for the scene source. Alpha
sources, all four radii, empty controls, paired ratios, first-use values and
every CPU/setup/completion interval remain in the
[archived raw artifact](https://github.com/mikbry/ui/blob/4313e136f168654e256a821249bb0e732dc00eb3/docs/studies/embedded-glass-250/selective-raw.json.gz) and
[normalized summary](selective-summary.json).

| Physical target | Radius / layout | Full GPU median | Selective GPU median | Full GPU p95 | Selective GPU p95 |
| --- | --- | --- | --- | --- | --- |
| 640×360 | 128 / full | 0.067–0.068 | 0.067–0.068 | 0.069–0.096 | 0.069–0.089 |
| 640×360 | 128 / quarter | 0.052–0.053 | 0.045–0.046 | 0.053–0.218 | 0.047–0.110 |
| 1920×1080 | 64 / full | 0.381–0.382 | 0.381–0.381 | 0.384–0.390 | 0.383–0.389 |
| 1920×1080 | 64 / quarter | 0.249–0.249 | 0.134–0.135 | 0.252–0.253 | 0.138–0.139 |
| 1920×1080 | 64 / overlap | 0.489–0.491 | 0.260–0.262 | 0.496–0.497 | 0.271–0.275 |
| 1920×1080 | 128 / full | 0.381–0.381 | 0.381–0.381 | 0.383–0.385 | 0.385–0.385 |
| 1920×1080 | 128 / quarter | 0.249–0.249 | 0.140–0.141 | 0.252–0.252 | 0.144–0.152 |
| 1920×1080 | 128 / overlap | 0.490–0.491 | 0.273–0.275 | 0.495–0.501 | 0.281–0.290 |
| 3840×2160 | 64 / full | 0.735–1.451 | 0.736–1.451 | 1.445–1.457 | 1.445–1.456 |
| 3840×2160 | 64 / quarter | 0.906–0.909 | 0.440–0.442 | 0.910–0.915 | 0.445–0.449 |
| 3840×2160 | 64 / overlap | 0.917–1.805 | 0.452–0.878 | 1.798–1.812 | 0.881–0.885 |
| 3840×2160 | 128 / full | 0.740–1.454 | 0.741–1.454 | 1.448–1.459 | 1.446–1.460 |
| 3840×2160 | 128 / quarter | 0.908–0.909 | 0.449–0.451 | 0.910–0.916 | 0.452–0.938 |
| 3840×2160 | 128 / overlap | 0.915–1.804 | 0.458–0.896 | 1.804–1.811 | 0.897–0.903 |

At radius 128, the 1080p quarter-pane median improves by about 44%, and the
4K quarter-pane median improves by about 50%. Full-screen medians remain
essentially equal. The 640×360 quarter-pane median gain is only about 13–14%,
below the unchanged 20% limit; neither small control passes it.

Across all radii, sources and runs at each large extent, the original timing
gate passes 22/24 quarter and 21/24 overlap comparisons at 1080p, and 23/24
quarter and 24/24 overlap at 4K. Full coverage passes 0/24 at each large
extent. For just radii 64 and 128, partial coverage passes 45/48 comparisons:
1080p quarter 12/12 and overlap 10/12; 4K quarter 11/12 and overlap 12/12.
The six failing partial comparisons across the complete timing matrix are
retained below. Each passes the median requirement but fails p95; ratios are
candidate divided by baseline, with a required maximum of 0.8 for both.

| Run | Target | Content | Radius / layout | Median ratio | p95 ratio |
| --- | --- | --- | --- | --- | --- |
| 1 | 1920×1080 | alpha | 32 / quarter | 0.535 | 3.219 |
| 1 | 1920×1080 | alpha | 64 / overlap | 0.534 | 2.188 |
| 1 | 1920×1080 | alpha | 128 / overlap | 0.557 | 1.666 |
| 1 | 1920×1080 | scene | 32 / quarter | 0.530 | 1.225 |
| 1 | 3840×2160 | scene | 128 / quarter | 0.495 | 1.025 |
| 2 | 1920×1080 | scene | 16 / overlap | 0.524 | 0.815 |

The 4K/radius-128 scene quarter-pane candidate p95 reaches 0.938 ms in run 1,
versus 0.916 ms for the baseline, despite the approximately halved median.
The baseline p95s and every tail are kept; no runs or outliers were discarded.
With 30 warm intervals and nearest-rank p95, these tails are meaningful to
the declared gate even when medians are stable. The 4K full/overlap median
ranges also reveal roughly twofold variation within these offscreen runs.
Alternating pairs reduces order bias without controlling device scheduling,
frequency, power or thermal state.

For that same 4K/radius-128 scene quarter-pane case, baseline/candidate CPU
encode p95 ranges are 0.050–0.271 / 0.060–0.561 ms, and submit/wait p95 ranges
are 1.150–6.374 / 0.665–4.573 ms. CPU setup ranges are 53.182–144.022 /
0.653–2.246 ms, excluding source/output allocation. The baseline is always
constructed first; the second instance uses identical shaders/pipelines and
benefits from device pipeline caching. Setup is consequently order-dependent,
not an independent cold compilation speedup. Encoding and submit/wait values
are separate clocks and do not establish a CPU or host-frame throughput gain.

**Keep production routing unchanged.** Exact quality and substantial partial
pane median savings make this a useful bounded candidate for #250. No global
size/radius threshold satisfies the original every-content/every-layout
performance gate: full-screen work is unchanged, and several partial-pane
p95s fail. Even restricting consideration to large partial panes does not
make every sampled combination pass. This evidence does not justify relaxing
the gate, silently dropping tail samples, or promoting a production tier.
No automatic threshold is selected; #250 remains open. Lavapipe supplies
portability/quality validation here, without software timing budget claims.

## Reproduction

Use a disjoint target and two Cargo jobs. Native runs used stable Rust
1.100.1, the Command Line Tools SDK, `CARGO_INCREMENTAL=0`, and debug info
disabled in dev/test profiles. Release timing optimization is unchanged.
Exact commands, exit codes, test totals and log/source hashes are retained
in [selective-validation.json](selective-validation.json). Results contain
public source identifiers and normalized measurement records, without local
build paths, credentials or private refs.

```sh
export CARGO_TARGET_DIR="$PWD/target/selective-validation/native"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export DEVELOPER_DIR=/Library/Developer/CommandLineTools
export SDKROOT=/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk

cargo test --locked -p mikui-wgpu --features gpu-tests --lib render::backdrop:: -- --nocapture --test-threads=1
cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests --lib render::backdrop:: -- --nocapture --test-threads=1
cargo test --release --locked -p mikui-wgpu --features gpu-tests --lib compare_selective_quality -- --ignored --nocapture --test-threads=1 > metal-quality-slug.log 2>&1
cargo test --release --locked -p mikui-wgpu --no-default-features --features gpu-tests --lib compare_selective_quality -- --ignored --nocapture --test-threads=1 > metal-quality-bitmap.log 2>&1
for run in 1 2 3; do
  cargo test --release --locked -p mikui-wgpu --features gpu-tests --lib profile_selective_host_glass -- --ignored --nocapture --test-threads=1 > "metal-timing-$run.log" 2>&1
done
```

On Linux use a separate target, exact Vulkan/Lavapipe with the software ICD
pinned via `VK_ICD_FILENAMES`, and `VK_LAYER_KHRONOS_validation` enabled.
Run the same focused suites and quality experiment in both feature lanes.
Do not interpret software Vulkan timings as physical GPU performance.

```sh
python3 docs/studies/embedded-glass-250/summarize-downsample.py --candidate selective --output target/selective-reproduced metal-quality-slug.log metal-quality-bitmap.log vulkan.log metal-timing-1.log metal-timing-2.log metal-timing-3.log
mkdir -p target/embedded-glass-250
git show 4313e136f168654e256a821249bb0e732dc00eb3:docs/studies/embedded-glass-250/selective-raw.json.gz > target/embedded-glass-250/selective-raw.json.gz
git show ebf7fa6acc1fea1c1aeffb9cee30d3f72e02c5b4:docs/studies/embedded-glass-250/downsample-raw.json.gz > target/embedded-glass-250/downsample-raw.json.gz
python3 docs/studies/embedded-glass-250/summarize-downsample.py --candidate selective --from-raw target/embedded-glass-250/selective-raw.json.gz --output target/selective-reproduced
python3 docs/studies/embedded-glass-250/summarize-downsample.py --from-raw target/embedded-glass-250/downsample-raw.json.gz --output target/downsample-reproduced
cargo fmt --all -- --check
git diff --check
```

## Limits

Exact agreement preserves the shipped sparse kernel's phase response and
aliasing. It establishes compatibility with that reference; closeness to an
ideal dense Gaussian or a perceptual preference is not measured.

This experiment is bounded to single-sample, axis-aligned snapshot panes and
finite, visible rectangles. The test hook rejects transformed or per-axis
scaled coverage. It does not claim support for arbitrary transforms, host
MSAA output, browser timing, HDR/float formats, mobile/Windows/discrete GPUs,
window presentation or pipelined host frame throughput. The ordinary #734
regressions remain in the focused suites. Full-size scratch allocation and
clear/store costs remain even when fewer fragments are shaded. Larger radii
increase the necessary halo and can reduce savings. This technique offers
no structural full-screen savings and no demonstrated radius-specific cliff.

Real Metal is offscreen Apple hardware; Lavapipe is CPU software Vulkan.
Frequency, thermals, scheduler load and power are uncontrolled. Generated
fixtures do not establish perceptual superiority or a universal frame budget.

## Local validation

The full locked aggregate excludes the mutually exclusive console, web and
native showcases and macOS Python, then checks each separately. No global
`--all-features` workspace invocation unifies incompatible backends.

```sh
cargo test --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py
cargo build --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --all-targets
cargo clippy --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --no-deps
for package in console-showcase web-showcase native-showcase mikui-py; do
  cargo test --locked -p "$package"
  cargo build --locked -p "$package" --all-targets
  cargo clippy --locked -p "$package" --all-targets -- -D warnings
done
cargo test --locked -p mikui-wgpu --no-default-features
cargo build --locked -p mikui-wgpu --no-default-features --all-targets
cargo clippy --locked -p mikui-wgpu --no-default-features --all-targets -- -D warnings
```

Completed normal gates:

- Aggregate: 3,349 passing tests, zero failures, 13 existing ignored tests;
  all-target build, strict all-target Clippy and strict rustdoc pass.
- Isolated console/web/native showcases: tests, all-target builds and strict
  all-target Clippy pass, including native's canonical fixture test.
- Isolated Python: default tests/build/strict all-target Clippy pass. This
  configuration has no interpreter/parity tests; no Python parity claim.
- No-default WGPU: 1,304 passing tests, zero failures, six existing ignored;
  all-target build and strict all-target Clippy pass.
- Per-package compatible all-feature suites: core, runtime, text, web,
  console, vector2d and vector2d-wgpu tests, all-target builds and strict
  all-target Clippy pass. WGPU all-feature test compilation (`--no-run`)
  and all-target build pass.
- C console/web backend suites and bridge web/console/WGPU/WGPU+Slug/no-backend
  suites: separate tests, all-target builds and strict all-target Clippy pass.
- WGPU Wasm builds in both feature lanes pass. Strict Wasm library Clippy
  passes for no-default WGPU and the web crate with WebGPU enabled.

Supplemental strict all-target Clippy with `gpu-tests` enabled, in both
feature lanes, retains #757's pre-existing failures: four non-test-library
diagnostics in each lane, plus 18 library-test diagnostics with Slug and ten
without. The WGPU all-feature strict Clippy invocation has the same Slug
failures. They concern unused pipeline helpers and constant-size chunk
iteration in unchanged renderer/capture/GPU-test functions. No final
diagnostic points at the selective hook, candidate harness or shader, and no
lint allowance or unrelated renderer change was added to force a green gate.
The manifest identifies superseded development checks and the final runs.

The native toolchain also emitted nonfatal temporary-cache and debug-strip
helper warnings during tests/builds. They did not fail the completed normal
gates. The JSON manifest retains exact command exit codes and log hashes;
raw measurement artifacts exclude compiler output and local build paths.

Artifact verification reproduces both the original #757 and new raw/summary
files byte-for-byte, verifies decompressed SHA-256 values and complete matrix
counts, and rejects 13 corruptions per candidate: missing/duplicate cases or
frames, changed quality limits, outside changes, false pass labels, invalid
timestamps, incorrect scratch, order, phase and algorithm/identity values.
The manifest includes the self-contained verification command. Formatting,
tracked and newly created file whitespace checks pass. No commit, push,
issue creation or public write was performed.
