# wgpu screenshot capture (#542)

A native-GPU screenshot of `examples/shadcn-parity`'s own canvas-pane
fixture — the *exact* Card/Button/Input/ScrollArea tree and Lato font
registration `canvas_demo::canvas_start` mounts into the real WebGPU
canvas pane (`webgpu.html`). Every other "ground truth" screenshot of that
fixture goes through headless Chrome + WASM + swiftshader software Vulkan
(`capture.mjs`/`webgpu-smoke.mjs`); this binary instead drives `mikui-wgpu`'s
`OffscreenRenderer`/`capture_scene_rgba_with_slug_weights` pipeline
directly against a *real* native GPU adapter (Metal on macOS, Vulkan/
Lavapipe in CI, DX12 on Windows) — no browser, no WASM — so a
native-GPU-vs-browser rendering divergence (the #512 disabled-opacity
saga's own category of bug) is something a developer can screenshot and
compare, not just suspect.

Not a pixel-diff gate against `shadcn.html` or the browser WebGPU
capture — this just produces the native-rendered PNGs; comparing them is
a manual/follow-up step (see `examples/shadcn-parity`'s own
`capture.mjs`/`compare-computed-styles.mjs` pipeline for that half). Not
wired into CI either, same reasoning.

## Build and run

```sh
cargo run -p wgpu-screenshot --release --features offscreen --bin shadcn-parity-screenshot
```

Needs the `offscreen` feature (off by default — see `Cargo.toml`'s own doc
comment on why: unlike `slug`, it needs a real GPU adapter at *run* time,
with no silent skip) and whatever GPU backend the local machine actually
has — `OffscreenRenderer::with_backends(wgpu::Backends::PRIMARY, …)` picks
Metal on macOS, Vulkan/Lavapipe in CI, DX12 on Windows. This is a
deliberate difference from the library's own `gpu-tests` acceptance suite,
which pins Vulkan+CPU specifically for cross-machine determinism (see
`crates/wgpu/src/render/offscreen.rs`'s module docs) — a screenshot tool
should run wherever a developer is sitting, not only on the CI runner.

`--no-default-features --features offscreen` is the bitmap-fallback
opt-out (no Lato/Slug font).

Writes `shadcn-parity-{light,dark}.png` plus a `manifest.json` into
`screenshots/shadcn-parity/`. Width is 1280 CSS px —
`examples/shadcn-parity/index.html`'s own default canvas-pane width (the
"Desktop (1280px)" toggle); height is this tree's own natural content
height (`mikui_wgpu::natural_content_height`), the same auto-height-to-
content measurement the real wasm canvas path already uses
(`crates/web/src/canvas.rs`'s `CanvasApp::rebuild_and_render`) — not a
guessed fixed size. `manifest.json` records each PNG's adapter/backend/
device type (mirroring `examples/shadcn-parity/screenshots/manifest.json`'s
own shape) — goldens here are adapter-specific the same way
shadcn-parity's are Chrome-version-specific: a different machine or
backend can shift anti-aliasing, and the manifest is what tells "different
adapter, expected drift" from "same adapter, something actually
regressed." The committed PNGs were captured on Metal (Apple Silicon);
re-running on Lavapipe (CI) or DX12 is expected to shift anti-aliasing
slightly.

This binary clears to — and bakes disabled-dim composites against
(`WalkOptions::root_backdrop`) — each theme's own `tokens.surface`, forced
opaque: the exact sRGB conversion of shadcn's real `tokens.css`
`--background` for that mode. That is the one background color this
native capture and a real browser canvas pane's own page can actually
agree on, so a side-by-side comparison isn't fighting an unrelated
native-window chrome color on top of whatever real rendering differences
it's meant to surface.
