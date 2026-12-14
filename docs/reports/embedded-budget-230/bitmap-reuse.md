# Embedded Bitmap triangle reuse on Metal

On 2026-12-14 the locked release [HUD profiles](check-profiles.py) ran at
`f53ddf6f842f2b92919b64b883859f9a802ebb22` and again with this change.
The Mac Studio has an Apple M4 Max and 36 GiB unified memory, running macOS
15.7.3 (24G419), arm64, Homebrew Rust/Cargo 1.100.1, wgpu 30.0.1. Both runs
used hardware Metal, 1 ns timestamp ticks, a single-sampled 1920×1080
`Bgra8UnormSrgb` offscreen target and a matching logical viewport.

The fixed HUD includes a toast and world labels. Each frame rebuilds the scene
at time zero, clears to black and draws the HUD. GPU queries bracket the HUD
pass. Waits, query resolution, readback and logging sit outside the CPU timer.
Builds and other tests ran outside the captures. The results include local
scheduling variation. The host serializes frames and omits the cube, drawable
acquisition and presentation.

## Three overlays

Each revision and lane used three processes with one cold and 60 warm frames
per overlay per process. CPU is scene build plus UI preparation and encode.
Cold values are in process order. Warm p95 is rank 171 of 180. Times are ms.

| Lane and overlay | Revision | Cold CPU | Warm CPU median / p95 / max | Warm CPU > 1 ms | Cold GPU | Warm GPU p95 / max |
| --- | --- | --- | --- | ---: | --- | --- |
| Bitmap Open | before | 1.681 / 1.155 / 1.116 | 0.8840 / 1.243 / 1.454 | 67 | 0.252333 / 0.251208 / 0.252208 | 0.244250 / 0.263250 |
| Bitmap Open | after | 1.292 / 1.291 / 1.458 | 0.0675 / 0.172 / 0.299 | 0 | 0.25425 / 0.247083 / 0.254208 | 0.235417 / 0.251459 |
| Bitmap Settings | before | 1.234 / 1.19 / 1.151 | 1.0090 / 1.217 / 2.108 | 104 | 0.270834 / 0.264041 / 0.261916 | 0.270083 / 0.294917 |
| Bitmap Settings | after | 1.417 / 1.662 / 2.491 | 0.0630 / 0.135 / 7.349 | 1 | 0.256042 / 0.257625 / 0.256083 | 0.262125 / 0.289417 |
| Bitmap QuitConfirm | before | 1.15 / 1.094 / 1.067 | 1.0125 / 1.129 / 1.447 | 111 | 0.309333 / 0.327375 / 0.32525 | 0.305500 / 0.397667 |
| Bitmap QuitConfirm | after | 1.454 / 1.439 / 1.479 | 0.1005 / 0.161 / 0.259 | 0 | 0.304958 / 0.307 / 0.306584 | 0.301542 / 0.324709 |
| Slug Open | before | 1.682 / 1.314 / 1.322 | 0.3670 / 0.465 / 0.567 | 0 | 0.1855 / 0.185584 / 0.19 | 0.209875 / 0.228167 |
| Slug Open | after | 1.769 / 1.555 / 1.496 | 0.5090 / 1.152 / 1.623 | 12 | 0.169625 / 0.182667 / 0.222708 | 0.218167 / 0.229459 |
| Slug Settings | before | 1.197 / 1.213 / 1.202 | 0.3690 / 0.403 / 0.478 | 0 | 0.124 / 0.095 / 0.121208 | 0.202083 / 0.217166 |
| Slug Settings | after | 1.38 / 1.354 / 1.341 | 0.5365 / 1.784 / 4.735 | 46 | 0.1885 / 0.191542 / 0.178416 | 0.208125 / 0.232917 |
| Slug QuitConfirm | before | 1.218 / 1.189 / 1.241 | 0.3830 / 0.409 / 0.470 | 0 | 0.138708 / 0.137291 / 0.139541 | 0.288750 / 0.312542 |
| Slug QuitConfirm | after | 1.445 / 1.427 / 1.544 | 0.5780 / 1.754 / 3.642 | 50 | 0.26225 / 0.290083 / 0.257667 | 0.294750 / 0.324333 |

