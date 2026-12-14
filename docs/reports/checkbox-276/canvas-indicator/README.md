# Canvas Checkbox indicator candidate — #276 after #813

`webgpu.html?checkboxPaint=measured&checkboxIndicator=reference` adds a second
opt-in to the existing measured palette. Ordinary startup, palette-only
startup, shared/native painters, DOM CSS, panel, surface format and input
handlers remain unchanged. The real walker still resolves a 16px box,
28px hit region and 22px keyboard halo. Disabled controls retain the
existing recipe, including checked/mixed disabled paint.

The actual pinned shadcn/Radix component renders **the same check for mixed
and checked**, not a mixed dash. The candidate replaces the square and mixed
dash with Lucide 0.468.0's `M20 6 9 17l-5-5`, in a centered 14px SVG-equivalent
box, with 2-unit stroke and round caps/joins. Checked uses primary fill,
border and primary foreground; mixed uses idle Input fill/border and body
foreground. Only draw flags change: the Node's checked/mixed/disabled
properties and accessibility state are untouched. The cached vector path
uses the existing Slug chrome lane in **both** text configurations.

## Live result

Full system Chrome 158.0.8127.108 on macOS arm64, DPR 1, 1280 × 2400,
250ms settled captures. Both adapter matrices passed: actual Apple
non-fallback Metal 3 and Google fallback SwiftShader, each associated with
the device configuring the real `mikui-canvas`, opaque `bgra8unorm` surface.
The separate capability probe is not presented as the rendering adapter.

Mean absolute RGB error against each run's real pinned reference, measured
over the existing 40 × 40 compositor crops. Each arrow is palette-only →
indicator candidate. Values below use Slug; each adapter’s Canvas pixels
are identical across text lanes. Independently captured reference pixels
can cause small per-lane differences in the reference comparison metrics.

| Adapter / theme | Nine-state mean | Initial checked | Initial mixed |
|---|---:|---:|---:|
| Metal / light | 4.980 → 0.611 | 6.113 → 0.715 | 23.742 → 0.617 |
| Metal / dark | 5.090 → 0.728 | 5.346 → 0.440 | 24.926 → 0.392 |
| SwiftShader / light | 5.015 → 0.596 | 6.229 → 0.680 | 23.689 → 0.563 |
| SwiftShader / dark | 5.123 → 0.717 | 5.459 → 0.418 | 24.886 → 0.356 |

This remains **partial visual equivalence**. Initial candidate checked/mixed
retain 32/24 pixels above the 8-byte channel tolerance in Metal light and
24/16 in Metal dark; SwiftShader has 35/23 and 22/15 respectively.
The DOM gate remains mean ≤0.2 with zero pixels above tolerance, and passes
all 18 states in every run. No Canvas threshold has been relaxed or newly
declared passing. Disabled paint and its dark-theme visual gap are preserved.

The compact [Metal](metal-summary.json) and
[SwiftShader](swiftshader-summary.json) summaries retain exact per-state
metrics, source/bundle/reference bindings, live SVG styles, capture hashes
and initial checked/mixed leftover partitions. The partitions are geometric:
14 × 14 interior, the remaining 16px box edge, and outside the box.
On both adapters, light has 8 outside-box pixels above tolerance with maximum
delta 9; dark has no outside-box difference in these two states. Interior
maximum deltas still reach 52–62. These measurements do not separate shadow
from edge coverage effects. The CSS `shadow-xs` and SVG/Slug antialiasing
remain uncertainties; no compensating token, glyph offset, shadow or shader
tuning is inferred from them, and native linear8 precision is not established.

Direct cross-adapter Canvas RGBA comparison finds 21 of 36 Slug crops
identical, with maximum channel difference 34 across the remaining crops;
the bitmap lanes independently equal Slug on their respective adapter.
This is recorded rather than treated as cross-adapter pixel equivalence.
Independently captured reference pixels can also vary; they are never the
basis for the exact cross-lane gate.

Metal candidate, light and dark:

[Metal light candidate](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-indicator/metal-webgpu-light.png)
[Metal dark candidate](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-indicator/metal-webgpu-dark.png)

Compare [Metal light baseline](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-indicator/metal-baseline-light.png) /
[reference](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-indicator/metal-shadcn-light.png), [Metal dark baseline](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-indicator/metal-baseline-dark.png) /
[reference](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-indicator/metal-shadcn-dark.png). SwiftShader:
[light candidate](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-indicator/swiftshader-webgpu-light.png) /
[baseline](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-indicator/swiftshader-baseline-light.png) /
[reference](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-indicator/swiftshader-shadcn-light.png),
[dark candidate](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-indicator/swiftshader-webgpu-dark.png) /
[baseline](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-indicator/swiftshader-baseline-dark.png) /
[reference](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-indicator/swiftshader-shadcn-dark.png).

