# Near-black storage study — public #464

The reports describe the revisions measured at the time. For current
production checks, see [Readable sRGB canvas](production-canvas.md).
Historical JSON and PNG links point to the
[archived study](https://github.com/mikbry/ui/tree/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/studies/precision-464).
Run the commands in each report from the repository root. Fresh measurements
belong under ignored `target/precision-464/`. The following example reads
the original embedded results from Git history into that directory.

```sh
mkdir -p target/precision-464/archive
git show 3067776141fe3ffa5cae814b86946f6a5d7d3ff4:docs/studies/precision-464/embedded-results.json > target/precision-464/archive/embedded-results.json
```

After [#806](https://github.com/mikbry/ui/pull/806), the
[native Card consumer qualification](card.md) measures the actual spatial
halo, independent exterior/interior samples and consumer-only tuning limits
through the readable host-texture seam. Defaults remain unchanged.

After #744 and #778, the [actual embedded integration proof](embedded.md)
checks sRGB storage through the unmodified dispatcher, text, transparent
present and host blur paths. It also reproduces the linear-target layer
blocker and keeps adoption internal. Production setup remains unchanged.

After [#744](https://github.com/mikbry/ui/pull/744), the next bounded gate is
the [real Chrome WebGPU canvas experiment](canvas.md): shipped canvas trace,
opaque linear8/sRGB storage, 1x/4x resolve, both present views, encoding
controls and compositor pixels. Its 17-case SwiftShader run passes; browser
hardware and performance acceptance remain open. Production defaults stay
unchanged. The earlier studies and their historical execution records follow.

Follow-up after [#708](https://github.com/mikbry/ui/pull/708) and the
[#734](https://github.com/mikbry/ui/pull/734) snapshot contract:
[native opaque MSAA/present decision gate](opaque-msaa.md), with measured
Metal/Lavapipe results in both feature lanes. That closes one compatibility
requirement below; production formats remain unchanged. The original flat
study and its execution record follow unchanged.

Base: [`e65f50ae0227d7629aae39a70741878919af5e29`](https://github.com/mikbry/ui/commit/e65f50ae0227d7629aae39a70741878919af5e29).
Audit date: 2026-12-12. Scope: the existing [#464](https://github.com/mikbry/ui/issues/464).
No renderer format, pipeline, token, or hosting contract is changed by this study.
Only a test module and study documentation/fixtures are added. No commits,
new issues, or public writes were made.

**Decision: retain the current production formats.** The host execution
reported for this study passed Chrome's 32 WebGPU results and four DOM
cases on Apple Metal, plus the native Metal comparison with default Slug
features and with `--no-default-features`. These are flat storage/present
probes, not a format-migration compatibility or performance acceptance suite.
The restricted-session failures below do not invalidate those host passes.

## Current contract, audited before implementing the study

| Consumer | Authored input / storage / presentation | Implication for #464 |
| --- | --- | --- |
| Native window `Renderer` | `Color` RGB is sRGB perceptual; `to_linear_rgba` / `gui_vertices` linearize RGB, leaving alpha as coverage. UI, Slug, image and analytic shadow lanes blend into `INTERMEDIATE_FORMAT = Rgba8Unorm`. MSAA resolves into the same format. `present.wgsl` samples the linear result. | Linear8 quantization happens before presentation; a later encode cannot restore distinctions already erased. |
| Native opaque presentation | Prefer an sRGB surface view; otherwise the present shader applies the OETF. | Display bytes differ from raw intermediate bytes. Compare at the same boundary. |
| Native transparency / vibrancy | Clear RGB is linear and premultiplied. Present recovers straight RGB, encodes it, then premultiplies the encoded result. On sRGB attachments the shader compensates for the attachment encode when alpha is fractional. | A storage change must preserve #657's alpha contract, including transparent clear, partial coverage and disabled groups. |
| `EmbeddedRenderer` | Direct draw into a host-owned format. `Linear` means an sRGB attachment or a linear float store; `EncodedUnorm` selects encode-before-blend entry points. | `EncodedUnorm` intentionally blends display-encoded values. Changing native `INTERMEDIATE_FORMAT` does not change this API or its host's target. |
| WebGPU canvas | `canvas.rs` chooses the first advertised surface format, then chooses `Linear` for sRGB, `EncodedUnorm` otherwise; the walker receives the corresponding `BlendSpace`. | The old browser measurements are consistent with a documented direct encoded blend, not proof of a GPU implementation defect. There is no native-style intermediate/present pass here. Negotiated format still needs live capture. |
| Offscreen acceptance harness | Independent `TARGET_FORMAT = Rgba8Unorm`; tests usually assert raw linear bytes. | This constant is separate from `INTERMEDIATE_FORMAT`. Changing the latter alone does not migrate all tests. Some tests assert equality between the two. |
| Headless PNG capture | `EmbeddedColorSpace::Linear` into the offscreen target; CPU `encode_srgb_in_place` unpremultiplies before encoding, returning **straight** RGB for PNG. | PNG output and transparent surface output have different alpha representations; neither is interchangeable with raw linear bytes. |

Source anchors in this checkout: `crates/wgpu/src/types.rs`,
`render/{mod.rs,offscreen.rs,embedded.rs,present.wgsl,capture.rs}`,
`render/{ui_triangles.wgsl,shadow.rs,shadow.wgsl}`,
`crates/web/src/canvas.rs`, and ADRs [0006](../../architecture/0006-wgpu-declarative-bridge.md#color-space--blending-linear-in--srgb-at-boundary-135)
and [0012](../../architecture/0012-host-owned-gpu-embedding.md).

The issue's description predates the current two-layer shadow. Today
`card_shadow_tokens()` supplies two black layers at nominal alpha `0.1`,
blur `3/2`, spread `0/-1`, offset `(0,1)`. Dark elevation derives white
overlay colors from the surface, using nominal `.02 * (.1 / .35)` per
layer. The vertex boundary applies the `0.6` shadow factor. Neither the old
single `.15` value nor the later single `.05` value is today's literal.
Dark card fill remains 92% opaque. It composites over the shadow beneath
the footprint, so its final tone is coupled to that shadow.

## Landed evidence and local coordination

- [#680](https://github.com/mikbry/ui/pull/680) is merged at
  `38a8bf6a796ba4e6444f3f18e59676e8b88036fa`, an ancestor of this base.
  Its patch changes `tessellation.rs` and `linear_blend_gpu.rs`:
  rounded corners, continuous falloff and low-opacity accumulation for the
  tessellated fallback, including one unfaded shape at zero blur. Its
  faint-shadow acceptance test probes white: expected center about 252,
  with a separately measured halo. This establishes geometry/faint
  shadow behavior on that background, not near-black storage headroom.
  It does not replace the analytic shadow pipeline. Preserve both paths.
- [#657](https://github.com/mikbry/ui/pull/657) is merged at
  `a455e88faefd8a3c67416a8364eb4f1588d34b5d`, also an ancestor. Its
  final code includes alpha-aware presentation, transparent clear handling,
  straight-alpha PNG capture, and disabled-group compositing with 1x/4x
  handling. `present_premultiply_gpu.rs` compares sRGB/UNORM surface views
  and transparent/partial/full coverage. `disabled_layer.rs` contains an
  explicit 255-scale branch only for plain RGBA8/BGRA8 UNORM; other formats
  use zero. That branch must be audited with the shaders before any
  migration; switching a shared format is not sufficient compatibility
  evidence. The PR's reported CI results are historical, not rerun here.
- [#452](https://github.com/mikbry/ui/issues/452) owns translucent token
  calibration against a real backdrop/blend space. Keep that work separate:
  no alpha retuning in this study. Give it each measured storage format,
  blend space, backdrop, effective alpha and final display-byte table.
  A native storage improvement does not justify applying the same alpha
  correction to an `SrgbDirect` browser target. The `.03` white overlay
  below is an experiment, not a proposed token.
- [#695](https://github.com/mikbry/ui/pull/695) was open and unmerged when
  checked. It adds analytic quadratic strokes and retains Slug fallbacks.
  Its public description reports Metal timing and Chromium 1x/4x readbacks,
  not validation of a new intermediate format. Keep this study independent
  of that branch. Before migration, validate both analytic entry points and
  fallback lanes under the candidate format, with identical scene order,
  clipping, transform opacity and 1x/4x settings. Rebase against the landed
  implementation before drawing conclusions about its compatibility.

Coordination here is a local handoff only; no messages/comments were posted.

## Reproducible probes

`precision_gpu.rs` is gated by `test + gpu-tests`, independent of `slug`.
It uses the real Rust `gui_vertices`, UI pipeline builders, present pipeline
and offscreen readback. It requests Metal on macOS, Vulkan elsewhere, prints
the adapter, and fails if unavailable. It compares linear RGBA8, sRGB RGBA8,
linear RGBA16Float and a direct-encoded UNORM control, at 1x and 4x MSAA.
Three 16px strips isolate background, overlay, and overlay followed by the
current card-fill token; center probes are `(8,8)`, `(24,8)`, `(40,8)`.
Readbacks are **final RGBA8 display bytes**, not raw intermediate bytes.

`run-browser.mjs` serves the real checkout's UI/present WGSL on loopback.
It uploads the same 22-float UI vertex layout, runs the same storage/MSAA
matrix in WebGPU, and maps the output buffer. It also reads actual DOM
compositor pixels through CDP one-pixel PNG screenshots of matching CSS
strips, with DPR 1 and an sRGB color profile. It asserts the direct-encoded
control agrees with the DOM within one byte. It prints adapter/browser/DPR
metadata and all byte tables as JSON; missing adapters, validation errors
and Chrome failures are hard failures. No model result substitutes for a
failed measurement. Only a disposable profile under this checkout's
`target/` is created and cleaned up.

Both GPU fixtures deliberately use flat triangle coverage. The combined
full-coverage shipped-alpha case collapses two layers before quantization:
it is a combined-alpha precision probe, **not an exact rendering of the two
spatially distinct shadow layers**. They do not measure analytic/tessellated
blur, complete card geometry, a live swapchain, AppTree walking or native
window presentation. Keep the existing `card_shadow_vector_gpu`,
`linear_blend_gpu`, `present_premultiply_gpu`, embedded, disabled-layer,
image and Slug golden tests as separate compatibility requirements.

Run from the checkout root:

```sh
node --test docs/studies/precision-464/model.test.mjs
node docs/studies/precision-464/run-browser.mjs
env CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 \
  cargo test -p mikui-wgpu --features gpu-tests --lib precision_gpu --locked -- --nocapture
env CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 \
  cargo test -p mikui-wgpu --no-default-features --features gpu-tests --lib precision_gpu --locked -- --nocapture
```

Node 22+ and Chrome with a working WebGPU adapter are required; the browser
fixture needs no npm dependencies or WASM build. The native commands use
Metal on macOS and Vulkan elsewhere. Each native invocation runs one test
containing 32 combinations (four formats/blend modes × four cases × 1x/4x).
Enabling Slug compiles that lane but this test draws no Slug geometry.

Use `CHROME_BIN` for another Chrome installation and `CHROME_EXTRA_ARGS`
for the host's required software-WebGPU flags. Record those flags alongside
the JSON, especially when using SwiftShader. Pin Lavapipe's ICD on Linux.

## Arithmetic controls — not hardware measurements

`model.mjs` freezes this base's neutral OKLCH surface L=.145, card L=.205,
card opacity .92 and shadow alpha derivation. It quantizes on **every
write**, then encodes once for presentation. `ideal` has no intermediate
quantization; it is not a simulation of half-float rounding. Values below
are gray display bytes in surface/overlay/card order, with opaque alpha.

| Flat probe | Linear RGBA8 prediction | sRGB RGBA8 prediction | Ideal linear prediction |
| --- | --- | --- | --- |
| No overlay | 13 / 13 / 22 | 10 / 10 / 22 | 10 / 10 / 22 |
| Black, effective alpha .10 | 13 / 13 / 22 | 10 / 9 / 22 | 10 / 9 / 22 |
| Combined shipped full-coverage control | 13 / 13 / 22 | 10 / 13 / 22 | 10 / 13 / 22 |
| White, nominal CSS .03, effective linear alpha .00273689 | 13 / 22 / 22 | 10 / 17 / 23 | 10 / 17 / 23 |

These controls reproduce the precision mechanism without asserting that no
alpha can ever work in every current geometry. They also show why merely
checking `halo >= background` establishes non-regression, not visibility.
The original issue's Lavapipe byte measurements remain historical evidence;
this table is new arithmetic only.

## Readbacks on Apple Metal and Linux Lavapipe

Headless Chrome reported adapter architecture `metal-3` at DPR 1 and returned
32 WebGPU comparisons and four DOM controls. Native WGPU Metal passed the
same probe in both feature lanes. Linux ARM64 Lavapipe passed both feature
lanes and matched the GPU bytes below. The following one-sample readbacks
agreed between Chrome and native. Each cell gives the displayed 8-bit
neutral channel for surface, overlay, and card.

| Attachment and output | Combined shipped-alpha probe | White CSS .03 control |
| --- | --- | --- |
| Linear `Rgba8Unorm` + present | 13 / 13 / 22 | 13 / 22 / 22 |
| `Rgba8UnormSrgb` + present | 10 / 13 / 23 | 10 / 17 / 23 |
| `Rgba16Float` + present | 10 / 13 / 22 | 10 / 17 / 23 |
| Encoded `Rgba8Unorm` direct | 10 / 10 / 22 | 10 / 11 / 22 |
| Chrome DOM compositor | 10 / 10 / 22 | 10 / 11 / 22 |

The combined-alpha probe had no overlay-to-surface distinction on the
current linear attachment in these flat readbacks. Both alternate storage
formats produced a three-level distinction after present. Chrome's direct
encoded control matched the DOM in both cases. These measurements cover
offscreen triangles and the probe's output conversion. Spatial shadow
geometry, swapchain behavior, and migration performance require separate
measurements.

## Execution record and remaining migration scope

| Check | Result |
| --- | --- |
| Node arithmetic tests | 3 passed |
| JavaScript syntax, Rust formatting and whitespace checks | Passed |
| Chrome DOM and WebGPU | 32 GPU comparisons and four DOM controls on Apple Metal |
| Native Metal and Linux Lavapipe | Passed in default and no-default-features lanes |
| macOS workspace tests, build, strict Clippy and docs | Passed with the backend-specific showcases validated separately and the CI Python exclusion |

Reproduce the local workspace checks with:


```sh
cargo fmt --all -- --check
git diff --check
node --test docs/studies/precision-464/model.test.mjs
node --check docs/studies/precision-464/browser.mjs
node --check docs/studies/precision-464/run-browser.mjs
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
cargo test --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked
cargo build --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --all-targets --locked
cargo clippy --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --all-targets --locked -- -D warnings
```

**Distinct coverage still needed:** Validate the candidate in the actual
production swapchain and browser surface configuration.
Hardware coverage exists on Apple Metal, so another Apple run is not needed
merely to establish hardware execution. A different GPU/backend and browser
SwiftShader remain untested. Live native swapchain and browser canvas runs
are needed before changing hosting/presentation behavior: both fixtures use
offscreen textures, even though the DOM reference comes from Chrome's actual
compositor. Those gaps do not block reviewing this isolated study; they do
block claiming migration acceptance. No performance measurements are supplied.

Before a migration within #464:

1. Extend the passed Apple Metal probes to Linux Lavapipe and browser
   SwiftShader and a distinct hardware/backend configuration. Save raw
   intermediate values separately from final
   display bytes when capturing full scenes. Confirm live canvas format,
   selected entry points, MSAA and present flags; do not infer them from
   screenshots alone. Capture current full dark/light card geometry and
   edge-aligned DOM reference pixels at DPR 1/2/3 with both shadow paths.
2. Measure warm GPU timestamps and submit/wait completion independently,
   CPU preparation, allocation counts and peak memory at identical window
   sizes and sample counts. No timing is reported here. sRGB RGBA8 retains
   four bytes/texel; RGBA16Float doubles storage to eight. At 3840x2160,
   a resolved target plus a 4x attachment grows from about 158 to 316 MiB,
   before backdrop/disabled-layer/accumulation allocations.
3. Keep the offscreen raw-byte oracle explicit. Compare golden diffs rather
   than regenerating baselines wholesale. Exercise transparent and opaque
   clears, zero/partial/full alpha, both present attachment views, disabled
   groups and their snapshots, backdrop blur, image decoding/sampling,
   rounded clipping, Slug/bitmap text and #695 stroke/fallback lanes.
   Review texture-copy compatibility and sample-count capabilities.
4. An sRGB intermediate still blends in linear light but changes storage,
   sampling and per-write quantization. It requires revising ADR 0006's
   literal “encode once at boundary” representation, not removing color
   linearization or adding a second shader encode. A float intermediate
   keeps linear storage but has a measurable memory/bandwidth cost.
5. A browser fix is a separate hosting decision: native intermediate changes
   cannot correct `EncodedUnorm` direct drawing. Any browser intermediate
   must preserve host-owned load/composition semantics and justify the extra
   pass against ADR 0012's direct-render contract. Reconcile token calibration
   with #452 only after that contract and actual measurements are stable.

Until those checks provide a measured win and compatibility evidence, keep
this as a reproducible study on #464 rather than a format migration.
