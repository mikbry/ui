# Host-supplied backdrop snapshot (#250 after #716)

The subsequent [downsample study](downsample-study.md) compares an isolated
candidate with this full-resolution path without changing this contract.

`EmbeddedRenderer::render_into_with_backdrop` makes #716's measured composition
seam available to hosts. It records the existing full-resolution two-pass blur
at each backdrop boundary, in the host's encoder. It does not submit, acquire
or present. The old `render_into` and `render_into_timed` signatures and behavior
remain: backdrop interiors are skipped, shadows are drawn, and
`GlassMode::Solid` is the explicit fallback. In particular, Blur's tint belongs
to the skipped backdrop; the old call does not automatically paint a tint.

## Contract and use

```rust,ignore
// Host records/resolves the background into `source` first, and paints
// whatever should remain outside the glass into `destination`.
// Both textures belong to this renderer's device.
embedded.render_into_with_backdrop(
    device,
    queue,
    &mut encoder,
    mikui_wgpu::EmbeddedBackdropTarget {
        source: &source,
        destination: &destination,
    },
    &overlay_scene,
    text_system,
)?;
// Host records any further work and submits/presents on its own schedule.
```

The API accepts textures and creates whole-texture views itself. This avoids
unchecked host declarations about a view's extent, format or subresources.
A swapchain texture is usable as the destination when it meets the contract;
no sampling or copy usage is needed on it.

| Property | Enforced behavior |
| --- | --- |
| Separation | Distinct texture identities, including cloned handles. No destination sampling or copy. |
| Shape | Both single-sample 2D textures, one layer and one mip, identical physical extents. |
| Source usage | `TEXTURE_BINDING`. A host can render/resolve into it earlier in the same encoder. |
| Destination usage | `RENDER_ATTACHMENT`; its native format must match the renderer. |
| Format | Independently selected RGBA8/BGRA8 UNORM or sRGB source/output formats. No float, integer, depth or HDR contract. |
| Color | Renderer uses `EmbeddedColorSpace::Linear`. sRGB sampling decodes automatically; plain UNORM source values must already be linear. Output hardware encoding follows its format. Premultiplied alpha follows the existing backdrop shader. |
| Mapping | Full source maps one-to-one to full destination in screen space. Existing logical viewport/DPR and panel coverage conventions apply; finite viewport axes must be at least one. No crop or source scaling. |
| Resize | The host supplies matching new source/destination textures. Scratch resizes on the next call containing backdrops; old extents are rejected. |
| Ordering | Each panel samples the same supplied snapshot. Ordinary UI, panel shadows, blur boundaries and later foreground draws retain scene order. |
| Failure | Validation errors return before recording UI or changing counters/resources. Same-device, live-resource requirements remain subject to wgpu validation. |

The host owns source freshness and synchronization. A snapshot is deliberately
independent of earlier destination UI: overlapping panels do not recursively
blur one another, and a later panel does not automatically sample an intervening
quad or text run. To include such content, split scenes into calls, refresh a
separate source between calls, then pass that source again. A host whose output
cannot be sampled or copied can redraw its background/UI into a suitable source.
There is no hidden destination-copy fallback. A missing source uses the older
entry point with an explicitly chosen `GlassMode::Solid`, or the existing skip
behavior; unsupported source/output configurations return an error.

The snapshot applies only to backdrop interiors. It neither seeds the output
nor changes the host's existing composition outside panel coverage. Standard
backdrops retain standalone screen-space coverage; the exterior-halo variant
retains its affine and independent-axis coverage behavior. This slice does not
change the WGPU walker or app, or add a new transform/opacity policy.

## Resource boundary and #722

Blur resources are lazy and retain one scratch texture, reused across panels
and frames. Scratch uses the destination format, four logical bytes per pixel:
7.91 MiB at 1920×1080 and 31.64 MiB at 3840×2160. Resizing replaces it; source
views and bind groups are not cached across calls. In-flight work may keep old
allocations alive until GPU completion. Each panel still creates transient
uniform and composite-vertex buffers, as in the measured renderer.

`backdrop_scratch_bytes()` exposes retained logical scratch storage.
`release_backdrop_resources()` drops the renderer's blur resources when a host
disables the effect. These are separate from #722's
`last_frame_shadow_vertex_bytes()` and the existing per-call triangle/Slug
counters. No existing HUD total is silently redefined as including blur.
Neither counter measures device residency, driver overhead, host-owned source
or output textures, nor overlapping allocations from in-flight frames.

