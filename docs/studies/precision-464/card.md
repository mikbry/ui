# Native near-black Card consumer qualification (#464)

This qualifies a bounded **host opt-in**, using the readable native texture
API merged in [#806](https://github.com/mikbry/ui/pull/806). It preserves the
default native intermediate, theme tokens, direct-view behavior and color
transfer contract. No production renderer file or shader changes. This work
is independent of regional backdrop blur [#250](https://github.com/mikbry/ui/issues/250).

Base: `5731eb66996984ee73267658cdd48fd41cfe000b`. The earlier
[#778 browser Metal observations](hardware-canvas.md) and
[#795 embedded integration observations](embedded.md) establish storage and
transfer behavior; [the #806 opacity evidence](opacity.md) establishes the
readable-target composition seam. Their byte tables are historical, not
measurements of this fixture's consumer override. In particular, #795's
legacy linear-scope omission is superseded by #806's explicit texture call.

## Actual path and host contract

The native `test + gpu-tests` [fixture](../../../crates/wgpu/src/render/precision_card_gpu.rs)
calls `components::card` with `WgpuTheme::dark().card_elevated()`. It checks
the emitted two analytic `Shadow` primitives and the real vector Card chrome
with Slug enabled, or triangulated chrome with default features disabled.
It renders actual `Primitive::Text`, using registered Abel Slug and bitmap
text independently in the Slug build, and bitmap in the feature-off build.
The text crop must distinguish the registered Slug and bitmap renderings.

`EmbeddedRenderer::new(device, Rgba8UnormSrgb, EmbeddedColorSpace::Linear)`
selects linear shader output and hardware sRGB storage. The host owns a
single-sample, one-mip, one-layer D2 destination with exactly
`RENDER_ATTACHMENT | COPY_SRC`. `TEXTURE_BINDING` is unnecessary for the
readable texture API. The host clears/resolves first, then calls
`render_into_with_layers`, preserving Load and the sole host submission.
Both 1x and 4x **host** clears/resolves precede the 1x embedded draw. This is
not multisampled embedded UI. Flat balanced group scopes use the complete
shadow footprint, rather than clipping to the Card's rect.

For inspection, the fixture explicitly copies the host destination into a
separate bindable texture. It reads raw stored bytes and runs the existing
present pipeline into both UNORM and sRGB output views. The sRGB source
sampling decode and output encode each occur once: hardware performs the
output encode on an sRGB attachment; the present shader performs it on a
UNORM attachment. Missing/double-encode controls must fail by more than 16
display bytes. Raw linear8 bytes are not mislabeled as display bytes.
Unscoped readable draws must exactly match the legacy direct-view call.

The positive backdrop is the opaque default dark `surface`. The Card fill
remains 92% opaque, so its interior is measured independently after painting
over its own shadow. This fixture does not establish a recipe for transparent
hosts, other themes/backdrops, nested scopes, or backdrop blur. Existing
transparent presentation and readable-opacity regressions run separately.

## Spatial measurements and tuning boundary

The 192×192 fixture uses a Card at `(48,40)` with extent `96×64`, DPR 1.
Independent probes are far field `(8,8)`, exterior bottom rim `(96,104)`
(pixel center y=104.5, beyond the Card's bottom edge), and interior `(96,80)`.
A second far field `(96,116)` must exactly match the first. Bottom-center
pixels y=104..112 record the falloff. The no-shadow control proves that the
rim witness contains neither fill nor border. Every RGB channel must satisfy
`outside < halo < interior`, without tolerance on either gap. The fixture
also scans the complete padded exterior: a bounded recipe must keep its
brightest exterior pixel below the independently measured interior.

The sweep retains shipped style and no-shadow controls, then overrides only
the two resolved shadow colors, using per-layer nominal sRGB white-overlay
strengths `.01, .02, .025, .028, .03, .04, .05, .08, .12, .20`.
Geometry remains blur `3/2`, spread `0/-1`, offset `(0,1)`. It tests unscoped
Cards, group opacity 1 and .5, and a zero-opacity control. Each frame repeats
exactly on reused resources. An independent f64 oracle models straight-edge
coverage, each attachment write, the coupled fill and CSS group interpolation;
its display tolerance is three bytes, separate from the strict ordering gate.

Opacity scopes add a second quantization limit. Their transparent scratch
stores alpha in linear UNORM8 even when RGB uses sRGB. Alpha can round to
zero while RGB remains nonzero, and the existing 1x compositor discards that
pixel. The oracle includes this actual discard policy. sRGB color precision
alone does not guarantee a multi-pixel halo inside an opacity scope.

The exterior sweep found that `.04` and `.05` can pass at y=105 yet
tie or exceed the interior at the brighter y=104 rim. That is why the final
gate checks the exterior maximum. No universal alpha interval is inferred
from an isolated pixel, a flat combined-alpha strip, or a passing `>=` check.

Actual neutral display channels at outside / rim / interior (alpha 255):

| Target and local style | Group opacity | Apple Metal | Lavapipe | Result |
| --- | --- | --- | --- | --- |
| Linear8, shipped | None | 13 / 13 / 22 | 13 / 13 / 22 | Halo ties outside |
| sRGB, no shadow | None | 10 / 10 / 22 | 10 / 10 / 22 | Negative control |
| sRGB, shipped | None | 10 / 12 / 23 | 10 / 12 / 22 | Thin rim distinction |
| sRGB, shipped | .5 | 10 / 10 / 16 | 10 / 10 / 16 | Coverage discarded |
| Linear8, local .03 | None | 13 / 22 / 22 | 13 / 22 / 22 | Halo ties interior |
| sRGB, local .03 | None | 10 / 20 / 23 | 10 / 21 / 23 | Strict ordering |
| sRGB, local .03 | 1 | 10 / 21 / 23 | 10 / 21 / 23 | Strict ordering |
| sRGB, local .03 | .5 | 10 / 15 / 16 | 10 / 16 / 17 | Strict, one-byte upper gap |
| sRGB, local .03 | 0 | 10 / 10 / 10 | 10 / 10 / 10 | Entire frame unchanged |
| sRGB, local .04 | None | 10 / 24 / 23 | 10 / 24 / 23 | Overshoot |
| sRGB, local .04 | .5 | 10 / 16 / 16 | 10 / 17 / 17 | Halo ties interior |

These points agree across host resolve sample counts and both text lanes.
The recipe's brightest exterior pixel equals its reported rim, so the
positive result is not hiding a brighter exterior patch. At `.03` without a
scope, the first four bottom exterior rows are `20,16,13,10` on Metal and
`21,16,13,10` on Lavapipe. With group opacity .5 they are `15,10,10,10` and
`16,10,10,10`: the visible grouped rim is only one pixel wide. A full-opacity
scope also discards its faint tail; scope opacity 1 is not byte-equivalent
to omitting a scope at these coverage levels.

The sampled unscoped `.02, .025, .028, .03` points satisfy the bounded gate.
The sampled grouped `.025, .028, .03` points do too; `.02` loses its grouped
halo. The fixture explicitly requires the unscoped `.02..=.03` and scoped
`.028..=.03` **sampled** points. `.04` already fails the upper bound. This
does not prove a continuous interval, or a safe multiplier across arbitrary
opacity, DPR, backdrop and geometry. No tested linear8 strength supplies the
same bounded ordering. The stronger `.08, .12, .20` points overshoot on sRGB.

## Consumer recipe

Use a local style value in the consuming application; do not mutate global
tokens. The fixture's `.03` point is authored through the public helper:

```rust
let theme = WgpuTheme::dark();
let mut card_style = theme.card_elevated();
let css_per_layer = 0.03;
let alpha = mikui_wgpu::types::linear_alpha_for_srgb_blend(
    Color::rgb(1.0, 1.0, 1.0), theme.tokens.surface, css_per_layer,
) / 0.6;
for layer in card_style.shadow.as_mut().unwrap() {
    layer.color = Color::rgba(1.0, 1.0, 1.0, alpha);
}
components::card(&mut scene, card_rect, card_style);
// Host target: Rgba8UnormSrgb, RENDER_ATTACHMENT | COPY_SRC, single sample.
// Host clear/resolve is complete before this call, in the same encoder if desired.
let mut ui = EmbeddedRenderer::new(device, target.format(), EmbeddedColorSpace::Linear);
ui.render_into_with_layers(device, queue, encoder, &target, &scene, text_system)?;
// The host submits and presents, using the target's actual transfer contract.
```

Dividing by `.6` compensates for the existing analytic shadow opacity factor;
it does not change blending space or remove any encoding. The nominal CSS
strength describes each layer's full-coverage calibration over this backdrop,
not the spatial halo's final opacity. This recipe requires the explicit sRGB
host texture and correct transfer interpretation. Increasing alpha on the
legacy linear8 target does not supply the missing precision.
For `.03` the resolved `ShadowStyle.color.a` is about `.004561489` per layer,
and the full-coverage post-factor alpha is about `.002736893`.

Adoption remains bounded: sampled strengths, one neutral opaque backdrop,
this geometry and DPR, flat scopes and native RGBA8. A one-byte rim gap is a
numeric distinction, not a perceptual or broad display acceptance threshold.
Measure a consumer's complete exterior and its own coupled interior again
after changing size, scale, geometry, opacity or backdrop. Wider blur, default
format adoption, live swapchain/loss behavior, GPU timings and allocation
acceptance remain separate work; this report does not close #464.

## Reproduction and evidence

```sh
python3 docs/studies/precision-464/validate-embedded.py --card
python3 docs/studies/precision-464/validate-embedded.py --card --host-features
python3 docs/studies/precision-464/validate-embedded.py --card --gpu-only
```

Use actual Metal on macOS and pin `VK_ICD_FILENAMES` to Lavapipe on Linux,
with a writable `XDG_RUNTIME_DIR`. There is no adapter-unavailable skip. The
script uses two Cargo compilation jobs, isolated target storage, no debug
information and no incremental compilation. Backend-pinned showcases,
bindings and compatible feature suites run separately. No service is started
and port 8000 is untouched. No commit, push or public write is involved.

[Compact measurements](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/studies/precision-464/card-results.json) retain raw and display probes,
the complete strength sweep and bottom falloff, final source hashes, adapter
identities and capture-log hashes. All 888 records render twice (1,776 frames).
The exporter verifies exact spatial-byte equality across the three text
configurations (Slug-build bitmap, registered Slug, and feature-off bitmap)
and both host resolve counts before collapsing them to 74 rows per backend.
This equality applies to the reported spatial probes and exterior maxima;
the text crops deliberately differ. Metal's oracle error is at most one byte,
Lavapipe's three; both present views agree within one byte. All 24 missing/
double-encode controls separate from the positive frame by at least 61 bytes
in maximum frame difference.

[Validation](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/studies/precision-464/card-validation.json) records 114 ledger executions, including
the final Lavapipe Slug capture/full-suite rerun. Successful broad checks and
the already-final Metal and Lavapipe bitmap runs were reused. The broad
workspace commands do not enable this GPU-only fixture. There are 110 distinct
backend/command scopes: 105 pass and **five strict optional GPU Clippy scopes
remain failed**. This is not an all-green lint result.

| Gate | Final result |
| --- | --- |
| Locked workspace tests, all-target build, strict Clippy and strict rustdoc | Passed; three backend-pinned showcases and Python checked separately |
| Each showcase/Python test, all-target build and strict Clippy | Passed |
| Compatible all-feature, bridge/C backend and feature-off suites | Passed separately; no mutually exclusive workspace all-features invocation |
| Gamepad, host-wgpu all-features/bitmap, Bevy test/build/Clippy/docs | Passed |
| Actual Wasm builds/strict Clippy; Node model/adapter tests | Passed |
| Focused Metal/Lavapipe integration, both feature builds | Eight tests passed in each run, including Card, readable opacity and blur regressions |
| Full Lavapipe Slug / bitmap GPU library suites | 1,544 / 1,411 passed; 12 / 10 ignored, plus passing integration tests and doctests |
| Strict GPU Clippy | Five existing failed scopes; no diagnostic in the new fixture |

The failed scopes are Metal `--lib --tests`, Metal all-targets in both feature
builds, and Lavapipe all-targets in both builds. They report unused plain
UI/image/shadow builders and `chunks_exact_to_as_chunks` in existing capture,
offscreen, embedded and font/native test code. Every diagnostic source file
was compared byte-for-byte with this base revision and is unchanged. No lint
allowances or renderer/embedded-blur implementation edits were introduced.
Compilers: Metal Rust 1.100.1, Lavapipe Rust 1.99.0; adapters: Apple M4 Max
Metal and Mesa 22.3.6 llvmpipe Vulkan CPU. Ignored tests are not executed passes.

To export a fresh run, use the [exporter](summarize-card.py) with logs
from the same checkout revision on both hosts. After running `--card --gpu-only`
on each host, copy the Linux `target/precision-464/card/gpu-validation/`
directory, including its manifest and numbered logs, to
`target/precision-464/card/lavapipe/` on the Mac. Leave the Mac logs in
`gpu-validation/`. The Linux suite includes an extra full test run per
lane, so its bitmap log is `004.log` while Metal's is `003.log`.

```sh
card=target/precision-464/card
python3 docs/studies/precision-464/summarize-card.py \
  --capture metal:slug:$card/gpu-validation/000.log \
  --capture metal:bitmap:$card/gpu-validation/003.log \
  --capture lavapipe:slug:$card/lavapipe/000.log \
  --capture lavapipe:bitmap:$card/lavapipe/004.log \
  --ledger metal:gpu:$card/gpu-validation/manifest.json \
  --ledger lavapipe:gpu:$card/lavapipe/manifest.json
```

The exporter writes `card-results.json` and `card-validation.json` under
`target/precision-464/card/` by default. Append `--check` to compare with
those exports or use `--out` to select another directory. To include the
broader Metal checks, also pass `--ledger metal:workspace:$card/validation/manifest.json`
and `--ledger metal:host-features:$card/host-feature-validation/manifest.json`
after running the first two commands above. The exporter rejects missing
lanes, failed capture tests, stale log/source hashes, spatial disagreements
and violated numeric gates. The archived summaries cannot replace the
original capture logs as exporter inputs.
