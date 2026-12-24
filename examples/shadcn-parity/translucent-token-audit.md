# Translucent token audit (#452)

Follow-up after #724: [isolated Destructive idle audit](../../docs/reports/token-audits-452.md#destructive-button-idle)
adds real Chromium DOM/WebGPU captures and native Metal readbacks without
changing production recipes or public theme fields.

Baseline: public `f72ef830`. Reference: this fixture's pinned neutral tokens,
Tailwind **4.1.12**, Chromium **156.0.8078.149**, device scale 1, forced sRGB profile. Measurements
use text-free interiors; they do not claim glyph, edge, shadow, or whole-widget
pixel parity. Light backdrops: `#ffffff`, `#f5f5f5`; dark: `#0a0a0a`, `#171717`.

`audit-translucent.mjs` compiles the existing theme mapping with the button
recipes and captures real DOM screenshots through CDP. It sends actual mouse
move/down/up events and requires a hover-capable pointer: headless Chromium's
default no-hover media feature otherwise silently disables Tailwind's hover
rules. Held and hovered interiors matched for every recipe/background tested.
The landed dark Destructive `/60` cascade and Ghost `accent/50` recipe are
correct on the sRGB canvas path; neither needs a new hover/press recipe.

## Demonstrated alpha corrections

All values below are grayscale sRGB bytes. WGPU uses the actual button color
resolver and `EmbeddedRenderer`, with both linear and encoded targets. An sRGB
attachment measures the linear blend before the native 8-bit linear target's
dark-end quantization. It performs the final encode in hardware; no CPU alpha
formula stands in for a GPU readback.

| Theme/background | Recipe | DOM hover = held | WGPU linear before | WGPU encoded before |
| --- | --- | ---: | ---: | ---: |
| light/255 | Default primary/90 | 46 | 92 | 46 |
| light/245 | Default primary/90 | 45 | 89 | 45 |
| dark/10 | Default primary/90 | 208 | 219 | 208 |
| dark/23 | Default primary/90 | 209 | 219 | 209 |
| light/255 or 245 | Ghost accent | 245 | 245 | 245 |
| dark/10 | Ghost accent/50 | 24 | 28 | 24 |
| dark/23 | Ghost accent/50 | 30 | 31 | 30 |

After correction, linear sRGB-attachment readbacks are respectively
46, 45, 207, 208, 245, 24, and 31 (within one byte of DOM). The encoded
canvas target retains its original bytes.

Native's actual `Rgba8Unorm` intermediate also has readback coverage. Default
reads 46, 46, 207, 209 on the four backgrounds. Dark Ghost reads **28** on
both dark backgrounds, versus DOM's 24 / 30: quantization of the background
draw and subsequent blend can mask the continuous-space alpha improvement.
Those native bytes are pinned separately, not called exact DOM parity or
hidden by widening the DOM tolerance. Changing intermediate precision is out
of scope; the renderer's linear blend contract is preserved.

Only Default's active fill and the walker's CSS Ghost hover fallback acquire
`linear_alpha_for_srgb_blend` calibration. Resolution uses the actual target
blend space and ambient backdrop. The CSS alpha remains in the tokens and
passes unchanged to `SrgbDirect`. Hover/held state precedence, authored state
overrides, idle colors, focus ring fields, and disabled group opacity retain
their existing paths. The context-free Default style uses its existing card
backdrop assumption; callers with a real backdrop should use
`button_style_for_blend_space`.

## Remaining inventory and limits

This is an alpha audit, not a claim that every existing palette matches shadcn.
The original pre-correction hover/held WGPU readbacks used the same resolver and render path.
Representative interiors (RGB; alpha 255 throughout):

| Background | Recipe | DOM | Native 8-bit linear + encode | Encoded WGPU canvas |
| --- | --- | --- | --- | --- |
| light/255 | Secondary | 247,247,247 | 241,241,239 | 241,241,239 |
| light/245 | Secondary | 245,245,245 | 239,239,237 | 239,239,237 |
| dark/10 | Secondary | 32,32,32 | 34,34,34 | 31,31,31 |
| dark/23 | Secondary | 34,34,34 | 34,34,34 | 35,35,35 |
| light/255 | Destructive | 233,25,35 | 234,88,90 | 233,25,35 |
| light/245 | Destructive | 232,24,34 | 233,85,86 | 232,24,34 |
| dark/10 | Destructive | 158,64,66 | 203,77,81 | 157,64,66 |
| dark/23 | Destructive | 163,69,71 | 204,79,83 | 162,69,71 |
| light/255 or 245 | Outline | 245,245,245 | 245,245,245 | 245,245,245 |
| dark/10 | Outline | 28,28,28 | 28,28,28 | 28,28,28 |
| dark/23 | Outline | 40,40,40 | 38,38,38 | 40,40,40 |

