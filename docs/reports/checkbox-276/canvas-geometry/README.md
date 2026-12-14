# Canvas Checkbox: isolated 16px fixture candidate

The latest [merge-source reconciliation](merge-provenance.md) diagnoses
job 150818208739 and rebuilds the candidate against fixed main `71fdcd67`,
including #777. Earlier captures below retain their original provenance.

For the exact #776 Linux midline failure, reproduction, separated required
CI checks and fresh source-bound evidence, see the
[Linux follow-up](linux-midline.md). The historical geometry and visual
results below still hold for the measured Chrome/SwiftShader environment;
they do not establish Linux canvas visual parity.

This follow-up to [#756](https://github.com/mikbry/ui/pull/756) advances
[#276](https://github.com/mikbry/ui/issues/276) by sizing only the opt-in
browser WebGPU fixture's four Checkboxes at **16 × 16px**, using the existing
`w-4 h-4` utilities. It is a fixture candidate, not a new shared default.
The shared Checkbox painter, theme, input contract, DOM CSS, and native
fixture root are unchanged. No browser-launch, Sheet, worker, or retained
DOM implementation was edited.

## Why geometry

The pinned React/Radix reference's measured DOM boxes are 16 × 16px in
both themes. Fresh Chrome baseline captures measure 18 × 18px painted
canvas boxes for unchecked, checked, mixed, and disabled states. The
shared WGPU leaf measurer and renderer deliberately default to 18px and
already honor explicit sizes. A fixture utility is sufficient to test
the measured design without changing native callers or shared tokens.

The inspected shared style has a 1px border, 4px radius, sunken idle fill,
primary fill at 0.9 alpha, border at 0.4 alpha, primary-foreground marker,
and 6px hit padding. Disabled paint dims its colors; focus uses the
shared ring emitter. Checked still paints an inset square and mixed
still paints a dash on a filled box. The pinned source instead uses
CheckIcon for checked **and mixed**, with an unfilled mixed box. Those
differences, state colors, shadow and focus treatment remain open.
Changing a shared palette or marker recipe is not justified by this
single fixture measurement.

## Actual Chrome evidence

Chrome for Testing / Headless Shell 159.0.8154.59 on macOS, SwiftShader
software WebGPU, viewport 1280 × 2400, DPR 1, 250ms settling per state.
Screenshots are real compositor captures over the existing CDP harness.
Nine 40 × 40 crops per pane/theme align on each control's own center;
filmstrips display them at 2× nearest-neighbor scale.

| Text lane | Theme | Painted initial boxes before → after | Mean RGB error over nine states before → after |
|---|---|---|---|
| Slug | light | 18 × 18 → 16 × 16 | 11.154 → 8.890 |
| Slug | dark | 18 × 18 → 16 × 16 | 14.648 → 7.483 |
| Bitmap | light | 18 × 18 → 16 × 16 | 11.154 → 8.890 |
| Bitmap | dark | 18 × 18 → 16 × 16 | 14.648 → 7.483 |

The measured horizontal center spacing changes from 34px to 32px,
preserving the 16px gap. The row becomes 2px shorter; later fixture rows
move upward accordingly. Shared hit padding stays 6px, so explicit 16px
boxes have 28px hit regions, compared with 30px at the default 18px.

Full per-state errors and mismatched-pixel counts are in
[summary.json](summary.json). The largest remaining errors are mixed:
light 31.344 → 23.691 and dark 33.056 → 24.886. Every state/theme's mean
error improves in this run. **This does not establish full canvas visual
parity.** Light disabled has zero pixels exceeding the channel tolerance,
but its mean RGB error is still 0.985, above the DOM gate's 0.2 limit.

The center color probes remain unchanged in every state. For example,
unchecked interiors are RGB (242,242,240) in light and (16,16,16) in dark;
disabled interiors are (249,249,248) and (13,13,13). Reference unchecked
interiors are (255,255,255) and (21,21,21). The fixed inset probe crosses
indicator antialiasing when filled boxes shrink, so its changed values
are retained but are not presented as a change to fill tokens. Shared
style hashes are equal before/after.

Light canvas, before and after:

[Light before](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-geometry/before-slug/webgpu-light.png)
[Light after](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-geometry/after-slug/webgpu-light.png)

Dark canvas, before and after:

[Dark before](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-geometry/before-slug/webgpu-dark.png)
[Dark after](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-geometry/after-slug/webgpu-dark.png)

## Guards against false parity

- The pre-geometry-edit Slug capture is retained in [before-slug](before-slug/measurements.json).
  Measurement instrumentation and the default-preserving text-lane probe
  are already present in that baseline; the 16px size classes are absent.
  A [same-bundle 18px control replay](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-geometry/legacy-slug/measurements.json) must
  reproduce its per-state visual errors and paint probes exactly.
  [Bitmap control](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-geometry/before-bitmap/measurements.json) and
  [Slug](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-geometry/after-slug/measurements.json) / [bitmap](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-geometry/after-bitmap/measurements.json)
  candidates use the same final source and Wasm bundle, switching only
  fixture geometry and text-lane query parameters.
- Initial painted extents are measured independently from screenshot
  midlines. Visual contrast keeps the >8-byte channel threshold; the
  separate centered geometry proof uses exact byte differences and rejects
  blank, wrong-size and displaced screenshot controls. Unavailable canvas
  evidence is explicit and fails strict live geometry mode.
  The focused-state extent includes its halo and is not called box size.
  The reference's light vertical extent includes a 1px shadow: 17 painted
  pixels does not turn its measured 16px DOM box into a 17px box.
- Trusted CDP Tab / Shift-Tab, repeated Space, click on/off, mixed-to-checked,
  disabled skipping and disabled clicking all run in every pane/theme/lane.
  Events must be trusted, DOM effective activations total four, and the
  disabled crop must stay unchanged. These are settled-state checks.
- Every capture preserves the existing 18 DOM visual comparisons, with
  mean error ≤0.2 and zero pixels over tolerance. No threshold or
  allowlist was relaxed.
- Slug mode selects registered Lato and allocates GPU Slug buffers.
  Bitmap mode explicitly passes `BitmapTextSystem` and no Slug font IDs.
  Bitmap text still coexists with vector component chrome: its 2,336
  Slug buffer bytes are recorded, not falsely required to be zero.
  The browser build remains Slug-feature-enabled, as required by the
  existing WebGPU feature. Separate no-default-feature Rust tests cover
  the bitmap-only package configuration.
- A host-side real walker regression checks resolved size, painted quad,
  expanded hit regions and disabled status for all four boxes, then guards
  the native roots and DOM builder against acquiring the size utilities.
  Library style hashes are checked against the baseline and current files.

Native hardware GPU rendering, other browsers, DPR >1 Checkbox parity,
custom theme overrides and transition-frame parity are not claimed.

## Reproduce

Use the locked reference/Tailwind installations documented in the parent
report. Build with one target directory, two jobs, no incremental or debug
information. For the release captures here, both fixture variants were
built with `cargo build --release --locked -p shadcn-parity --target
wasm32-unknown-unknown` (second invocation adds `--features webgpu-canvas`),
then processed with matching wasm-bindgen 0.2.130 into `pkg/` and
`pkg-canvas/`. CSS/reference bundling follows `build.sh`; its launcher
implementation is unchanged.

```sh
export CARGO_TARGET_DIR="$PWD/target" CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
export CHROME_EXTRA_ARGS="--no-sandbox --single-process --in-process-gpu --enable-unsafe-webgpu --use-angle=swiftshader --use-webgpu-adapter=swiftshader --enable-features=Vulkan --disable-vulkan-surface"
export CHECKBOX_REQUIRE_GEOMETRY=1
# Set CHROME_BIN to your existing Chrome for Testing executable.
CHECKBOX_GEOMETRY=legacy CHECKBOX_OUT=/tmp/checkbox-legacy CHECKBOX_GATE=1 node examples/shadcn-parity/measure-checkbox.mjs
CHECKBOX_OUT=/tmp/checkbox-16 CHECKBOX_GATE=1 node examples/shadcn-parity/measure-checkbox.mjs
# Repeat both with CHECKBOX_TEXT=bitmap.
node examples/shadcn-parity/verify-checkbox-canvas.mjs
node examples/shadcn-parity/verify-checkbox-canvas.mjs --retained
```

The offline verifier reads the retained report directories above; capture
into distinct temporary directories when reproducing without replacing
historical evidence. The browser fixture defaults to the 16px candidate;
`?checkboxGeometry=legacy` restores its original row, and
`?checkboxText=bitmap` selects bitmap text. Native `canvas_root()` and DOM
`checkboxes()` continue to construct their original rows.

See [validation](validation.md) for the final command results.
