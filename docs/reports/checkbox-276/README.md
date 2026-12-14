# Checkbox DOM visual and input parity — #276

Next: the [opt-in Canvas palette/focus candidate](canvas-focus/README.md)
retains 16px geometry. Full system Chrome exposed a Space-repeat focus
bug in both Canvas paints. The shared input repair passed the full Chrome
Metal and SwiftShader matrices.

Follow-up: the [isolated canvas geometry candidate](canvas-geometry/README.md)
measures 18px → 16px Checkbox boxes in actual Chrome with Slug and bitmap
text. It preserves shared/native defaults and reports the remaining canvas
visual gaps. The DOM evidence below remains historical and unchanged.

A bounded change to the shared DOM Checkbox defaults replaces native browser
chrome with the pinned shadcn recipe: 16px box, 4px corners, CheckIcon mask,
state colors, shadow, focus halo, and disabled opacity. The real native
`<input type="checkbox">` retains keyboard, label, form and disabled behavior.
The pinned source uses CheckIcon for **both checked and indeterminate**;
its indeterminate state has an unfilled box. This deliberately follows that
source rather than inventing a dash.

## Selection and scope

On 2026-12-12, the existing public tracker and its comments were read.
All six open pull requests' changed filenames and the local worktree
branches were checked before implementation. None overlapped the Checkbox
DOM defaults or this reference/runtime fixture. The adjacent rendering,
console and native-host work was left alone. No new issue, issue reference,
commit, push or public comment was created.

Checkbox was a measured mismatch, so no adjacent P0 component was selected.
The existing four shared `Checkbox` builders and their backend dispatchers
are reused. Theme tokens, default font choice and the fixture's Lato files
are unchanged. No painter, layout, shared activation or native input
implementation was changed.

## Method and provenance

The reference is the **unmodified** [pinned shadcn Checkbox source](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/checkbox.tsx),
with actual React/Radix/Lucide rendering and input handling. The source,
MIT license and dependency lock live in the existing fixture's
[`reference/`](../../../examples/shadcn-parity/reference/README.md).
Other shadcn reference rows retain their existing static implementation.

`measure-checkbox.mjs` reuses the existing CDP harness and measures all
three real browser panes. Baseline screenshots were taken before editing
production. An injected CSS candidate was measured before promotion; the
focused checked border was corrected to follow the reference's precedence.
The existing workspace outline test then required a transparent outline;
that correction was separately injected and remeasured before its final
production edit. The retained candidate is this last version. There were
no weakened tests or allowed new style gaps.

- Chromium Headless Shell 159.0.8154.59 on Apple Silicon macOS.
- WebGPU used the browser's real bundled SwiftShader Vulkan adapter;
  this is software WebGPU, not a Metal hardware measurement.
- 1280 × 2400 viewport, DPR 1, both light/dark, 250ms settling per state.
- Nine 40 × 40 compositor crops per pane/theme, aligned on each control's
  own center. Filmstrips show those crops at nearest-neighbor 2× scale.
- Metric: mean absolute RGB byte error across the entire crop (0–255).
  A mismatched pixel has any RGB channel delta greater than 8.
- The DOM visual gate requires mean error ≤0.2 and zero mismatched pixels
  for every state. WebGPU's remaining visual errors are reported separately.

Trusted CDP input reaches the first three controls through Tab, skips the
disabled control, traverses backwards with Shift-Tab, sends Space including
an actual repeat, clicks on/off, clears mixed to checked, and clicks the
disabled control. DOM change events total exactly four effective activations.
Canvas debug state verifies actual toggles; disabled before/after screenshots
must remain equal within the same 8-byte tolerance. Event logs assert
`isTrusted` throughout. These are settled-state comparisons, not keydown
versus keyup timing or transition-frame parity measurements.

The manifests retain source revision, stylesheet/candidate and both Wasm
hashes, pinned source/dependency-lock hashes, browser version, coordinates,
observed state and input events:
[baseline](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/baseline/measurements.json),
[isolated candidate](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/candidate/measurements.json),
[production before P2 review](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/production-before-p2/measurements.json),
[final production](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/production/measurements.json).
The measured [candidate CSS](candidate.css) is retained for reproduction.

### PR #756 P2 follow-up

The follow-up starts from expected head
`9ed2ec948eb392e4eb87f0e34d4efff14fad16fe`. The shared runtime preference's
CSS selector now includes Checkbox, so enabling reduced motion removes an
active focus shadow transition. The Chrome regression uses the rendered
Checkbox and its actual `:focus-visible` recipe: it first verifies a running
transition, then zero animations and the exact settled shadow after the
preference changes. It also checks restored motion and an unmanaged host
Checkbox. The regression passes with both system motion settings. There is
no existing system-media binding in this renderer; the explicit shared
preference remains authoritative.

The React reference now exports a mount promise resolved by its layout
effect after commit. The page awaits import and commit with a ten-second
deadline, validates four visible Radix buttons and their initial states,
and only then proceeds to its existing self-check and `data-smoke="pass"`.
Import failure, a missing commit, and an empty reference enter the page's
failure path. The CDP harness's existing animation settling delay is no
longer used to establish reference readiness. The new CI browser check
serves the real fixture and compiled bundle with a 1.5-second module delay,
then independently exercises HTTP absence, module failure, no commit, and
an empty successful mount. All five cases pass their expected outcomes.

