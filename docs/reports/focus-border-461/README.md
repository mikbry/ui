# Input focused-border timing after #706

Local follow-up for [#461](https://github.com/mikbry/ui/issues/461) and
[#276](https://github.com/mikbry/ui/issues/276), captured on 2026-12-12 at
`969624d3` plus this uncommitted patch. One alignment: the shared WGPU
TextField painter switches the focused border immediately. The pinned Input
transitions `color, box-shadow`, excluding `border-color`; #706's
[original capture](../focus-ring-461/README.md) measured the reference border
already at its focused color while the canvas border still interpolated.
The halo retains its existing linear 150 ms alpha fade and reduced-motion
endpoint. No new animation storage, chaining, routing, fill or drag behavior.

The internal style resolver no longer takes a fade factor, so its border
cannot accidentally inherit the halo clock. Its bridge and headless snapshot
callers already supplied a settled factor; their paint is unchanged. Normal
and invalid border selection, disabled handling and explicit focus colors
continue through the existing style resolution. Native WGPU shares this
painter, but these captures exercise browser WebGPU only.

## Measured result

[`measurements.json`](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/focus-border-461/measurements.json) contains 48 compositor screenshot
samples across eight conditions. All **40 focused border samples** match
the reference endpoint: `rgb(161,161,161)` in light and `rgb(115,115,115)`
in dark. All sampled pixels have alpha 255. Against that endpoint, the
maximum sampled canvas border-channel error changes from **42 to 0** in
light normal motion and **1 to 0** in dark normal motion. The before data
is #706's preserved JSON, not a simultaneous paired run. These maxima
describe the captured samples, not every frame or whole-image parity.

| Condition | First canvas capture bracket (ms) | First ring / border gray | Ring / border at requested 250 ms | Contact sheets |
| --- | ---: | ---: | ---: | --- |
| Light, normal | 6.0–67.2 | 240 / 161 | 208 / 161 | [Canvas](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/focus-border-461/webgpu-light-normal.png), [reference](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/focus-border-461/shadcn-light-normal.png) |
| Dark, normal | 3.9–65.2 | 27 / 115 | 63 / 115 | [Canvas](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/focus-border-461/webgpu-dark-normal.png), [reference](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/focus-border-461/shadcn-dark-normal.png) |
| Light, reduced | 17.5–71.3 | 208 / 161 | 208 / 161 | [Canvas](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/focus-border-461/webgpu-light-reduced.png), [reference](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/focus-border-461/shadcn-light-reduced.png) |
| Dark, reduced | 9.1–38.1 | 63 / 115 | 63 / 115 | [Canvas](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/focus-border-461/webgpu-dark-reduced.png), [reference](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/focus-border-461/shadcn-dark-reduced.png) |

Normal-motion ring pixels show intermediate output: light 240, 225, 208,
208, 208 and dark 27, 48, 62, 63, 63 across requested delays 0, 50, 100,
150, 250 ms. Every reduced-motion canvas sample already has settled ring
and border pixels. Media emulation and the explicit runtime preference
both read back correctly. The reference continues to animate under reduced
motion; its pinned recipe has no reduced-motion override. This patch
preserves the runtime's reduced-motion behavior rather than copying that
reference behavior.

The reference still uses cubic-bezier(0.4,0,0.2,1) and interpolates shadow
spread and alpha, while canvas uses a linear alpha fade at full ring width.
The light settled ring remains 207 in the reference versus 208 in canvas.
Those differences remain open. No exact 150.0 ms endpoint, fade-out,
invalid-focus animation, hardware-GPU or cross-browser parity is claimed.

## Reproduce and verify

The verifier reads the pre-fix #706 baseline directly with `git show`.
In a shallow clone, fetch that commit first with
`git fetch origin 8a7ceaa0e065757a9819a13d22aca1b35e5fa881`.

Follow the [parity build instructions](../../../examples/shadcn-parity/README.md#build)
to build the WebGPU pane, CSS and reference bundle. Run these commands
from the repository root with Node 22 or later.

```sh
CHROME_BIN=/path/to/chromium \
CHROME_EXTRA_ARGS='--no-sandbox --enable-unsafe-webgpu --use-angle=swiftshader --enable-unsafe-swiftshader --use-vulkan=swiftshader --enable-features=Vulkan' \
node examples/shadcn-parity/measure-focus-ring.mjs
node docs/reports/focus-border-461/verify.mjs
```

Both commands use `target/focus-ring-461/` by default. Export
`FOCUS_CAPTURE_OUT` before both commands to use a different directory.
To replay the archived #723 comparison without Chrome, run these commands
from the repository root with both commits available locally.

```sh
mkdir -p target/focus-border-461
git show fc71d809ffca950176208fe2ef78d83ee0c6d094:docs/reports/focus-border-461/measurements.json > target/focus-border-461/measurements.json
FOCUS_CAPTURE_OUT=target/focus-border-461 node docs/reports/focus-border-461/verify.mjs
```

The verifier checks all eight conditions, all focused border samples,
intermediate normal halos, reduced canvas endpoints, and the settled ring
at the requested 150 ms delay. It does not equate requested delays with
presentation times.

Environment: Chromium 156.0.8078.149, Debian bookworm ARM64 container,
SwiftShader Vulkan, DPR 1, captured viewport 1280×657. The existing CDP
harness uses real wall-clock waits, independent refocus trials, actual PNG
screenshots and page-clock brackets around each request. It does not
disable transitions or use virtual time or live WebGPU readback. The same
pinned reference, Lato fonts and compact `?focusCapture=1` scene as #706
were used; the normal showcase remains separate. Contact sheets were
visually inspected. Brackets describe request latency and can contain
older submitted frames; they do not prove exact presentation timestamps.
Programmatic DOM focus and dispatched canvas Tab are not trusted input.
The explicit runtime preference is separate from CSS media emulation;
automatic OS preference synchronization and mid-fade toggles are untested.

## Validation

- Workspace tests (3,220 passing test assertions) and build, including default Python, with the three
  backend-specific showcases excluded as required by the one-backend rule.
- Strict workspace Clippy with all targets; workspace format check.
- Console, web and native showcases each separately tested, built and
  linted with strict Clippy.
- Wasm canvas build and strict Clippy; separate DOM Wasm build.
- Python embedded parity tests with `--no-default-features --features parity-test,console`.
- All 18 comparison-library Node tests and the capture verifier.
- All 44 existing WebGPU browser smoke checks with the Vulkan flags above.

Rust commands used `--locked`; Clippy used `-- -D warnings`. An initial
concurrent test compilation was killed for memory pressure; the successful
workspace run used two Cargo jobs. Python embedded tests required the
container's Python development library. The test suite also emitted
environmental XDG runtime diagnostics. No native GPU capture is claimed.
All work remains local and uncommitted.
