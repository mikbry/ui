# Bounded 4K embedded backdrop policy (#250, after #807)

`EmbeddedBackdropPolicy::MetalM4Max4kRegions` explicitly opts a snapshot call
into regional horizontal shading on the measured Apple M4 Max / Metal adapter.
`render_into_with_backdrop` continues to use `FullFrame`. The opt-in is per call,
and unsupported cases use the existing full-frame algorithm. #250 remains open
for broader adapters, viewports, radii, representative workloads and downsampling.

## Selection boundary

The public method `render_into_with_backdrop_policy` retains the existing
snapshot validation, color, freshness, ordering, host submission and resource
contracts. It obtains the adapter identity from the supplied device using the
locked wgpu 30.0.1 `Device::adapter_info()`. No caller-supplied adapter name or
backend assertion is accepted. Texture metadata comes from the actual textures.

| Axis | Required for regional shading |
| --- | --- |
| Adapter | Exact `Apple M4 Max`, Metal backend |
| Physical extent | Exactly 3840 × 2160 for both source and output |
| Format | Both `Rgba8Unorm`, with the existing linear color contract |
| Scale | Uniform physical/logical ratio exactly 1 or 4 |
| Radius | Physical radius exactly 64 or 128 pixels |
| Coverage | Existing finite/visible pane guard; sampling footprint strictly below half the frame |
| Geometry | Ordinary screen-space backdrop; transformed/exterior-halo paths keep their fallback |

The footprint uses #783/#807's shared calculation, including its vertical
sampling halo, fractional/bilinear margins and frame clamp. The kernel, taps,
full-sized scratch, UVs and composite coverage are unchanged. Each eligible
pane samples the same immutable host snapshot, including panes separated by UI.
Mixed scenes can contain both regional draws and full-frame fallback draws.

The plain snapshot call, legacy views, standalone renderer and native opacity
texture seam retain their established behavior. The policy does not propagate
to later calls. No format migration, #464 precision/encoding change, opacity
change, allocation reduction or consumer GPU-budget saving is claimed.

## Evidence and limits

The reducer revalidates the existing complete reconciled raw artifact and
reproduces its summary before selecting the 72 eligible 4K comparisons: three
processes × two text lanes × two DPRs × two radii/content fixtures × three pane
layouts. Every selected comparison passes at least 20% lower warm GPU median
and nearest-rank p95. The other 84 eligible comparisons include 42 failures;
1080p and odd near-1080 mixed cases therefore provide negative timing controls.
The [compact manifest](4k-qualification.json) records the hashes and case
indices for the [archived reconciled timings](https://github.com/mikbry/ui/blob/cd9ddd6554d6740b3c62f0cbc31a16ed6bf583bc/docs/studies/embedded-glass-250/reconciled/host-region-raw.json.gz)
and their [archived summary](https://github.com/mikbry/ui/blob/cd9ddd6554d6740b3c62f0cbc31a16ed6bf583bc/docs/studies/embedded-glass-250/reconciled/host-region-summary.json).
The worst selected median ratio is 0.751821 and the worst p95 ratio is 0.763311
(regional/full-frame). These are the prior actual-pass GPU intervals; the new
entry point adds no GPU work beyond that same measured candidate.

The new output fixture compares complete real GPU readbacks from the default
full-frame call and the opt-in call. It exercises radius-64 scene and radius-128
premultiplied-alpha content, quarter/grouped/mixed panes, intervening text,
shadows and buttons, intersecting clips and the rotated exterior halo fallback.
It also checks shrink/grow/reselect, both one-pixel extent boundaries, small and
odd targets, all 16 supported source/output format pairs, unsupported scales,
nonuniform mapping, nearby unqualified radii, fullscreen, empty and Solid.
Actual regional draw counts are asserted in addition to byte equality.

Metal runs both Slug and bitmap lanes. The fixture writes a representative
radius-128 mixed before/after PNG pair per lane to local `target/4k-evidence/`;
the manifest retains matching SHA-256s. Fingerprints diagnose individual cases;
the equality assertion compares every pixel byte, not just fingerprints.
Focused backdrop and embedded precision/opacity suites protect the surrounding
contracts. Lavapipe runs both lanes with validation layers: public opt-in must
fall back there, and an explicitly test-only replay exercises the regional
algorithm for correctness. No Linux software timing is collected.

All 64 normal gates and all 12 Metal/Lavapipe checks passed against the same
source hashes. The retained log hashes were verified before finalization, and
both Metal lanes match all 49 pre-policy output fingerprints and allocation
counts. Supplemental strict Clippy with `gpu-tests` fails in both lanes on
existing unused pipeline helpers and constant-size chunk lints; every diagnostic
site matches the public baseline. These supplemental failures remain recorded
separately in the manifest; normal strict all-target Clippy passed.

The fixtures are synthetic and offscreen, with no present, host frame throughput,
power control or representative game capture. The existing timing evidence is
local hardware evidence, not a universal frame budget. The narrow public switch
allows hosts to evaluate it explicitly without silently changing existing users.

## Reproduction

Run in a detached worktree at the measured PR #827 head so the evidence phase
has the original qualification source and both #807 inputs. The reducer
regenerates the reconciled summary from the raw timings and checks it against
the copy in that checkout. The manifest records both file hashes under
`reused_evidence`.

Use compatible scoped native/Linux caches. When other heavy local validation
is active, share a nonblocking `--gate` path.
Defaults use `target/4k-native` and the separate named Linux volume. Every Cargo
command is locked, with two jobs and disabled debug information/incremental
compilation. No existing caches are deleted.

```sh
git fetch origin refs/pull/827/head
git worktree add --detach ../embedded-glass-250-4k 8ed82af5fbbf7eaf7ccce6eaca1b1377827cb017
cd ../embedded-glass-250-4k
python3 docs/studies/embedded-glass-250/validate-4k.py normal
python3 docs/studies/embedded-glass-250/validate-4k.py metal
python3 docs/studies/embedded-glass-250/validate-4k.py lavapipe
python3 docs/studies/embedded-glass-250/validate-4k.py supplemental
python3 docs/studies/embedded-glass-250/validate-4k.py evidence
git diff --check
```

The normal phase reuses the established 64-gate matrix: locked workspace tests,
all-target build, strict all-target Clippy and rustdoc; isolated backend
showcases and Python; bitmap WGPU and the compatible feature suites. The
supplemental phase records feature-specific GPU Clippy diagnostics separately
from required normal strict Clippy. Raw build/GPU logs and rendered PNGs stay
local; only the compact validated manifest is retained publicly.
