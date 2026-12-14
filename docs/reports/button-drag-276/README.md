# Primary Button pointer drag smoke (#276)

This is the historical #717 discrepancy capture. The
[#731 regression run](../button-drag-276-fixed/README.md) checks held
re-entry and asserts idle paint outside. It measured zero WebGPU drag-out
difference in both themes.
Its default output is `target/button-drag-276-fixed/`.

Ran in Chrome 158 at a forced 1280 × 800 CSS-pixel viewport, DPR 1.
The [measurements](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/button-drag-276/measurements.json) contain 36 samples across all six pane
and theme combinations.

This bounds one unmeasured interaction on an already shipped component:
press the existing actionable Primary “Keyboard focus” button, move outside
while holding, then release outside. A subsequent ordinary click is the
positive control. The name identifies the existing fixture button; this
smoke measures pointer paint and activation, not keyboard focus.

## Why this state

The WGPU walker's `armed_but_not_hovered_still_uses_active_fill` test in
[`walker.rs`](../../../crates/wgpu/src/walker.rs) explicitly pins active
paint for an armed button after the pointer has left its hit region.
The pinned DOM button has `hover:bg-primary/90` but no `active:` background
class, and [mikui.css](../../../examples/shadcn-parity/mikui.css) similarly
applies its translucent Primary fill through `:enabled:hover`.
These are source/test observations suggesting a useful drag-out paint
comparison. They do **not** establish which state a live browser dispatcher
supplies to the walker or what pixels are presented during the gesture.
The full workspace test run passed these existing walker tests.

## Reproduce

Use the [#717 harness](https://github.com/mikbry/ui/blob/7e194a0c70ec761d65af234065475d66a47328ab/examples/shadcn-parity/measure-button-drag.mjs)
and the pre-fix renderer together. The archived `sourceRevision` records
the checkout before the harness was committed. At #717 the vendored
shadcn Button used the Tailwind lockfile in `examples/web-showcase`.
The separate `examples/shadcn-parity/reference` package arrived with #756.

Run from the repository root with Node 22+, Rust with the
`wasm32-unknown-unknown` target, wasm-pack and WebGPU-capable Chrome.
The temporary worktree keeps the historical build separate and writes
the results to `target/button-drag-276/` in the original checkout.

```sh
(
  set -e
  root=$PWD
  baseline=$(mktemp -d)
  git worktree add --detach "$baseline" 7e194a0c70ec761d65af234065475d66a47328ab
  trap 'git -C "$root" worktree remove "$baseline"' EXIT
  cd "$baseline"
  npm ci --prefix examples/web-showcase
  CARGO_TARGET_DIR="$baseline/target" examples/shadcn-parity/build.sh
  BUTTON_DRAG_OUT="$root/target/button-drag-276" node --input-type=module -e '
    await import("./examples/shadcn-parity/measure-button-drag.mjs")
    process.exit()
  '
)
```

The historical harness can leave Node waiting on Chrome pipes. The
explicit exit runs only after the harness finishes writing the report.
An assertion failure rejects the import and exits nonzero.

`CHROME_BIN` selects another Chrome executable, `CHROME_EXTRA_ARGS` passes
space-separated browser flags, and `BUTTON_DRAG_OUT` selects the output
directory. A failed measurement records an incomplete result.
The existing HTTP/CDP harness is reused without modification.

The intended matrix is light/dark × pinned shadcn DOM/mikui DOM/WebGPU
canvas, at 1280×800 CSS pixels and DPR 1. Each condition captures:

1. Pointer outside, target idle.
2. Hover inside.
3. Left button held inside.
4. Move outside with the left button still held.
5. Release outside: zero activations; canvas disarmed.
6. Click inside and move outside: exactly one activation.

The DOM target is selected by its existing fixture marker/ID. The canvas
target is identified by the existing focused-control API, its center is
read from actual layout, then the canvas is blurred before pointer input.
No renderer hooks or fixture-tree changes are needed. Real CDP mouse input
drives the gesture. DOM click listeners count actual delivered clicks;
canvas activation uses the existing fixture callback counter. The shadcn
reference is the vendored markup and compiled CSS pinned to
`shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4`, not a mounted Radix
application.

On a successful run the script saves six contact sheets and per-state
observations/RGBA samples. It captures compositor PNGs after 500ms real
settling time, decodes those PNGs, and samples a flat 5×3 interior patch
above the text. Crops align on each pane's own target center. It asserts
that hover changes paint and outside release restores idle paint, and
reports the maximum channel difference against the pinned DOM for every
state. Color differences are reported, not silently accepted as a parity
pass. This is a settled fill smoke, not whole-image, text, geometry,
focus-ring or transition-timing parity.

## Evidence and unverified paths

All six browser conditions cancelled activation on outside release and
activated exactly once on a normal click. Canvas disarmed on release.

| Pane | Light drag-out max channel difference | Dark drag-out max channel difference | Other measured states |
| --- | ---: | ---: | --- |
| Mikui DOM | 0 | 0 | Up to 1 in light hover/held, 0 otherwise |
| Mikui WebGPU | 23 | 22 | 0 across both themes |

WebGPU retains the held fill while the pointer is outside. Pinned shadcn
and Mikui DOM return to the idle fill during that interval. All panes
restore idle fill after outside release.

Contact sheets: [shadcn light](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/button-drag-276/shadcn-light.png), [shadcn dark](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/button-drag-276/shadcn-dark.png),
[Mikui DOM light](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/button-drag-276/mikui-light.png), [Mikui DOM dark](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/button-drag-276/mikui-dark.png),
[WebGPU light](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/button-drag-276/webgpu-light.png), [WebGPU dark](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/button-drag-276/webgpu-dark.png).

Native WGPU walker tests passed. No native visual/input capture or console
measurement was performed.

Narrow/mobile layouts, touch/pen, multiple pointers, re-entry while held,
keyboard activation, disabled buttons, other variants and other browsers
are unverified by this smoke. Mobile recipe #711, focus capture #706 and
Carousel #583 are outside this patch.

## Local validation

Rerunning #717 in Chrome 158.0.8127.108 reproduced all 36 archived
samples and all six contact sheets byte for byte.

The [validation manifest](validation.json) records successful commands.
Full locked workspace tests (including doctests), build, and strict
all-target Clippy passed with the three mutually exclusive backend
showcases and Python excluded from aggregate commands. Console, web and
native showcases each passed tests/build/strict all-target Clippy
separately. Python passed its default checks separately and all 27 enabled
embedded tests with `parity-test,console`. WGPU no-default-features strict
all-target Clippy and formatting passed. Both DOM/canvas Wasm fixture
builds and the pinned Tailwind CSS build passed; JavaScript syntax checked.

Initial environment failures were retried with the stable toolchain,
Command Line Tools SDK, writable temporary storage and a Git excludes
override. The fixture used the installed matching wasm-bindgen 0.2.130
through wasm-pack's `--mode no-install` after installer-cache access failed.
Recoverable xcrun cache warnings remained in successful native logs.
