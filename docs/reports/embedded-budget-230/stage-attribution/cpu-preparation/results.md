# Repeated Metal CPU attribution observations

Twenty optimized test processes passed on 2026-12-13 UTC: five uninstrumented
anchor/probe pairs per text lane, with alternating lane and mode order. All
2,440 frame rows and 1,220 probe sidecars are retained as local evidence.
[The reproduction commands](README.md#reproduce) regenerate the capture
logs, source and build manifests, generated patch and run order outside
version control. [The reducer](summarize.py) produced a byte-identical summary on Python 3.14 with SHA-256
`bb879dca78353bd8f2a51f7177c08f537fad8e083cb5b4ccfa466eb8de531416`.

Compilation and all validation finished before capture. The build-only and
capture-only phases used the same named advisory gate. No other build/test
command from this run overlapped a measured interval, and capture-only invoked
no Cargo command. Host-wide process inspection was unavailable, so unrelated
activity and scheduling contention could not be excluded. These observations
are not isolated-host performance proof. No speedup, stable instrumentation
overhead, external-load diagnosis or budget-acceptance claim is made. Every
repeat is retained, including the slower fifth bitmap pair and CPU outliers.

The actual adapter was `Apple M4 Max / Metal`, timestamp period 1 ns, at
1920×1080 target and scene, single-sampled `Bgra8UnormSrgb`. The host was
Mac16,9, 14 CPU cores, 36 GiB unified memory, macOS 15.7.3 (24G419), arm64,
Rust/Cargo 1.100.1 and wgpu 30.0.1. Builds were locked, optimized at level 3,
without debug information/assertions, using two Cargo jobs and separate
normal/probe target directories. The [method](README.md) defines all timers
and limitations.

## Per-process anchors

Each cell is warm UI CPU **median / p95**, in milliseconds, across 120 frames
per process. Each lane/mode has 600 warm samples across five fresh processes.
The uninstrumented anchors use the same revision, scene and feature scope as
the corresponding probes. They are not the earlier report's historical runs.

| Lane | Repeat | Uninstrumented anchor | Instrumented probe |
| --- | ---: | ---: | ---: |
| Slug | 1 | 0.474 / 0.591 | 0.491 / 0.609 |
| Slug | 2 | 0.467 / 0.566 | 0.484 / 0.608 |
| Slug | 3 | 0.476 / 0.589 | 0.472 / 0.567 |
| Slug | 4 | 0.515 / 0.625 | 0.463 / 0.555 |
| Slug | 5 | 0.498 / 0.585 | 0.511 / 0.616 |
| Bitmap | 1 | 1.333 / 1.598 | 1.244 / 1.503 |
| Bitmap | 2 | 1.302 / 1.548 | 1.315 / 1.635 |
| Bitmap | 3 | 1.275 / 1.512 | 1.300 / 1.606 |
| Bitmap | 4 | 1.363 / 1.807 | 1.304 / 1.530 |
| Bitmap | 5 | 1.708 / 2.356 | 1.812 / 2.573 |

Probe-minus-anchor p95 differences span −0.070 to +0.042 ms in Slug and
−0.277 to +0.217 ms in bitmap. Their changing signs and drift prevent a
constant-overhead correction. No slower sample was removed. Slug has one
warm CPU sample above 1 ms in each mode; bitmap has 600/600 in each mode.
Those counts describe this fixture and do not establish hardware acceptance.
The cold and mutation samples and both 60-frame warm phase distributions are
available in the locally generated summary.

## Location of measured encode wall time

For each probe process, a fraction is the sum of an interval's 120 warm
durations divided by the sum of the same frames' inclusive encode durations.
The table gives the range across five processes. These are elapsed-time
locations, including possible scheduling delays, rather than sampled thread
CPU costs or proof of the cause of an outlier. The minima/maxima in different
rows need not belong to the same process.

| Interval | Slug encode fraction | Bitmap encode fraction |
| --- | ---: | ---: |
| Existing Slug preparation | 58.10–58.57% | unavailable |
| Expansion | 19.12–19.51% | 0.0011–0.0015% |
| Tessellation | 2.66–2.93% | 23.31–27.16% |
| Triangle packing | 2.66–2.87% | 34.05–37.49% |
| Triangle buffer initialization | 8.49–8.76% | 30.34–32.78% |
| Shadow packing | 0.052–0.070% | 0.023–0.032% |
| Shadow buffer initialization | 2.66–2.82% | 2.33–2.49% |
| Pass recording | 0.72–0.78% | 0.17–0.27% |
| Residual | 4.57–4.69% | 4.23–5.65% |

The probe puts separate boundaries around preparation, packing and buffer API
work. The same-frame evidence does not justify attributing the encode residual
to pass recording, treating buffer initialization as measured bus traffic,
or choosing a production optimization. Individual stage percentiles are not
additive. The existing production timer hooks remain unchanged.

The largest warm Slug probe sample was repeat 5, frame 98: UI CPU 1.897084 ms,
encode 1.881000 ms, existing Slug preparation 1.070918 ms, expansion
0.468042 ms, tessellation 0.195624 ms and pass recording 0.007167 ms. Its
same-frame HUD GPU interval was 0.233917 ms and Slug geometry upload was zero.
The largest Slug anchor sample was repeat 4, frame 81, at 1.580750 ms UI CPU;
its encode and Slug preparation intervals were 1.549625 and 0.934669 ms.
No new disjoint stages are inferred for the uninstrumented anchor.

The largest bitmap probe sample was repeat 5, frame 102: UI CPU 3.304126 ms,
encode 3.284667 ms, tessellation 1.424958 ms, packing 0.886624 ms, triangle
buffer initialization 0.818500 ms and pass recording 0.008584 ms. Its HUD GPU
interval was 0.294167 ms. The summary retains the six largest warm CPU frames
from every run, their full same-frame fields, and stage means for those six
versus the remaining 114 warm frames. These are observations, not a diagnosis
of host contention or of the historical #745 tail.

## Invariants and scope

All 20 processes reported actual Metal. Every frame's raw HUD timestamp pair
advanced and agreed with its logged duration. Resource counters matched
exactly by lane/frame across all repeats and both modes. Normal frame rows
passed the preserved parser's CPU/byte sum, phase, target and GPU checks before
sidecars were joined. Each sidecar matched its frame/phase and its disjoint
durations fit inside inclusive encode, allowing only logger rounding tolerance.

Slug geometry upload was 107,580 bytes on each cold frame and zero on every
warm and mutation frame. Resident arena capacity was 458,752 bytes throughout.
Warm triangle/shadow initialization payload was 89,400 bytes. Peak listed UI
memory was 573,560 bytes in Slug and 3,851,400 bytes in bitmap; the host target
adds 8,294,400 bytes separately. These source-accounted resources exclude CPU
heap/driver allocations and are not a complete memory-ceiling proof. The
selection mutation increased the transient Slug draw allocation by 16 bytes.

Source revision was `e5f4197b427b765f3140dbde9bdca06bb76f2ed8`; the checkout's
Rust sources and lockfile remained unchanged. The preserved disposable copy
matched the current generator exactly and differed in only its two intended
instrumentation files. An earlier exploratory batch without bitmap probe
sidecars was excluded; all included pairs have distinct hashed anchor/probe
executables and complete sidecars. This revision differs from the earlier
stage report, so its timing difference is not a controlled regression result.

The [locked validation matrix](validation.md) is separate from measurement.
Physical minimum-spec/representative 8 GB evidence and Windows acceptance
remain open, as do presentation/compositor, visual and live-host acceptance.
The fixture does not authorize closing #230 or changing production defaults.
