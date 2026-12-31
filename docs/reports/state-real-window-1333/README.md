# State, views and tasks in a real window: recorded runs

Recorded for issue #1333. The design is
[ADR 0026](../../architecture/0026-state-views-and-async.md). Recorded on 25
December 2026 on an Apple M4 Max. The raw records:

- [`20261225T162903Z-5a2112d0`](20261225T162903Z-5a2112d0/summary.md): all five
  runs, the first recording.
- [`20261225T185047Z-97da24a3`](20261225T185047Z-97da24a3/summary.md): the large
  data again, with a recorder that also keeps a redraw's time with the wait for
  a drawable.

The last part of a folder's name is the `crates` tree that ran. The commit in a
record is one of the working branch.

## Results

Every run is valid: the screen was unlocked, every frame after the first was
drawn, and the build is release.

**Large data (2 GiB).** No copy is made, and closing takes under 16 ms. That no
frame takes more than 16 ms is **not shown for a busy machine**: two redraws of
the second recording did.

| Run | Redraw busy, median / max | Redraw with the wait for a drawable, median / max | Close event | Close until `run` returns | Peak memory |
|---|---|---|---|---|---|
| streamed for 30 s, first | 2.65 / 12.74 ms | not kept; the longest wait was 17.33 ms | 6.99 ms | 13.43 ms | 2,501 MiB |
| streamed for 30 s, second | 2.80 / 22.92 ms | 3.05 / 22.96 ms | 8.93 ms | 14.78 ms | 2,500 MiB |
| closed while loading, first | 0.35 / 8.94 ms | not kept; the longest wait was 15.81 ms | 5.71 ms | 13.62 ms | 1,212 MiB |
| closed while loading, second | 0.45 / 9.58 ms | 0.85 / 16.12 ms | 5.74 ms | 10.29 ms | 1,038 MiB |

- **Busy time over 16 ms:** none of 855 redraws in the first recording, 2 of 509
  in the second (22.92 and 16.21 ms). Builds ran on the machine during both.
- **What the slow redraws were.** A temporary probe, not in the repository, read
  the thread's processor time around each of 2,663 redraws in five more runs.
  No redraw used more than 12.6 ms of it. Eight were busy for more than 16 ms,
  up to 47.5 ms, all in one run, and used at most 5.4 ms. So the thread was
  waiting, most likely for a processor. The probe cannot exclude a wait inside
  the graphics system. A recording on a quiet machine is missing.
- **The wait for a drawable** is what holds a window to the rate of its display:
  one refresh at 60 Hz is 16.7 ms. Counted with it, 20 of the 509 redraws took
  more than 16 ms.
- **No copy:** the loading thread, the view and the reading thread saw the data
  at the same address, its type has no `Clone`, and the peak is about 450 MiB
  above the 2,048 MiB of data. The live table alone uses about as much.
- The worker dropped the last reference, in about 22 ms, off the interface
  thread.
- Loading took 0.47 s. Every piece of text was accepted.
- Opening the window took one event of 36 to 39 ms, before the first frame. It
  drew no frame, but it alone would make `limit_met` `false`.

**Live table (300 rows of 4 cells), 600 s each.**

| Updates | Frames drawn | Redraw busy, median / p99 / max | Wake event, median / max | Memory after 5 s / at the end | Processor, of one core |
|---|---|---|---|---|---|
| 10 a second | 6,051 | 31.55 / 38.25 / 48.73 ms | 1.85 / 5.19 ms | 459 / 454 MiB | 35 % |
| 1,000 a second | 20,419 | 26.95 / 32.50 / 51.81 ms | 1.80 / 6.30 ms | 459 / 455 MiB | 103 % |
| none | 60, all at the start | 13.95 / 20.93 / 20.93 ms | none | 117 / 113 MiB | 0.23 % |