Baseline and candidate files remain byte-for-byte historical evidence.
The prior production files are preserved unchanged under
`production-before-p2/`; their recorded revision is the pre-commit base,
and their CSS hash matches the expected PR head's stylesheet. `production/`
is a fresh capture of the uncommitted P2 fixes on that head, explicitly
labeled in the manifest. In addition to the existing hashes, it records
the measured fixture, test, source and compiled bundle hashes and all six
filmstrip hashes. See [fresh validation](validation.md#pr-756-p2-follow-up).

## DOM results

The original native control was 13 × 13px versus shadcn's 16 × 16px.
Production now measures 16 × 16px. Across nine states, mean RGB error
falls from **12.723 to 0.043 in light** and **14.645 to 0.037 in dark**.
Mismatched pixels fall from **1,864 to zero in light** and **2,550 to zero
in dark**. Every one of the 18 final state/theme comparisons passes.

| Theme | State | Baseline RGB error | Candidate | Production | Mismatched pixels baseline → production |
|---|---|---:|---:|---:|---:|
| light | unchecked | 4.848 | 0.020 | 0.020 | 118 → 0 |
| light | checked | 13.495 | 0.023 | 0.023 | 122 → 0 |
| light | mixed | 21.803 | 0.026 | 0.026 | 230 → 0 |
| light | disabled | 2.274 | 0.052 | 0.052 | 100 → 0 |
| light | focus-unchecked | 16.414 | 0.061 | 0.061 | 315 → 0 |
| light | space-checked | 20.696 | 0.066 | 0.066 | 314 → 0 |
| light | click-unchecked | 17.478 | 0.061 | 0.061 | 313 → 0 |
| light | mixed-to-checked | 15.228 | 0.023 | 0.023 | 252 → 0 |
| light | disabled-click | 2.271 | 0.052 | 0.052 | 100 → 0 |
| dark | unchecked | 7.607 | 0.005 | 0.005 | 250 → 0 |
| dark | checked | 12.244 | 0.011 | 0.009 | 124 → 0 |
| dark | mixed | 20.299 | 0.019 | 0.019 | 250 → 0 |
| dark | disabled | 6.437 | 0.115 | 0.115 | 223 → 0 |
| dark | focus-unchecked | 21.141 | 0.020 | 0.020 | 452 → 0 |
| dark | space-checked | 21.278 | 0.018 | 0.018 | 324 → 0 |
| dark | click-unchecked | 22.134 | 0.020 | 0.020 | 452 → 0 |
| dark | mixed-to-checked | 14.227 | 0.011 | 0.011 | 252 → 0 |
| dark | disabled-click | 6.434 | 0.115 | 0.115 | 223 → 0 |

Light: real reference, baseline DOM, production DOM:

[Light shadcn reference](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/production/shadcn-light.png)
[Light baseline DOM](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/baseline/mikui-light.png)
[Light production DOM](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/production/mikui-light.png)

Dark: real reference, baseline DOM, production DOM:

[Dark shadcn reference](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/production/shadcn-dark.png)
[Dark baseline DOM](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/baseline/mikui-dark.png)
[Dark production DOM](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/production/mikui-dark.png)

## WebGPU result and deliberate limit

All trusted interaction checks pass. Its 18px box, idle and filled tones,
inset-square checked marker, filled dash for mixed, and focus treatment
still differ from the 16px reference. The largest mean
crop error remains 31.344 in light / 33.056 in dark for mixed. This change
advances DOM parity and does not claim complete Checkbox backend parity.
Native Metal, other browsers, DPR >1 and custom theme overrides were not
measured here.

[Light production WebGPU](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/production/webgpu-light.png)
[Dark production WebGPU](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/production/webgpu-dark.png)

## Reproduction

```sh
npm ci --prefix examples/web-showcase
npm ci --prefix examples/shadcn-parity/reference
examples/shadcn-parity/build.sh
CHECKBOX_GATE=1 node examples/shadcn-parity/measure-checkbox.mjs
```

This writes fresh captures under `target/checkbox-parity-work/production/`.
For an isolated candidate on a baseline build, set
`CHECKBOX_CSS=docs/reports/checkbox-276/candidate.css` and a distinct
`CHECKBOX_OUT`. The original production stylesheet is available at base
revision `8e5d19b2`; its manifest hash identifies the exact baseline.

The local runner's filesystem permissions blocked desktop Chrome startup,
Mach child-process registration, ChromeDriver's extension temp directory
and CLI screenshot compositing. No production change was made while the
baseline was blocked. A workspace-local headless shell ran with:

```sh
CHROME_EXTRA_ARGS="--no-sandbox --single-process --in-process-gpu --enable-unsafe-webgpu --use-angle=swiftshader --use-webgpu-adapter=swiftshader --enable-features=Vulkan --disable-vulkan-surface"
```

The 24-shot capture used `PARITY_CAPTURE_CDP=1` with the same in-page
self-checks and real compositor screenshots. Browser teardown now first
requests `Browser.close`, retaining the existing signal fallback.
ChromeDriver used its supported `debuggerAddress` attach mode on fresh
blank pages, avoiding its inaccessible extension temp directory. The
standard Wasm test runner executed browser-configured suites in Chrome
and Node-configured suites in Node. No test cases were filtered out of
their declared runtime. See [validation](validation.md) for all checks.
