# Embedded HUD release evidence for #230

The [merged accounting comparison](bitmap-integration.md) rechecks Bitmap
reuse against the accounting squash on main. The [original Bitmap study](bitmap-reuse.md)
used the earlier accounting branch. The results below predate both changes.

Captured on 2026-12-12 at approximately 18:57 UTC, using the existing host HUD
profiling test without source changes. This advances
[#230](https://github.com/mikbry/ui/issues/230) with a reproducible local baseline.
It does **not** establish representative hardware or Windows acceptance.

| Property | Capture |
| --- | --- |
| Actual platform | Mac Studio (Mac16,9), Apple M4 Max, 14 CPU cores (10 performance / 4 efficiency), 32 GPU cores, 36 GB unified memory |
| OS / target | macOS 15.7.3 (24G419), `aarch64-apple-darwin` |
| GPU execution | Hardware Metal adapter; the test rejects `DeviceType::Cpu` and requires timestamp queries |
| Toolchain | Homebrew Rust 1.100.1 (`20ddd0171`), Cargo 1.100.1, wgpu 30.0.1 |
| Source | `12bb191c8357f9ebc535ee17fc3d13537b6c465e`, clean before adding this evidence |
| Build | Locked standard Cargo release profile, optimized, host default `slug` feature, no custom Rust flags |
| Target / logical scene | 1920×1080 / 1920×1080, 1×, single-sampled `Bgra8UnormSrgb` |
| Fixture | Synthetic fixed inputs, scene time zero, Lato Medium, default hinting; real GPU execution into an offscreen texture |
| Samples | Three new test processes; two scenes per process, each with a fresh host and renderer, one cold and 60 warm frames |

The synthetic part is the scene state and offscreen host: a black clear replaces
the cube pass, and no drawable acquisition or presentation occurs. The actual
execution platform is this Mac's Metal GPU. This is separate from the Vulkan /
Lavapipe CI rendering checks. No Windows, representative 8 GB machine, live
surface, compositor, controller, or visual text-clipping acceptance is inferred.

## Reproduce and inspect

From the repository root, build before collecting the three sequential process
runs. Leave `MIKUI_HUD_PROFILE_HANDHELD` unset. Keep other builds and tests out
of the capture interval; these captures completed before validation started.

```sh
set -e
export CARGO_BUILD_JOBS=2
out=target/embedded-budget-230
mkdir -p "$out"
cargo test --release --locked -p host-embed-wgpu \
  tests::profile_embedded_hud_geometry --no-run
for run in 1 2 3; do
  WGPU_BACKEND=metal cargo test --release --locked -p host-embed-wgpu \
    tests::profile_embedded_hud_geometry -- --exact --ignored --nocapture --test-threads=1 \
    > "$out/run-$run.log" 2>&1
  grep -Fq 'test result: ok. 1 passed; 0 failed;' "$out/run-$run.log"
done
python3 docs/reports/embedded-budget-230/summarize.py > "$out/summary.json"
```

All three original invocations passed with 122 frames each.
[Replay the original 366 frames](../measurement-history.md#replay-the-hud-captures)
to verify the published results. By default the script reads the three full
logs above. It also accepts three explicit log paths in process order.
The current host adds a separate `Settings` scene between `Open` and
`QuitConfirm`, giving 183 frames per run. Use the same scene set in all
three runs and keep each text lane separate. The tables below describe the
original two-scene capture.

Run `python3 docs/reports/embedded-budget-230/check-profiles.py` to capture
and replay both current text lanes on Metal, including the 122-frame stage
tests. The [host instructions](../../../examples/host-embed-wgpu/PROFILING.md#reproduce-the-offscreen-run)
give the individual commands. Historical headers without `text_lane` use the
original Slug checks. Bitmap frames require zero Slug bytes and report Slug
preparation time as `unavailable`.

The standard-library [summarizer](summarize.py) checks the configuration,
complete ordered frame sequences, cold/warm labels, advancing raw timestamp
pairs, rounded GPU durations, allocation sums, and cold-only Slug geometry
uploads before printing JSON. Warm summaries pool 180 frames per scene;
median averages sorted positions 90 and 91, and nearest-rank p95 is position
171. CPU logger precision is 0.001 ms; a four-decimal median reflects averaging,
not extra timer precision. GPU statistics below use raw ticks at 1 ns/tick.

Cold means the first rendered frame with empty renderer caches. Renderer /
pipeline construction, font registration, toast and tooltip setup, and the
precomputed projection precede the timed frame. `QuitConfirm` always follows
`Open` in the same process, so its cold sample can benefit from process/driver
initialization. These are not whole-application startup or cold-driver timings.
Each warm frame rebuilds the scene with unchanged inputs. Each frame waits
for render completion, then resolves and maps queries in a later submission.
Those waits, query resolution, and readback are outside the CPU intervals;
the serialization changes scheduling compared with an interactive game loop.

## CPU and GPU measurements

`cpu_update_ms` measures scene construction from prepared host state.
`cpu_ui_ms` brackets HUD preparation and encoding inside
`EmbeddedRenderer::render_into_timed`. `ui_cpu_ms` is their sum before logger
rounding. `cpu_render_ms` also includes encoder creation, the clear, finish,
and submission, and overlaps `cpu_ui_ms`; do not add them. GPU timestamps
directly bracket the HUD pass, excluding the clear. Each offscreen row pairs
the same frame's CPU, GPU and byte counters. The live window logger instead
has a one-frame GPU lag, as documented in [the host methodology](../../../examples/host-embed-wgpu/PROFILING.md).

| Scene | Measurement (ms) | Cold runs 1 / 2 / 3 | Warm median | Warm p95 | Warm max |
| --- | --- | ---: | ---: | ---: | ---: |
| Open | Scene build | 0.042 / 0.043 / 0.024 | 0.0090 | 0.016 | 0.044 |
| Open | UI preparation + encode | 3.916 / 8.767 / 3.855 | 0.5605 | 1.523 | 3.640 |
| Open | UI CPU total | 3.958 / 8.810 / 3.879 | 0.5715 | 1.538 | 3.655 |
| Open | CPU through submit | 6.154 / 18.183 / 6.267 | 0.6720 | 1.798 | 3.783 |
| Open | Slug preparation | 3.148 / 7.211 / 3.064 | 0.2845 | 0.758 | 2.202 |
| Open | HUD GPU pass | 0.125792 / 0.124625 / 0.129500 | 0.078875 | 0.120875 | 0.137416 |
| QuitConfirm | Scene build | 0.010 / 0.010 / 0.010 | 0.0060 | 0.015 | 0.067 |
| QuitConfirm | UI preparation + encode | 1.258 / 1.233 / 1.261 | 0.4980 | 1.444 | 3.201 |
| QuitConfirm | UI CPU total | 1.268 / 1.242 / 1.271 | 0.5060 | 1.455 | 3.213 |
| QuitConfirm | CPU through submit | 1.397 / 1.372 / 1.433 | 0.5905 | 1.693 | 3.407 |
| QuitConfirm | Slug preparation | 0.530 / 0.541 / 0.532 | 0.2485 | 0.797 | 2.449 |
| QuitConfirm | HUD GPU pass | 0.116042 / 0.115333 / 0.117500 | 0.116041 | 0.124834 | 0.202125 |

`Open` includes the base HUD, active toast, pause menu and Quit tooltip.
`QuitConfirm` adds the confirmation dialog and suppresses the tooltip. Every
cold UI CPU total exceeds 1 ms. Warm totals exceed 1 ms in 75/180 `Open`
frames and 61/180 `QuitConfirm` frames, and both p95s exceed the target.
The measured CPU budget is therefore not met across these samples.

All 366 timestamp pairs advanced in order. Cold deltas were
125,792 / 124,625 / 129,500 ticks for `Open` and
116,042 / 115,333 / 117,500 ticks for `QuitConfirm`. Warm ranges were
69,916–137,416 and 113,250–202,125 ticks. Every measured HUD GPU duration was
below 0.5 ms on this Mac in this fixture. These short sequential runs are
observations, not a sustained-load guarantee or a cross-machine comparison.

## Repeat geometry preparation and bytes

| Counter (bytes) | Open | QuitConfirm |
| --- | ---: | ---: |
| Frame-accounted UI allocation, cold and warm | 571,456 | 573,512 |
| Triangle vertex buffers, each frame | 91,872 | 92,400 |
| Analytic shadow vertex buffers, each frame | 816 | 1,224 |
| Transient Slug draw buffers, each frame | 20,016 | 21,136 |
| Slug referenced arena allocation, cold and warm | 458,752 | 458,752 |
| Slug geometry payload uploaded, cold | 97,256 | 98,396 |
| Slug geometry payload uploaded, every warm frame | 0 | 0 |
| Slug cache used payload, cold and warm | 97,256 | 98,396 |
| Slug CPU path storage, cold and warm | 17,752 | 17,752 |

All byte counters are constant within each phase/scene across all three runs.
The Slug cache allocated counter equals referenced arena allocation in these
captures; they describe the same allocations and must not be added together.
The offscreen host color target adds 8,294,400 bytes outside UI accounting.

The measured frame-accounted peak is **573,512 bytes**, including the corrected
shadow counter, below 64,000,000 bytes for the listed resources. This is not a
complete residency ceiling: image resources, clip-mask buffers, disabled-layer
resources, pipeline/driver allocations, and overlapping in-flight resources
are outside this sum. No device-wide memory capture was made. The historical
table in `PROFILING.md` predates shadow accounting and uses a different source
revision; do not treat differences as a measured optimization/regression.

The repeat evidence is zero Slug geometry upload with positive Slug preparation
CPU time (warm median 0.2845 / 0.2485 ms), plus unchanged triangle/shadow/draw
buffer allocations each frame. In
[`EmbeddedRenderer`](../../../crates/wgpu/src/render/embedded.rs), the
`make_triangles` closure tessellates each range, packs `gui_vertices`, and
calls `create_buffer_init` on every render. Shadows and transient Slug draw
buffers are also recreated. The logged `cpu_ui_ms` contains these stages and
other preparation/encoding; `slug_prepare_ms` is a subset, not an additional
cost. No isolated tessellation, packing, or buffer-creation timing is claimed.
Those attributions still require a CPU trace; only Command Line Tools, not
full Xcode Instruments, were available here. Geometry reuse remains tracked
by [#303](https://github.com/mikbry/ui/issues/303).

This example builds immediate scenes without an `AppTree`/`WalkCache`.
These measurements cannot attribute CPU tails to subtree cache misses or
justify changing [#253](https://github.com/mikbry/ui/issues/253). No renderer,
cache, walker, or host `main.rs` changes were made.

## Source identity

SHA-256 at capture time (repository-relative names only):

```text
20f94143c8193716d8fe655d181ec41523c4bd01b901516aeb89d1a7c878e0ef  Cargo.lock
36a4ebca451c706e4986ee0922305908700b2aca1e9890a8e2af9849e3035698  examples/host-embed-wgpu/src/main.rs
c9d39752c6f2fa9ed70ee44e8e146fa9fcbd3d1569f1e166c288b0416ebbcdd3  crates/wgpu/src/render/embedded.rs
0996a5a99a9f4edafd1e49412f67a9e02068c0db358b16f5490ad44502de406f  crates/vector2d-wgpu/src/lib.rs
```

## Validation

Validation results are recorded after the capture; see the commands and
outcomes in [validation](validation.md).
