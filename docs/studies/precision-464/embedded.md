# Embedded sRGB integration gate for #464

Historical #795 findings are retained below. The subsequent
[bounded native opacity implementation](opacity.md) adds an explicit readable
texture seam and checked direct-view refusal; default formats remain unchanged.

**Keep adoption internal.** `Rgba8UnormSrgb` with
`EmbeddedColorSpace::Linear` improves near-black storage through the actual
`EmbeddedRenderer` dispatcher, but its linear path currently ignores public
layer scopes. The integration proof rejects these scopes with a typed
fallback before recording. This is a test-only gate, not a new supported API
or a change to an application's target, preferences, canvas setup or tokens.

This advances [#464](https://github.com/mikbry/ui/issues/464) after the
[#744 native opaque study](opaque-msaa.md) and
[#778 real Chrome Metal transparent study](hardware-canvas.md). The new
[fixture](../../../crates/wgpu/src/render/precision_embedded_gpu.rs) is gated
by native `test + gpu-tests`. The only renderer module change registers that
test. Native `INTERMEDIATE_FORMAT`, the offscreen raw-byte oracle, present
shaders and every application default remain unchanged. No goldens were
regenerated. The shadcn example and native font preference are untouched.

Base: `e622e1b2` (2026-12-12 checkout). No `AGENTS.md` was present in the
checkout or its filesystem ancestors; the main checkout and its development
ancestors also had none. ADR [0006](../../architecture/0006-wgpu-declarative-bridge.md)
and [0012](../../architecture/0012-host-owned-gpu-embedding.md), the issue and
its comments, and the two studies were read before implementation.

## Actual path and enforced coherence

The fixture calls `EmbeddedRenderer::new` and `render_into` directly; it does
not patch pipeline descriptors, sample counts, fragment entry points or WASM.
A borrowed host texture is explicitly selected as linear RGBA8 or sRGB RGBA8.
The internal `TargetProof` requires `Linear`, matching renderer/texture format,
single-sample D2, one mip/layer, finite positive viewport, and render, sample
and readback usages. It checks the device-enabled core format guarantees for
blendability and filtering. Wrong format/color interpretation, MSAA targets,
missing usage, invalid viewport and layer scopes return distinct test-only
fallback variants. The host still owns device identity and resource lifetime;
wrong-device/destroyed-resource validation is wgpu's responsibility. The gate
takes textures and creates default views, avoiding unverified view-format or
subresource declarations. The extra sample/readback usages serve this proof's
host presentation and oracle; they are not new requirements on existing
`render_into` callers.

| Stage | Actual behavior in the proof |
| --- | --- |
| Authored colors and walker contract | `Color` retains perceptual sRGB RGB and linear alpha. `gui_vertices`, Slug paints and image sampling deliver linear RGB. Renderer metadata maps to `BlendSpace::Linear`. This is a raw `Scene` integration, not an AppTree/walker migration. |
| UI, bitmap, shadow and image lanes | Existing non-encoding clipped fragment entry points blend in linear light into the borrowed attachment. Images use a registered sRGB source with fractional alpha. Ordered foreground, rounded image corners and text clip scopes are exercised. |
| Slug | The default-feature run draws card vector paths, plus bitmap text and separately font-backed Slug text selected with `set_slug_font`. The licensed Abel SFNT is registered in `CompositeTextSystem`. The fixture asserts the two actual text masks differ; merely compiling Slug is insufficient. The feature-off run draws bitmap text and the card's triangle fallback. |
| Storage | Linear RGBA8 quantizes linear values on every write. sRGB RGBA8 encodes and quantizes on write, decodes for blending/sampling. Alpha remains linear. Linear-light blending is retained; the storage representation changes. |
| Resolve and load | EmbeddedRenderer stays 1x and uses `LoadOp::Load`, with no own resolve target. A host-owned matching-format 4x clear resolves into the 1x destination before the blur/UI call. Untouched blue pixels prove this resolved host content survives. This does not claim multisampled embedded UI. |
| Presentation | The host explicitly calls the production present builder. Sampling the sRGB view decodes; present emits linear RGB into an sRGB output view, or applies the OETF into a plain UNORM view. Transparent output unpremultiplies, encodes, then premultiplies, including attachment compensation. The host owns the extra pass/submission in this offscreen proof. No present pass is inserted into the public embedded API. |
| Blur | `render_into_with_backdrop` validates a distinct same-extent host snapshot, renders the horizontal scratch at the destination format, then vertically samples and composites through the existing linear shader. All four linear/sRGB source/destination pairings are exercised. Earlier destination red is excluded; later green stays sharp. Aliasing returns the existing typed error. Retained scratch is four logical bytes/pixel and can be released. |
| Disabled/layer | Actual `composite_layers` is conditional on `EncodedUnorm`. Under `Linear`, markers are ignored. The internal gate refuses every push/pop marker, including malformed/empty scopes; it never promises a group fallback that was not implemented. |

“Encode once at the boundary” in ADR 0006 still describes default **linear
storage**. The candidate instead has storage encode/decode pairs with a single
final display transfer. Keeping the linear fragment lanes is essential.
`EncodedUnorm` into an sRGB attachment double-transfers authored RGB; it is
explicitly refused by the internal gate and measured as a negative.

## Measured acceptance boundary

The storage test uses an actual 192x192 scene with the shipped spatial
`card_elevated()` shadows and fill. Named surface/halo/card probes remain
(8,8), (72,88), (72,72), matching the earlier studies. Black .1, white .5,
opaque gray .5, quarter-gray .5 and image witnesses are separate. No alpha
is retuned. Both themes, zero/opaque clears, both storage formats and both
present attachment views run twice on reused renderer/target resources.
Full-frame repeats must match exactly. Present views must agree within one
byte over the entire frame; every positive transparent output must satisfy
RGB <= alpha. Text must produce at least 50 non-background pixels, and Slug
text must differ from bitmap in at least 50 pixels.

Raw copies retain attachment bytes; they are never reinterpreted as display
color. sRGB source storage can contain RGB at zero alpha due to independent
quantization. Correct transparent present sanitizes that to zero. Expected
precision changes and backend rounding are retained rather than hidden by
new golden images. The fixture separately measures omitted output encoding,
double output encoding, incorrect opaque-present settings on transparent
content, and the incompatible encoded fragment lane into sRGB storage.

[Machine-readable results](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/studies/precision-464/embedded-results.json) retain adapter identity,
device features/core format guarantees, each positive and negative probe,
full-frame storage/display hashes and cross-backend deltas. Real execution:
Apple M4 Max / Metal / IntegratedGpu (Rust 1.100.1), and Linux ARM64
llvmpipe / Vulkan / Cpu, Mesa 22.3.6 / LLVM 15.0.6 (Rust 1.99.0). Both feature
builds pass all three focused tests. Default features cover **both actual text
lanes**; feature-off additionally covers the permanent triangle/card fallback.
There are 48 recorded storage combinations across the four runs, each repeated.
The new Metal runs are native embedded-host tests; no new Chrome capture is
claimed. #778 remains the separate real-browser hardware evidence.

| Backend/theme, opaque display | Linear8 surface / halo / card | sRGB surface / halo / card |
| --- | --- | --- |
| Metal dark | 13 / 13 / 22 | 10 / 12 / 23 |
| Lavapipe dark | 13 / 13 / 22 | 10 / 12 / 22 |
| Both, light | 255 / 245 / 255 | 255 / 244 / 255 |

These interiors agree across bitmap/Slug text selection and the two feature
builds. Raw linear8 stores dark surface/halo at **1 / 1**; its later OETF maps
both to 13. sRGB stores **10 / 12**, samples linear, and correctly presents the
same encoded bytes. This is the expected per-write quantization mechanism,
not a different blend space. Opaque gray .5 presents 128 for linear8 and 127
for sRGB on these adapters; that one-byte rounding is retained in the evidence.
The light shadow changes by one byte at its named halo. Candidate-versus-baseline
maximum full-frame differences range from 2–6 bytes depending on theme,
alpha and lane; these are not new parity goldens. Across Metal and Lavapipe,
the candidate's maximum raw/display difference is two bytes. Linear8 differs
by at most one raw byte but up to **12 display bytes**: transparent Slug text
at (53,147) stores `[0,0,0,159]` on Metal versus `[1,1,1,159]` on Lavapipe,
which presents as `[0,0,0,159]` versus `[12,12,12,159]`. Unpremultiply/OETF/
repremultiply amplifies the raw near-black quantization step. This is measured
backend divergence in the existing baseline, not a candidate regression.

Transparent source half-white stores sRGB RGB/alpha **188/128** and correctly
presents **128/128 on Metal**, **127/128 on Lavapipe**. Quarter-gray at half
alpha presents **32/128** on both (linear8 gives 31/128). Zero-alpha output
has zero RGB. The opaque-present negative instead leaves half-white at
**188/128** and quarter-gray at **44/128** for the candidate. Missing final
transfer moves opaque gray to 54; double transfer moves it to 187. Selecting
the encoded fragment lane into sRGB storage gives gray 188 on Metal / 187 on
Lavapipe, independently exposing that incompatible pairing. Both positive
present views agree within one byte over every frame.

The black/white blur witness remains neutral **199** with a linear8
destination and **198** with sRGB on both backends, independent of the
source's linear/sRGB format. It now has an equation-derived two-byte bound
instead of the former 100–230 range. A second panel samples a colored step:
left authored sRGB `(0.25, 0.5, 0.75)`, right `(0.75, 0.25, 0.5)`.
Plateau probes `(80,152)` and `(112,152)` isolate transfer, and `(96,152)`
checks linear-light mixing. Each RGB channel at all three probes, in both
raw destination storage and display output, must be within **two bytes**
of an independent CPU calculation; alpha must be exactly 255. The raw
source plateaus must independently match within one byte.

The oracle uses scalar f64 IEC 61966-2-1 equations, without calling the
renderer’s `Color` conversion or present helpers. Let `D` be sRGB decode,
`E` encode, `Q(x)=round(255*x)/255`, and attachment round-trip
`R_linear(x)=Q(x)`, `R_srgb(x)=D(Q(E(x)))`. For authored channel values
`a,b`, the horizontal mix is
`h=(1-p)*R_source(D(a))+p*R_source(D(b))`.
At radius 8 and DPR 1, sigma is 4, taps are -4 through 4 at unit spacing,
and the edge's right-side weight is
`p=(1+sum(exp(-i*i/32),i=1..4))/(1+2*sum(exp(-i*i/32),i=1..4))`.
Plateaus use `p=0` or `1`. All vertical taps at these probes see the same
horizontal result, giving `l=R_destination(R_destination(h))` after the
scratch and destination writes, and expected display `Q(E(l))`.
Raw destination bytes are `Q(l)` for linear8 or `Q(E(l))` for sRGB.
The correct left/edge/right display expectations are respectively
`[64,128,191] / [153,98,159] / [191,64,128]` across all four pairings;
measured sRGB-source plateau channels at authored .5 are 127, within the
bound. These are calculated expectations, not refreshed pixel goldens.

Each pairing also executes four calibrated negative controls. The source
producer omits the authored decode through the actual encoded fragment
lane, or receives an extra-decoded authored color through the linear lane:
replace `D(a)` with `a` or `D(D(a))` in the same equation. The destination
presentation flags separately omit or double the final encode, predicting
`Q(l)` or `Q(E(E(l)))`. These controls deliberately leave attachment
storage/sampling on the real production path. Every control must both match
its own independent prediction within two bytes and differ from the correct
expectation by at least 16 bytes at **each** midtone probe. This proves the
positive predicate rejects all four faults. Across the four refreshed runs,
all **192 negative probe checks** are rejected, with a minimum observed
separation of **60 bytes**; the maximum observed oracle error is one byte.
Per-pairing results retain all expectations, raw
source probes, raw destination probes, control readbacks and full-frame
source/raw/display hashes. Untouched blue and later green are exact.
These are opaque snapshot/blur results; transparent blur adoption is still
open. No #250 blur region or production shader/renderer changes are made.

[Validation](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/studies/precision-464/embedded-validation.json) records the passing matrix and the
existing optional GPU lint failures. Raw/display `.rgba` files and
complete logs stay ignored under `target/precision-464/embedded/`.

## Why a public opt-in remains blocked

1. `render_into_internal` only composites `PushLayer`/`PopLayer` under
   `EncodedUnorm`. A zero-opacity white layer over black produces **white**
   under `Linear`/sRGB; the existing encoded-UNORM control correctly stays
   black. These are actual dispatcher readbacks. Some component paths bake
   disabled colors on the CPU when layers are unavailable; that does not
   implement the public scope semantics. Switching renderer metadata also
   changes the walker's Outline/disabled branch. A raw scene proof cannot
   establish full disabled-component parity.
2. The embedded `DisabledLayer` scratch uses the host format and
   `fs_composite_encoded`, scaling premultiplied samples before a hardware
   blend. Reusing it for an sRGB target would perform the final group-opacity
   interpolation in linear light; this is not the documented CSS sRGB group
   interpolation. The native `DisabledLayerCompositor` instead samples a
   backdrop snapshot and reconstructs enabled appearance before its CSS
   interpolation. Its separate single/per-sample paths and UNORM rounding
   branch need explicit review, not a format constant change. Embedded's
   view-only entry point cannot silently copy or sample arbitrary host views.
3. A supported intermediate would need a reviewed host load/composition and
   presentation contract. `render_into` promises direct drawing with no hidden
   target, copy or submit (ADR 0012). The present helpers used here remain
   internal. Correct opaque output does not authorize applying its flags to
   premultiplied transparent surfaces. No default canvas/native negotiation
   or extra pass is introduced here.
4. Transparent blur/snapshot composition, nested/transformed layer support,
   complete built-in disabled widgets, sustained presentation/resize/loss,
   warm GPU/CPU timings and memory behavior at application resolutions remain
   separate adoption gates. The current proof establishes clipped font text,
   images, spatial shadows and opaque blur, not the whole scene language.
   No performance benefit is claimed from equal four-byte storage.

The next implementation step is a deliberately specified linear-target
layer compositor with an explicit readable host backdrop contract (or a
supported, typed refusal/fallback at the public host seam), plus real walker
component coverage. Do not select `EncodedUnorm` to regain layer dispatch on
an sRGB attachment: the gray negative proves the resulting double transfer.

## Reproduction

Run from the checkout root, with the locked Rust dependencies and a real
Metal adapter on macOS, or a pinned CPU Lavapipe Vulkan ICD on Linux:

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target/embedded-native"
mkdir -p target/precision-464/embedded
MIKUI_PRECISION_OUTPUT="$PWD/target/precision-464/embedded/slug" \
  cargo test --locked -p mikui-wgpu --features gpu-tests \
  --lib precision_embedded_gpu -- --nocapture
MIKUI_PRECISION_OUTPUT="$PWD/target/precision-464/embedded/bitmap" \
  cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests \
  --lib precision_embedded_gpu -- --nocapture
python3 docs/studies/precision-464/validate-embedded.py
python3 docs/studies/precision-464/validate-embedded.py --host-features
```

The refreshed matrix has **105 passing commands and three blocked optional
GPU strict-lint commands**. The two unchanged native validators account for
97 passes and one optional lint failure; final-source Metal captures and
focused Linux test/build scopes add eight passes and two optional lint
failures. The full Lavapipe WGPU GPU suites also pass in both feature
builds: library summaries are 1497 passed / 10 ignored with Slug and 1368
passed / 8 ignored without Slug, plus their integration tests and doctests.
Ignored manual timing/profile cases were not represented as executed.

| Required check | Result |
| --- | --- |
| Locked workspace tests, all-target build, strict Clippy and rustdoc | Passed, showcases and Python separated |
| Each console/web/native showcase and Python tests/build/strict Clippy | Passed |
| Compatible all-feature crates and isolated C/bridge backend combinations | Passed |
| WGPU bitmap, web WebGPU, WGPU all-feature compile-only | Passed |
| Actual WASM fixture/web/WGPU bitmap builds and strict Clippy | Passed on installed Rustup target |
| Metal precision/opaque/premultiplied-present/host-snapshot regressions, both features | Passed |
| Final embedded proof, Metal/Lavapipe, both features | Three tests passed in each of four runs |
| Full Lavapipe GPU suites and all-target GPU builds, both features | Passed |
| Gamepad, host-wgpu all features and bitmap, Bevy tests/build/strict Clippy and docs | Passed |
| Formatting, whitespace, validator syntax and evidence source hashes | Passed |
| Optional WGPU `gpu-tests` strict Clippy, Metal and both Linux features | Existing diagnostics outside this fixture; details below |

The validator serializes commands in a dedicated native/WASM target cache,
with two compilation jobs, no debug information and no incremental build.
It runs locked workspace tests, all-target build, strict all-target Clippy and
rustdoc; the mutually exclusive showcases and Python are separate. Compatible
all-feature crates, isolated C/bridge backend combinations, WGPU bitmap,
web WebGPU, WGPU all-feature compile-only and actual WASM builds/Clippy are
separate suites. `--host-features` additionally checks gamepad, all host-wgpu
features, host bitmap and Bevy embedding in the same scoped cache (the optional host matrix is intended for macOS). Focused
GPU regressions remain backend-aware; broad existing
GPU tests that hard-code Vulkan are not mislabeled as Metal passes. Native
and both Linux optional GPU strict lint attempts remain blocked by three
existing unused plain pipeline builders and `chunks_exact_to_as_chunks`
diagnostics in capture/offscreen/embedded/Slug test code outside this fixture
(on Rust 1.100 and 1.99). None emits a diagnostic in
`precision_embedded_gpu.rs`; no allowance or unrelated cleanup was added.
Workspace, feature-off and WASM strict Clippy pass separately. The Linux
image’s missing Clippy component was installed in an ephemeral container
before rerunning both strict lint scopes; no missing-tool run is counted.

The refreshed validation and capture records use exact base
`d769d4b277ead1f0a16011bf8f81adc608555806` and the final fixture hash.
Both native validators are rerun in full, including the separated showcase,
Python, feature and WASM suites. `--retry-failed` reproduces only failed
commands while preserving initial logs. Logs are local; the manifest
contains relative paths and hashes only.

No commits, pushes, public edits or external messages were made.
