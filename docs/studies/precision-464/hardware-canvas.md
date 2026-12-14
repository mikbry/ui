# Hardware Chrome follow-up for #464

**The bounded canvas candidate passes all 25 cases on independent-host
Chrome / Apple M4 Max Metal. Keep production rendering, shaders,
`INTERMEDIATE_FORMAT` and tokens unchanged.** This advances only the
[#744 native study](opaque-msaa.md) and [#764 canvas study](canvas.md).
It establishes hardware-browser pixel evidence for this fixture, not a
production migration, performance win or closure of #464. The #276 shadcn
example is untouched.

## Hardware identity and provenance

Measured 2026-12-12 with installed **Chrome 158.0.8127.108**, revision
`5ff9b21a37fbc784561076fb23670ae4694bb605`, on macOS 15.7.3. All 25 actual
WebGPU adapter requests report vendor `apple`, architecture `metal-3`, and
`isFallbackAdapter=false`; device and description are privacy-empty.
Browser-target CDP identifies vendor **4203 / 0x106b**, driver Apple 15.7.3,
and `ANGLE Metal Renderer: Apple M4 Max`. WebGPU and GPU compositing are
reported enabled. The independently collected [Dawn diagnostics](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/studies/precision-464/hardware-canvas-dawn.json) include
`<Integrated GPU> Metal backend - Apple M4 Max` and a separate CPU Vulkan
SwiftShader adapter. Enumeration of the latter does not mean it was used:
the selected WebGPU adapter is Apple/non-fallback in every case.

The WebGPU architecture value is independent of ANGLE: Dawn's
[Metal physical-device implementation](https://dawn.googlesource.com/dawn/+/refs/heads/chromium/8029/src/dawn/native/metal/PhysicalDeviceMTL.mm)
assigns `metal-3` from the actual Metal device's supported family.
[CDP SystemInfo](https://chromedevtools.github.io/devtools-protocol/tot/SystemInfo/)
supplies the additional browser GPU diagnostics. A requested flag or Mac
user-agent alone is insufficient. The final acceptance helper requires
Apple identity, a reported `metal-N` architecture, non-fallback status,
an Apple browser GPU, a Metal renderer and no selected software identity.
Unknown or privacy-empty required identity fails rather than skips.

Follow the [canvas build and baseline instructions](canvas.md#reproduction-and-validation)
through the wasm-bindgen step. For the hardware run, use installed Chrome
with the same flags as the independent host:

```sh
REQUIRE_APPLE_METAL=1 \
CHROME_BIN='/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' \
CHROME_EXTRA_ARGS='--enable-unsafe-webgpu --use-angle=metal' \
  node docs/studies/precision-464/run-canvas.mjs
```

[Results](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/studies/precision-464/hardware-canvas-results.json) retain the executable, complete meaningful argv (ephemeral profile path normalized),
CDP GPU diagnostics, all descriptors, source/WASM hashes, probes,
comparisons and screenshot hashes. [Screenshots](https://github.com/mikbry/ui/tree/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/studies/precision-464/hardware-evidence) retain
all 25 compositor captures. Uncompressed raw/display buffers stay ignored
under `target/precision-464/hardware-canvas/`.
The host recorded identical input hashes before/after the run and empty
runner stderr. [Independent verification](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/studies/precision-464/hardware-canvas-verification.json)
rechecked every adapter/capability record and all 75 raw/display/PNG hashes.
The final independent-host recapture used the final canvas JS, runner,
adapter checks, Rust fixture, production canvas/present sources and built
WASM. Source hashes refer to that revision. Earlier Dawn
diagnostics remain separately attributed to their original source hashes.

## Capabilities and measured behavior

The adapter advertises 27 features, including `timestamp-query`. The actual
device enables only `core-features-and-limits`; timestamp queries remain
disabled. Adapter/device maximum 2D dimensions are **16384 / 8192**;
maximum buffer sizes are **4294967292 / 268435456** bytes. Both full numeric
limit sets and the exact device request are retained. The renderer requests
its ordinary limits and no optional features.

The original 17 opaque cases remain: both themes, direct production canvas,
linear8 and candidate sRGB storage at 1x/4x, both positive present views,
missing/double OETF negatives, and a fresh-page repeat. Successful rendering,
explicit resolve, sampling and copy/readback exercise the required format
capabilities directly. WebGPU has no general per-format capability query.

Dark neutral-channel interiors are identical at 1x and 4x:

| Path | Surface | Halo | Card | White .5 | Gray .5 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Shipped direct canvas | 10 | 10 | 22 | 132 | 128 |
| Linear8 raw storage | 1 | 1 | 2 | 128 | 55 |
| Linear8 after present | 13 | 13 | 22 | 188 | 128 |
| Candidate sRGB after present | 10 | 12 | 23 | 188 | 127 |
| Missing OETF negative | 1 | 1 | 2 | 128 | 54 |
| Double OETF negative | 55 | 61 | 85 | 223 | 187 |

Linear8 loses the near-black distinction before presentation; the candidate
retains surface < halo < card without changing scene colors or tokens.
Opaque candidate present views are byte-identical over the full frame.
The geometric witness changes 39 pixels with 4x in each theme. The repeated
dark sRGB 4x frame is byte-identical. Light surface/halo/card is
255/245/255 for linear8, versus 255/244/255 for the candidate. Candidate
versus linear8 maximum full-frame channel changes are 4 dark and 1 light.

Eight additional cases cover transparent linear8, sRGB shader-encoded
present and sRGB-attachment present at both sample counts, plus the
incorrect opaque-present flag at both counts. Only fixture descriptors
change: zero source clear, premultiplied canvas and the real present shader's
transparent flag. A quarter-gray half-alpha geometric witness distinguishes
correct handling from the negative.

Both positive candidate views agree within one byte over the full frame.
Half-white stores source sRGB RGB/alpha **188/128** and presents **128/128**;
its quarter-gray witness presents **32/128** (linear8 gives **31/128**).
Full-coverage gray stays within one byte of 128 at alpha 255. Every positive
transparent output pixel has RGB <= alpha, and every zero-alpha output has
zero RGB. Source halo storage can quantize to RGB 2 / alpha 0; correct present
sanitizes it to zero. The negative leaks that RGB, presents half-white
**188/128**, and moves the witness to **44/128**. Its maximum channel error
against correct present is 60. This establishes that a transparent
candidate cannot reuse the opaque sRGB-view present flags unchanged.

Every hardware canvas/compositor comparison has **zero byte error**, including
transparent output composited over the fixture's white page. This is measured
compositor evidence, distinct from checking copied texture alpha.

## Comparison and remaining limits

The unchanged #764 SwiftShader baseline gives dark linear8 **13/13/22** and
candidate **10/12/22** after present. Hardware gives **13/13/22** and
**10/12/23**. Across the 17 shared cases, maximum probe deltas are 1 raw and
2 presented bytes (the latter in the double-encode negative). Only one
complete raw frame and one display frame hash match exactly; this is not a
claim of whole-frame cross-adapter equality. Browser versions and current
production-source hashes also differ, so small changes cannot be attributed
solely to the GPU backend. The precision conclusion and negative-control
separation agree with #764 and #744's native evidence.

The 50 recorded submission observations include cold setup, instrumentation,
readback and scheduling. They are not GPU timestamps or comparative production
frame timings. Warm GPU timing, sustained presentation, resize/loss, DPR
variants, backdrop/disabled-layer integration and broad scene migration still
need separate evidence before a production decision.

## Agent sandbox and local validation

Agent-side installed Chrome aborted loading `libaperitif.dylib` with
`file system sandbox blocked open()`. Cached Chrome Headless Shell trapped at
`bootstrap_check_in org.chromium.Chromium.MachPortRendezvousServer.<pid>:
Permission denied (1100)`. Escalation retries produced the same failures,
before adapter discovery. These failed attempts are separate from the
successful independent-host execution above. No SwiftShader substitution was
made in this follow-up.

Exact stderr, `run-apple-metal.sh`, and `host-acceptance.txt` remain ignored
under `target/precision-464/hardware/`. The command builds the existing fixture
with Cargo.lock and matching wasm-bindgen 0.2.130 before running the browser.
Hardware mode rejects software, disabled-GPU, single-process and in-process-GPU
flags. Success writes `hardware-canvas/results.json`; failure exits nonzero
and writes `failure.json`. A previous results file is removed before starting.

The [validation manifest](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/studies/precision-464/hardware-canvas-validation.json) records the
existing preflight and all 78 supplemental checks through the shared gate:

| Check | Result |
| --- | --- |
| Locked full workspace tests/build, all-target strict Clippy, strict rustdoc and formatting | Passed; backend showcases and Python handled separately |
| Workspace all-target build; separate showcase/Python builds and strict Clippy; Python tests | Passed |
| Compatible crate all-feature suites and isolated C/bridge backend suites | Tests, all-target builds and strict Clippy passed |
| WGPU bitmap and web WebGPU suites; WGPU all-feature compile-only gate | Passed |
| Native Metal precision, opaque/MSAA and premultiplied-present tests, both Slug and bitmap | Passed, explicitly Apple M4 Max / Metal / IntegratedGpu |
| WASM fixture, web WebGPU and WGPU bitmap builds / strict Clippy | Passed after the cache rechecks described below |
| Adapter rejection/model tests, JS syntax, formatting and diff checks | Passed |

Three initial WASM **builds** reported a missing `headless::Sheet` export
from the reused cache; the current source exports it and was not changed.
All three equivalent locked builds then passed in one scoped fresh host
WASM target, and its bound fixture is byte-for-byte identical to the measured
WASM. The initial failures and successful rechecks remain separately recorded.
WASM strict Clippy had already passed. The duplicate queued agent retry was
stopped before running. Native caches were reused without broad cache copies.
No production sources were edited to address a cache artifact.

No commits, pushes or public writes are part of this work.
