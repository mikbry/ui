# Performance baseline on two screens

Frame time and memory of the Graphics renderer on two screens, so that the
same run can be made again after the platforms are ported (issue #1213).
Words follow [ADR 0018](../../docs/architecture/0018-vocabulary-and-layers.md).

| Screen | What is built |
|---|---|
| `components` | the components example with its default `button` preview |
| `native-showcase` | the native showcase window: the same tree, sidebar, Lato faces and theme |

Both are built as `WgpuApp`, as the windows are, at 1280x720 logical and
scale 2.0 (2560x1440 physical).

## Repeat the run

```sh
scripts/performance-baseline.sh
```

It needs macOS, `jq` and a GPU adapter. It builds both screens in release,
then refuses to measure while a `cargo`, `rustc`, `clippy-driver`,
`wasm-pack` or `wasm-bindgen-test-runner` process runs, waits up to five
minutes for the 1-minute load average to settle (`PERF_MAX_LOAD`, by default a
quarter of the logical cores) and runs each screen three times, alternating.
It discards the runs if a build starts meanwhile. After the build, measuring
takes a little over a minute, plus the wait for the load.

A recorded run needs a clean tree (earlier result folders are ignored). For a
trial, use `--allow-dirty` (the record then says `"trial": true`) and
`--out <dir>` to write outside the repository. `--build-only` builds and stops.

Text has the weight the native window gives it; run with
`MIKUI_TEXT_SMOOTHING=antialiased` to measure the plain outlines with the same
binary.

## Interaction script

Fixed in [`measure.rs`](measure.rs) and copied into every result file.

1. 120 warm-up frames, not counted.
2. Four phases of 300 counted frames, each preceded by 30 uncounted idle
   frames:
   - `idle`: no input; the run fails if the scene is rebuilt;
   - `scroll`: 16 logical px per frame on the first scroll area that can move
     (the menu in `components`, the page in `native-showcase`), reversing at
     the ends if it reaches one;
   - `tab_focus`: one Tab press per frame;
   - `theme_toggle`: one light/dark toggle per frame.

A frame whose input changes nothing (scroll offset, focused node or theme)
fails the run. Frames run back to back, with no pacing.

## What each time contains

All times are in microseconds, per frame.

| Key | From and to |
|---|---|
| `interaction_us` | the input call. `scroll_area_by` rebuilds the scene inside this call |
| `update_us` | `update_frame`. Tab and theme rebuilds happen here; idle does nothing |
| `scene_us` | `interaction_us` + `update_us`: the whole scene update |
| `encode_submit_us` | creating the command encoder, the clear pass, `EmbeddedRenderer::render_into` (tessellation, glyph preparation, buffer creation), `finish` and `queue.submit` |
| `gpu_wait_us` | a blocking poll until this frame's own submission has completed |
| `frame_us` | the sum of the four intervals above, `scene_us` counted once |

`gpu_wait_us` is the completion latency of one frame with nothing else in
flight. It is not GPU busy time, and it includes wake-up and clock changes of
an otherwise idle GPU. One device, target and renderer serve the whole run.
Nothing is read back.

## Results

Each run has its own folder under `results/`, named by UTC time and the start
of the `crates` tree hash:

- `machine.json`: commit, `crates` tree hash (it survives a squash merge; the
  commit does not), count of changed paths, CPU, memory, cores, OS, power
  source, low-power mode, `rustc`, build profile, adapter, backend and load
  before and after. The load after includes the measuring itself.
- `<screen>-run<N>.json`: viewport, script, raw samples (`samples_us`),
  median, p95, p99 and max per phase (`stats_us`, nearest rank) and memory.

`footprint_bytes` is the physical footprint of the process, from
`/usr/bin/footprint`, at start (before the screen and the GPU device), after
warm-up and after each phase; `footprint_peak_bytes` is the peak so far. It
includes the offscreen target and its unused readback buffer, and the result
samples. `embedded_memory` is `EmbeddedRenderer::last_frame_memory` for the
last frame of a phase: logical GPU bytes of one frame, not device residency.

To compare two runs, compare the same screen, phase and key, on the same
machine, power source and `rustc`. Start with the median, and look at how far
the three runs differ before reading anything into a difference. p99 and max
are sensitive to other processes.

```sh
jq '.phases[] | {name, frame: .stats_us.frame_us}' results/*/components-run1.json
```

### Baseline of 22 December 2026

Folder [`20261222T122411Z-aa6d7f37`](results/20261222T122411Z-aa6d7f37/machine.json): Apple M4 Max, macOS 15.7.3, AC power,
release build, clean tree. No build was running and the 1-minute load average
was 3.44 before the first run; ordinary desktop applications were open.
Each cell is the lowest and the highest of the three runs. Times are in
milliseconds, memory in MiB.

| Screen | Phase | Frame, median | Frame, p95 | Scene, median | Encode + submit, median | GPU wait, median | Footprint |
|---|---|---|---|---|---|---|---|
| `components` | `idle` | 1.33 to 1.34 | 1.42 to 1.94 | 0.00 to 0.00 | 0.38 to 0.41 | 0.91 to 0.96 | 402 to 406 |
| `components` | `scroll` | 1.98 to 1.99 | 2.10 to 2.22 | 0.61 to 0.62 | 0.40 to 0.40 | 0.93 to 0.95 | 405 to 408 |
| `components` | `tab_focus` | 1.97 to 2.04 | 2.07 to 2.37 | 0.60 to 0.64 | 0.40 to 0.43 | 0.94 to 0.97 | 407 to 408 |
| `components` | `theme_toggle` | 2.25 to 2.28 | 2.45 to 2.54 | 0.60 to 0.62 | 0.53 to 0.67 | 1.00 to 1.01 | 408 to 409 |
| `native-showcase` | `idle` | 4.23 to 4.49 | 4.85 to 5.04 | 0.00 to 0.00 | 2.47 to 2.51 | 1.66 to 1.83 | 411 to 420 |
| `native-showcase` | `scroll` | 16.82 to 16.88 | 17.42 to 17.61 | 11.61 to 11.68 | 2.58 to 2.61 | 2.60 to 2.67 | 420 to 424 |
| `native-showcase` | `tab_focus` | 16.65 to 16.78 | 17.22 to 17.39 | 11.45 to 11.60 | 2.58 to 2.61 | 2.58 to 2.61 | 419 to 422 |
| `native-showcase` | `theme_toggle` | 16.66 to 16.73 | 17.25 to 17.43 | 11.50 to 11.55 | 2.67 to 2.68 | 2.51 to 2.56 | 418 to 421 |

## Limits

- The run is offscreen. It excludes the platform event loop, input dispatch
  from a window, window presentation and vsync. These are not frame times seen
  on a display.
- It draws through the embedded dispatcher (`EmbeddedRenderer`), not the
  windowed one. A change that only touches the windowed path does not show.
- `render_into` ignores layer markers, so a layer's contents are drawn without
  group compositing, and it skips the inside of backdrops. `last_frame` counts
  both (`layer_markers`, `backdrops`), for the last frame of each phase only.
- The target is `Rgba8Unorm` blended in linear light, with no present pass, as
  in the screenshot capture.
- The input calls are the app's methods, not events: scrolling skips the
  cursor hit test.
- An animation would advance with wall time. The run has none in `idle`.
