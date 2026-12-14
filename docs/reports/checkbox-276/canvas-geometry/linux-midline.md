# Linux Checkbox midline follow-up for #776

For the subsequent retained-source failure on GitHub's #777 merge checkout,
see [merge provenance](merge-provenance.md). That round retains these
historical captures and adds a fresh source-bound candidate.

Base source: `ff86594170d487c2819acaf0a3983fdf8555eeea`. These are
uncommitted follow-up changes; each fresh measurement records the exact
source SHA-256 values, browser version, flags, adapter probe, and bundle hashes.
The original `before-slug` evidence is preserved.

## Failure and reproduction

The [failed public job](https://github.com/mikbry/ui/actions/runs/49029312430/job/150809283952)
checked out merge `3ff902436ae19d7029e654019c48adfb55f1127d` of that head
into `e5179429894b044267c610c1894525909ed68d70`. Its log reports Google
Chrome 158.0.8127.88, Ubuntu 26.04.1 x86-64, Mesa 26.2.4, and:

```text
--no-sandbox --disable-dev-shm-usage --use-angle=vulkan
--enable-features=Vulkan --disable-vulkan-surface --enable-unsafe-webgpu
```

Both DOM panes and the complete WebGPU smoke succeeded before the new
`visible Checkbox midline` assertion failed. Its stack establishes the
horizontal axis in the initial four-state loop, but does not identify
which initial state. No failing screenshot was retained by that job.

An independent local container, `mikui-776-checkbox-chrome158`, runs actual
Linux x86-64 Chrome for Testing **158.0.8127.88** with those same flags and
`VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json`. It uses Debian 13
Mesa **25.0.7**, under Docker's x86-64 emulation on an ARM Mac. This is a
software rendering reproduction, not the exact Ubuntu/Mesa CI machine.
It reuses the source-matched retained release Wasm; CI built dev Wasm and
tested a merge with additional main-branch changes. This is an exact-head
source replay with the exact Chrome version, not a byte-identical CI replay.
The normal-flags WebGPU adapter probe reports Google SwiftShader;
installing/selecting the Lavapipe ICD does not establish that Dawn chose
Lavapipe as its WebGPU adapter. ANGLE's Vulkan path and Dawn's selected
adapter must not be conflated.

The reproduced first failing state is **light, unchecked, horizontal**.
An unmodified pristine `git archive` of the requested head also reproduces
the original assertion at `measure-checkbox.mjs:163`, with the same stack
through the initial-state loop. The diagnostic replay changes only
measurement instrumentation to retain the otherwise-lost crop.
Its debug center is **(32,1158)**; the rounded screenshot clip is
**(12,1138,40,40)**. Both axes have maximum RGB difference **0** from the
white background. The entire crop is opaque RGBA **(255,255,255,255)**.
Later canvas crops also lack midline signal in both themes. The final
[Linux measurement](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-geometry/linux-chrome158/measurements.json) retains the crops,
contrast values, viewport/scroll coordinates, all trusted input events,
and explicit unavailable geometry results.

[Linux initial unchecked crop: only background](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-geometry/linux-chrome158/webgpu-light-unchecked.png)

The canvas CSS and backing dimensions are both 1280×2849, DPR 1, with
`scrollX=scrollY=0` at measurement. The checkbox centers are (32,1158),
(64,1158), (96,1158), (128,1158). Initial capture is unfocused; the same
absence persists through keyboard focus and trusted activations. Slug
buffers are nonzero and debug states respond correctly. Separate full
viewport screenshots [before](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-geometry/linux-chrome158/viewport-before.png) and
[after](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-geometry/linux-chrome158/viewport-after.png) the metrics override are entirely
transparent RGBA (0,0,0,0), whereas clipped captures return the page
background. The reference/DOM screenshots capture their controls correctly.
This establishes unusable compositor pixel evidence locally; it does not
prove the renderer's actual surface was blank.

Thus neither a focus halo, scroll offset, guessed disabled center, nor
the >8-byte color threshold explains this local failure: even >0 finds
no box. The original unconditional assertion mixed a screenshot geometry
requirement into a browser job whose canvas pixels were never a visual
parity gate. Without the original CI crop, the exact CI state and its
pixel values cannot be asserted from the matching local failure alone.

## Repair and independent proof

`measure-checkbox.mjs` still runs every pane/theme and all trusted Tab,
Shift-Tab, repeated Space, click, mixed and disabled checks. The DOM gate
still requires mean RGB error ≤0.2 and zero pixels above an 8-byte channel
difference. Its thresholds, trusted-input assertions and allowlists are
unchanged. No browser startup implementation or shared widget source changed.

Visual contrast and geometry are now separate results. A missing visual
midline is `null`, with its maximum channel delta recorded. Geometry uses
exact RGB byte differences against this uniform fixture background and
requires the independently painted, centered extent on both axes. It
rejects blank screenshots, the opposite 16/18px expectation, and actual
screenshot pixels shifted two pixels horizontally or vertically. Focus
halos are never used as initial box dimensions.

An entirely uniform canvas crop yields **geometry unavailable**, never a
size, pass, or parity claim. Canvas comparison metrics are `null` for
unavailable samples; raw screenshot differences are separately labeled.
`canvasVisualParity` remains `not-established`, including successful
geometry runs. `CHECKBOX_REQUIRE_GEOMETRY=1` makes unavailable geometry a
hard failure for a dedicated live geometry capture.

The required normal-flags CI browser step is retained. A second required
CI step runs `verify-checkbox-canvas.mjs --retained`: a separate Node PNG
decoder reconstructs the original 40×40 crops from the retained real
Chrome 2× filmstrips, verifies nearest-neighbor pixels and screenshot
hashes, and reruns the geometry checks and all four negative controls.
It also verifies exact current captured source hashes, shared default
hashes, trusted input, strict DOM results, and A/B bundle identity.
This is explicitly retained capture evidence, not a claim that CI's
fresh **dev** Wasm is the captured **release** Wasm. Without `--retained`,
the verifier additionally requires local built Wasm hashes to match.

The fresh strict live captures on macOS Chrome 159.0.8154.59 / SwiftShader
retain the original 18→16px proof in both themes and text lanes. The
same-bundle legacy replay still matches the true pre-edit baseline's
paint probes and visual errors. The candidate's remaining canvas visual
gaps remain open. No shared Checkbox paint, sizing default, hit region,
theme or production DOM CSS was changed.

## Reproduction and limits

Use the existing locked build and browser environment in the parent
report, adding `CHECKBOX_REQUIRE_GEOMETRY=1` for the four controlled live
geometry captures. Then run both verifier modes:

```sh
CHECKBOX_GATE=1 node examples/shadcn-parity/measure-checkbox.mjs
CHECKBOX_REQUIRE_GEOMETRY=1 CHECKBOX_GATE=1 node examples/shadcn-parity/measure-checkbox.mjs
node examples/shadcn-parity/verify-checkbox-canvas.mjs
node examples/shadcn-parity/verify-checkbox-canvas.mjs --retained
```

Use separate output directories and repeat the strict capture with
`CHECKBOX_GEOMETRY=legacy` and `CHECKBOX_TEXT=bitmap`. The fresh Linux
normal-flags result demonstrates DOM/input success with unavailable
canvas geometry; it is not Linux canvas visual parity. A separate
normal-process SwiftShader compositor attempt also returned blank crops.
A Linux single-process/in-process-GPU attempt hit a Rust mutable-borrow
panic while querying debug focus; it was not treated as valid geometry
evidence or repaired in this task.

The first independent older ARM Linux container,
`mikui-776-checkbox-midline` (Chromium 156 / Mesa 22.3.6), stalled at DOM
screenshot capture and was stopped. Neither container used or stopped
`mikui-769-startup`. No change was made to `measure-input-text.mjs`.
Logs, the pristine head archive/replay, and failed experimental captures
live under ignored `target/checkbox-776-work/`. See the accompanying
`midline-validation.json` manifest for final checks and log hashes.

Native hardware GPU, other browsers, DPR >1 and transition-frame Checkbox
parity remain unvalidated. No commit, push or public write was performed.
