# Primary Button canvas drag-out paint (#276, #717)

The canvas paint adapter now omits pointer-armed Primary buttons from the
walker's armed paint input while outside their hit region. `PointerState`
remains armed, so re-entry restores held paint and release dispatch keeps
its existing semantics. Keyboard paint still uses its existing fallback.
The runtime source edit is limited to `crates/web/src/canvas.rs`; the
native shared walker/app and Toggle integration #601 are untouched.

## Trusted browser evidence

The [measurements](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/button-drag-276-fixed/measurements.json) contain 54 compositor samples from
Chrome 158, 1280 × 800 CSS pixels, DPR 1, with 500ms settling per state.
The equipped shared-host capture was verified against this checkout's
adapter source and built canvas Wasm SHA-256 hashes, both recorded in the
manifest. It measures the uncommitted working tree, not just the recorded
base revision.

Light/dark × pinned shadcn DOM, Mikui DOM and WebGPU each pass:

1. Idle → hover → held inside.
2. Held drag outside: idle fill, zero activations; canvas remains armed.
3. Held re-entry: held fill, zero activations; canvas remains armed.
4. Release inside: exactly one activation; canvas disarmed.
5. Press again, drag out, release outside: no additional activation;
   canvas disarmed and idle fill.
6. Ordinary click followed by leaving: exactly one additional activation.

Recorded pointerdown/move/up/click events are trusted. The held outside
move explicitly records `buttons=1` at viewport coordinates `(2, 2)`.
PNG interior patches establish idle paint outside and restored held paint
on re-entry independently of the internal arming observations.

WebGPU matches the pinned DOM fill in all nine sampled states in both
themes: maximum channel difference **0**, including the previous **23**
(light) / **22** (dark) drag-out discrepancy. Mikui DOM has at most one
channel level of difference in light hover/held/re-entry, and zero outside.
This is settled interior-fill evidence, not whole-image or timing parity.

Contact sheets: [shadcn light](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/button-drag-276-fixed/shadcn-light.png), [shadcn dark](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/button-drag-276-fixed/shadcn-dark.png),
[Mikui DOM light](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/button-drag-276-fixed/mikui-light.png), [Mikui DOM dark](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/button-drag-276-fixed/mikui-dark.png),
[WebGPU light](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/button-drag-276-fixed/webgpu-light.png), [WebGPU dark](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/button-drag-276-fixed/webgpu-dark.png).

## Reproduce and validation

From the current repository root, install both locked dependency sets
and build the fixture before running the regression check.

```sh
npm ci --prefix examples/web-showcase
npm ci --prefix examples/shadcn-parity/reference
examples/shadcn-parity/build.sh
node examples/shadcn-parity/measure-button-drag.mjs
```

`CHROME_BIN`, `CHROME_EXTRA_ARGS` and `BUTTON_DRAG_OUT` select the browser,
additional flags and output directory. Failed runs record incomplete
results. The default output is `target/button-drag-276-fixed/`. The original [#717 baseline](../button-drag-276/README.md) is
preserved. The reference remains vendored pinned shadcn markup/CSS, not a
mounted Radix application.

The [validation manifest](validation.json) records full locked workspace
tests/build/strict all-target Clippy and strict docs, with console/web/native
showcases separated. Each showcase also passed its own tests/build/strict
Clippy. Python default tests/build/strict Clippy and embedded
`parity-test,console` tests passed separately. WGPU no-default strict Clippy,
native WebGPU feature tests/build/strict Clippy, Wasm WebGPU all-target strict
Clippy, 145 Wasm unit tests, both fixture Wasm builds, Tailwind CSS and JS
syntax checks passed.

Validation used the equipped host's shared gate, stable Rust, Command Line
Tools, three Cargo jobs and disabled incremental compilation. Native
linking emitted recoverable xcrun cache-write warnings. Process inspection
and access to the default Tailwind cache were denied even on elevated
retries; CSS built using the equipped shared temporary cache. This editing
process's normal Chrome launch was blocked by framework-library access.
The completed equipped-host capture described above supplies the trusted
browser evidence; it was independently checked for hashes, events, paint,
arming and activation observations before being copied here.

Touch/pen, multiple pointers, other button variants, native visual/input
capture, narrow layouts and other browsers remain outside this bounded
change. No commits, pushes or external writes were made.
