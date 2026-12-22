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
