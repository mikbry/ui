# The live table in both macOS windows: recorded runs

Recorded for issue #1444 on 31 December 2026 on an Apple M4 Max, commit
`14dba2fbf` of the working branch. `mikui::run` opens the AppKit window on
macOS; the winit window is recorded beside it. The program, the method and the
words are those of the [recorded runs of #1333](../state-real-window-1333/README.md).

Each window was recorded twice, in turn: AppKit, winit, AppKit, winit. A run
lasted 45 s. Every run is valid: release build, screen unlocked, no frame
skipped after the first drawn one. Other builds ran on the machine during all of
them, which can only make a frame slower.

## Results

The table has 300 rows of 4 cells. Each cell gives the first and second round.

| | AppKit | winit |
|---|---|---|
| Processor, no updates, from 10 s after the start, of one core | 0.00 / 0.00 % | 0.00 / 0.00 % |
| Processor, 10 updates a second, from 10 s after the start | 8.43 / 8.30 % | 5.01 / 4.96 % |
| Processor time for each run of the view, 10 updates a second | 12.7 / 12.9 ms | 8.2 / 8.5 ms |
| Processor time for each run of the view, 1,000 updates a second | 13.1 / 12.5 ms | 7.8 / 7.7 ms |
| Redraw busy, median, 10 updates a second | 11.30 / 9.40 ms | 4.45 / 4.65 ms |
| Redraw busy, median, 1,000 updates a second | 11.80 / 11.90 ms | 4.85 / 4.80 ms |
| Wake busy, median, 10 updates a second | 0.05 / 2.00 ms | 2.00 / 1.95 ms |
| Wake busy, median, 1,000 updates a second | 0.05 / 0.05 ms | 2.35 / 2.35 ms |
| Longest redraw, 1,000 updates a second | 1,142.59 / 45.45 ms | 140.43 / 20.44 ms |

- **At rest neither window uses the processor.** Without updates each ran the
  view once.
- **An update costs more in the AppKit window,** about 4 to 5 ms of processor
  time. It publishes an accessibility tree after each run and the winit window
  does not. These runs do not measure how much of the difference that is.
- **Compare wake and redraw together.** The view runs in the wake event or in
  the redraw that follows, and the two windows do not always choose the same.
- **One frame of the first AppKit round took 1,142.59 ms.** The cause is not
  known. The longest of the second round took 45.45 ms.
- Processor time for each run of the view is that of the whole run, the start
  included, divided by the runs of the view.
- The time from the close to the return of `run` is in the records, but does not
  compare the windows: the AppKit window is already closed when it starts.

## Make the runs again

On macOS, with the screen unlocked and a clean tree, for each window:

```sh
scripts/record-real-window.sh --window appkit --seconds 45 --only table --out <dir>
scripts/record-real-window.sh --window winit --seconds 45 --only table --out <dir>
```

## Records

- [appkit, `20261231T082543Z-48a4c8f4`](appkit/20261231T082543Z-48a4c8f4/summary.md)
- [appkit, `20261231T083021Z-48a4c8f4`](appkit/20261231T083021Z-48a4c8f4/summary.md)
- [winit, `20261231T082802Z-48a4c8f4`](winit/20261231T082802Z-48a4c8f4/summary.md)
- [winit, `20261231T083240Z-48a4c8f4`](winit/20261231T083240Z-48a4c8f4/summary.md)