## Selection mutation

One additional 122-frame QuitConfirm process per lane and revision includes
host maintenance in the CPU total. Frame 61 sends Down to move from Cancel to
Quit. Each 60-frame warm phase has identical primitives to its preceding
cold or mutation frame. Warm cells give median / p95 / max in ms, using
rank 57 for p95. The final column covers all 122 frames.

| Lane | Revision | Cold CPU | Warm CPU before selection | Mutation CPU | Warm CPU after selection | GPU max |
| --- | --- | ---: | --- | ---: | --- | ---: |
| Bitmap | before | 1.257042 | 0.9746455 / 1.191376 / 1.247041 | 0.944542 | 0.9683545 / 1.105458 / 1.206209 | 0.351792 |
| Bitmap | after | 1.456375 | 0.148959 / 0.393959 / 0.630291 | 2.709292 | 0.103583 / 0.176333 / 0.230707 | 0.335042 |
| Slug | before | 1.381209 | 0.403438 / 0.562958 / 0.787334 | 0.417458 | 0.4080415 / 0.441666 / 0.495541 | 0.303667 |
| Slug | after | 1.469666 | 0.497292 / 0.621584 / 0.675458 | 0.531625 | 0.4833745 / 0.571333 / 0.604916 | 0.319709 |

## Allocation and initialization

The cache keeps a single ordered snapshot of at most 512 primitives, 16 KiB
of text and 4 MiB of immutable vertex buffers per renderer. The original
triangle allocation and initialization happened every frame. After reuse,
both occur on the cold and mutation frames and fall to zero on warm frames.
Reused bytes stay in the frame total. Retained capacity overlaps those bytes.

| Bitmap scene | Retained triangle bytes | Fresh geometry bytes on hit | UI bytes before and after |
| --- | ---: | ---: | ---: |
| Open | 3,126,288 | 816 | 3,127,152 |
| Settings | 3,655,872 | 816 | 3,656,736 |
| QuitConfirm | 3,850,176 | 1,224 | 3,851,448 |

Each total includes the 48-byte shared mask. In the stage fixture, geometry
initialization falls from 3,851,400 to 1,224 bytes per unchanged frame, the
remaining shadow vertices. Both selection states cost 3,851,448 UI bytes.
The initial and changed draws each initialize 3,850,176 triangle bytes.
Slug used zero Bitmap cache bytes, retained its 458,752-byte arena, and
uploaded Slug geometry only on cold frames. Its peak across the three overlays
was 574,656 bytes. The host target adds 8,294,400 bytes separately.

## Isolating triangle CPU work

A separate [disposable probe](stage-attribution/cpu-preparation/README.md)
timed Bitmap stages in five pairs of release processes, alternating revision
order starting with the baseline. Both source copies used the updated
`prepare.py` anchors and separate build directories. The probe reader
validated phase order, timestamp and timing sums. All frame byte counters
matched the corresponding uninstrumented stage capture. Pooled warm times
cover 600 frames per revision. These samples include instrumentation and
different scheduling from the headline runs.

| CPU interval (ms) | Before median / p95 | After median / p95 | Mutation frame median with reuse enabled |
| --- | ---: | ---: | ---: |
| Tessellate | 0.387396 / 0.870709 | 0 / 0 | 0.412958 |
| Pack | 0.5519785 / 0.995500 | 0 / 0 | 0.595625 |
| Create and initialize triangle buffers | 0.510812 / 1.027417 | 0 / 0 | 0.469750 |
| Total UI CPU | 1.6070625 / 3.194166 | 0.092396 / 0.165917 | 1.624875 |

All three scoped intervals were zero on every warm hit because the renderer
skipped those calls. Buffer creation measures CPU API time. Percentiles of
individual stages cannot be summed.

## Alternating runs and remaining misses

