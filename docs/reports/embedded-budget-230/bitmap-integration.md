# Bitmap reuse on the merged accounting baseline

On 2026-12-14, warm Bitmap CPU p95 fell below 0.15 ms in every uninstrumented
fixture on this Mac. Cold frames and selection changes still exceeded 1 ms.
[Issue #230](https://github.com/mikbry/ui/issues/230) remains open for
representative 8 GB macOS and Windows hardware, sustained interactive
workloads and complete GPU residency.

The baseline was main at `0158ab587e743aaf8b05764f24c3acd5453c51eb`.
The candidate was its direct child `14229c01d8a673af10bb7f7073043a2ec771cf85`,
the single cherry-pick of `8044eb1caac1cfb1964547ab0e712c89c21ded83`.
The [original study](bitmap-reuse.md) used a different parent.

## Metal timing

The Mac Studio ran macOS 15.7.3 (24G419) on an Apple M4 Max with 36 GiB
unified memory. Both builds used Homebrew Rust and Cargo 1.100.1, locked
wgpu 30.0.1 and the [release profile commands](bitmap-reuse.md#reproduction-and-checks).
The builds reused an idle Cargo target sequentially. I saved each revision's
two test executables before rebuilding. No build from this study ran during
the timed tests. Other host workloads included unrelated builds.

The [offscreen fixture](../../../examples/host-embed-wgpu/PROFILING.md)
rebuilt the HUD at time zero with a toast and world labels, cleared to black
and drew into a single-sampled 1920×1080 `Bgra8UnormSrgb` target at 1×.
Metal timestamps bracketed the HUD pass at 1 ns per tick. CPU includes
scene build, preparation and encoding. The stage test also includes host
update and changes Cancel to Quit at frame 61. The cube, presentation,
query readback and GPU waits are outside the measured work.

[check-profiles.py](check-profiles.py) validated three processes per lane
and revision, each with one cold and 60 warm frames per overlay. Times are
ms. Cold columns show the median of three frames. Warm p95 is rank 171 of
180. Each cell gives baseline → candidate.

| Lane and overlay | Cold CPU | Warm CPU p95 | Cold GPU | Warm GPU p95 |
| --- | ---: | ---: | ---: | ---: |
| Bitmap Open | 1.181 → 1.269 | 1.334 → 0.116 | 0.246541 → 0.248000 | 0.241958 → 0.239916 |
| Bitmap Settings | 1.276 → 1.520 | 1.524 → 0.114 | 0.258584 → 0.256791 | 0.265500 → 0.261500 |
| Bitmap QuitConfirm | 1.368 → 1.458 | 1.446 → 0.113 | 0.309792 → 0.307917 | 0.301209 → 0.303917 |
| Slug Open | 1.461 → 1.560 | 0.670 → 0.620 | 0.191500 → 0.180167 | 0.210375 → 0.210334 |
| Slug Settings | 1.301 → 1.366 | 0.561 → 0.559 | 0.194333 → 0.190667 | 0.209167 → 0.209333 |
| Slug QuitConfirm | 1.326 → 1.384 | 0.531 → 0.574 | 0.269667 → 0.260542 | 0.292250 → 0.294791 |

Each lane also ran one 122-frame stage process per revision. Across the
two 60-frame warm phases Bitmap CPU p95 fell from 1.491584 to 0.092166 ms.
Mutation CPU rose from 1.125751 to 1.359792 ms.

### Alternating repeats

I ran six more pairs per lane and fixture with the saved executables,
using the same exact test names and flags. Odd repeats ran Slug then
Bitmap, baseline first in each pair. Even repeats reversed both orders.
Each overlay has 360 warm samples per revision and each stage row has 720.
Times are ms, using nearest-rank p95.

| Warm CPU | Baseline median / p95 | Candidate median / p95 |
| --- | ---: | ---: |
| Bitmap Open | 1.1595 / 2.557 | 0.044 / 0.119 |
| Bitmap Settings | 1.465 / 3.144 | 0.034 / 0.095 |
| Bitmap QuitConfirm | 1.4135 / 3.687 | 0.041 / 0.137 |
| Bitmap stages | 1.340083 / 2.543958 | 0.046021 / 0.140832 |
| Slug Open | 0.469 / 0.601 | 0.478 / 0.600 |
| Slug Settings | 0.477 / 0.614 | 0.475 / 0.582 |
| Slug QuitConfirm | 0.487 / 0.579 | 0.495 / 0.597 |
| Slug stages | 0.518250 / 1.233209 | 0.5173125 / 1.563707 |

Warm Bitmap frames over 1 ms fell from 1,792/1,800 to 1/1,800. The
remaining outlier took 2.029457 ms. Both revisions missed the CPU target
on all 24 Bitmap cold frames and all six mutations. Median mutation time
rose from 1.2799175 to 1.459375 ms. Slug warm misses rose from 53 to 83
of 1,800, concentrated in the stage fixture. Slug bypassed this cache.
The timing variation limits conclusions about its tail latency.
Across the initial and alternating captures, the maximum GPU time was
0.363917 ms before and 0.421250 ms after. All 10,004 passes met 0.5 ms.

### Triangle preparation

I ran five alternating pairs of the [disposable CPU probe](stage-attribution/cpu-preparation/README.md)
using the candidate's `prepare.py` on both revisions and separate idle
build targets. Each revision contributed 600 warm Bitmap frames. The
reader verified phase order, timing sums and timestamps. Every byte counter
matched the corresponding uninstrumented stage frame. Unrelated builds
were active, so these timings are separate from the comparison above.

| CPU interval (ms) | Baseline warm median / p95 | Candidate warm median / p95 | Candidate mutation median |
| --- | ---: | ---: | ---: |
| Tessellation | 0.6414585 / 1.220500 | 0 / 0 | 0.636750 |
| Packing | 0.8561045 / 1.208958 | 0 / 0 | 1.136167 |
| Triangle buffer creation and initialization | 0.9614585 / 1.807542 | 0 / 0 | 0.920958 |
| Total UI CPU | 2.8840835 / 4.840000 | 0.128771 / 0.214584 | 2.979167 |

All three calls were skipped on every warm hit and ran again on mutation.
The buffer interval measures CPU API time. Individual percentiles do not add.

## Output and memory

I compared all 5,002 corresponding frame pairs with the geometry and
stage readers. The only byte differences were the new cache counters and
the removal of reused bytes from fresh allocation and initialization.
The [original allocation table](bitmap-reuse.md#allocation-and-initialization)
held for all three overlays. QuitConfirm retained 3,850,176 triangle bytes
within the 4 MiB limit. Warm geometry initialization fell from 3,851,400
to 1,224 bytes of shadows. The 48-byte mask brought the unchanged peak
frame total to 3,851,448 bytes. Slug peaked at 574,656 bytes. The host
target used another 8,294,400 bytes. These counts exclude driver overhead,
overlapping submissions, staging, pipelines and layer or blur intermediates.

The [pixel test](../../../examples/host-embed-wgpu/src/field_guide_acceptance.rs)
matched fresh and cached RGBA8 sRGB output. Selection changed 20,656 pixels.
For a direct comparison, I also used the same readback helper in disposable
copies of both revisions. First and repeated draws matched byte for byte
within and across revisions for Open, Settings and both QuitConfirm selections
at 1920×1080, plus the changed selection at 1440×810 with the original viewport.

## Validation

The locked macOS workspace checks separated the three mutually exclusive
showcases and Python, following the [CI matrix](../../../.github/workflows/ci.yml).
Formatting, debug build, all-target release build, strict all-target Clippy
and all-target tests passed (3,678 passed, five ignored). Doctests had 14
passes and eight ignored. Cargo reported existing unused dependencies and
example filename collisions for `generic_dialog` and `sheet`.
The separate console, web and native showcase builds, tests and strict
Clippy checks passed. Only native defined a test. The Python binding passed
the same checks with `--no-default-features --features parity-test,console`
(27 tests). Bitmap-only builds, tests and strict Clippy passed for
`mikui-wgpu` (1,397 passed, three ignored) and `host-embed-wgpu` (62 passed,
two ignored). The host pixel fixture also passed strict Clippy.

The [budget tests](../../../crates/wgpu/src/render/embedded_budget_tests.rs)
passed on Metal with `gpu-tests` (10) and `gpu-tests,slug` (11). They covered
the primitive, text and buffer limits, changed raster revisions, bypass,
draw order, empty runs, clips, transforms, layout and eviction before
submission. Each lane also passed 28 backdrop tests and one precision test
with nine opt-in backdrop studies ignored. [Historical replay](check-history.py)
matched both archived summaries and passed the malformed-input checks.

## Signed zero and fresh allocations

On the same M4 Max, a [test provider](../../../crates/wgpu/src/render/embedded_budget_tests.rs)
kept its bitmap revision fixed and moved a single glyph ten pixels when
the font size changed from `+0.0` to `-0.0`. At `f7b9cf82`, the cached Metal
draw differed from a fresh draw by 36 pixels. With bitwise comparison,
the sign change rebuilt the geometry and an identical repeat reused it.
Both draws matched the fresh result. NaNs still force a miss.

The [host region study](../../../crates/wgpu/src/render/host_region_study.rs)
used the 1920×1080 quarter panel at 4×. The Bitmap frame allocated 2,983,200
triangle bytes on its first draw and reused them on its second. The study
now reports zero fresh triangle bytes for that second draw. Slug bypassed
the cache and allocated 6,864 triangle bytes on each draw. Full and region
output matched in both lanes.

I repeated the 1080p release measurements above, comparing `f7b9cf82` with
the fix. Six alternating pairs per fixture and lane gave 360 warm frames
per overlay and 720 per stage fixture for each revision. All byte counters
matched across 3,660 corresponding frame pairs. QuitConfirm still retained
3,850,176 triangle bytes, with 1,224 warm geometry upload bytes and a peak
accounted UI footprint of 3,851,448 bytes. In five separate pairs of
control and instrumented runs, all 600 warm Bitmap probe frames skipped
tessellation, packing and triangle buffer creation.

| Warm CPU p95 (ms) | Bitmap before | Bitmap fixed | Slug before | Slug fixed |
| --- | ---: | ---: | ---: | ---: |
| Open | 0.146 | 0.134 | 1.592 | 1.671 |
| Settings | 0.111 | 0.134 | 1.438 | 1.654 |
| QuitConfirm | 0.146 | 0.150 | 1.677 | 1.508 |
| Stages | 0.141166 | 0.151208 | 1.072832 | 1.487250 |

In the paired runs, Bitmap CPU exceeded 1 ms on 0 of 1,800 warm frames
before and 2 of 1,800 after. All 24 Bitmap cold frames and six mutations
exceeded 1 ms on each revision. Bitmap GPU time exceeded 0.5 ms on 2 of
1,830 passes before and 4 after, peaking at 0.540084 ms after the fix.
Slug stayed below 0.5 ms GPU throughout. Host load varied. In the separate
[profile check](check-profiles.py), fixed Bitmap warm CPU p95 ranged from
0.146 to 0.267 ms across overlays. These runs leave representative hardware
and sustained workload acceptance open.