#716's full-resolution timing remains the baseline. This change adds no
downsample tier, threshold, new timing result, shader or attachment migration.
The large-radius performance/quality part of #250 remains open.

## Validation

The equipped shared macOS host used stable Rust 1.100.1, the Command Line
Tools SDK, writable temporary/target directories, two build jobs, disabled
incremental compilation and the shared preflight lock. Builds and GPU checks
were serialized against other users of that lock. No shared caches were
deleted. SDK cache permission warnings remained nonfatal.

Passed:

- Workspace tests (3,236 passes, zero failures, nine existing ignored tests),
  all-target build, strict all-target Clippy and strict rustdoc. As in the supplied preflight,
  mutually exclusive showcases and macOS Python were excluded from the
  aggregate and checked separately.
- Separate console, web and native showcase tests, all-target builds and
  strict all-target Clippy. Python's separate default tests/build/strict
  Clippy also passed; its default tests execute no interpreter/parity cases.
- The no-default WGPU tests (1,253 passes), all-target build and strict
  all-target Clippy.
- Apple M4 Max / Metal: the full backdrop set passed in both Slug and bitmap
  lanes, 19 tests per run with only the explicit performance experiment
  ignored. This includes all five new public-contract tests and #716's
  original composition/fallback probes, plus existing shader, placement,
  transparency, transform, halo and deferred MSAA resolve coverage.
- #722's shadow-accounting GPU test passed in both feature lanes: 816 bytes
  on cold/warm frames, resetting on empty. The new actual glass test also
  checks 408 shadow bytes separately from retained scratch and empty reset.
- WGPU wasm builds with Slug enabled and disabled, plus the WebGPU web build
  and strict all-target wasm Clippy (including the new browser test).
- The existing `resolve-compat` host probe passed all nine Metal cases:
  sRGB linear, encoded UNORM and linear float outputs at three resize/DPR
  configurations, with host 4× MSAA resolved before the legacy embedded
  single-sample overlay. This preserves older callers' target compatibility;
  it does not extend the new snapshot contract to float or MSAA outputs.

The public matrix exercises all 16 source/output format pairs, DPR 1/2,
64×64 → 96×48 → 64×64 resize with fresh source contents, untouched rounded
corners/outside pixels, overlapping snapshot panels and sharp later UI.
A separate non-endpoint color oracle checks linear-light source decoding and
output encoding across all 16 pairs. Other tests reject alias clones, stale
extents, unsupported formats, missing usages, multisampling, mip/array/3D
shapes, encoded output and invalid viewports. A successful render uses a
destination with neither sampling nor copy usage. Rounded/empty clips,
adjacent halo ordering, affine halo coverage, scratch release and legacy
skip behavior after opt-in use are exercised.

The supplemental `gpu-tests` strict Clippy gate still fails on existing
code, as recorded by #716: unused `build_ui_pipeline`, `build_image_pipeline`
and `build_shadow_pipeline` in the non-test library, plus
`clippy::chunks_exact_to_as_chunks` diagnostics in capture and existing GPU
test files on Rust 1.100.1. This run reports four library and 18 library-test
diagnostics; none points at the new contract/probe code. No warning allowance
or unrelated implementation change was added to force this optional gate.

The browser WebGPU readback passed in headless Chrome with the Wasm test
runner. It sampled the source texture and verified that subsequent foreground
UI remained sharp. This covers the browser adapter path with software GPU
acceleration on the macOS host.

Reproduce the focused gates:

```sh
cargo test --locked -p mikui-wgpu --features gpu-tests --lib render::backdrop:: -- --nocapture --test-threads=1
cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests --lib render::backdrop:: -- --nocapture --test-threads=1
cargo test --locked -p mikui-wgpu --features gpu-tests --lib shadow_vertex_accounting -- --nocapture --test-threads=1
cargo test --locked -p mikui-web --features webgpu --target wasm32-unknown-unknown --test backdrop_snapshot
```

The browser command needs the installed wasm-bindgen runner, ChromeDriver,
and a WebGPU-capable browser configured for the runner. An unavailable
adapter fails the test instead of silently passing. The original study's
[reproduction commands](README.md#validation-record) describe the aggregate
and isolated native checks.

No physical window, swapchain presentation, Windows adapter, mobile browser,
HDR/float or encoded-UNORM source, host MSAA blur output, or representative
large-radius quality/performance comparison is accepted by these offscreen
checks. The host can resolve its MSAA source first; this API itself requires
single-sample source/output textures. Lavapipe was not rerun for this slice.