The following candidates were inspected and intentionally retain their values:

| Candidate | Evidence / disposition |
| --- | --- |
| Input and Outline fill `/30`, Outline hover `/50` | Already resolve through the helper for Linear and preserve CSS alpha for `SrgbDirect`. DOM dark/10 interiors are 21 idle and 28 Outline hover; dark/23 are 33 and 40. Light input is transparent. No additional alpha correction. |
| Input selection | Already solid `input_selection_fill`, not the obsolete primary/40 cited in the issue. No translucent selection token to calibrate. |
| Scrollbar track | [Isolated track measurement](../../docs/reports/token-audits-452.md#scrollbar-track): Chrome CSS/canvas and linear Metal readbacks show zero track effect against a track-free control. No tuning. Already transparent. DOM thumb is opaque 229 light, and approximately 35/46 on the two dark backdrops. WGPU's dark `border` alpha is an authored 0.16 rather than CSS 0.10; calibrating it would not by itself establish the same palette. |
| Destructive | DOM hover/held is `(233,25,35)` light/white and `(158,64,66)` dark/10, `(163,69,71)` dark/23. The landed dark `/60` replaces, rather than multiplies, the token's authored 0.92 alpha. The helper averages channel solutions: it cannot exactly reproduce a saturated CSS composite using one alpha. Retain the recipe and authored idle palette; a channel-aware material conversion is outside this neutral-alpha correction. |
| Secondary hover `/80` | Runtime behavior is unchanged. Reproducible baseline and test-only candidate measurements, plus implementation options, are separated below. Native dark quantization remains a separate limitation. |
| `surface`, `card_fill`, `border`, `card_border`, `secondary`, `accent`, associated labels | Constructors explicitly preserve authored dark HUD/material opacity overrides. These are not literal CSS opacity matches. Do not blanket-convert the shared tokens, which also feed non-CSS components. |
| `glass_tint`, solid glass fallback | Authored frosted material, no corresponding pinned shadcn glass recipe. Solid fallback must remain opaque. |
| `backdrop` | Independently authored 0.55 dialog scrim, not a pinned CSS opacity promise. It overlays arbitrary content, not one known flat backdrop. |
| Slider/progress, toggle/checkbox/radio/segmented, sunken surfaces, counter chip, captions/body text, swatch stroke, badge halo | Authored component/material and contrast choices. Their alpha literals alone do not establish a CSS pixel target. |
| Focus rings, invalid rings/strokes | Preserve existing interaction and rendering behavior. They are layered border/ring/coverage effects, not isolated neutral fill swatches; this audit does not establish new ring pixel parity. |
| Floating/card shadows | Existing elevation calibration also accounts for the shadow renderer's opacity scale. No new shadow pixel mismatch demonstrated here. |

The helper is a per-background approximation. Neutral fills over the measured
neutral opaque backdrops have exact channel solutions. Colored or translucent
backdrops, custom chromatic overrides, overlapping borders, and arbitrary
blurred content are not covered by that guarantee. The renderer continues to
blend in linear light.

## Reproduce

Use the dependencies locked in `examples/web-showcase/package-lock.json`:

```sh
CHROME_BIN=chromium \
TAILWIND_CLI=/path/to/node_modules/@tailwindcss/cli/dist/index.mjs \
node examples/shadcn-parity/audit-translucent.mjs > /tmp/translucent-dom.json

# Linux with Vulkan/Lavapipe; unavailable adapters fail rather than skip.
CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 \
cargo test -p mikui-graphics --locked --features gpu-tests --lib \
  css_neutral_translucent_button_pixels -- --nocapture
```

The DOM helper needs Node 22+ and leaves its small compiled fixture/profile in
the system temporary directory. It does not rebuild WASM or overwrite the
fixture's checked-in screenshots. GPU regressions pin DOM bytes, exercising
both hover and held resolution against both background pairs and both blend
spaces, with a one-byte rounding tolerance. A third target exercises native's
actual `Rgba8Unorm` intermediate plus the present OETF, pinning its measured
quantized bytes separately with the same one-byte tolerance.

Validation used Linux ARM64 / Mesa llvmpipe 22.3.6 (LLVM 15.0.6), Cargo 1.99.0,
one build job, incremental compilation off, and dev/test debug info off.
Workspace tests (including doctests), workspace build, and
`cargo clippy --workspace --all-targets --locked -- -D warnings` passed with
the repository's three backend-specific showcases excluded from the aggregate
command and tested/built/linted individually. The targeted pixel regression,
85 disabled tests (including compositor GPU readbacks), and 144 focus tests
passed. `cargo fmt --all -- --check` and `git diff --check` passed.

## Integration with main `e65f50ae` (2026-12-12)

The validation below includes main at `e65f50ae`. Production changes
remain confined to this audit's Default/Ghost resolution and conformance
fixture blend-space selection. The landed #692 geometry/console, #693 IME,
and #698 font fallback implementations are preserved. No second calibration
was added. Two additional walker regressions cover translucent named-token
overrides, one-time calibration against different backdrops, unchanged encoded
target alpha, and authored hover/active override precedence and alpha.

Validation used the existing local Linux ARM64 / Lavapipe image and build
cache, Cargo 1.99.0, one build job, incremental compilation off, and dev/test
debug info off. Workspace tests (including doctests and Python), build, and
strict all-target Clippy passed with the three mutually exclusive backend
showcases excluded; each showcase was tested, built, and strictly linted
separately. The targeted translucent GPU run passed 12 tests, including the
48 Default/Ghost readbacks across three attachment modes. Disabled GPU checks
passed 86 tests and focus checks passed 145. Bitmap-only tests and strict
all-target Clippy also passed.

For `wasm32-unknown-unknown`, strict library Clippy passed for bitmap-only
`mikui-graphics`, `mikui-web --features webgpu`, and
`shadcn-parity --features webgpu-canvas`; the canvas fixture built, and core/web
Wasm tests compiled with `--no-run`. Strict Clippy uses `-- -D warnings`.
Formatting and staged/unstaged whitespace checks passed. Existing DOM captures
and their fixture were not regenerated or modified. These checks do not
exercise a live macOS IME session or execute the compiled Wasm browser tests.

## Secondary `/80` measurements after #702 (API-preserving revision)

Source baseline: `8453db61`, including #702. This follow-up contains
measurements and implementation options, **not a Secondary runtime fix**.
The proposed optional public `ThemeTokens` field was removed: adding even an
optional field breaks external exhaustive struct literals. `ThemeTokens`,
its constructors, the theme resolver, and the fixture theme entry points
are unchanged from this baseline. Existing callers need no initializer edits.
Default/global materials and interaction recipes retain their behavior.

The isolated DOM audit was rerun with locked Tailwind 4.1.12, Chromium
156.0.8078.149, device scale 1 and forced sRGB. All 84 captures completed.
The script asserts the actual backdrop pixel on every screenshot and all
12 Secondary idle/hover/held samples, using dispatched pointer events.
No formula substitutes for screenshot bytes.

The GPU test separately labels `candidate=false` (the unchanged runtime
resolver) and `candidate=true` (a test-only palette/alpha experiment). The
candidate uses opaque catalog `secondary` RGB for idle and the existing
neutral-alpha helper on `secondary.with_alpha(0.8)` for hover/held, against
the actual backdrop and attachment blend space. It does not configure the
fixture, add a selector, or run through a new production branch. It cannot
establish that a shipped Secondary button paints these candidate colors.

Actual GPU readbacks use `EmbeddedRenderer` on Linux ARM64 / Vulkan / Mesa
llvmpipe 22.3.6 (LLVM 15.0.6). Alpha is 255 throughout. Hover and held match.
Triples below are RGB bytes; scalar values mean equal R/G/B channels.

| Exact backdrop | DOM idle | Runtime idle: linear sRGB / native / encoded | DOM hover/held | Runtime hover/held: linear sRGB / native / encoded |
| --- | ---: | --- | ---: | --- |
| light `#ffffff` | 245 | `(237,237,235)` in all modes | 247 | `(241,241,239)` in all modes |
| light `#f5f5f5` | 245 | `(237,237,235)` in all modes | 245 | `(239,239,237)` in all modes |
| dark `#0a0a0a` | 38 | 37 / 38 / 37 | 32 | 34 / 34 / 31 |
| dark `#171717` | 38 | 38 / 38 / 37 | 34 | 35 / 34 / 35 |

| Exact backdrop | Test-only candidate idle, all modes | Candidate hover/held: linear sRGB attachment | Candidate hover/held: native 8-bit linear + encode | Candidate hover/held: encoded canvas |
| --- | ---: | ---: | ---: | ---: |
| light `#ffffff` | 245 | 247 | 247 | 247 |
| light `#f5f5f5` | 245 | 245 | 245 | 245 |
| dark `#0a0a0a` | 38 | 33 | 34 | 32 |
| dark `#171717` | 38 | 35 | 34 | 35 |

The candidate removes the light palette mismatch. Its calibrated linear
sRGB and encoded results are within one byte of DOM. The native dark/10
result remains **34 versus DOM 32**, pinned separately rather than widening
the DOM tolerance. The 8-bit linear intermediate cannot represent every
desired dark result; changing precision is separate work.

The regression now checks 120 GPU readbacks: the existing 48 Default/Ghost
hover/held samples, 36 unchanged Secondary runtime idle/hover/held samples,
and 36 test-only candidate samples, across four backdrops and three modes.
Runtime samples have their own measured references, including the light
RGB tint; they are not asserted to match DOM. The existing exhaustive
`ThemeTokens` literal and Secondary recipe regressions compile unchanged.

### Implementation options for a separate decision

| Option | Scope and limitation |
| --- | --- |
| Keep measurements only (this revision) | Preserves source compatibility and runtime behavior; Secondary mismatches remain documented and reproducible. |
| Fixture-scoped explicit state override | Reuse an existing override only if it can carry the palette and opacity independently, retain hover/held and disabled precedence, and calibrate once against the actual backdrop. Current `StateStyle` background overrides carry named color roles, not an arbitrary Secondary color plus alpha, so they cannot cleanly express this recipe. Reusing unrelated card/accent tokens would change other controls. |
| Private renderer recipe selected by the fixture | Keep palette and selector configuration out of `ThemeTokens` and global defaults. Requires an actual fixture-to-renderer selection route shared by live rendering and conformance; a GPU-test-only branch would not prove runtime parity. This revision adds no such route. |
| New public token/configuration | Requires a separately authorized API change or compatibility design. An `Option` field still breaks exhaustive literals and is not included here. |

Limits remain explicit: saturated Destructive still reads DOM
`(233,25,35)` / `(232,24,34)` light and `(158,64,66)` / `(163,69,71)` dark
in this Chromium run. Its native mismatch is not solved by the neutral
candidate. Chromatic/translucent backdrops, glyphs, edges, shadows and
whole-widget pixel parity are not established. The comparison page has no
Secondary Button row; these are isolated recipe and GPU measurements, not
a full-page or browser WebGPU capture. No #281 toggle, #601 focus, or
application routing changes are included.

### Revision validation

Revised-source validation used Cargo/Clippy 1.99.0, one build job,
incremental compilation off, and dev/test debug info off:

- Chromium: 84 screenshot captures, including all 12 Secondary assertions.
- Lavapipe: all 120 translucent readbacks passed; disabled checks passed
  across library and integration targets, and 140 library focus checks passed.
- Workspace tests (including doctests and Python), build, and strict
  all-target Clippy passed with `console-showcase`, `web-showcase`, and
  `native-showcase` excluded from aggregate commands. Each excluded showcase
  separately passed tests, build, and strict all-target Clippy.
- Bitmap-only `mikui-graphics`: 1,206 library tests and strict all-target Clippy
  passed.
- `wasm32-unknown-unknown`: strict library Clippy passed for bitmap-only
  `mikui-graphics`, `mikui-web --features webgpu`, and
  `shadcn-parity --features webgpu-canvas`; the canvas fixture built.
- Formatting, JavaScript syntax, and whitespace checks passed. The theme,
  walker, and fixture entry-point source files match the baseline exactly.

All Clippy checks above used `-- -D warnings`. The additional command
`cargo clippy -p mikui-graphics --locked --all-targets --features gpu-tests -- -D warnings`
was rerun on both this revision and a clean source archive of `8453db61`.
Both fail with the same four unchanged diagnostics: `dead_code` for
`build_ui_pipeline`, `build_image_pipeline`, and `build_shadow_pipeline`,
plus `clippy::chunks_exact_to_as_chunks` at
`crates/graphics/src/render/capture.rs:375`. No suppressions or unrelated
renderer edits were added. This feature-specific lint failure is separate
from the passing workspace/showcase strict Clippy and actual GPU execution.

These runs do not execute the Wasm canvas in a browser or establish
physical-GPU/Metal parity. No commits or public writes were made.
