# Destructive idle fill audit — #452 after #724

Public source baseline: [`3118d228`](https://github.com/mikbry/ui/commit/3118d228).
This follow-up measures **Destructive idle**, which #724's Secondary audit
and earlier Destructive hover/held inventory did not measure. Input selection
is already solid (`input_selection_fill`); the issue's old primary/40 recipe
no longer exists.

**Disposition: measurements only.** The current idle recipe visibly diverges
from CSS. Replacing its alpha improves the encoded canvas, but applying the
existing single-alpha calibration still misses dark red on a linear target.
No production recipe, theme field, renderer attachment, blend space, shared
canvas host, or runtime path changes here. #464 and #601 remain separate.

## Reference and method

- shadcn neutral tokens and theme mapping are reused directly from
  `../shadcn-parity`, pinned to
  [`shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4`](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/button.tsx).
  The independently checked Destructive variant is `bg-destructive
  text-white hover:bg-destructive/90 focus-visible:ring-destructive/20
  dark:bg-destructive/60 dark:focus-visible:ring-destructive/40`.
  Tailwind is **4.1.12**, matching the repository lockfile. CSS dark `/60`
  replaces alpha and wins over hover `/90` in the compiled cascade.
- Chromium **159.0.8154.59**, device scale 1, forced sRGB profile,
  hover-capable pointer. `capture.mjs` dispatches real mouse movement,
  press and release for CSS, and asserts `:hover`/`:active`. The browser's
  WebGPU implementation is **SwiftShader CPU**, reporting `BrowserWebGpu`,
  with an actual **Bgra8Unorm** canvas surface, `EncodedUnorm` renderer and
  `SrgbDirect` walker. It is not a native Metal browser measurement.
- The standalone Rust fixture walks a public `Button` with variant `Destructive`.
  Baseline reads the resulting fill quad, including real hover/held state
  resolution. It relocates that quad to `(8,8)` and removes its radius and
  stroke. Both panes use a text-free 64×36 interior on a 128×64 image;
  center sample `(32,32)`, backdrop sample `(0,0)`. Background pixels are
  asserted on **every** browser screenshot. This measures fills, not glyphs,
  edges, shadows, full buttons or application-level input routing.
- All 36 browser images are actual `Page.captureScreenshot` PNGs. The
  script samples the captured PNG, not a formula or a WebGPU readback
  standing in for browser presentation. Baseline/candidate browser states
  are supplied explicitly to the walker; this isolated host does not mount
  or exercise `mikui-web::canvas`'s event listeners.
- Native: macOS **15.7.3 (24G419)**, Apple **M4 Max / Metal**, wgpu **30.0.1**.
  The same scene uses `EmbeddedRenderer` and real mapped texture readbacks.
  Three targets isolate linear blending with hardware sRGB encoding
  (`Rgba8UnormSrgb`), the current native linear8 storage plus CPU OETF
  (`Rgba8Unorm`), and the encoded canvas model (`Rgba8Unorm`). These are
  fixture-owned targets; production attachment configuration is untouched.
  The native linear8 measurement includes background and fill quantization,
  but does not execute the windowed present shader or capture a native window.

Raw evidence: [browser.json](browser.json), [native-metal.json](native-metal.json),
and [36 screenshots](evidence/). Alpha is 255 throughout. Hover equals held
in every measured path. Chromium 159's light hover is one byte above #724's
Chromium 156 capture in R/G; the new bytes are recorded explicitly below.

## Idle baseline and candidate

The shipped idle resolver uses `tokens.destructive.multiply_alpha(0.6)`:
alpha **0.6 light**, **0.552 dark** because the authored dark material token
has alpha 0.92. CSS instead uses **1.0 light**, **0.6 dark**.

The **fixture-only candidate** replaces alpha with those CSS values, then
uses `linear_alpha_for_srgb_blend` only on linear targets, against the exact
opaque backdrop. Hover/held candidate uses 0.9 light, 0.6 dark. Its RGB remains
the theme's catalog Destructive RGB; no global material is changed. No shipped
control can select this experiment.

All entries are sRGB byte triples, not raw linear bytes.

| Backdrop | CSS idle | Browser baseline | Browser candidate | Screenshots: CSS / baseline / candidate |
| --- | --- | --- | --- | --- |
| light `#ffffff` | 231,0,11 | 241,102,108 | 231,0,11 | [CSS](evidence/light-255-0-dom.png) / [baseline](evidence/light-255-0-baseline.png) / [candidate](evidence/light-255-0-candidate.png) |
| light `#f5f5f5` | 231,0,11 | 237,98,104 | 231,0,11 | [CSS](evidence/light-245-0-dom.png) / [baseline](evidence/light-245-0-baseline.png) / [candidate](evidence/light-245-0-candidate.png) |
| dark `#0a0a0a` | 158,64,66 | 145,60,61 | 157,64,66 | [CSS](evidence/dark-10-0-dom.png) / [baseline](evidence/dark-10-0-baseline.png) / [candidate](evidence/dark-10-0-candidate.png) |
| dark `#171717` | 163,69,71 | 151,65,67 | 162,69,71 | [CSS](evidence/dark-23-0-dom.png) / [baseline](evidence/dark-23-0-baseline.png) / [candidate](evidence/dark-23-0-candidate.png) |

| Backdrop | Metal baseline: linear sRGB / native linear8 | Metal candidate: linear sRGB / native linear8 |
| --- | --- | --- |
| light `#ffffff` | 241,170,170 / 241,170,170 | 231,0,10 / 231,0,13 |
| light `#f5f5f5` | 237,163,163 / 237,163,163 | 231,0,10 / 231,0,13 |
| dark `#0a0a0a` | 196,75,78 / 196,75,79 | 164,62,64 / 164,64,64 |
| dark `#171717` | 197,77,79 / 197,77,79 | 172,67,69 / 172,66,69 |

Metal's encoded target equals the browser baseline/candidate bytes above
exactly in this run. Native linear8 backdrop bytes are **255, 245, 13, 22**;
the other two native modes preserve **255, 245, 10, 23**. This background
round-trip loss is recorded separately rather than hidden in a DOM tolerance.

## Hover/held control measurements

These establish the idle-specific difference and expose why a blanket
single-alpha helper application would still be insufficient.

| Backdrop | CSS = browser baseline = browser candidate, except dark R below | Metal baseline: linear sRGB / native linear8 | Metal candidate: linear sRGB / native linear8 |
| --- | --- | --- | --- |
| light `#ffffff` | 234,26,35 | 234,89,90 / 234,90,90 | 232,56,58 / 232,56,59 |
| light `#f5f5f5` | 233,25,34 | 233,85,87 / 233,85,86 | 232,54,56 / 232,53,56 |
| dark `#0a0a0a` | CSS 158,64,66; browser 157,64,66 | 204,78,81 / 203,79,81 | 164,62,64 / 164,64,64 |
| dark `#171717` | CSS 163,69,71; browser 162,69,71 | 204,80,82 / 204,79,83 | 172,67,69 / 172,66,69 |

The idle candidate's dark red error is **+6 / +9** even in the linear sRGB
attachment, before linear8 quantization. Its light hover green error is
**+30 / +29** there. The helper averages different per-channel alpha solutions;
neutral fills have a shared solution, saturated red over neutral backdrops
does not. This is a separate limitation from #464's storage precision.

## Why no runtime fix

Changing shared `destructive` alpha would also change Badge, Toast, invalid
strokes and authored materials. The existing public `ThemeTokens` type is
exhaustively constructible; adding an optional field still breaks callers.
This audit adds no public theme fields, selectors or signature changes.

A local idle alpha replacement could fix the encoded canvas mismatch, but
does not establish cross-backend CSS parity. Calibrating that replacement
with the current helper still misses red on the higher-precision target.
This evidence does not justify silently changing the existing material
contract globally. A future component-scoped CSS recipe needs a compatible
selection route and a chromatic material strategy. Precompositing RGB to an
opaque color would also change layering semantics and needs its own design.
Neither an attachment change nor a neutral-alpha tolerance increase solves
the demonstrated chromatic error. The candidate stays isolated here.

## Reproduce

Use the repository's Rust toolchain, Node 22+, wasm-bindgen **0.2.130** and
Tailwind **4.1.12** from the locked `examples/web-showcase` dependencies:

```sh
cargo run --locked -p destructive-token-audit -- \
  examples/destructive-token-audit/native-metal.json > /tmp/destructive-native.json
cargo run --locked -p destructive-token-audit --no-default-features -- \
  examples/destructive-token-audit/native-metal.json > /tmp/destructive-bitmap.json
cargo build --locked -p destructive-token-audit --lib --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir examples/destructive-token-audit/pkg \
  target/wasm32-unknown-unknown/debug/destructive_token_audit.wasm
CHROME_BIN=/path/to/chrome-headless-shell \
TAILWIND_CLI=/path/to/node_modules/@tailwindcss/cli/dist/index.mjs \
CHROME_EXTRA_ARGS='--single-process --in-process-gpu' \
node examples/destructive-token-audit/capture.mjs > /tmp/destructive-browser.json
```

`CHROME_EXTRA_ARGS` was required for this macOS sandbox's child-process
bootstrap restriction; it may be omitted on an unrestricted host. SwiftShader
is selected explicitly. The script prints its temporary PNG directory in the
JSON and closes Chromium through CDP. It does not rebuild or overwrite the
main parity fixture. Native's optional reference argument verifies all 72
readbacks to within one byte against this Metal recording; omit it to measure
another adapter without asserting this recording. No GPU-unavailable skip.
The 24 browser WebGPU screenshots are checked against the independently
recorded encoded native readbacks, while the 12 CSS screenshots have separate
CSS expectations. Encoded candidate-to-DOM comparisons allow one byte for
color conversion/rounding. The larger native chromatic mismatches retain
their own recorded values and are never asserted as DOM parity.

## Validation

Cargo/Rust/Clippy **1.100.1**, three build jobs, incremental compilation off,
Python **3.13**. All of these completed successfully:

- 36 Chromium screenshots: 12 CSS, 12 runtime baseline, 12 candidate.
  Exact CSS bytes, exact backdrops, hover/held equality, one-byte candidate
  comparison, and independent encoded native references all passed.
- 72 Metal readbacks with default Slug; the same 72 passed with
  `--no-default-features`. Both runs verified the recorded reference within
  one byte. This is native Metal evidence; no new Lavapipe run is claimed.
- `cargo test --locked --workspace`, `cargo build --locked --workspace`,
  and `cargo clippy --locked --workspace --all-targets -- -D warnings`,
  each excluding only `console-showcase`, `web-showcase`, `native-showcase`
  to avoid unifying their mutually exclusive bridge features. Python was
  included. Tests include integration tests, doctests and native AppKit
  checks; default `mikui-graphics` library: **1,288 passed**.
- Each of those three showcases separately passed tests, build and strict
  all-target Clippy (`cargo <command> --locked -p <showcase>`).
- Bitmap-only `mikui-graphics`: library **1,220 passed**, integrations and
  doctests passed, strict all-target Clippy passed. Bitmap-only audit fixture
  strict all-target Clippy also passed.
- `wasm32-unknown-unknown`: strict library Clippy passed for this fixture,
  `mikui-web --features webgpu` and `shadcn-parity --features webgpu-canvas`.
  Both the isolated fixture and existing canvas fixture built. The isolated
  fixture's generated WASM was actually executed in Chromium above.
- `mikui-py --no-default-features --features parity-test,console` tests
  passed separately with the interpreter linked.
- Formatting, JavaScript syntax and whitespace checks passed.

Every Clippy command used `-- -D warnings`; none used lint suppressions.
The host emitted existing manifest and Xcode cache-location warnings;
Cargo reports that its linker-message lint ignores `-D warnings`. They did
not prevent linking, native execution or successful strict Clippy exits.
The Vulkan-only `gpu-tests` suite was not run on this Metal host.
