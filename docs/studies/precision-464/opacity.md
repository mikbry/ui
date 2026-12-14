# Bounded embedded opacity after #795

`EmbeddedRenderer::render_into_with_layers` now composes flat opacity scopes
on an explicitly copyable, native RGBA8 linear/sRGB host texture. It reuses
`DisabledLayerCompositor`, including its live-backdrop reconstruction,
premultiplied-alpha policy and CSS sRGB group interpolation. A checked
`try_render_into` call returns `EmbeddedLayerError::ReadableTargetRequired`
for linear scopes on an arbitrary direct host view. This advances
[#464](https://github.com/mikbry/ui/issues/464) without adopting an sRGB
production intermediate or claiming complete scene composition.

Base: `bc3f6243` ([#795](https://github.com/mikbry/ui/pull/795)). No
`AGENTS.md` was present in the checkout or its filesystem ancestors; none
was present at the main checkout's expected location either. ADRs
[0006](../../architecture/0006-wgpu-declarative-bridge.md) and
[0012](../../architecture/0012-host-owned-gpu-embedding.md), #464's public
comments and the #795 study informed the boundary below.

## Host contract and refusal

The new texture call requires `EmbeddedColorSpace::Linear` and either
`Rgba8Unorm` (linear bytes) or `Rgba8UnormSrgb`. It creates whole-texture
views itself, validates the renderer format, single-sample D2 shape with
one mip/layer, `RENDER_ATTACHMENT | COPY_SRC`, finite positive viewport,
finite layer parameters and opacity in [0,1]. Device identity, destroyed
resources, synchronization and GPU lifetime remain host responsibilities.
The destination itself does not need `TEXTURE_BINDING`.

Scopes follow the existing native policy: flat, balanced and backdrop-free.
Nested scopes, unmatched markers, blur, encoded color interpretation,
unsupported formats/shapes and insufficient usage are typed refusals before
recording or changing frame counters/resources. A nested component container
can still contain a disabled button's flat chrome scope. This does not add
nested group semantics to the renderer or walker.

The host finishes drawing/resolving before the call, possibly in the same
encoder. The renderer loads the target, draws earlier UI, renders each
scope's enabled contents to transparent scratch, snapshots that scope's
**current** destination scissor, and invokes the native group compositor.
The next scope sees the previous composite. Later UI is drawn normally.
The host owns the sole submission and presentation; no hidden resolve,
present pass, target negotiation or full-frame host copy is inserted.
The texture call is an explicit opt-in to the extra group passes/copies,
separate from ADR 0012's direct-view entry point.

One layer and one snapshot are allocated lazily at target extent and reused
until resize or `release_layer_resources()`: eight logical bytes per pixel
for the pair, excluding pipeline/buffer/driver overhead. The 1x native
compositor already allocates a full-size snapshot while copying only the
active scissor. This change reuses that policy. It introduces no blur-region,
downsampling, budget, or #250 implementation code.

The native compositor's 1x shader is reused unchanged. Hardware sRGB writes
encode storage and reads decode it; authored UI shaders still emit linear
RGB. The final CSS group interpolation remains in sRGB, reconstructed over
the actual premultiplied backdrop. Selecting `EncodedUnorm` on an sRGB
attachment would double-transfer colors and is refused by the texture seam.
The old encoded-UNORM compositor, shaders, production formats, offscreen byte
oracle, tokens and goldens remain unchanged.

The legacy `render_into`/`render_into_timed` signatures and behavior remain
available, including their historical omission of linear scopes. Their docs
now point to the checked call. View-only hosts can catch the typed refusal
and explicitly walk without disabled-layer capability to request the existing
component color-bake fallback, supplying their known backdrop; that fallback
is not equivalent to arbitrary group composition. The new native texture
call does not enable layers in the existing blur snapshot entry point.
WASM direct views gain checked refusal, not a new composition implementation.

## Acceptance coverage

The native `test + gpu-tests` fixture calls public renderer entry points;
it never substitutes pipelines, shader entry points or blend descriptors.
The original #795 integration tests remain, including their **legacy-view**
zero-opacity failure witness and encoded/sRGB double-transfer negative.
New tests exercise:

- Plain texture drawing identical byte-for-byte to legacy direct drawing;
  zero-opacity white over blue preserved through the new seam.
- Both RGBA8 stores; backdrop alpha 0, 0.5 and 1; group opacity 0, 0.5 and 1;
  overlapping fractional-alpha contents; two sequential groups; earlier
  translucent destination UI; later opaque green; untouched host pixels.
- Host-owned 1x and 4x clear/resolve before single-sample embedded drawing.
  Direct 4x textures are refused; this is not multisampled embedded UI.
- Exact warm-frame repeats, both opaque and premultiplied-transparent
  presentation into UNORM and sRGB output views, and RGB <= alpha on every
  positive transparent display pixel.
- Walked disabled Primary and Outline buttons inside a container and clip,
  with a deliberately incorrect CPU `root_backdrop`. The GPU result must
  follow the actual colored host background. Registered Abel Slug and bitmap
  glyphs execute separately; their actual output must differ in at least 50
  channels. The feature-off build exercises permanent bitmap/triangle paths.
- Card vector/triangle fallback, analytic shadows, rounded fractional-alpha
  images, ordered foreground and clipped text inside a real group. The
  entire frame is compared to the group equation applied to isolated enabled
  contents, rather than a regenerated screenshot golden.
- Typed direct-view, nested/unbalanced, MSAA, format and usage refusals;
  rejected draws leave a pre-recorded blue clear and zero frame counters
  intact. Nonfinite/out-of-range scene parameters are also unit-tested.

For interiors, an independent scalar f64 IEC 61966-2-1 oracle models each
attachment write/quantization. Let `L` and `B` be linear-premultiplied layer
and live backdrop values after storage round trips. Form enabled appearance
`F.rgb = L.rgb + B.rgb*(1-L.a)` and `F.a = L.a + B.a*(1-L.a)`.
For opacity `o`, output alpha is `a=(1-o)*B.a+o*F.a`. Encode the straight
endpoint colors, weight them by `(1-o)*B.a` and `o*F.a`, divide their sum
by `a`, decode, and multiply by `a` before the output storage round trip.
Zero-alpha endpoint contributions are zero. No renderer color or present
helper is called by this oracle. Raw interiors allow two bytes, alpha one
byte and displayed interiors three bytes for attachment/backend rounding.
The per-pixel widget/mixed-lane check allows two raw bytes.

The new measured wrong-background negative omits the earlier destination UI
and executes the same compositor over the stale host clear. Its actual
readback must match its separate scalar prediction within three bytes and
miss the positive result by more than eight bytes. The double-transfer
negative executes the real present pipeline with incorrect encoding flags
and must differ by more than sixteen bytes. For a transparent clear, the
sRGB-output opaque-present negative must differ by more than eight bytes.
The plain-UNORM present shader already compensates fractional alpha even
when the transparency flag is false; it is not mislabeled as that negative.

## Validation and reproduction

Run from the checkout root with the locked dependencies:

```sh
python3 docs/studies/precision-464/validate-embedded.py --opacity
python3 docs/studies/precision-464/validate-embedded.py --opacity --host-features
python3 docs/studies/precision-464/validate-embedded.py --opacity --gpu-only
```

The last mode runs focused tests, all-target build and strict Clippy in both
feature lanes on Metal. On Linux it also runs each full WGPU GPU test suite;
select a pinned Lavapipe Vulkan ICD and a writable `XDG_RUNTIME_DIR`.
All commands use two compilation jobs, no debug information/incremental
build, and compatible scoped caches. Backend-pinned showcases, Python,
bridge/C backend combinations, optional host features and WASM suites stay
separate. Logs and manifests stay under `target/precision-464/opacity/`.

[Machine-readable measurements](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/studies/precision-464/opacity-results.json) and
[validation](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/studies/precision-464/opacity-validation.json) record executed adapters, final source
hashes, command statuses and log hashes. See also the
[historical #795 results](embedded.md). No commit, push, public edit or
external message is part of this work.

This bounded seam does not close #464: default native/canvas format adoption,
complete nested composition, transparent blur, sustained presentation/loss,
application-scale memory/performance and broader disabled-widget parity
remain separate work.

The measured scope matrix has 36 combinations per run (144 across the two
backends and feature lanes), each rendered twice on reused resources. Metal
interior oracle errors are at most one raw/display/alpha byte. Lavapipe is
within two raw/display bytes and has exact predicted alpha in these cases.
The 112 executed fault controls separate from the positive RGB by at least
67 bytes for the wrong background, 69 for double transfer and 25 for opaque
presentation of fractional alpha. These margins exceed the positive
predicate's three-byte display tolerance. They are semantic/precision
measurements, not a performance or default-format adoption claim.

The final validation manifest contains 114 command executions: 110 distinct
backend/command scopes, with 105 passing and five remaining optional
`gpu-tests` strict-Clippy failures. The initial rustdoc link failure was fixed
and the full strict workspace documentation command passes on retry.
Workspace tests, all-target build, strict Clippy, separated showcases/Python,
compatible feature and backend suites, actual WASM build/Clippy, gamepad,
host-wgpu (all features and bitmap), and Bevy test/build/strict Clippy/docs
all pass. Each backend/feature focused integration run passes seven tests.
Full Lavapipe GPU library suites pass with 1526 tests / 10 ignored (Slug)
and 1392 / 8 ignored (bitmap), plus their integration tests and doctests.
Metal's backend-aware focused regressions pass; Vulkan-pinned full GPU tests
are not mislabeled as Metal execution. Ignored manual timing cases are not
counted as executed.

The five distinct strict GPU lint failures are the Metal `--lib --tests`
scope, Metal all-target scopes in both feature lanes, and Lavapipe all-target
scopes in both feature lanes. They report the existing unused plain UI/image/
shadow builders and `chunks_exact_to_as_chunks` diagnostics in older
capture/offscreen/embedded/font test code (plus native AppKit/font tests).
No diagnostic points into the new layer implementation or fixture. No lint
allowance or unrelated baseline cleanup was added. These commands remain
failed in the manifest; they are not counted as passes.
