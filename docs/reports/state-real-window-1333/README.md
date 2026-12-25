# State, views and tasks in a real window: recorded runs

Part B of issue #1333. The design is
[ADR 0026](../../architecture/0026-state-views-and-async.md).

| Run | State |
|---|---|
| large data | **not recorded yet** |
| live table, 10 updates a second | **not recorded yet** |
| live table, about 1,000 updates a second | **not recorded yet** |
| live table, no updates | **not recorded yet** |
| Web, Console and AppKit | recorded, 25 December 2026 |

The recorder is ready. The screen of the machine was locked, so no frame could
be drawn and no run could be valid.

## Make the runs

On macOS, with the screen unlocked, a clean tree and no build running:

```sh
scripts/record-real-window.sh --out docs/reports/state-real-window-1333
```

It takes a little over 30 minutes. Keep the window visible and leave the
machine alone. It writes a folder with one JSON record for each run and a
`summary.md` table. The exit code is 0 when every run is valid, 2 when one is
only a trial (its record says why), and 1 on a failure. `--trial`,
`--seconds N` and `--only large|table` are for trying the recorder.

## Method

The program is the example
[`recorded_runs`](../../../crates/mikui/examples/recorded_runs/main.rs), run
in release with `wgpu,macos-winit,slug` and `MIKUI_APPKIT=winit`, through
`mikui::Application::run`. What an application would write imports `mikui`
only: [`live_table.rs`](../../../crates/mikui/examples/live_table.rs) and
[`large_data.rs`](../../../crates/mikui/examples/recorded_runs/large_data.rs).

| Run | What happens |
|---|---|
| `large` | 2 GiB of numbers that do not compress are written on a worker, with progress, and held in a state as an `Arc` of a type without `Clone`. The worker then reads them and appends a piece of text every 10 ms for up to 30 s, and the window is closed. The window shows the last 30 lines only |
| `large-close-loading` | the window is closed at 25 % of the load |
| `table-10`, `table-1000` | the live table's view of 300 rows, updated every 100 ms or every 1 ms by a thread, for 600 s |
| `table-idle` | the same view with no updates, for 600 s |

**Frame time** is the time the interface thread is busy with one delivered
event, from the delivery to its return, view runs included. The time blocked
until the system gives a drawable is taken out and recorded apart. Both are
kept by kind of event. The limit of 16 ms is on every event, and on the time
from `CloseRequested` until `run` returns. Events over the limit are listed
(the first 200) and counted, those before the first drawn frame apart.

**The last reference** to the large data is the worker's. The application does
this: after its stream ends, the worker waits until it holds the only `Arc`,
then drops it. The states are freed with the window, so the drop is never on
the interface thread. The record says on which thread it happened, how long it
took, and the address of the data wherever it was seen.

**Memory** is the physical footprint of the process, as in the
[performance baseline](../../../examples/performance-baseline/README.md): at
start, after 5 s and then every minute, before the close, and the peak that
the system kept. **Processor use** is the processor time of the process over
the run, in percent of one core; `samples` has it at each reading.

**A run is valid** when it was not asked for as a trial, the build is release,
the screen stayed unlocked, no build ran, at least one frame was drawn and
none was skipped after the first drawn one. The large data refuses to start
with less than 8 GB of memory available, and the program refuses to run when
`CI` is set.

## Limits

- A frame's time is what the interface thread does. It does not say when the
  frame reached the display, nor how long the GPU worked on it.
- Time the thread spends outside a delivered event is not seen, except between
  the close and the return of `run`.
- The histograms have steps of 0.05 ms up to 50 ms; the maximum is exact.
- Reading the footprint can pause the process. A listed event that started
  while it was read has `during_memory_sample: true`.
- The recorder wakes the window once, at the end, to close it, and its script
  reads memory from outside once a minute.
- One machine, one window of the default size, macOS on winit only.

## A fault found while trying the recorder

With 300 rows the table takes more than 16 ms to rebuild. In a release trial
on an Apple M4 Max, with the screen locked (so nothing was drawn), at 10
updates a second:

| Event | What it does | Busy time |
|---|---|---|
| `wake` | applies the update, runs the view, applies the differences | up to 10.6 ms |
| `redraw` | lays out and walks the tree again; the surface then gives nothing to draw into | median 17.5 ms, maximum 19.9 ms |

Drawing comes on top of the second when the screen is unlocked. In a 15 s
sample of the same build, 1073 of the 1147 samples inside an event were in
`walk_app_tree_inner_with_snapshot` and its layout, and 894 were in
`CompositeTextSystem::layout`: the text of every cell is laid out again on
every rebuild, kerning included, although most cells did not change. Nothing
in this change alters that; keeping the laid out text of unchanged cells is
the part that is missing.

## Web, Console and AppKit

Raw output: [`web-console-appkit.txt`](web-console-appkit.txt).

| Host | The live table's view | `examples/live_table.rs` | A program without a view |
|---|---|---|---|
| Web | refused: `this platform has no loop to run a view again; run the application with run_on` | stops before that: its `thread::spawn` panics with `operation not supported on this platform`, seen in the page as `RuntimeError: unreachable` | a table of three rows is mounted in the element with id `app` |
| Console | refused with the same error | the same error | the same table is drawn |
| AppKit window | refused with the same error, before a window opens | the same error | not tried, the screen was locked |

What is missing:

- **All three.** `Application::run` in
  [`mikui`](../../../crates/mikui/src/application.rs) calls
  `into_single_window` in
  [`mikui-core`](../../../crates/core/src/application.rs), which refuses a view,
  a state, a resource or a task. A host runs views through
  `Application::run_on`, which needs a `Platform`; only winit has one
  (`crates/graphics/src/winit_platform.rs`).
- **Web.** `mikui-web` has no `Platform` over the page's loop. It also has no
  threads: `live_table` feeds its table from one, and `spawn_blocking` is not
  there on `wasm32`. A page's example needs a task that waits on the page's
  clock instead.
- **Console.** `mikui-console` has no `Platform` over its terminal loop.
- **AppKit window.** The host of `mikui-graphics` without winit
  (`crates/graphics/src/app/appkit_host.rs`) has its own loop and no
  `Platform`, so it has nothing to give `run_on`.
