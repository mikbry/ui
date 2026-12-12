# Phone host flow execution evidence — 2026-12-12

This advances public [#180](https://github.com/mikbry/ui/issues/180) after
[#711](https://github.com/mikbry/ui/pull/711) and
[#727](https://github.com/mikbry/ui/pull/727). **Physical acceptance remains
pending.** No iPhone, Android phone, mobile OS keyboard or mobile WebGPU run
was performed. Use the [physical-device checklist](README.md#physical-device-checklist-pending-no-physical-execution-claimed).

The runnable recipe is `phone-flow.html`, with Rust state/navigation in
`src/phone_flow.rs` and a dependency-free CDP runner in `check-phone-flow.mjs`.
Only this example's manifest, entry point, documentation and the workspace
lockfile changed. No shared renderer, shadcn-parity, HUD or controller paths
changed. There are no new dependency versions.

## Actual desktop browser execution

Real **Chrome for Testing / HeadlessChrome 159.0.8154.59** on macOS, with a
fresh profile for every case and metrics/touch emulation set before navigation.
These are generic CSS viewport profiles, not named-device or mobile OS tests.
Both separately generated packages passed the trusted flow:

| Profile | CSS viewport / DPR | DOM held-drag values | WebGPU held-drag values |
| --- | --- | --- | --- |
| Small portrait | 320×568 / 2 | 62 → 74 → 86 | 60 → 71 → 82 |
| Portrait | 390×844 / 3 | 62 → 73 → 85 | 60 → 71 → 82 |
| Landscape, fresh load | 844×390 / 3 | 61 → 72 → 84 | 60 → 71 → 82 |

Each starts at 50. Browser-dispatched trusted touch completes menu →
interaction, Back → menu → interaction, name entry (`Ari é 🚀`), held drag and
release → saved result → menu → interaction → result. The Rust text/range
state, live power readout, final summary and repeated result agree. Touch,
pointer and text-input event trust, heading focus, one visible screen,
visibility and horizontal overflow assertions passed. `Input.insertText`
supplies desktop text after a trusted field tap; no virtual keyboard claim.

Measured CSS targets: buttons and text field are **256–408×48px**; DOM range
inputs are **256–408×48px**. The production canvas renderer reported an
actual **206×48px slider hit region**, wholly inside the canvas, with DPR
backing width verified. Footer links measured **197.66×48px** and
**48.77×48px**. DOM thumb size is explicitly 44×44px consumer CSS; the runner
measures the input hit rectangle, not an independently exposed native thumb.
Short landscape uses document scrolling to expose controls. These sizes apply
to this recipe and theme; they establish no toolkit-wide minimum.

The missing-viewport negative control passed by detecting the incorrect CSS
viewport. A seventh positive case loads the feature-enabled package without
the URL opt-in and completes the same flow through DOM. Default DOM and the
feature-enabled package's default leave the canvas unmounted.
The small-portrait case also follows the actual footer links from the DOM
package to the opt-in WebGPU package and back, requiring each to initialize
and land on the menu.

The final command used the installed Chrome for Testing executable through
`CHROME_BIN` and these desktop-only flags:

```sh
CHROME_EXTRA_ARGS='--no-sandbox --single-process --in-process-gpu --use-angle=metal --enable-features=WebGPU,Metal' \
  node examples/web-recipe-smoke/check-phone-flow.mjs
```

The runner also supplies `--headless=new` and `--enable-unsafe-webgpu`.
Initial ordinary Chrome launches were blocked by this environment's macOS
framework/Mach permissions. Single-process Chrome launched successfully;
its initial GPU configuration exposed no adapter, while explicit Metal
completed the production WebGPU mount and input flow. This is desktop browser
configuration evidence, not Safari/Android support or physical acceptance.

Latest generated artifacts (ignored build outputs):

- `target/phone-flow/report.json`: `status: pass`, seven positive cases and
  the missing-viewport control; actual browser, flags, metrics, rectangles,
  trusted events, navigation sequences, Rust names and power values.
- `target/phone-flow/{dom,webgpu}-{portrait-small,portrait,landscape}-{menu,interaction,result}.png`:
  18 screenshots of the six primary cases; three additional screenshots cover
  the feature-enabled package's DOM default. Small-portrait interaction
  screenshots were visually inspected.
- `target/phone-flow-smoke-final.log`: successful final runner output.
- `target/phone-flow-dom/` and `target/phone-flow-webgpu/`: separate runnable
  WASM/JS builds. See the README for rebuild and interactive serve commands.

## Workspace and feature validation

`target/phone-flow-validation/results.json` records **32 successful commands**
with exact arguments, exit codes, durations and individual logs:

- Full locked workspace test (including doctests), build, and
  `clippy --all-targets -- -D warnings`, excluding the three backend-pinned
  showcases to respect Cargo's one-backend feature invariant.
- Separate test/build/strict Clippy for console-showcase, web-showcase and
  native-showcase.
- All-feature tests for core, runtime, text, web, console, vector2d and
  vector2d-wgpu; bridge web/console/wgpu/no-backend tests; C console/web tests;
  WGPU without defaults, plus all-feature GPU-test **compilation only**.
- Recipe `phone-webgpu` tests and strict Clippy for host and WASM, WGPU strict
  Clippy without default features, and interpreter-linked Python tests.

After the final readout/label adjustment,
`target/phone-flow-validation/final-results.json` records **eight further
successful commands**: both WASM binding builds, full workspace test/build/
strict Clippy, recipe feature tests and host/WASM strict Clippy. Rust formatting,
JavaScript syntax and `git diff --check` passed. The installed matching
wasm-bindgen generator was used with wasm-pack's `--mode no-install` because
automatic installation hit a temporary-directory restriction. Cargo emits an
existing unused workspace `ratatui` manifest warning; strict source Clippy
passes. Native offscreen GPU feature tests were compiled, not executed.

Fifteen mounted Wasm browser regressions also passed with `mikui-web`'s
`webgpu` feature enabled: `dispatch_scope` (1), `slider_off_grid_endpoint` (6)
and `windowed_collection` (8). These are separate DOM regression suites, not
physical phone tests. Their exact command is:

```sh
cargo test -p mikui-web --target wasm32-unknown-unknown --features webgpu \
  --test slider_off_grid_endpoint --test dispatch_scope --test windowed_collection --locked
```

The local runner used matching wasm-bindgen-test-runner/ChromeDriver with
`WASM_BINDGEN_USE_BROWSER=1` and
`CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner`.
Direct WebDriver startup/cleanup hit OS temporary-directory and process-kill
restrictions, so each suite attached through ChromeDriver to a fresh
single-process Chrome debugging session with the same Metal flags above.
`target/phone-flow-validation/browser-mounted-results.json` records three zero
exit codes; individual `browser-{dispatch_scope,slider_off_grid_endpoint,windowed_collection}.log`
files contain the test results. The temporary driver service was shut down.
