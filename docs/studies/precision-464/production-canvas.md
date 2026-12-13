# Readable sRGB canvas

With `mikui-web`'s `webgpu` feature, call
`canvas::mount_with_render_mode` with `CanvasRenderMode::ReadableSrgb`.
The built-in dark theme carries a fractional surface alpha. For an opaque
canvas, set `theme.tokens.surface = theme.tokens.surface.with_alpha(1.0)`
before mounting. The Card uses its existing elevation style and fill.

The canvas renders into a size-matched, single-sample `Rgba8UnormSrgb`
attachment. Its shaders output linear values and the attachment blends in
linear light, then stores sRGB bytes. The shared present shader samples the
decoded attachment and encodes once for the browser's plain UNORM SDR sRGB
canvas. `CanvasHandle::active_render_mode` reports the last submitted path.

Direct rendering is the default for `canvas::mount` and is also used for unsupported canvas or
attachment formats, non-opaque theme surfaces, and frames with explicit
opacity layer markers. The canvas keeps its existing alpha configuration and
backdrop policy. Switching to an opaque theme can restore the readable path.

## Chrome compositor check

Build the existing `precision-canvas` fixture with the wasm-bindgen CLI
version pinned in `Cargo.lock`. Run the screenshot checker on a Chrome host
with WebGPU enabled. This command requires Apple Metal on macOS.

```sh
cargo build --locked -p precision-canvas --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir examples/precision-canvas/pkg \
  target/wasm32-unknown-unknown/debug/precision_canvas.wasm
REQUIRE_APPLE_METAL=1 CHROME_EXTRA_ARGS='--enable-unsafe-webgpu --use-angle=metal' \
  node docs/studies/precision-464/run-canvas.mjs --production
```

The runner samples actual Chrome screenshots of the Card surface, halo and fill.
It checks the unchanged direct path, the same Card through the existing
linear8 instrumented control, a flat Card without its shadow, light mode,
translucent and opacity-layer fallbacks, bitmap and Slug text, and recovery
after a theme switch and resize. Gray, half-white and near-black swatches
test the transfer and blend behavior independently of the shadow. Production
cases use the public mount API without changing any GPU descriptor.
Screenshots, adapter identity, checkout commit, and the SHA-256 of the Wasm
served by the runner go to
`target/precision-464/production-canvas/`.

## Canonical shadcn parity pane

`examples/shadcn-parity/webgpu.html` requests readable sRGB for its opaque
page, including after a theme change. It keeps the authored Card fill and
shadow. Build the `shadcn-parity` package with `webgpu-canvas` and generate
`pkg-canvas` using the pinned wasm-bindgen version.

```sh
cargo build --locked -p shadcn-parity --features webgpu-canvas --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir examples/shadcn-parity/pkg-canvas \
  target/wasm32-unknown-unknown/debug/shadcn_parity.wasm
REQUIRE_APPLE_METAL=1 CHROME_EXTRA_ARGS='--enable-unsafe-webgpu --use-angle=metal' \
  node docs/studies/precision-464/run-canvas.mjs --parity
```

The probe checks the actual Card's surface, bottom halo and fill, plus the
opaque SDR canvas configuration, Slug draws, light mode, a runtime theme
change and the explicit direct override. The production fixture above covers
translucent and opacity-layer fallback and checks the transfer function with
independent swatches.

## Native window frame

Ordinary opaque SDR windows can use sRGB storage at 1× when the adapter
supports the frame's texture operations. With MSAA, the sRGB path also
requires Metal and support for the sample count and resolve. Other MSAA
backends keep their sample count and resolve into linear `Rgba8Unorm`.
Requested transparent windows (#558), non-SDR surfaces and configurations
missing candidate format capabilities also use the linear fallback.

On Apple M4 Max Metal, the production frame's dark surface, halo and fill
measured 10/12/23 with sRGB storage and 13/13/22 with the linear fallback.
The probe compares both storage formats at 1× on Metal and Vulkan. At 4× it
compares both formats on Metal and exercises linear storage on Vulkan. It
covers geometric edges, shader and attachment present transfers, bitmap and
Slug text, nested clips, backdrop blur, disabled groups and resize without a
window.

```sh
cargo test --locked -p mikui-wgpu --features gpu-tests --lib precision_opaque_gpu -- --nocapture
cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests \
  --lib precision_opaque_gpu -- --nocapture
```
