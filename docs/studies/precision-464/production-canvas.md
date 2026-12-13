# Opt-in readable sRGB canvas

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

Direct rendering is the default and is also used for unsupported canvas or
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
