# #180 keyboard readiness execution evidence — 2026-12-12

This is the bounded follow-up after public
[#711](https://github.com/mikbry/ui/pull/711) and
[#742](https://github.com/mikbry/ui/pull/742). **Physical iPhone Safari / Android
Chrome acceptance remains pending.** No platform keyboard tray or IME was
exercised. Use the [reproduction commands and device protocol](phone-keyboard-acceptance.md).

## Actual Chrome execution

Chrome for Testing **HeadlessChrome/159.0.8154.59** on macOS passed the new
`node examples/web-recipe-smoke/check-phone-flow.mjs --keyboard` probe:
five positive cases (two portrait profiles × two backends, plus the
feature-enabled package's DOM default), the missing-viewport control, and a
blur sensitivity control in each positive case. Separate DOM-only and WebGPU
WASM bindings were generated from the current locked workspace.

| Profile | DOM field / focus | Opt-in WebGPU field / focus | Live metrics sequence |
| --- | --- | --- | --- |
| 320×568 / DPR 2 | DOM input, 256×48px, `pilot` | DOM input, 256×48px, `pilot` | 320×320/2 → restore → 390×700/3 → restore |
| 390×844 / DPR 3 | DOM input, 326×48px, `pilot` | DOM input, 326×48px, `pilot` | 390×320/3 → restore → 320×568/2 → restore |

All modes kept the same DOM TextField focused through live metrics changes,
kept DOM and Rust text equal to `Ari é 🚀`, and retained the collapsed insertion
offset at UTF-16 position 8. Browser Backspace deleted the final emoji; browser
text insertion restored it. Save produced `Flight saved for Ari é 🚀 at power
50.` and re-entry preserved state and allowed field refocus. This is desktop
editing, not platform IME composition or canvas text entry.

Each of the four metrics transitions emitted a trusted visualViewport resize
event and changed its measured dimensions as requested. Layout dimensions
changed too; scale stayed 1 and visual offsets stayed 0. No visualViewport
scroll event was emitted in these cases. Two trusted **window scroll** events
were observed per case, and visualViewport `pageTop` tracked the document
scroll. The report explicitly records `visualViewportScrollObserved: false`.
It does not fabricate visual-only keyboard resize/offset behavior.

In the 320px-high stress viewport, the runner deliberately scrolled the focused
field out of view, observed `inVisualViewport: false` without losing focus or
text, then explicitly scrolled back and required full field visibility plus
an exposed center hit point. For small portrait, scrollY was 267px in DOM and
283px alongside WebGPU; for larger portrait it was 281px / 297px. Recovery
returned scrollY to 0 with the 48px field at y=133. This demonstrates document
scroll reachability; it does not demonstrate automatic avoidance of a real
keyboard tray. The optional page observer never scrolls or changes focus.

The real WebGPU canvas backing width followed live DPR changes: 280 CSS px ×
DPR 3 = 840px, and 256 CSS px × DPR 2 = 512px. Its observed production slider
hit region stayed 206×48 CSS px. Both default modes kept the canvas unmounted.
The original phone-flow runner also passed all seven positive cases across
small portrait, portrait and fresh landscape, plus its missing-viewport control,
covering trusted touch drag/release, Back, footer mode links and saved state.
These are recipe-specific target sizes, not a toolkit-wide minimum guarantee.

The successful run used `CHROME_BIN` pointing to the installed Chrome for
Testing headless shell and:

```sh
CHROME_EXTRA_ARGS='--no-sandbox --single-process --in-process-gpu --use-angle=metal --enable-features=WebGPU,Metal' \
  node examples/web-recipe-smoke/check-phone-flow.mjs --keyboard
```

The shared launcher adds `--headless=new` and `--enable-unsafe-webgpu` for
desktop evidence. No physical display was awakened or reconfigured.
Small-portrait constrained DOM and WebGPU screenshots were visually inspected;
they show the focused field in the reduced desktop viewport. They contain no
phone keyboard tray.

Generated outputs are ignored build artifacts:

- `target/phone-keyboard/report.json`: `status: pass`, all cases, browser,
  targets, focus/selection snapshots, viewport transitions, events and limits.
- `target/phone-keyboard/*-{focused-baseline,constrained-portrait,restored-original,result}.png`:
  20 screenshots from the five positive cases.
- `target/phone-flow/report.json`: `status: pass`, the existing full-flow regression.
- `target/keyboard-validation/chrome-keyboard-final.log`: successful final probe.
  Earlier attempt logs retain runner-development failures: missing virtual key
  code for Backspace and an incorrect assumption that these steps must emit a
  visualViewport scroll event. The final probe uses the proper key code and an
  explicit document scroll stress step. The final report is authoritative.

## Read-only local hardware availability

`ioreg -p IOUSB -w 0` listed hubs, display bridge devices and an Apple keyboard;
no phone was visible in that USB tree. `adb` and `idevice_id` were absent from
PATH. `xcrun devicectl list devices` could not run: devicectl was unavailable
and xcrun's normal temporary cache location was restricted. A read-only
`system_profiler SPDisplaysDataType` query reported the Mac GPU and two sleeping
external displays. No display/device settings, wake, pairing, simulator, device
orientation or keyboard state was changed. This does not rule out an unlisted
or wireless phone; no usable physical device was established and no device
acceptance was attempted.

## Workspace validation

Exact command arguments, environment, exit codes, durations and individual
logs are recorded under `target/keyboard-validation/`. All Cargo commands use
`--locked`, `CARGO_BUILD_JOBS=2`, `CARGO_INCREMENTAL=0`,
`CARGO_PROFILE_DEV_DEBUG=0` and `CARGO_PROFILE_TEST_DEBUG=0`.
The reproduction protocol above uses the same settings. The directory named
`target/debug` is Cargo's dev-profile output; debug information is disabled.

The validation record covers workspace tests including doctests, build and
strict all-target Clippy (`-D warnings`), with the backend-pinned showcases
tested/built/linted separately. Python uses its separate interpreter-linked
test configuration on macOS. Package-aware feature tests preserve the
one-backend invariant. Native all-feature GPU tests are compiled only; this
record does not claim their execution. Host tests for WASM-only suites do not
establish browser execution; actual browser evidence here comes from the two
explicit Chrome fixture runners above.

The recorded matrix includes:

- Workspace test/build/strict Clippy excluding console/web/native showcases
  and Python; test/build/strict Clippy for each showcase separately.
- All-feature tests for core, runtime, text, web, console, vector2d and
  vector2d-wgpu; WGPU without defaults; WGPU all-feature test compilation only.
- Bridge tests with web, console, wgpu, wgpu+slug and no backend separately;
  C binding tests with web and console separately.
- Python test/build/strict Clippy with `--no-default-features --features
  parity-test,console`, linked to the local Python 3.14 interpreter.
- Recipe `phone-webgpu` tests, host and WASM all-target strict Clippy, and
  WASM feature-test compilation (not automatic browser test execution).

`results.json` preserves the initial 40-command matrix, including the first
Chrome failure and an additional WASM all-target Clippy failure. The latter
was an existing `useless_vec` lint in `worker_ingress.rs`'s malformed-batch
test. Its one-line array replacement changes no production code or test
semantics. `final-results.json` records seven successful final checks (both
Chrome runners, formatting, whitespace and three JS syntax checks).
`lint-final-results.json` records the successful WASM Clippy/test-compilation
rerun and final workspace test/build/strict Clippy, formatting and whitespace
checks after that test-only correction. Cargo's existing manifest dependency
warnings remain visible in logs; strict source Clippy passes.
