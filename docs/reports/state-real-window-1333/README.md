# State, views and tasks in a real window: recorded runs

Recorded for issue #1333. The design is
[ADR 0026](../../architecture/0026-state-views-and-async.md). Recorded on 25
December 2026 on an Apple M4 Max; the raw records are in
[`20261225T162903Z-5a2112d0`](20261225T162903Z-5a2112d0/summary.md).

The records name a commit of the working branch. Its `crates` tree,
`5a2112d0`, is the state of the code that ran; the merged code differs from it
in one test only.

## Results

All five runs are valid: the screen was unlocked, every frame after the first
was drawn, and the build is release.

**Large data (2 GiB).** After the window opened, no event took more than
12.8 ms, closing included.

| Run | Redraw busy, median / max | Close event | Close until `run` returns | Peak memory |
|---|---|---|---|---|
| loaded, streamed for 30 s, closed | 2.65 / 12.74 ms | 6.99 ms | 13.43 ms | 2,501 MiB |
| closed while loading | 0.35 / 8.94 ms | 5.71 ms | 13.62 ms | 1,212 MiB |

- No copy: the loading thread, the view and the reading thread saw the data at
  the same address, its type has no `Clone`, and the peak is 453 MiB above the
  2,048 MiB of data. The live table alone uses about as much.
- The worker dropped the last reference: 21 ms, off the interface thread.
- Loading took 0.46 s. All 795 pieces of text were accepted.
- Opening the window took one event of 36 ms, before the first frame. It drew
  no frame, but it is why `limit_met` is `false` in these two records.

**Live table (300 rows of 4 cells), 600 s each.**

| Updates | Frames drawn | Redraw busy, median / p99 / max | View run and compare, median / max | Memory after 5 s / at the end | Processor, of one core |
|---|---|---|---|---|---|
| 10 a second | 6,051 | 31.55 / 38.25 / 48.73 ms | 1.85 / 5.19 ms | 459 / 454 MiB | 35 % |
| 1,000 a second | 20,419 | 26.95 / 32.50 / 51.81 ms | 1.80 / 6.30 ms | 459 / 455 MiB | 103 % |
| none | 60, all at the start | 13.95 / 20.93 / 20.93 ms | none | 117 / 113 MiB | 0.23 % |

- **Updates faster than the screen** do not pile up: 600,124 were accepted,
  none was refused, and the last run of the view saw 600,102 of them. The view ran 20,421 times for 20,421 redraws,
  two of which the system skipped before the first frame.
- **Without updates the window is idle.** In seven of the nine minutes after
  the first, no event arrived or one did. In another, 812 short events arrived
  that the program did not ask for; none was a frame. After its first 5 s the
  process used 0.33 s of processor time in the ten minutes.
- **A redraw of the table is slow.** It takes more than 16 ms nearly every
  time, so about 34 frames a second is the most that this table reaches. A
  sample showed most of the time in laying out the text of every cell again on
  each rebuild, kerning included, although most cells did not change. Keeping
  the laid out text of unchanged cells is the missing part.

## Make the runs again

On macOS, with the screen unlocked and a clean tree:

```sh
scripts/record-real-window.sh --out docs/reports/state-real-window-1333
```

It takes a little over 30 minutes. The window stays on top of the others: a
covered window draws nothing. The exit code is 0 when every run is valid, 2
when one is only a trial (its record says why), and 1 on a failure. `--trial`,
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
the screen stayed unlocked, at least one frame was drawn and none was skipped
after the first drawn one. Other builds ran on the machine meanwhile, which can
only make a frame slower; each record says so. The large data refuses to start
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

## Web, Console and AppKit

Raw output: [`web-console-appkit.txt`](web-console-appkit.txt).

| Host | The live table's view | `examples/live_table.rs` | A program without a view |
|---|---|---|---|
| Web | refused: `this platform has no loop to run a view again; run the application with run_on` | stops before that: its `thread::spawn` panics with `operation not supported on this platform`, seen in the page as `RuntimeError: unreachable` | a table of three rows is mounted in the element with id `app` |
| Console | refused with the same error | the same error | the same table is drawn |
| AppKit window | refused with the same error, before a window opens | the same error | not tried |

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