The initial captures showed slower Slug p95s and one 7.349 ms Bitmap
Settings hit (7.339 ms inside UI preparation and encode). To check timing
variation, I also ran six pairs per lane and fixture with prebuilt binaries
from separate source roots. Odd repeats ran Slug then Bitmap, baseline first
within each pair. Even repeats reversed both orders. The same replay readers
checked all 48 process logs. Warm values pool 360 frames per overlay and
720 across the two unchanged stage phases per lane and revision.

| Warm CPU (ms) | Before median / p95 | After median / p95 |
| --- | ---: | ---: |
| Bitmap Open | 1.126 / 1.310 | 0.033 / 0.069 |
| Bitmap Settings | 1.3825 / 1.708 | 0.032 / 0.072 |
| Bitmap QuitConfirm | 1.3415 / 1.748 | 0.034 / 0.066 |
| Bitmap stages | 1.269271 / 1.600417 | 0.036125 / 0.067166 |
| Slug Open | 0.489 / 1.267 | 0.4755 / 0.595 |
| Slug Settings | 0.4825 / 0.570 | 0.466 / 0.600 |
| Slug QuitConfirm | 0.4985 / 0.606 | 0.4975 / 0.943 |
| Slug stages | 0.5089785 / 0.822999 | 0.504916 / 0.751792 |

Bitmap warm frames above 1 ms fell from 1,756/1,800 to 0/1,800 in this
repeat. The six mutation frames still exceeded 1 ms on both revisions.
Their median rose from 1.2609795 to 1.438500 ms. Slug tails varied across
runs, so these results support no general Slug speedup. The original
outlier remains in the first table.

The maximum HUD GPU duration in the original uninstrumented comparison was
0.397667 ms before and 0.335042 ms after. Cold CPU, changed frames and
occasional warm frames still miss budget. Host-wide load was uncontrolled.
[Issue #230](https://github.com/mikbry/ui/issues/230) remains open for
representative 8 GB macOS and Windows hardware, sustained live workloads and
complete GPU residency. The per-frame estimates exclude overlapping command
buffers, driver allocations, pipelines, staging and layer/blur intermediates.

## Reproduction and checks

Use a separate checkout and Cargo target per revision. Run `check-profiles.py`
on each revision before comparing their summaries. Keep the handheld
override unset and builds outside the measured intervals. The
[host guide](../../../examples/host-embed-wgpu/PROFILING.md) lists individual
test commands and counter definitions. For the scoped measurements, use this
revision's `prepare.py` in both checkouts and run the generated Bitmap
`profile::profile_embedded_hud_stages` test with the same release flags.

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 WGPU_BACKEND=metal
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
python3 docs/reports/embedded-budget-230/check-profiles.py
python3 docs/reports/embedded-budget-230/check-history.py
cargo test --locked -p host-embed-wgpu --no-default-features --features resolution-probe \
  bitmap_hud_reuse_matches -- --ignored --nocapture --test-threads=1
for features in gpu-tests gpu-tests,slug; do
  cargo test --locked -p mikui-wgpu --no-default-features --features "$features" \
    --lib render::embedded::budget_tests -- --test-threads=1
done
```

The independent RGBA8 sRGB readback matched fresh rendering byte for byte
before and after selection and at 1440×810 with the same logical viewport.
Selection changed 20,656 pixels at 1080p. Focused Metal tests covered text,
atlas revision and bypass, clipping, opacity, layout, ordering, empty runs,
bounds and eviction before submission. Both historical summaries replayed
unchanged. All unrelated stage byte counters matched the baseline frame by
frame.

Locked workspace all-target release build, tests (3,663 passed, five
ignored), doctests (14 passed, eight ignored), formatting and strict Clippy
passed. Console, web and native showcases each built, tested and passed
strict Clippy separately. Separate Bitmap-only host and renderer checks
passed, as did focused Metal backdrop and precision tests in both lanes.
Cargo emitted existing unused dependency and example filename warnings.
The GPU test feature also emitted existing unused pipeline helper warnings.
