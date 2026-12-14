# Native opaque MSAA/present gate for #464

**Decision: the sRGB RGBA8 candidate passes this native opaque offscreen
compatibility gate at 1x and 4x on Metal and Lavapipe. Retain the production
`INTERMEDIATE_FORMAT = Rgba8Unorm`.** This resolves the representative
opaque scene / MSAA resolve / present-view requirement left open by
[#708](https://github.com/mikbry/ui/pull/708), within the existing
[#464](https://github.com/mikbry/ui/issues/464). It does not establish a
production migration or close the whole issue.

Base: [`d8dcace83a189dd1148e0e30cce0091c5452c7b4`](https://github.com/mikbry/ui/commit/d8dcace83a189dd1148e0e30cce0091c5452c7b4),
including the host snapshot contract from
[#734](https://github.com/mikbry/ui/pull/734). Measured 2026-12-12.
Only a native GPU test module and study artifacts are added. No component
tokens, #452 parity fixture, public APIs, default formats or shaders change.

## Experiment and acceptance boundary

[`precision_opaque_gpu.rs`](../../../crates/wgpu/src/render/precision_opaque_gpu.rs)
renders a 192x128 scene using the current dark/light `card_elevated()`
geometry, its two spatial shadow layers, bitmap text, a rounded image with
fractional source alpha, and later foreground UI. A separate black 10%
control isolates near-black precision. A hard diagonal with 50% alpha and
contrast against each theme ensures MSAA actually changes geometric coverage.

The fixture prepares ordered native `LaneDraw`s using production vertex and
paint helpers, then calls the native `draw_pass_segment`,
`force_msaa_resolve`, and production present pipeline. Default features draw
the card's Slug vector fill/border; `--no-default-features` draws its permanent
triangle fallback. Bitmap text is drawn in both lanes. The clipped production
pipelines use an empty clip mask; this does not validate nested clip scopes,
AppTree walking, font-backed Slug text, stroke fallbacks, or the complete
windowed `Renderer` frame loop.

Each of four runs covers two themes x two storage formats x 1x/4x MSAA.
Every combination renders through both RGBA8 UNORM and sRGB present views,
then repeats the UNORM frame with reused attachments. Assertions require:

- All final alpha bytes are opaque; later foreground survives lane changes,
  and the rounded image corner excludes its source.
- The two present views agree within one byte over the **entire frame**.
  Present flags follow the destination view, with opaque output; no manual
  encode is inserted at the candidate's UI boundary.
- Repeated frames are byte-identical; flat interiors agree between 1x/4x
  within one byte; the diagonal edge has different 1x/4x coverage.
- The candidate retains faint near-black occlusion and places the current
  spatial card halo strictly between surface and card at the named probe.
  Linear8's occlusion control still ties its background.

Raw attachment storage is copied directly to a buffer before CPU inspection.
It is **not** reinterpreted as display color. Display bytes come from the
production present shader. Optional `.rgba` dumps contain tightly packed
192x128 RGBA8 bytes; sRGB raw files contain encoded RGB, whereas linear8 raw
files contain linear RGB. Alpha remains linear in both. The offscreen raw-byte
oracle and its `TARGET_FORMAT` are unchanged; no goldens are regenerated.

## Measured result

[Machine-readable evidence](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/studies/precision-464/opaque-msaa-results.json) contains all 32 storage
records, raw/display probes, five-row halo profiles, full-frame differences,
raw/display SHA-256 hashes, adapter/driver metadata and the fixture source
hash. The comparisons use identical scenes and authored colors for baseline
and candidate within each feature lane. They are not DOM or parity scores.

Native hardware: Apple M4 Max / Metal, macOS 15.7.3, Rust 1.100.1.
Software comparison: Linux ARM64 / llvmpipe Vulkan, Mesa 22.3.6 / LLVM 15.0.6,
Rust 1.99.0, pinned Lavapipe ICD with `VK_LAYER_KHRONOS_validation` requested.
wgpu is locked to 30.0.1. Adapter/device failures and unsupported 4x attachment
or resolve behavior fail the test; no missing-adapter skip exists.

At both sample counts and in both feature lanes, the neutral display channel
at surface `(8,8)`, halo `(72,88)`, card interior `(72,72)` and black control
`(24,112)` was:

| Backend / theme | Linear RGBA8 baseline | sRGB RGBA8 candidate |
| --- | --- | --- |
| Metal dark | 13 / 13 / 22 / 13 | 10 / 12 / 23 / 9 |
| Lavapipe dark | 13 / 13 / 22 / 13 | 10 / 12 / 22 / 9 |
| Metal light | 255 / 245 / 255 / 243 | 255 / 244 / 255 / 243 |
| Lavapipe light | 255 / 245 / 255 / 243 | 255 / 244 / 255 / 243 |

All candidate present-view comparisons were byte-identical. Baseline Metal
views were identical; Lavapipe dark baseline differed by one byte in four
channels. All repeatability, coverage, alpha, image-corner and foreground
assertions passed. The candidate's maximum full-frame change from its linear8
baseline was four channel bytes in dark scenes, one in Metal light scenes,
and one/three in Lavapipe light at 1x/4x respectively. Full RGBA mean absolute
deltas are recorded in the JSON; dark means range from 1.37 to 1.62 bytes.

The backend results are not identical or universal golden images: the maximum
Metal/Lavapipe full-frame difference is six bytes. Below the sampled halo,
Metal's candidate returns to background 10 at row 89; Lavapipe retains 11
through row 90. The spatial result is more limited than #708's collapsed
full-coverage alpha probe. This is evidence for storage headroom and the
covered resolve/present paths, not token calibration for
[#452](https://github.com/mikbry/ui/issues/452).

## Contracts and remaining production gates

The candidate retains linear-light blending: sRGB decode on read and encode
on write change storage quantization. It is not the encoded-before-blend
`EmbeddedColorSpace::EncodedUnorm` path. Both compared formats have four
logical bytes per texel; this experiment supplies **no timing, allocation or
peak memory measurement**, and no performance recommendation.

The transparent/vibrancy/premultiplied contract remains unchanged. Existing
premultiplied-present tests pass separately on both backends and feature
lanes; they validate the shipped source format, not a transparent candidate
migration. Candidate transparent clears, partial coverage, disabled-group
scratch/snapshots and their per-sample composition remain production gates.

The #734 source contract also remains unchanged: an sRGB host snapshot
contains encoded RGB decoded when sampled; plain RGBA8/BGRA8 UNORM sources
must contain **linear** values. Source and destination remain distinct,
single-sampled textures with matching extents. Host encoder, submission,
source freshness and ownership rules are unchanged. The existing
`host_glass_probe` acceptance tests pass independently. That is regression
coverage of the host API, not a new native backdrop/disabled-layer migration
or authorization to relabel an arbitrary host snapshot as sRGB.

Before a production switch, measure warm GPU timestamps, submit/wait and CPU
preparation independently at representative resolutions; cover live native
swapchain negotiation/reconfiguration and presentation; validate candidate
transparent, disabled-layer and native backdrop paths, clipping/transforms,
font-backed text, strokes and reviewed golden differences. Update ADR 0006's
literal encode-at-boundary storage description if sRGB storage is adopted.
Live WebGPU format negotiation/entry points remain another slice of #464;
native offscreen evidence does not settle the browser hosting contract.

## Reproduction and validation

From the repository root, on macOS (Metal selected automatically) or Linux
with Lavapipe installed and its ICD pinned:

```sh
mkdir -p target/precision-464
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
MIKUI_PRECISION_OUTPUT="$PWD/target/precision-464/default" \
  cargo test -p mikui-wgpu --features gpu-tests --lib precision_opaque_gpu \
  --locked -- --nocapture > target/precision-464/default.log 2>&1
MIKUI_PRECISION_OUTPUT="$PWD/target/precision-464/fallback" \
  cargo test -p mikui-wgpu --no-default-features --features gpu-tests \
  --lib precision_opaque_gpu --locked -- --nocapture \
  > target/precision-464/fallback.log 2>&1
```

Linux ARM64 used
`VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.aarch64.json`,
`VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation` and `XDG_RUNTIME_DIR=/tmp`.
The test requests Vulkan/CPU on Linux and Metal on macOS. Dump paths should
be absolute because Cargo executes library tests from the crate directory.
Each successful log includes one `PRECISION_OPAQUE_JSON=` record. Hash the
fixture and `.rgba` files with SHA-256 to compare with the evidence file.

| Check on this patch | Result |
| --- | --- |
| New opaque experiment, Metal and Lavapipe, default/fallback | Four runs passed; eight storage combinations per run, both present views and repeat frame |
| #708 flat precision test, both backends/features | Four runs passed |
| `present_premultiply_gpu`, both backends/features | Five tests passed per run |
| `host_glass_probe`, both backends/features | Seven acceptance tests passed per run; explicit timing test left ignored |
| Full macOS workspace tests / all-target builds / strict Clippy | Passed with CI's three showcase and Python exclusions |
| Console, web and native showcases | Each tested, built and checked with strict Clippy separately |
| `mikui-py` | Tested, built and checked with strict Clippy separately |
| `mikui-wgpu --no-default-features` | Tests and all-target strict Clippy passed |
| Formatting / whitespace | Passed |

Workspace commands are the three aggregate commands in the
[original study](README.md#execution-record-and-remaining-migration-scope).
For each separated package use `cargo test -p PACKAGE --locked`,
`cargo build -p PACKAGE --all-targets --locked`, and
`cargo clippy -p PACKAGE --all-targets --locked -- -D warnings`.
GPU regression filters above use `cargo test -p mikui-wgpu --features
gpu-tests --lib FILTER --locked -- --nocapture`, repeated with
`--no-default-features`. These are scoped GPU results, not a claim that the
entire Metal GPU suite is portable or that the live browser was rerun.

Two additional diagnostic attempts remain outside the passing matrix:

- The broad `--lib backdrop` filter passed on Lavapipe. On Metal it passed
  64 tests but selected the existing embedded disabled-outline test whose
  helper explicitly requests Vulkan, and failed on adapter unavailability
  in each feature lane. The supported `host_glass_probe` filter passes on
  Metal without modifying that helper.
- Optional `--features gpu-tests --lib --tests` strict Clippy remains blocked
  by existing dead-code diagnostics for the three plain pipeline builders
  and Rust 1.100 `chunks_exact_to_as_chunks` diagnostics in capture,
  offscreen, embedded and Slug GPU tests. No diagnostic remains in the new
  module. Aggregate workspace and feature-off strict Clippy pass without
  allowances. No unrelated GPU test/lint cleanup is included here.

No commits, pushes, public comments, issue edits or new issues were made.