- A wake event applies the updates. It also runs the view and compares the
  result, except when the view waits for the next redraw, which then does it.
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
scripts/record-real-window.sh --window winit --out docs/reports/state-real-window-1333
```

`--window winit` records the window that these records have. Without it the
recorder records the AppKit window (`--window appkit`, the default).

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

The records here were made this way. The recorder now takes `--window`: `winit`
builds and starts as above; `appkit`, the default, builds with `wgpu,slug` and
starts without `MIKUI_APPKIT`. A new record names its window and has
`processor_at_rest`: the processor time from 10 s after the first event until
just before the window is closed, or `null` if the window closes sooner. It
starts that late because a new AppKit window keeps its loop turning for a while
after it is shown, also without any code of ours. In a run with updates the
window is not at rest, and the field is the processor time under updates. The
records here do not have it.

| Run | What happens |
|---|---|
| `large` | 2 GiB of numbers that do not compress are written on a worker, with progress, and held in a state as an `Arc` of a type without `Clone`. The worker then reads them and appends a piece of text every 10 ms for up to 30 s, and the window is closed. The window shows the last 30 lines only |
| `large-close-loading` | the window is closed at 25 % of the load |
| `table-10`, `table-1000` | the live table's view of 300 rows, updated every 100 ms or every 1 ms by a thread, for 600 s |
| `table-idle` | the same view with no updates, for 600 s |

**Frame time** is the time the interface thread is busy with one delivered
event, from the delivery to its return, view runs included. The time blocked
until the system gives a drawable is taken out and recorded apart. Both are kept
by kind of event, and since the second recording so is their sum. The limit of
16 ms is on the busy time of every event, and on the time from `CloseRequested`
until `run` returns. Events over the limit are listed (the first 200) and
counted, those before the first drawn frame apart.

**The last reference** to the large data is the worker's. The application does
this: after its stream ends, the worker waits until it holds the only `Arc`,
then drops it. The states are freed with the window, so the drop is never on
the interface thread. The record says on which thread it happened, how long it
took, and the address of the data wherever it was seen.

**Memory** is the physical footprint of the process, as in the [performance
baseline](../../../examples/performance-baseline/README.md): at start, after 5 s
and then every minute, before the close (not in `large-close-loading`), and the
peak that the system kept. **Processor use** is the processor time of the
process over the run, in percent of one core; `samples` has it at each reading.

**A run is valid** when it was not asked for as a trial, the build is release,
the screen stayed unlocked, at least one frame was drawn and none was skipped
after the first drawn one. Other builds ran on the machine meanwhile, which can
only make a frame slower; each record says so. A run whose window is closed
early, or whose data is loaded before the early close, is refused. The large
data refuses to start with less than 8 GB of memory available, and the program
refuses to run when `CI` is set.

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
- One machine, one window of the default size; these records have macOS on winit
  only.

## Web, Console and AppKit

**Note, 31 December 2026:** since issue #1444 the AppKit window runs views. The
table and the raw output show what was seen when they were recorded.

Raw output: [`web-console-appkit.txt`](web-console-appkit.txt).

| Host | The live table's view | `examples/live_table.rs` | A program without a view |
|---|---|---|---|
| Web | refused: `this platform has no loop to run a view again; run the application with run_on` | stops before that: its `thread::spawn` panics with `operation not supported on this platform`, seen in the page as `RuntimeError: unreachable` | a table of three rows is mounted in the element with id `app` |
| Console | refused with the same error | the same error | the same table is drawn |
| AppKit window | refused with the same error, before a window opens | the same error | not tried |

What is missing:

- **Both Web and Console.** `Application::run` in
  [`mikui`](../../../crates/mikui/src/application.rs) calls
  `into_single_window` in
  [`mikui-core`](../../../crates/core/src/application.rs), which refuses a view,
  a state, a resource or a task. A host runs views through
  `Application::run_on`, which needs a `Platform`; winit and the AppKit loop
  have one (`crates/graphics/src/winit_platform.rs` and
  `crates/graphics/src/appkit_platform.rs`).
- **Web.** `mikui-web` has no `Platform` over the page's loop. It also has no
  threads: `live_table` feeds its table from one, and `spawn_blocking` is not
  there on `wasm32`. A page's example needs a task that waits on the page's
  clock instead.
- **Console.** `mikui-console` has no `Platform` over its terminal loop.
