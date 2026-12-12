# Public web recipe browser smoke

## Forced-colors selected-state semantics (#204)

After the [#707 accessibility audit](../../docs/design/accessibility-204-status.md)
and #723's focus-border fix, the default stylesheet adds one focused DOM
fallback: the checked `SegmentedSelect` button has a 2px underline only in
`forced-colors: active`. Chromium can flatten the ordinary selected fill;
native buttons do not paint `aria-checked` themselves. The underline follows
that existing ARIA state without using the focus outline as a selection cue,
changing layout, or opting out of the user's palette. See
[MDN's forced-colors behavior](https://developer.mozilla.org/en-US/docs/Web/CSS/Reference/At-rules/@media/forced-colors).

```sh
wasm-pack build examples/web-recipe-smoke --target web --dev --no-opt --out-dir ../../target/forced-colors-pkg --locked
node examples/web-recipe-smoke/check-forced-colors.mjs
```

Node 22+ and Chrome/Chromium are required (`CHROME_BIN` overrides the executable).
The runner serves only the isolated fixture, real default stylesheet and
generated WASM package over loopback. `forced-colors.html` mounts the public
Rust `SegmentedSelect`, including a disabled group. CDP emulates forced colors
and opposed OS light/dark preferences while consumer CSS owns the theme and
the distinct body/HUD font families. Assertions cover the selected cue,
restoration after emulation, no layout shift, palette adjustment, font
preservation and a consumer override. Browser-dispatched Tab/Space and pointer
input verify separate focus/selection cues, live ARIA changes, callbacks and
disabled blocking. Chromium's accessibility tree must expose matching radio
names, checked and disabled states. An old-CSS negative control removes only
the new rule and must fail the same selected-cue assertion. Screenshots and
JSON evidence go under `target/forced-colors-probe/`; failures exit nonzero.

Local validation (2026-12-12): the probe passed in HeadlessChrome
159.0.8154.59, including the old-CSS negative control, and its screenshots
were visually inspected in both forced palettes and with keyboard focus.
The macOS host restricted ordinary browser subprocess IPC; this run used an
isolated headless shell with `--single-process --no-zygote --no-sandbox` via
`CHROME_BIN`. The existing Wasm DOM suite also ran through local ChromeDriver
attached to that shell: 137 tests passed, with two existing doctests ignored.
Locked workspace tests/build/strict all-target Clippy passed, with the three
backend-pinned showcases and Python checked separately. Formatting and JS
syntax checks also passed. This configuration is desktop Chromium emulation.

This is a DOM forced-colors fallback, not #204's selectable cross-backend
contrast palette or plain-font toggle. Light/dark and HUD fonts remain
author-controlled. No shared WebGPU canvas focus (#725), runtime/core or
native accessibility adapter behavior changes. Chromium desktop emulation
and accessibility-tree inspection do not establish physical Windows High
Contrast or screen-reader navigation acceptance; #204 remains open.

## WebGPU canvas touch slider follow-up (#180)

This independent fixture complements #711's DOM taps with one ordinary host
interaction: press, drag and release a stepped slider. It uses the public
canvas mount API and the shipped slider renderer/input path. A test renderer
delegates drawing to that renderer and exposes its live Rust value and actual
hit rectangle for assertions; JavaScript never sets the slider value.
The same shared slider also mounts through the DOM renderer: trusted native
range dragging must update both the DOM value and its live Rust tree. This
adds a continuous host interaction beside #711's enabled/disabled button taps.
No production code, dependencies, desktop parity fixture or CI lane changes.
The ordinary WASM test runner reports no automatic tests for `mobile_canvas`
and exits successfully; its WebGPU browser gate is the explicit command below.

```sh
cargo test --locked -p mikui-web --features webgpu --target wasm32-unknown-unknown --test mobile_canvas --no-run
# Use the mobile_canvas .wasm artifact reported by Cargo above:
wasm-bindgen --target web --out-name fixture --out-dir target/canvas-touch-pkg <artifact.wasm>
node examples/web-recipe-smoke/check-canvas-touch.mjs
```

Requires Node 22+, Chromium with WebGPU, the installed WASM target, and a
`wasm-bindgen` CLI matching Cargo.lock. `CHROME_BIN` selects the browser;
`CHROME_EXTRA_ARGS` supplies space-separated optional GPU backend flags.
The runner enables unsafe WebGPU for this local probe and never disables GPU
acceleration. Missing WebGPU or mount failure fails the run, without a DOM
fallback or passing skip. Only fixture HTML and two generated WASM package
files are served on loopback.

Each of the same three generic viewport/DPR profiles used by #711 runs in a
fresh Chromium profile with mobile metrics and touch enabled before navigation.
Checks cover CSS/visual viewport, DPR backing width, overflow, the actual
≥44px Rust hit rectangle inside the visible canvas, trusted touch pointer
down/move/up, successive live Rust value increases while held, retained value
after release, a fresh touch, and no stale drag on a subsequent mouse move. The consumer sets
slider hit padding to 20px through public theme tokens; this does not certify
default slider touch sizing. `touch-action: none` belongs to this canvas fixture.
A missing-viewport negative control must detect the incorrect CSS viewport.
Screenshots and JSON (browser version, adapter information, metrics, rectangle, value samples and
trusted event log) are written to `target/canvas-touch/`.

Passing is **desktop Chromium touch emulation with a real WebGPU canvas**.
It does not establish physical mobile acceptance or close #180. Physical
iPhone Safari/WebGPU, mid-range Android Chrome, the multi-screen menu →
interaction → end flow, on-screen stick/buttons, platform virtual keyboard,
live rotation and multi-touch remain pending. A fresh landscape load is not
a rotation test. Existing regular browser CI remains separate and unchanged.

Local validation (2026-12-12): shared-host preflight passed full workspace
tests/build, strict Clippy and docs, with backend showcases separated. Extra
showcase/Python Clippy, Python tests/build, WASM WebGPU all-target strict Clippy,
fixture compilation/binding generation, formatting, JavaScript syntax and diff
whitespace checks passed. On the host, real Chrome passed all three touch
profiles for WebGPU and DOM, and the missing-viewport negative control.
The related mounted Chrome suite passed all eight windowed collection tests
and its action-dispatch isolation test with the WebGPU feature enabled.


## Phone viewport prerequisite probe (#180)

Audit: `.github/workflows/ci.yml` runs `wasm32` compilation,
`wasm32-browser-tests` in Chrome, and `shadcn-parity-browser` checks. The
parity capture and computed-style scripts use 1280px and 500px desktop
windows; `capture.mjs` explicitly defers CDP mobile metrics because Chrome
clamps ordinary window widths. `crates/web/webdriver.json` sets sandbox
flags only. Container-width checks and mocked `innerWidth` tests do not
establish a phone viewport or touch dispatch. There was no
`setDeviceMetricsOverride`, `setTouchEmulationEnabled`, or
`dispatchTouchEvent` runner in these fixtures when this probe was added.

The independent `mobile.html` uses the existing Rust recipe unchanged.
It adds a viewport meta tag and consumer-owned layout/target sizing.
It deliberately tests the DOM backend first, without changing shared
widgets, existing parity fixtures, dependencies, or any CI lane.

```sh
wasm-pack build examples/web-recipe-smoke --target web --dev --no-opt --out-dir ../../target/mobile-probe-pkg --locked
node examples/web-recipe-smoke/check-mobile.mjs
```

Use Node 22+ and Chrome/Chromium (`CHROME_BIN` overrides the executable).
The runner serves only the fixture and its WASM package over loopback.
CDP sets mobile metrics at 320×568/DPR 2, 390×844/DPR 3, and
844×390/DPR 3 **before navigation**. These are explicit generic viewport
profiles, not named-device or mobile OS simulations. Each starts in a fresh
browser profile. Assertions verify actual CSS/visual viewport dimensions,
DPR, initial scale, touch capability, coarse pointer, no horizontal overflow,
visible ≥44 CSS-pixel controls, and an exposed enabled hit region ≥44px wide.
Browser-dispatched touch taps must leave the disabled callback silent and
invoke the existing Rust enabled callback exactly once, with trusted touch,
pointer and click events. A missing-viewport-meta negative control must
produce the wrong CSS viewport width. Reports include browser version,
measured metrics, rectangles and events; screenshots and JSON go under
`target/mobile-probe/`. A failing assertion exits nonzero.

Any passing run supplies Chromium desktop emulation evidence only. It does **not** close
#180: physical iPhone Safari/WebGPU and mid-range Android Chrome runs,
the representative menu → interaction → end flow, canvas touch/drag/stick
input, and platform virtual keyboard usability remain unverified. Target
sizing here proves this consumer recipe, not all default widget sizes.
Landscape is a fresh load, not a live rotation test. Existing WebGPU CI
coverage remains separate from this DOM prerequisite.

Local validation (2026-12-12): all three emulated phone profiles passed in
Chrome, including trusted touch delivery through the Rust callback. The
missing-viewport negative control detected the incorrect CSS viewport.
JavaScript syntax, Rust formatting, WASM compilation and binding generation
also passed.


## Isolated Aspect Ratio case (#583)

`aspect-ratio.html` mounts the shared `AspectRatio` through the public web
wrapper beside the static wrapper/content markup from shadcn's Radix reference.
It uses the original percentage-padding/absolute-inset styling, with no npm
dependencies, showcase CSS, or changes to the parity fixture used by #687.
This verifies layout parity; it does not execute React or import Radix at runtime.

```sh
wasm-pack build examples/web-recipe-smoke --target web --dev --no-opt --out-dir ../../target/aspect-ratio-pkg
node examples/web-recipe-smoke/check-aspect-ratio.mjs
```

The runner serves only the isolated case and generated WASM package, checks
16:9, square and 9:16 at widths 320, 160, 96 and zero, checks child activation
and overflowing content, and saves `target/aspect-ratio-browser.png` and
`target/aspect-ratio-dom.html`. Set `CHROME_BIN` to select Chromium.
Sizing classes belong on an enclosing `View`; `AspectRatio::class` styles the
inner content, as in shadcn/Radix. Image fitting is separate from the frame.

The native companion uses the existing capture wrapper:

```sh
cargo run -p wgpu-screenshot --features offscreen --bin aspect-ratio-screenshot --locked
```

It checks six ratios at constrained widths 160 and 80 against shared layout
and real GPU readback, saving `target/aspect-ratio-native.png`.

For console, `cargo run -p console-showcase --bin aspect-ratio --locked` uses
the existing noninteractive console wrapper. The three 10-column frames
reserve 3, 5 and 9 terminal rows (8×16 logical-pixel cells, rounding up),
fitting together in the default 80×24 terminal. Conformance tests also check
20-column frames reserving 6, 10 and 18 rows.
Terminals with different cell proportions may look different. Content taller
than a frame remains readable and extends the line stream; the console does
not emulate overlapping pixel boxes. Text lines fit the frame width; existing
interactive control rendering and identities remain intact.

Sources: [shadcn Radix documentation](https://ui.shadcn.com/docs/components/radix/aspect-ratio),
[shadcn wrapper](https://github.com/shadcn-ui/ui/blob/main/apps/v4/registry/new-york-v4/ui/aspect-ratio.tsx),
[Radix original styling](https://github.com/radix-ui/primitives/blob/main/packages/react/aspect-ratio/src/aspect-ratio.tsx).

## Default component recipe

This standalone consumer uses `mikui_web::Mikui`, shared `Card`/`Button` builders,
and `mikui_web::DEFAULT_COMPONENT_CSS`. It imports no showcase CSS or components
and requires no npm dependencies or Tailwind compilation.

From the repository root, using the Rust toolchain with the WASM target installed:

```sh
wasm-pack build examples/web-recipe-smoke --target web --dev --no-opt --out-dir pkg
python3 -m http.server 8000 --directory examples/web-recipe-smoke
```

Open `http://localhost:8000`. The page reports `PASS` (and sets
`document.documentElement.dataset.smoke` to `pass`) only after checking default
computed fill/foreground/border/radius/shadow, application CSS variable and class
overrides, child inheritance, disabled opacity, browser overlap hit ordering,
and click dispatch. Failure reports `FAIL` with the assertion and stack.
It uses `elementFromPoint` followed by native `.click()` to exercise browser hit
selection and native disabled semantics; this is not a trusted OS input test.

For an automated smoke, a headless Chromium invocation can use `--dump-dom
--virtual-time-budget=10000` against the served URL; require `data-smoke="pass"`
in its output. `pkg/` is generated and ignored. `cargo test -p mikui-web` is a
separate host-only contract suite and does not replace this browser check.

## Tailwind cascade regression

The separate CSS-only fixture compiles the public recipe with the showcase's
locked Tailwind 4 dependencies, then checks computed styles in headless Chrome.
It needs Node/npm and Chrome, but no WASM build or additional npm dependencies:

```sh
npm ci --prefix examples/web-showcase
node examples/web-recipe-smoke/check-cascade.mjs
```

Set `CHROME_BIN` to your Chromium executable if needed (defaults to Google
Chrome's standard macOS path or `google-chrome` on Linux). To reuse an existing
installation, set `TAILWIND_NODE_MODULES` to its absolute `node_modules` path.
The script copies CSS into a temporary directory and creates an absolute
`node_modules` symlink only there; it does not alter the dependency installation.

The checks cover the standalone Tailwind recipe, the actual showcase CSS entry
point (with normalized theme tokens), and the unchanged Tailwind-free recipe.
They assert Card's computed border/fill/foreground/radius/shadow, disabled
opacity and pointer behavior, theme variables, and consumer overrides from
unlayered rules, the `components` layer, and actual generated Tailwind utilities.
A negative control compiles the old recipe-before-Tailwind ordering and must
fail the Card border assertion, proving this regression is detected.

If a sandbox prevents Chrome subprocesses, run the command outside that sandbox.
Alternatively, `node examples/web-recipe-smoke/check-cascade.mjs --build-only`
prints and retains the compiled fixture directory. Open `tailwind.html`,
`showcase.html`, and `plain.html` there in Chrome; each must report `PASS` and
`data-smoke="pass"`. `regressed.html` must report
`FAIL: Error: Card border survives base reset`. These pages work with `file://`
and require no server or network. Remove the printed temporary directory after
inspection. Compilation alone is not a passing browser regression check.
