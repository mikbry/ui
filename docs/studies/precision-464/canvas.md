# Live Chrome canvas gate for public #464

**Decision: the bounded opaque browser candidate passes on Chromium
SwiftShader. Keep every production default unchanged.** This advances
[#464](https://github.com/mikbry/ui/issues/464) after the native/offscreen
compatibility report in [#744](https://github.com/mikbry/ui/pull/744).
It supplies live canvas negotiation, actual shader entry points, storage,
MSAA resolve, present-view and compositor evidence missing from the
[flat browser study](README.md) and [native gate](opaque-msaa.md).
It does not establish hardware-browser compatibility or a performance win.

Base: [`3108d9d6550cc9abb3d82979e4a966fb30023b0f`](https://github.com/mikbry/ui/commit/3108d9d6550cc9abb3d82979e4a966fb30023b0f).
Measured 2026-12-12 on macOS 15.7.3 / Apple M4 Max. wgpu 30.0.1,
Rust 1.100.1, wasm-bindgen 0.2.130, Node 22.14.0. The dependency lock adds
only the isolated fixture package, with no dependency version changes.

The [hardware follow-up](hardware-canvas.md) records independent-host
Apple Metal hardware results, the separate blocked agent attempts, and
additional adapter acceptance and transparent present controls. The measurements below remain the original
17-case SwiftShader evidence.

## Fixture and trace boundary

[`examples/precision-canvas`](../../../examples/precision-canvas/src/lib.rs)
mounts the real `mikui-web::canvas::mount` with its opt-in `webgpu` feature.
A custom AppTree node emits the public `components::card` helper with current
`card_elevated()` geometry, its two spatial analytic shadows, the Slug card
fill/border, and three ordinary UI swatches. The 112x72 card starts at
(16,16) in a 192x128 canvas. The swatches are black at alpha .1, white at
alpha .5, and authored sRGB gray .5. No token is retuned.

[`canvas.mjs`](canvas.mjs) installs test-only WebGPU interception before
WASM initialization. `direct` leaves the production format, shader entry
points, clear and drawing intact. It adds `COPY_SRC` usage and post-draw
measurement commands. Experimental modes redirect the acquired attachment
to an independent RGBA8 texture, retarget all production render pipelines
to its format/sample count, and select their existing linear-output fragment
entry points. The actual component geometry, GPU uploads, clip bindings,
lane dispatch and canvas host calls still come from the Rust renderer.

This is deliberately a descriptor experiment, not a supported extension of
`EmbeddedRenderer`, which remains single-sampled and directly hosted in
production. Its `color_space()` and walker blend-space metadata remain
`EncodedUnorm` / `SrgbDirect` during interception. The custom node's fixed
scene does not consult blend-space-dependent component calibration. This
does **not** validate other built-in components under a new walker contract.

The recorded paths are:

| Boundary | Shipped direct control | Experimental opaque path |
| --- | --- | --- |
| Canvas configuration | `bgra8unorm`, `alphaMode=opaque`, sRGB color space, initially no extra view formats | Same; sRGB-present variants explicitly add `bgra8unorm-srgb` to `viewFormats` |
| Acquired texture / attachment view | Real canvas `bgra8unorm`, 1x; default view | Real canvas texture is retained for presentation; drawing borrows an independent `rgba8unorm` or `rgba8unorm-srgb` view |
| UI / shadow / Slug fragment output | `fs_ui_triangles_clip_masked_encode_srgb`, `fs_shadow_encode_srgb_clip_masked`, `fs_slug_encode_srgb_clip_masked` | Existing corresponding entry points without `_encode_srgb`; RGB arrives linear |
| Draw encoder | `mikui-web canvas encoder`: clear then production `Load` pass | Same encoder and order, redirected attachments; clear RGB explicitly decoded |
| 4x storage / resolve | Absent | Persistent 4x attachment, matching format; each pass stores samples and explicitly resolves to the 1x source; later segments load retained samples |
| Present encoder | Absent in production | Separate `#464 capture/present` encoder in the same submission; production `present.wgsl` samples the resolved source with its matching view |
| Output | Canvas directly contains encoded RGB | Plain canvas view + `encode_srgb=1`, or sRGB canvas view + `encode_srgb=0`; `transparent=0` |

The fixture appends a hard, half-alpha triangle away from the card using the
real UI shader and 22-float vertex layout. White ink contrasts with dark,
black with light. This separate witness bypasses analytic quad AA, so its
39 changed pixels in each theme prove 4x geometric coverage and resolve are
active. It does not claim that every analytic edge must differ under MSAA.

An important observed distinction: the shipped dark theme's clear alpha is
.9. Direct canvas storage measured surface alpha 230 and card alpha 253,
while Chrome's opaque compositor returned alpha 255. Its RGB matched the
copied texture exactly. The experimental modes explicitly clear source
alpha to 1 **only in the fixture**, recorded as `experimentalOpaqueClear`.
That bounds this slice to the opaque contract of #744. Transparent-source
candidate behavior is not inferred from it. Production tokens/clear code
are untouched, and raw alpha is preserved in the evidence.

## Measured pixels and encoding controls

[`canvas-results.json`](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/studies/precision-464/canvas-results.json) contains 17 cases, complete
descriptor traces, adapter metadata, raw/display/compositor probes,
five-row halo profiles, frame differences, timing observations and SHA-256
hashes of the fixtures, built WASM, raw/display frames and screenshots.
[`canvas-evidence/`](https://github.com/mikbry/ui/tree/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/studies/precision-464/canvas-evidence) contains all 17 actual CDP screenshots.
Uncompressed `.rgba` files remain reproducible under
`target/precision-464/canvas/`; their RGB is never CPU gamma-converted.
BGRA copies are only channel-swizzled to RGBA.

Dark neutral-channel values below are measured at surface (8,8), spatial
halo (72,88), card (72,72), black control (24,112), white control (56,112)
and gray control (88,112). Correct-path interiors agree at 1x and 4x.

| Path / boundary | Surface | Halo | Card | Black .1 | White .5 | Gray .5 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Shipped direct canvas RGB / compositor | 10 | 10 | 22 | 9 | 132 | 128 |
| Linear8 **raw storage** | 1 | 1 | 2 | 1 | 128 | 55 |
| Linear8 after correct present | 13 | 13 | 22 | 13 | 188 | 128 |
| sRGB8 **raw storage** | 10 | 12 | 22 | 9 | 188 | 128 |
| sRGB8 after either correct present view | 10 | 12 | 22 | 9 | 188 | 128 |
| sRGB source, omitted output encode, plain canvas view | 1 | 1 | 2 | 1 | 128 | 55 |
| sRGB source, shader encode **plus** sRGB canvas view | 56 | 61 | 83 | 53 | 223 | 188 |

The linear8 raw ties expose quantization before presentation. The present
pass restores no missing near-black distinctions: 1 becomes 13 at both
surface and halo. sRGB storage changes per-write quantization while still
blending in linear light. In particular, white .5 is 188 rather than the
direct encoded blend's 132, independently identifying the blend space.

Sampling the sRGB source decodes it; either shader OETF into a plain canvas
view or attachment OETF into an sRGB canvas view produces the same result.
These two positive controls were **byte-identical over the full frame** in
both themes at both sample counts. The omitted-encode and double-encode
negative controls visibly fail by the amounts above. Raw sRGB bytes equaling
final bytes at these probes therefore does not imply skipped decoding or
an extra encode. No shader encode is added at the candidate's UI boundary.

Every case's compositor screenshot matched copied canvas **RGB exactly**;
opaque compositor alpha was independently asserted as 255. Raw alpha is
reported separately, including the direct case. A fresh-page repeated dark
sRGB 4x run was byte-identical. Full-frame candidate versus linear8 maximum
channel changes were 4 in dark and 1 in light. The dark halo profile at
rows 88/89/90 is 12/11/11 for sRGB, versus 13/13/13 for linear8. Row 87
samples the card border (83), not the external halo. Light surface/halo/card
is 255/244/255 for sRGB and 255/245/255 for linear8. These are storage
comparisons, not DOM parity scores or a #452 token recommendation.

## Browser, hardware and timing limits

Measured browser: **Chrome Headless Shell 159.0.8154.59**, protocol 1.3,
Chromium revision `feb46ee808abee961e9321277b70b55697d3f8ad`.
WebGPU adapter reports vendor `google`, architecture `swiftshader`,
`isFallbackAdapter=true`; device/description are privacy-empty. This is
actual Chromium canvas/compositor execution on a software adapter.
The user-agent's Intel-Mac string is not hardware identification.

The executable came from the official [Chrome for Testing distribution](https://googlechromelabs.github.io/chrome-for-testing/),
[mac-arm64 headless archive](https://storage.googleapis.com/chrome-for-testing-public/159.0.8154.59/mac-arm64/chrome-headless-shell-mac-arm64.zip),
archive SHA-256 `ecc6d4de24a3b0319fd1c6b7c284d05c6798ce4649c4b74a7d657fd6ad1b4c3b`.
All non-default flags are retained in the JSON and reproduction command.
The fixture serves only this checkout's files over loopback, uses a disposable
profile, and closes its browser through CDP after the run.

The installed full Chrome could not load its framework in this execution
environment. Workspace-local full Chrome then failed creating its macOS
singleton socket; normal headless-shell subprocess setup was denied Mach
port registration. Single-process/in-process-GPU mode launched, but exposed
no hardware adapter. Explicit SwiftShader flags produced the measured pass.
**No real-GPU Chrome canvas pass is claimed.** Native Apple M4 Max / Metal
passes below are a separate execution lane and do not close this browser gap.
Other browsers, headed Chrome, normal multiprocess Chrome, DPR 2/3,
resize/loss recovery, other hardware/backends and sustained presentation are
still unvalidated for this candidate.

The browser records 34 cold submission observations: fixture present/copy
encoding CPU time 0–0.1 ms, submit call 0–0.1 ms, and submit-to-completion
544.7–761.2 ms in this run. These are `performance.now()` observations with
coarse timer resolution, software execution, instrumentation, extra copies,
cold pipeline work and browser scheduling. They are **not GPU timestamps**,
isolated production frame timings, or comparative performance acceptance.
The first field excludes Rust scene preparation and the production encoder;
the submit field also includes finishing the fixture command buffer.
`timestamp-query` is advertised but not enabled on the device. No warm GPU
time, allocation counter or measured peak memory is supplied.

Before a production decision, repeat on hardware with normal browser hosting,
representative dimensions and warm frames; measure GPU, submit/wait and CPU
preparation independently, including the new pass and allocation lifetime.
Validate the new walker/hosting contract, transparent clears, partial alpha,
disabled-group scratch/snapshots, images, text, clipping/transforms and
backdrop integration separately. This fixture draws no images, text or
backdrop despite constructing their pipelines. Native format changes cannot
change the direct browser host's blend space. ADR 0006/0012 need a reviewed
hosting/storage decision before any production switch.

## Reproduction and validation

The study runner reads the original 17 SwiftShader cases with `git show`
at #764 (`a11084a49360a1b69e3aaee706753fc03cbe47f4`) and hashes the same
bytes for the source ledger. Both software and hardware studies need this
commit locally. In a shallow clone, fetch it first with
`git fetch origin a11084a49360a1b69e3aaee706753fc03cbe47f4`.
The [production and parity checks](production-canvas.md) run independently.

From the repository root, use a Rust toolchain with the WASM target installed
and a wasm-bindgen CLI matching Cargo.lock (0.2.130 here):

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
cargo build -p precision-canvas --target wasm32-unknown-unknown --locked
wasm-bindgen --target web --out-dir examples/precision-canvas/pkg \
  target/wasm32-unknown-unknown/debug/precision_canvas.wasm
cargo clippy -p precision-canvas --target wasm32-unknown-unknown \
  --locked -- -D warnings
CHROME_BIN=/path/to/chrome-headless-shell TMPDIR=/tmp \
CHROME_EXTRA_ARGS='--no-sandbox --single-process --in-process-gpu --enable-unsafe-webgpu --use-angle=swiftshader --enable-unsafe-swiftshader --use-webgpu-adapter=swiftshader' \
  node docs/studies/precision-464/run-canvas.mjs
```

For normal hardware Chrome, set `CHROME_BIN` and omit software/single-process
flags. Adapter/device absence, validation errors, missing pages, failed
pixels or failed witnesses fail the runner; there are no adapter skips or
modeled substitutes. Output is written only after all assertions pass to
`target/precision-464/canvas/results.json`, plus PNG/raw/display files.
The CLI must be on the WASM toolchain's PATH; this host's Homebrew Rust lacked
that target, while the rustup toolchain had it installed.

The [validation manifest](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/studies/precision-464/canvas-validation.json) records exact locked
commands and outcomes, with two jobs, debug info off and incremental off:

| Check | Result |
| --- | --- |
| Full macOS workspace tests / all-target build / all-target strict Clippy | Passed with the three backend showcases and `mikui-py` excluded from the aggregate |
| Console, web, native showcases and `mikui-py` | Each tested, all-target built and checked with strict Clippy separately |
| `mikui-wgpu --no-default-features` | Tests, all-target build and strict Clippy passed |
| `mikui-web --features webgpu` | Tests, all-target build and strict Clippy passed |
| New WASM fixture | Locked build and strict Clippy passed |
| Native Metal `precision_gpu`, `precision_opaque_gpu`, `present_premultiply_gpu`, `host_glass_probe` | Passed in default and no-default-feature lanes; explicit host timing test remains ignored |
| Browser | All 17 cases, raw/canvas/compositor controls, 1x/4x witness and repeat assertions passed on SwiftShader |
| Arithmetic model / JS syntax / workspace formatting / whitespace | Passed |
| Supplemental `mikui-wgpu --features gpu-tests --lib --tests` strict Clippy | Failed on existing plain-pipeline dead-code and Rust 1.100 `chunks_exact_to_as_chunks` diagnostics in capture/offscreen/embedded/Slug tests, as recorded by #744; no allowances or unrelated cleanup added |

No production renderer, shader, theme, shared Checkbox/parity or backdrop
file is changed. No commits, pushes, new issues, public comments, issue edits,
private references or alternate agents were used.
