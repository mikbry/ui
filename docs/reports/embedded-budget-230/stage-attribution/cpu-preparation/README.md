# Disposable CPU preparation attribution for #230

This supplements the [1080p host stage fixture](../README.md).
Instrumentation is generated in a disposable source copy. No renderer, host,
feature default, dependency or lockfile changes are required in the checkout.
The host remains the same test-only, offscreen QuitConfirm scene with one
Cancel → Quit selection change at frame 61; it never activates Quit.

[Results](results.md) summarize five alternating uninstrumented anchor/probe pairs
per lane on actual Metal. [Validation](validation.md) records the full locked
matrix and the existing supplemental all-features renderer Clippy failure.
The host-wide load visibility limitation is explicit in the results; these
captures do not establish isolated-host timing or budget acceptance.

## Measurement boundaries

The seven sidecar intervals are disjoint CPU wall-clock intervals inside
`cpu_encode_ms`. Each is accumulated across the frame's command runs.

| Sidecar | Boundary |
| --- | --- |
| `expand_ms` | Text/component expansion before command classification; bitmap has no expansion work |
| `tessellate_ms` | Calls to `tessellate_primitives_with_scale` |
| `pack_ms` | Triangle conversion to packed GUI vertices, including transforms |
| `triangle_buffer_ms` | Triangle `create_buffer_init`, including descriptor/content preparation; excludes clip bind groups |
| `shadow_pack_ms` | Calls to `shadow_vertices_for_range` |
| `shadow_buffer_ms` | Calls to `shadow_vertex_buffer` |
| `pass_record_ms` | Render-pass begin, draw/state recording and explicit pass drop |

The existing Slug preparation timer is a separate interval in the same outer
encode scope. `residual_ms` subtracts it and the seven sidecars from encode;
it includes command classification, glyph/path collection, clip/bind-group
work, accounting, resource cleanup and instrumentation overhead. It is not a
single measured operation. Buffer creation timings measure CPU API work,
not GPU transfers or allocation counts. All intervals can include scheduling
delays. Stage percentiles cannot be added.

The sidecars are read and printed after the outer encode timer stops. The
normal frame rows, resource counters and same-frame GPU timestamps remain
unchanged. Header fields declaring unavailable production stage hooks still
describe the normal fixture; the separate sidecars describe only this probe.
Only the fixture's final, ordinary HUD-pass path publishes the sidecars. This
probe is not a general instrumented renderer for backdrop/layer early returns.

## Reproduce

For the historical capture, run the drivers in a disposable checkout at
`e5f4197b427b765f3140dbde9bdca06bb76f2ed8` with this study's Python files
copied to the same repository-relative directory. For a new capture, run
the anchor-checked generator on the checkout to be measured.

Use a new disposable directory and a new local evidence directory. Keep source roots
in separate Cargo target directories: path-package artifact names can collide
when a normal and modified source copy share a target. Build both text lanes
and both modes before acquiring the capture window.

```sh
python3 docs/reports/embedded-budget-230/stage-attribution/cpu-preparation/prepare.py \
  target/cpu-attribution/instrumented-new
python3 docs/reports/embedded-budget-230/stage-attribution/cpu-preparation/capture.py \
  target/cpu-attribution/capture-new target/cpu-attribution/instrumented-new --build-only
```

Coordinate with other host workloads before capture. When using a named
advisory gate, all cooperating build/test/capture processes must honor the
same gate path. A file lock alone does not establish that unrelated activity
is absent. The capture-only mode verifies binary and capture-source hashes,
refuses existing extracted rows, and performs no Cargo invocation.
Both drivers also accept `--gate` for their build/validation phases, refusing
an occupied gate before starting Cargo. Use it whenever another cooperating
capture might be running. Set `MIKUI_CAPTURE_GATE` to the shared lock file
or omit `--gate "$MIKUI_CAPTURE_GATE"` when running alone.

```sh
python3 docs/reports/embedded-budget-230/stage-attribution/cpu-preparation/capture.py \
  target/cpu-attribution/capture-new target/cpu-attribution/instrumented-new \
  --capture-only --gate "$MIKUI_CAPTURE_GATE"
python3 docs/reports/embedded-budget-230/stage-attribution/cpu-preparation/summarize.py \
  target/cpu-attribution/capture-new > target/cpu-attribution/capture-new/summary.json
python3 docs/reports/embedded-budget-230/stage-attribution/cpu-preparation/check.py \
  target/cpu-attribution/capture-new
```

The capture driver uses locked optimized test executables, two Cargo jobs,
disabled incremental/debug information, actual Metal and one test thread.
Five fresh processes per lane/mode produce 20 runs: each has one cold frame,
60 warm-before frames, one mutation frame and 60 warm-after frames. Lane and
control/probe order alternate by repeat. Thus each lane/mode has 600 warm
samples across five processes. The controls anchor probe overhead on the
same revision; the two text lanes use different geometry and fonts.

The summarizer checks every legacy frame, GPU tick and byte invariant before
joining the ordered sidecars. It checks matching resources across modes and
repeats, adapter/configuration identity, optimized feature-scoped build
identities and complete paired order. Summaries retain cold/mutation rows,
per-run distributions, the largest six warm CPU frames and their same-frame
stage values. Nearest-rank warm p95 uses rank 114 of 120. Pair differences
describe these samples; they are not an overhead correction or causal proof.

Run the locked validation matrix outside all measured intervals:

```sh
python3 docs/reports/embedded-budget-230/stage-attribution/cpu-preparation/validate.py \
  target/cpu-attribution/validation-new
```

Aggregate workspace gates separate the mutually exclusive console, web and
native showcase backends and macOS Python. The remaining feature suites run
as separate commands. GPU-only correctness checks and optional Bevy/controller
suites are not live interaction or performance acceptance.

## Acceptance scope

This bounded Mac fixture does not establish the physical minimum hardware
specification or representative 8 GB behavior. Windows acceptance, surface
acquisition/presentation, compositor behavior, visual acceptance and sustained
live host interaction remain open. No default production optimization follows
from these measurements, and #230 remains open.