## Gates and reproduction

Each adapter's independent verifier passed 128 blank/wrong-size/displaced
screenshot negative controls, strict DOM pixels, initial centered geometry,
focus extents, source/bundle hashes and actual adapter/device association.
All 36 Canvas crops per adapter are byte-identical across text lanes.
The five states unaffected by indicator paint are also exactly equal between
baseline and candidate. Trusted Tab/Shift-Tab, disabled skipping/click,
mixed-to-checked and the complete #813 Space gesture pass: first keydown,
three repeats and keyup, one toggle, stable focus/control/document position,
prevented Checkbox keydowns and no repeat/release GPU submissions. The
unrelated RadioGroup repeat retains its ordinary unprevented default.
Live reference SVG path, bounds, stroke and state-dependent styles are checked.

Use the existing locked reference/Tailwind installations and CSS/reference
bundling commands in [the fixture build](../../../../examples/shadcn-parity/build.sh).
Build the two Wasm packages separately with matching wasm-bindgen 0.2.130:

```sh
export CARGO_TARGET_DIR="$PWD/target" CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
cargo build --locked -p shadcn-parity --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir examples/shadcn-parity/pkg target/wasm32-unknown-unknown/debug/shadcn_parity.wasm
cargo build --locked -p shadcn-parity --target wasm32-unknown-unknown --features webgpu-canvas
wasm-bindgen --target web --out-dir examples/shadcn-parity/pkg-canvas target/wasm32-unknown-unknown/debug/shadcn_parity.wasm
```

Set `CHROME_BIN` to the actual executable and choose launch flags for the
adapter. The full Chrome Metal run used `--enable-unsafe-webgpu
--use-angle=metal`; SwiftShader used
`--no-sandbox --enable-unsafe-webgpu --enable-unsafe-swiftshader
--use-angle=swiftshader --use-webgpu-adapter=swiftshader
--enable-features=Vulkan --disable-vulkan-surface`.
Supplementary Shell runs used `--no-sandbox --single-process --in-process-gpu` and
the same adapter flags (without `--enable-unsafe-swiftshader`).
Keep raw runs in ignored `target`, preserving all historical report trees:

```sh
export PARITY_PORT=8123 CHECKBOX_PAINT=measured CHECKBOX_GATE=1 CHECKBOX_REQUIRE_GEOMETRY=1
matrix=target/checkbox-indicator/fresh-metal # use a distinct directory per adapter
for lane in slug bitmap; do
  for variant in baseline reference; do
    indicator=legacy; if [ "$variant" = reference ]; then indicator=reference; fi
    CHECKBOX_TEXT="$lane" CHECKBOX_INDICATOR="$indicator" CHECKBOX_OUT="$matrix/$variant-$lane" \
      node examples/shadcn-parity/measure-checkbox.mjs
  done
done
node examples/shadcn-parity/summarize-checkbox-indicators.mjs "$matrix" metal
node examples/shadcn-parity/verify-checkbox-canvas.mjs --retained
```

The summarizer first runs the existing independent verifier in `--indicators`
mode. An optional third positional argument supplies a separately verified other-adapter
matrix for direct Canvas comparison. The summaries record the results and
the filmstrip links above point to the historical captures. [Validation](validation.json)
records the locked workspace and separated feature commands.

All 49 Cargo commands passed: workspace tests/build/strict all-target Clippy,
rustdoc, separated backend showcases, native bitmap, package feature suites,
Python parity, gamepad/Bevy, locked Wasm bundles, Wasm test compilation and
strict Wasm Clippy. Workspace tests report 3,475 passes and 13 existing
ignores; the Node-configured WebGPU library suite passes all 149 tests.
All-feature native GPU integrations were compiled, not claimed as executed.
The fresh Shell WebGPU smoke passes 44 checks, readiness passes five expected
outcomes and computed styles have no mismatches. Seven corrupted evidence
controls are rejected. Cargo jobs are scoped to two, with no incremental
compilation or dev/test/release debug information, in one worktree cache.

Direct runner reads of full system Chrome failed with `EPERM`, including
an escalated retry. An unrestricted same-Mac run on the coordinated exact
origin `http://127.0.0.1:8123` supplied the full Chrome matrix above. Both
fresh Shell 159 adapter matrices also passed; their raw runs remain in
ignored target and their compact outcomes are recorded in validation.
#813's existing full Chrome repair evidence is historical and untouched.
Other browsers, DPR >1 and transition-frame parity are not claimed. No
commit, push or public issue/PR write was made.
