# Native Toast row and TextField base chrome

This port changes only the native Toast row and TextField base emission. Both
use the existing rounded Slug fill/inset-border geometry when eligible.
Whole-pixel bounds remain mandatory. Fractional or tiny bounds, invalid
authored values, unqualified alpha/inset combinations, and active clip,
selection, transform or layer scopes retain their original Quad. Balanced
closed scopes do not prevent subsequent eligible chrome from using Slug.
With Slug disabled, the authored primitives and vertex bytes remain exact.
The shared rounded emitter's existing callers retain their original policy.

## Final results

All 65 standard validation legs passed. This includes locked full workspace
tests, debug/release builds and strict all-target Clippy; separate console,
web and native showcases; native bitmap tests/build/Clippy; standalone WGPU
tests/build/Clippy in both feature lanes; all configured feature suites;
and the atoms, text, vector and host examples in both lanes. The 11 affected
workspace/WGPU legs were rerun successfully after the added coverage was
finalized; unaffected completed results were retained. All four backend
conflict/dependency workflow blocks passed.

| Actual adapter | Slug focused suite | No-Slug focused suite |
| --- | --- | --- |
| Apple M4 Max, IntegratedGpu, Metal | 9 passed | 9 passed |
| llvmpipe LLVM 15.0.6, Mesa 22.3.6, Cpu, Vulkan | 9 passed | 9 passed |

These focused runs have zero failed or ignored tests. The Vulkan loader
trace confirms Khronos validation at both instance and device creation.
The host toolchain is Rust/Cargo 1.100.1; Linux uses 1.99.0.

Each text lane performs 310 ordered full-frame comparisons: 240 editing
cases, 40 read-only fields, 16 single Toast variants/heights, eight stack
cases and six ancestor scopes. Slug runs both bitmap and registered-SFNT
text lanes; no-Slug runs bitmap text. Another 16 captures per feature run
cover the independent 1×/4× geometry probes. Across the four runs, all
**652 no-Slug actual/legacy pairs are byte-identical**. The resulting
**1,924 cross-adapter frame comparisons** include both actual and legacy
frames. A contact sheet of final actual/legacy pairs was visually reviewed.

The strict raw cross-adapter command exits **1**: 25 SFNT fixtures contain
261 differing pixels beyond 2/255, with a maximum channel difference of
**115/255**. All of these pixels are byte-identical to legacy on each
adapter. The separate exact-preservation qualification exits **0**; every
pixel changed by this chrome port remains within the original 2/255
cross-adapter limit. No-Slug raw cross-adapter comparison also passes at
2/255. The raw SFNT failure remains recorded as a failure.

Supplemental strict Clippy with `gpu-tests` exits **101** in both feature
lanes. The diagnostics are existing unused pipeline functions in
`render/mod.rs`, `render/image.rs` and `render/shadow.rs`, and constant-size
`chunks_exact`/`chunks_exact_mut` sites in existing renderer/GPU tests.
The existing contrast-test chunk sites are unchanged by its added color
normalization. Neither supplemental command reports a diagnostic in the
three new input/Toast test files. No lint allowance or renderer change was
added. These failed supplemental checks are separate from the passing
standard strict Clippy checks above.

Text placement, shaping, selection partitions, composing underline, caret,
Toast shadows, lifecycle, stacking, overflow and hit routing retain the
legacy behavior. Production renderer, walker, input routing, theme,
manifests and lockfile are unchanged. Existing TextField/walker tests now
inspect the appropriate chrome primitive while retaining their color and
editing assertions. The contrast geometry test also normalizes vector
paint colors before comparing geometry.

## Independent checks

`input_toast_legacy.rs` freezes the previous Quad emitters independently of
the new chrome helper. Structural comparisons retain every non-chrome
primitive in order, compare its vertex bytes and verify the returned text
rectangle. Toast comparisons check every hit target across the complete
192 × 192 viewport, control precedence and lifecycle actions.

Coverage includes all four Toast variants in full and minimized single
rows, long mixed-font messages, light/dark themes, mixed stacks, overflow
and narrow regions. TextField cases cover read-only and editable values,
partial/full selection, composition, empty text and mixed SFNT/bitmap
fallback. Fractional, negative-origin, small and invalid geometry and
opaque, transparent and translucent paints are represented.

Independent geometry expectations pin requested/effective radius pairs
(-2, 0), (0, 0), (6, 6), (100, 12) on a 48 × 24 box. Outer and reversed
inner tangent points and closure are asserted without using the production
path builders to construct expectations. Authored inset widths -2, 0,
0.25, 2 and 100 have explicit effective expectations 1, 1, 1, 2 and 12.
Actual 1×/4× GPU pixel probes separately check silhouette, interior,
exterior, minimum inset and collapsed inset. Negative controls remove
chrome, selected text, selection, caret, shadow or message, and change
fill/thickness; every mutation must change the readback.

## Reproduction and evidence

All Cargo build, test and lint invocations use `--locked`, two Cargo jobs,
disabled incremental compilation and a scoped target directory. The
three incompatible showcase backends run separately. The runner records
each command, duration and exit code; successful resume entries require
matching compilation-input hashes. Run directories and readbacks are
ignored by Git.

```sh
python3 docs/reports/input-toast-chrome/run-validation.py \
  --out target/input-toast/validation --target-dir target/input-toast/build
python3 docs/reports/input-toast-chrome/configured-gates.py \
  --out target/input-toast/gates --target-dir target/input-toast/build
python3 docs/reports/input-toast-chrome/run-validation.py --gpu metal \
  --out target/input-toast/metal --target-dir target/input-toast/build
# Run the Vulkan leg on Linux with the Lavapipe ICD and Khronos validation.
python3 docs/reports/input-toast-chrome/run-validation.py --gpu vulkan \
  --out target/input-toast/vulkan --target-dir target/input-toast/linux-build
python3 docs/reports/input-toast-chrome/compare-readbacks.py \
  target/input-toast/metal target/input-toast/vulkan
```

The configured-gate script executes the four workflow blocks verbatim:
valid backend selections, intended conflict diagnostics, and native
showcase Slug dependency presence/absence. Conflict checks must fail with
the intended diagnostic; they are not treated as successful compilations.

## Cross-adapter text qualification

The strict raw whole-frame adapter comparison retains its 2/255 limit.
It also reports inherited SFNT text differences in the independent legacy
frames, so a raw adapter failure is not presented as a passing gate.

An additional `--qualify-preserved-text` comparison requires every pixel
outside that limit to match its own independent legacy frame **exactly on
both adapters, in all four channels**. It accepts no extra tolerance for
changed chrome, and still reports the failed raw gate and every affected
frame. This qualification distinguishes preserved pre-existing text
rasterization differences from a chrome regression without changing
production text rendering or removing those fixtures.

The ignored `target/input-toast/finish/` directory retains the broad matrix
and initial investigations. `target/input-toast/final/` retains final
affected-leg logs, verbatim workflow gates, all four GPU command logs and
raw readbacks, both comparison outcomes, supplemental lint logs, the
contact sheet and a verified result summary. The final verifier checks
test/frame counts, every standard outcome, validation-layer activation,
exact no-Slug bytes, the reported failures, public-file contents and the
exact changed-file set. It also compares production source against the
base: walker production and the shared rounded emitter remain exact;
TextField/Toast changes are confined to their base/row emission.

No commit, push or external publication is part of this work. The task
does not start or change an HTTP server.
