# Embedded HUD profiling

[#230](https://github.com/mikbry/ui/issues/230) remains open. The acceptance
targets are 1 ms CPU for UI update plus encode, 0.5 ms GPU for the HUD pass,
and less than 64 MB of UI GPU memory at 1920×1080 on representative macOS and
Windows hardware.

The [2026-12-12 evidence capture](../../docs/reports/embedded-budget-230/README.md)
adds three release runs at 1920×1080 on the actual M4 Max / Metal platform,
including corrected shadow bytes and a
[replay of all 366 frames](../../docs/reports/measurement-history.md#replay-the-hud-captures).
It is an offscreen fixed-input baseline. Representative hardware,
Windows, and complete memory-ceiling acceptance remain pending.

The [stage attribution experiment](../../docs/reports/embedded-budget-230/stage-attribution/README.md)
adds a test-only 122-frame sequence in each of the Slug and bitmap lanes:
cold, unchanged warm frames, one quit-menu selection mutation, then unchanged
warm frames. It splits host update, scene build, and inclusive UI preparation /
encode, with allocation and geometry payload counters separate from memory.
It uses actual Metal timestamp pairs and identifies unavailable inner-stage
timings. Use `profile_embedded_hud_stages` in the locked release command below,
and repeat with `--no-default-features` for bitmap. The report includes exact
commands with two jobs and debug symbols / incremental compilation disabled.

The [Bitmap reuse measurements](../../docs/reports/embedded-budget-230/bitmap-reuse.md)
compare the current renderer with the preceding accounting baseline. The
pixel check runs separately from the timed captures.

## Reproduce the offscreen run

Run from the repository root on macOS with a hardware Metal adapter and
timestamp-query support. Allow at least 20 GiB free before starting a release
rebuild.

For a complete check, run the [profile script](../../docs/reports/embedded-budget-230/check-profiles.py).
It builds both configurations with two jobs, checks that each exact test
ran once, and replays three 183-frame geometry runs and one 122-frame stage
run per lane. Logs and summaries stay under `target/embedded-budget-230/profiles/`.

```sh
python3 docs/reports/embedded-budget-230/check-profiles.py
```

For individual geometry runs, leave `MIKUI_HUD_PROFILE_HANDHELD` unset.

```sh
export CARGO_BUILD_JOBS=2 WGPU_BACKEND=metal
cargo test --release --locked -p host-embed-wgpu \
  tests::profile_embedded_hud_geometry -- --exact --ignored --nocapture --test-threads=1
cargo test --release --locked -p host-embed-wgpu --no-default-features \
  tests::profile_embedded_hud_geometry -- --exact --ignored --nocapture --test-threads=1
```

Keep the `hud_profile` header and all `frame_stats` rows. The header records the
selected backend, text lane, target extent, logical scene extent, format, timestamp period
and sample counts. The target is 1920×1080 texture pixels, single-sampled
`Bgra8UnormSrgb`, with a 1920×1080 logical scene (1×). The example uses its
default Slug feature, Lato Medium and default hinting for `text_lane=slug`.
With `--no-default-features`, `text_lane=bitmap` reports zero Slug bytes and
`slug_prepare_ms=unavailable`. The simulated scene
time is fixed at zero. The test clears the target to black and then draws the HUD.

The current fixture covers the pause menu with an active toast and Quit
tooltip (`Open`), the settings menu with Quality selected (`Settings`), and
the quit-confirm dialog (`QuitConfirm`). The historical two-scene baseline
predates the separate settings menu.

Each case constructs a fresh host and renderer, then captures frame 0
with empty renderer caches and frames 1–60 with the same scene inputs. Each
frame rebuilds the scene. Pipeline creation, font registration, and fixture
setup precede frame 0. Start a new test process for each repeat. Compare cold
frames separately and compute the median, nearest-rank p95, and maximum from
frames 1–60 for each case.

## Read the measurements

| Field | Measurement |
| --- | --- |
| `cpu_update_ms` | `build_hud_scene` with precomputed host state and projection. |
| `cpu_ui_ms` | CPU time inside `EmbeddedRenderer::render_into_timed`, including preparation and command encoding. |
| `ui_cpu_ms` | Sum of those intervals before rounding, for the fixed-state CPU comparison. |
| `cpu_render_ms` | Encoder creation, clear, HUD preparation and encoding, encoder finish and render submission. |
| `gpu_hud_ms` | Direct HUD pass duration, using the two Metal-backed wgpu timestamp writes. Multiply the raw end-minus-begin tick count by the header's period in ns and divide by 1,000,000. The test requires ordered, advancing ticks. |
| `triangle_vertex_bytes` | New triangle buffers initialized this frame. Zero on a complete hit. |
| `triangle_reused_bytes` | Previous triangle buffers referenced again this frame. |
| `triangle_cache_bytes` | Capacity held for the next frame, already counted as fresh or reused. |
| `shadow_vertex_bytes` | Actual analytic shadow vertex buffer sizes, freshly allocated per frame. Includes glass-panel shadows; no blur resources. |
| `image_vertex_bytes` | Fresh vertex buffers for successfully resolved image draws, including host images. |
| `image_texture_allocated_bytes` | New decoded textures this frame, measured as allocated RGBA8 width × height × 4. A cache hit contributes zero. |
| `image_texture_referenced_bytes` | Distinct renderer-owned texture allocations used by prepared draws, including any evicted later in the frame. |
| `image_cache_bytes` | Decoded texture capacity retained after preparation, including idle entries. Excludes registered host views and failed decodes. |
| `clip_mask_bytes` | Fresh rounded clip storage buffers, counted at creation before bind group cloning. |
| `noop_clip_mask_bytes`, `used_noop_clip_mask` | Capacity of the shared empty mask allocated at construction and whether any prepared draw used it this frame. |
| `transient_buffer_allocation_bytes` | Fresh triangle, shadow and image vertices, transient Slug draw buffers and fresh clip masks. |
| `slug_draw_buffer_bytes` | Transient Slug draw buffer allocation. |
| `slug_geometry_upload_bytes` | Curve, band and index payload written for Slug geometry this frame. |
| `slug_geometry_resident_bytes` | Allocated capacity of the Slug arenas referenced by the frame. |
| `slug_cache_allocated_bytes`, `slug_cache_used_bytes` | Active Slug cache allocation and used payload, for comparison with the referenced arenas. |
| `ui_gpu_mem_bytes` | Transient buffers plus reused triangles, referenced decoded textures, referenced Slug arena capacity and the shared empty mask once if used. The maximum is a frame estimate for this scene. |

The GPU readback uses a separate submission after the render submission
completes. Polling, query resolution and readback occur outside the recorded CPU
intervals. Each offscreen row pairs same-frame CPU, memory and GPU samples.
`cpu_acquire_ms=0` represents the absence of a drawable acquisition and
`host_gpu_mem_bytes` covers the offscreen color target. The UI allocation
estimate covers the resources listed above. Never add cache capacity or
upload counters to that sum. An empty render resets frame references and
allocations to zero while cached textures, the shared mask and the active
Slug arena can remain allocated. A registered host view contributes only
its draw buffers to the UI. The host counter covers the known host allocations
in this fixture, not arbitrary registered textures.

Stage schemas 2–4 include image vertex initialization in `geometry_upload_bytes`.
Schemas 3 and 4 count only freshly initialized triangles in that payload.
Schema 3 expects reuse in bitmap alone. Schema 4 expects warm triangle reuse
in both text lanes and a rebuild on the selection mutation. Both replay scripts
continue to validate historical captures under their original rules.
Mask storage, texture writes, Slug draw buffers and spare arena capacity are
outside this geometry payload. The historical captures predate image and mask
accounting. These counters exclude texture tiling and allocator padding,
disabled-layer or blur intermediates, pipelines, staging, swapchain resources,
overlapping in-flight frames or device-wide residency. A separate GPU trace
is still needed to evaluate the 64 MB ceiling.

## Triangle reuse

Each embedded renderer retains at most one set of immutable triangle buffers
(up to 4 MiB) for a scene containing bitmap text or Slug glyphs. The key
compares the ordered inputs after text expansion, logical viewport, physical
target size and the text system's `bitmap_geometry_revision`. The built-in face
has a fixed raster. The composite system changes revision with the registry.
Custom systems bypass the cache by default. To opt in, their revision must
cover all layout and glyph changes, including atlas edits.

The snapshot accepts up to 512 expanded primitives and 16 KiB of bitmap
text, including fallback spans. Each Slug glyph and vector path contributes
only a boundary marker. The renderer prepares their draws from the current
frame and retains none of their payloads in the triangle key. Images and
unexpanded positioned runs bypass the cache. A mismatch or bypass drops
the previous entry. On a hit each triangle run skips tessellation, packing
and buffer initialization. Clips, masks, shadows and pass commands still
use the current frame. The host can submit older commands later because
replacements use separate buffers. Overlapping lifetimes fall outside the frame
estimate. [#303](https://github.com/mikbry/ui/issues/303) tracks Slug and
vector geometry separately.

## macOS release baseline

Three consecutive test processes on an Apple M4 Max with 36 GiB of unified
memory and macOS 15.7.3 (arm64), using Rust 1.100.1, wgpu 30.0.1 and the
locked release dependency set. All three printed:

```text
hud_profile mode=offscreen backend=Metal target_px=1920x1080 scene_size=1920x1080 format=Bgra8UnormSrgb timestamp_period_ns=1 cold_frames=1 warm_frames=60
```

Times are in milliseconds. Cold samples appear in run order. Warm summaries
pool 180 frames per case, with p95 at rank 171.

| Scene | Measurement | Cold (runs 1 / 2 / 3) | Warm median | Warm p95 | Warm max |
| --- | --- | ---: | ---: | ---: | ---: |
| Pause + tooltip | Scene build | 0.053 / 0.027 / 0.032 | 0.003 | 0.012 | 0.124 |
| | UI encode | 3.649 / 3.591 / 3.688 | 0.359 | 1.235 | 2.826 |
| | UI CPU total | 3.701 / 3.618 / 3.720 | 0.362 | 1.244 | 2.834 |
| | CPU through submit | 26.259 / 5.629 / 5.903 | 0.408 | 1.418 | 2.968 |
| | Slug prepare | 2.898 / 2.884 / 2.958 | 0.183 | 0.687 | 1.096 |
| | HUD GPU pass | 0.122 / 0.119 / 0.118 | 0.079 | 0.118 | 0.129 |
| Quit confirm | Scene build | 0.009 / 0.007 / 0.009 | 0.004 | 0.015 | 0.026 |
| | UI encode | 5.062 / 1.148 / 1.188 | 0.426 | 1.523 | 10.401 |
| | UI CPU total | 5.072 / 1.155 / 1.197 | 0.430 | 1.546 | 10.416 |
| | CPU through submit | 5.336 / 1.259 / 1.347 | 0.485 | 1.687 | 10.988 |
| | Slug prepare | 1.829 / 0.454 / 0.498 | 0.212 | 0.770 | 5.312 |
| | HUD GPU pass | 0.124 / 0.117 / 0.128 | 0.115 | 0.120 | 0.130 |

All 366 Metal HUD timestamp pairs advanced in order. The raw cold deltas
were 122,208 / 119,292 / 117,583 ticks for pause + tooltip and
124,291 / 117,209 / 127,667 ticks for quit confirm. Warm delta ranges were
68,625–128,542 and 112,583–129,708 ticks respectively. Every measured HUD GPU
pass was below 0.5 ms. Both warm UI CPU medians were below 1 ms, while every
cold UI CPU sample and both warm p95s exceeded 1 ms.

| Scene | Peak frame-accounted UI bytes | Triangle vertex bytes per frame | Slug draw buffer bytes per frame | Slug resident arena bytes | Slug geometry upload bytes (cold / warm) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Pause + tooltip | 570,928 | 92,400 | 19,776 | 458,752 | 95,592 / 0 |
| Quit confirm | 574,384 | 92,928 | 22,704 | 458,752 | 100,008 / 0 |

These historical totals predate shadow vertex accounting and omit those
allocations; they must not be treated as complete UI memory ceilings.
Allocation totals stayed constant within each scene across all three runs.
The host color target added 8,294,400 bytes outside UI accounting. Fresh
triangle buffers and transient Slug draw buffers were still present every warm
frame.

## Shadow accounting follow-up

The original triangle counter covered only `make_triangles`. Analytic shadow
draws instead call `shadow_vertex_buffer`, creating a separate VERTEX buffer
that was absent from `FrameStats::new`'s sum. A shadow-only scene therefore
reported zero triangle/Slug bytes despite allocating and drawing geometry.
The renderer now sums actual `LaneDraw::Shadow` buffer sizes after preparation,
and the host includes that separate counter in `ui_gpu_mem_bytes`. This does
not alter draw preparation, backdrop processing, geometry or fonts.

The source-derived payload is 17 `f32` components per `ShadowVertex` (68 bytes),
six vertices per shadow: 408 bytes per shadow. Two adjacent shadows batch into
one 816-byte buffer. This is allocation accounting, not device residency or
an upload/reuse claim. Warm frames still recreate these buffers. The dedicated
test module checks the CPU payload and, in the GPU lane, compares the real
buffer helper's `Buffer::size()` with the renderer counter on cold/warm frames,
checks a drawn pixel, sums two draw buffers separated by a clip boundary,
and verifies reset on an empty scene. It uses plain
shadows, independently of the HUD/parity fixtures.

```sh
cargo test --locked -p mikui-graphics shadow_vertex_payload -- --nocapture
cargo test --locked -p mikui-graphics --features gpu-tests \
  shadow_vertex_accounting -- --nocapture --test-threads=1
cargo test --locked -p mikui-graphics --no-default-features --features gpu-tests \
  shadow_vertex_accounting -- --nocapture --test-threads=1
```

The GPU proof selects Metal on macOS and Vulkan elsewhere; missing adapters
fail the test. Rerun the release HUD command above to obtain corrected totals
for both complete HUD scenes. No corrected hardware totals are inferred from
the historical capture.

On 2026-12-12 the focused CPU and Metal tests passed. The two-shadow scene
reported 816 shadow vertex bytes and zero triangle bytes on both cold and
warm frames. An empty frame reset the counter. This measures the offscreen
buffer allocation for the probe, while the historical HUD timing table
above predates shadow-buffer accounting.

Full workspace tests, build, strict Clippy and rustdoc passed with the
backend-specific showcases validated separately and the macOS Python
exclusion used by CI. Representative Windows and windowed tests remain open.

## Image and clip-mask checks

Run the focused offscreen tests in both configurations on Metal or Vulkan.

```sh
export CARGO_BUILD_JOBS=2
cargo test --locked -p mikui-graphics --no-default-features --features gpu-tests \
  --lib render::embedded::budget_tests -- --test-threads=1
cargo test --locked -p mikui-graphics --features gpu-tests,slug \
  --lib render::embedded::budget_tests -- --test-threads=1
```

The 64×64 fixture draws the same 3×2 PNG twice under nested rounded clips.
Both draws allocate vertex buffers. The texture contributes 24 bytes on each
frame but allocates only on the cold frame. The two masks occupy 48 and 80
bytes (16-byte header plus 32 bytes per entry). An empty frame retains the
24-byte texture and the 48-byte empty mask, with zero frame bytes. Separate
cases cover host handles, failed decodes, cache overflow within a frame and
a clipped Slug path.

### Development-host check on 2026-12-14

On an Apple M4 Max with 36 GiB of unified memory, macOS 15.7.3, Metal and
Rust 1.97.1, the locked release fixtures used 1920×1080 at 1×. Three Slug
runs of 61 frames per overlay gave the same totals on cold and warm frames.

| Overlay | Transient buffers (bytes) | Referenced Slug arenas (bytes) | Shared mask (bytes) | Frame total (bytes) |
| --- | ---: | ---: | ---: | ---: |
| Open | 111,840 | 458,752 | 48 | 570,640 |
| Settings | 115,856 | 458,752 | 48 | 574,656 |
| QuitConfirm | 113,912 | 458,752 | 48 | 572,712 |

The 122-frame stage run in each lane peaked at 572,728 bytes for Slug and
3,851,448 for bitmap. Slug uploaded 113,292 geometry bytes on the cold frame
and zero thereafter. These HUD scenes use the shared empty mask and no
images. The focused tests above exercise the additional allocations.

Other builds were running during these checks. Warm CPU p95 exceeded 1 ms
in both stage runs and the cold bitmap GPU pass took 0.526 ms. Treat these
as accounting checks only. They do not establish timing or residency limits.

### Three-scene bitmap replay

On the same development Mac with Rust 1.100.1, three locked 1080p Metal
geometry runs per lane reproduced the Slug totals above. Bitmap frame totals
were 3,127,152 bytes for `Open`, 3,656,736 for `Settings` and 3,851,448 for
`QuitConfirm`, including the shared 48-byte mask. Each scene's totals were
constant across cold and warm frames. Only cold Slug frames uploaded Slug
geometry. Both 122-frame stage runs also passed.

In the final geometry replay, warm UI CPU p95 across 180 samples per scene
was 0.583 / 0.546 / 0.605 ms for Slug and 1.306 / 1.693 / 1.541 ms for
bitmap, in the scene order above. Every cold UI CPU sample exceeded 1 ms.
The longest measured HUD GPU pass was 0.329333 ms. These observations cover
the offscreen fixture on this Mac. Full GPU residency and sustained
performance on representative hardware remain open.

## Acceptance still pending

The macOS console session for #694's capture was locked. The offscreen fixture exercises the HUD
render pass on a texture, with a clear pass in place of the host cube. Surface
acquisition, presentation and compositor behavior require a window capture.
Representative 8 GB hardware and Windows measurements remain pending.

For a window capture, run the example in release mode, size its drawable until
`frame_stats` reports `target_px=1920x1080`, and record display scale and
logical dimensions as well. Focus Quit in the pause menu and wait for its
tooltip, then capture the dialog state separately. The live example rotates
the cube and updates HUD state. Its GPU columns describe the prior rendered
frame, so align them before comparing against the current row's CPU and
memory fields. Use an Instruments Metal System Trace on macOS or a PIX capture
on Windows to examine GPU allocation and in-flight frames.
