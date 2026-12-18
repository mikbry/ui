# Scrollbar track audit — #452 after #743

**Negative result: retain `scrollbar_track` unchanged.** This audit measures
exactly that token. Both shipped themes already resolve it to transparent;
the pinned shadcn vertical ScrollBar has no background class. Chrome CSS and
WebGPU track interiors equal their backdrop, and removing the native track
changes no frame bytes. No alpha tuning is justified.

Public baseline: [`2088bde3`](https://github.com/mikbry/ui/commit/2088bde3).
The earlier [inventory](../shadcn-parity/translucent-token-audit.md) identified
transparency from source and sampled the **thumb**, but did not isolate track
pixels against a track-free control. This closes that measurement gap using
[#743's isolated audit](../destructive-token-audit/README.md) method. The
recent [color-path evidence](../../docs/studies/precision-464/opaque-msaa.md)
is a precedent for separating raw attachment bytes from display bytes; this
adds no precision experiment or renderer change.

## Reference and scope

The independently verified reference is
[`scroll-area.tsx` at shadcn-ui/ui@0e5b2e6](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/scroll-area.tsx).
The vertical track uses `flex touch-none p-px transition-colors select-none
h-full w-2.5 border-l border-l-transparent`. Its separate thumb uses
`relative flex-1 rounded-full bg-border`. There is no CSS track opacity or
background to calibrate. Tailwind **4.1.12** is checked at capture time and
uses the existing parity fixture's neutral tokens and theme mapping.

The Rust fixture calls the production `WgpuTheme::scrollbar()` resolver and
public `components::scrollbar` atom. It preserves the emitted rounded track
and thumb, with a second scene that removes only the track quad. The thumb
remains in both as visible geometry; its palette is not evaluated here.
There is no synthetic replacement token or selectable runtime candidate.

The CSS fixture reproduces the pinned class strings, with explicit placement
and thumb extent standing in for layout. It does not mount Radix. The
standalone WebGPU host uses `EmbeddedRenderer`; it does not mount the shared
canvas host or exercise AppTree layout, scrolling, hit testing, hover/held
routing, focus, glyphs, shadows, or complete ScrollArea parity. Only the
static track is measured. Custom track overrides and chromatic or translucent
backdrops are outside these four opaque neutral samples.

## Captured result

All images are **128×64**. Track rectangle: `(24,8,10,48)`; thumb rectangle:
`(26,9,7,24)`. Text-free track probes `(29,44)` and `(29,50)` lie below the
thumb and away from rounded edges; independent backdrop probe `(0,0)`.
Alpha is **255** in every probe. Scalar entries below mean equal RGB bytes.

| Theme / requested backdrop | Chrome CSS | Chrome WebGPU | Metal linear sRGB | Metal native linear8 + encode | Metal encoded |
| --- | ---: | ---: | ---: | ---: | ---: |
| light / `#ffffff` | 255 | 255 | 255 | 255 | 255 |
| light / `#f5f5f5` | 245 | 245 | 245 | 245 | 245 |
| dark / `#0a0a0a` | 10 | 10 | 10 | 13 | 10 |
| dark / `#171717` | 23 | 23 | 23 | 22 | 23 |

Both track probes equal the measured backdrop in **every** mode and
track-free control. All four browser canvas/control PNG pairs are
byte-identical. All twelve Metal track/control pairs have **zero full-frame
raw-byte difference**. This comparison includes the retained thumb, but
makes no CSS thumb parity claim.

Native linear8's backdrop itself encodes to **255,245,13,22**; its raw linear
bytes are **255,233,1,2**. The unchanged track reproduces those values exactly.
The dark display discrepancy therefore exists without the track and is not
a track-alpha error. It is recorded separately, without relaxing a DOM
comparison or proposing a storage-format change.

Raw evidence: [browser.json](browser.json), [native-metal.json](native-metal.json),
and [12 actual screenshot PNGs](evidence/). Each browser row includes its PNG
SHA-256. Native rows include raw and display probes, resolved track RGBA,
attachment format, color-space mode, and full-frame control comparison.

- Chrome **159.0.8154.59**, device scale **1**, forced sRGB profile. All
  browser bytes come from `Page.captureScreenshot` PNGs decoded for sampling.
  CSS computed background and left border are separately asserted transparent;
  the track rectangle and device scale are checked. Every PNG asserts both
  track probes and the actual backdrop, not a computed alpha formula.
- Browser WebGPU: **SwiftShader CPU / BrowserWebGpu**, actual **Bgra8Unorm**
  surface, `EncodedUnorm`. The browser measurements are presentation pixels,
  not offscreen readbacks or a claim about a browser Metal adapter.
- Native: **macOS 15.7.3 (24G419), Apple M4 Max / Metal, wgpu 30.0.1**.
  Actual texture-to-buffer copies are mapped after GPU completion. The
  `Rgba8UnormSrgb` target uses **linear blending** and hardware encoding;
  `Rgba8Unorm` with `Linear` measures native linear8 storage, with CPU OETF
  only after readback. The third `Rgba8Unorm` target uses `EncodedUnorm` as
  the canvas model. No attachment is relabeled, and no CPU compositing
  calculation substitutes for GPU output. These fixture-owned targets do
  not execute the windowed present shader or capture a native window.

## Reproduce

Use Node 22+, the repository Rust toolchain with the Wasm target installed,
wasm-bindgen **0.2.130**, and the locked web-showcase npm dependencies:

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0

cargo run --locked -p scrollbar-track-audit -- \
  examples/scrollbar-track-audit/native-metal.json > /tmp/track-native.json
cargo run --locked -p scrollbar-track-audit --no-default-features -- \
  examples/scrollbar-track-audit/native-metal.json > /tmp/track-bitmap.json
cargo build --locked -p scrollbar-track-audit --lib --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir examples/scrollbar-track-audit/pkg \
  target/wasm32-unknown-unknown/debug/scrollbar_track_audit.wasm
CHROME_BIN=/path/to/chrome-headless-shell \
TAILWIND_CLI=/path/to/node_modules/@tailwindcss/cli/dist/index.mjs \
CHROME_EXTRA_ARGS='--single-process --in-process-gpu' \
node examples/scrollbar-track-audit/capture.mjs > /tmp/track-browser.json
```

The native optional reference argument verifies all **24** readbacks against
this Metal recording within one byte. Omit it to measure another adapter;
missing adapters fail. Independently of that optional comparison, each run
requires exact probe/backdrop equality and exact full-frame track/control
identity. Both default Slug and bitmap-only runs execute the GPU fixture.
The browser script checks encoded native references exactly, prints its
temporary screenshot directory, and closes Chrome through CDP. The extra
Chrome arguments accommodate restricted macOS child-process bootstrap and
can be omitted on an unrestricted host. Generated WASM and compiled CSS stay
outside tracked evidence; the main parity fixture is not rebuilt or changed.

## Validation

Validation results and exact commands are recorded in [validation.json](validation.json).
All build, test, run, and Clippy commands use `--locked`, **two jobs**,
incremental off, and dev/test debug info off. Every Clippy command uses
`-- -D warnings`.

Rust **1.100.1**, Clippy **0.1.100**, Python **3.13**. Completed checks:

- Full workspace tests, including integration tests, doctests and Python;
  all-target workspace build and strict Clippy. Only `console-showcase`,
  `web-showcase` and `native-showcase` are excluded from aggregate commands
  because their bridge backend features are mutually exclusive. Each
  separately passes tests, all-target build and strict Clippy.
- Default `mikui-graphics` library: **1,307 passed, 1 ignored**. Bitmap-only:
  **1,239 passed, 1 ignored**, plus integrations, doctests, all-target build
  and strict Clippy.
- Both default and bitmap-only audit configurations execute all **24 Metal
  readbacks** and verify the recording: **48 readbacks** across those runs.
  Both configurations pass all-target strict Clippy.
- Wasm strict library Clippy passes for the audit in both configurations,
  bitmap-only `mikui-graphics`, `mikui-web --features webgpu` and
  `shadcn-parity --features webgpu-canvas`. The canvas fixture builds. The
  final isolated Wasm fixture is built and actually executed for the **12
  Chrome screenshots**, with exact CSS/backdrop, canvas/control and encoded
  native-reference assertions.
- Interpreter-linked `mikui-py --no-default-features --features
  parity-test,console`, formatting, JavaScript syntax and whitespace checks.

The host emits manifest, Xcode cache-location and optional stripping-tool
warnings; recorded checks exit successfully without lint suppressions. The
Vulkan/Lavapipe-only full `gpu-tests` suite is not run on this Metal host.
The new fixture's native GPU runs fail on adapter absence rather than skip.
There is no new precision, backdrop/glass or Checkbox work, no production
token/blend-space/API change, and no commits or public writes.
