# The live table with kept text: recorded runs

Recorded for issue #1424 on 29 December 2026, on an Apple M4 Max with macOS
15.7.3. The program, the recorder and the method are those of
[the runs of #1333](../state-real-window-1333/README.md): a real window with 300
rows of 4 cells, in release.

`before` is `main` at 2d6949940. `after` is the branch at 8123aac0a: laid out
text is kept, and what a clip hides is not drawn. The `after` commit in the records
is one of the working branch. Before and after were recorded
in turn, 90 s for each run. `after-3` is a longer one, 300 s for each run.

## Results

**Ten updates a second.** Times are of the interface thread, busy with one
redraw.

| Run | Redraws | Median | p95 | p99 | Max | Redraws under 16 ms | Load average, start / end |
|---|---|---|---|---|---|---|---|
| [before-1](before-1/summary.md) | 958 | 27.25 ms | 29.00 ms | 34.05 ms | 49.57 ms | about 4 % | 20.4 / 9.0 |
| [before-2](before-2/summary.md) | 957 | 28.85 ms | 37.15 ms | 47.55 ms | 91.55 ms | about 2 % | 14.3 / 11.6 |
| [after-1](after-1/summary.md) | 967 | 4.45 ms | 6.25 ms | 10.70 ms | 19.33 ms | 99.8 % | 11.4 / 7.1 |
| [after-2](after-2/summary.md) | 829 | 4.65 ms | 7.10 ms | 16.35 ms | 99.31 ms | 98.9 % | 12.4 / 11.9 |
| [after-3](after-3/summary.md) | 2,022 | 4.55 ms | 8.25 ms | 13.85 ms | 289.82 ms | 99.2 % | 10.4 / 8.0 |

- **The median is under 8 ms** in every run.
- **99 of 100 under 16 ms:** met in two runs of three, and by the three together
  (27 of 3,818 redraws were slower, so 99.3 % were under). `after-2` missed it,
  with 9 slow redraws of 829.
- **The machine was not quiet.** Other work ran on it all the time, as the load
  averages show. A recording on a quiet machine is missing.

**The other runs**

| Updates | Redraw median, before | Redraw median, after | Frames a second, before | Frames a second, after | Processor, of one core, before | after |
|---|---|---|---|---|---|---|
| 10 a second | 27.25 / 28.85 ms | 4.45 / 4.65 / 4.55 ms | 10.5 / 10.5 | 10.6 / 9.1 / 6.7 | 32 / 34 % | 8 / 7 / 6 % |
| 1,000 a second | 30.25 / 32.95 ms | 4.65 / 4.80 / 4.90 ms | 31 / 27 | 115 / 117 / 114 | 102 / 100 % | 85 / 89 / 88 % |

- With 1,000 updates a second, 99.3 % or more of the redraws after the change
  were under 16 ms. The slowest took 472 ms.
- With no updates, a window draws about 60 frames at its start and then none,
  before and after.

**Memory**

| Run | Before, last reading in the run | After, last reading in the run | Peak, before | Peak, after |
|---|---|---|---|---|
| 10 a second | 463 / 458 MiB | 448 / 453 / 447 MiB | 477 / 495 MiB | 488 / 459 / 471 MiB |
| 1,000 a second | 462 / 458 MiB | 452 / 447 / 453 MiB | 468 / 500 MiB | 484 / 494 / 804 MiB |
| none | 116 / 118 MiB | 103 / 101 / 104 MiB | 496 / 482 MiB | 455 / 454 / 450 MiB |

The kept text itself is about 1 MB for this table. The peak of 804 MiB happened
once, in a run that also had single redraws of 427 and 472 ms while the load was
at 15. The six readings of that run are between 443 and 453 MiB. In the runs of
#1333, of 600 s, the peak was 511 MiB. The cause was not looked for.

## Fewer frames than updates

In `after-2` and `after-3` the view ran 766 times for 899 updates and 1,955
times for 3,000. No update was lost. The updates were already late when they were
sent. A temporary probe, not in the repository, read the time in the sending
thread just before each update, in two more runs of 150 s. The thread was more
than 20 ms late for 1,292 and 1,338 of its 1,500 updates, by 79 and 73 ms in the
median of these, so two updates often came together. Why it was late was not
proven. The likely reason is that macOS delays the timers of a process that is
mostly idle, which this one now is. The probe does not tell a late wake from time
spent in the update before. In `after-1` each update had its own view run.

## What is left in a redraw

Measured without a window, with the example
[`table_redraw`](../../../crates/mikui/examples/table_redraw.rs), on the same
busy machine, on 28 December, before the branch moved to 2d6949940. Medians of
several runs, ten cells with new values:

| Part | Before | After |
|---|---|---|
| Layout and painting of the tree | 8.8 to 9.1 ms | 3.1 to 3.5 ms |
| Drawing | about 12 to 13 ms | about 0.9 ms |
| The view | about 2.3 ms | about 2.3 ms |

A change that widens a column lays out all of its cells again, and takes 7.3 to
11.7 ms as a whole.

## Make the runs again

```sh
scripts/record-real-window.sh --only table --seconds 90 --out <dir>
```
