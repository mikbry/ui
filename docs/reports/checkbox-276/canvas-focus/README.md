# Canvas Checkbox palette and focus candidate — #276

This advances the existing tracker after #756/#776 with an **opt-in browser
fixture candidate**: `webgpu.html?checkboxPaint=measured`. The existing
16px geometry remains the default. The candidate is not promoted into the
shared renderer or the ordinary fixture startup. Full system Chrome 158
exposed a shared Canvas Space-repeat input bug in both built-in and
measured paint. The input repair passed an unrestricted full Chrome rerun with actual Metal and SwiftShader adapters.

The candidate reuses the real Checkbox painter, walker-resolved box and
6px hit padding. Only enabled, non-mixed boxes use the existing Input
fill/border tokens and opaque primary checked fill/border. The checked
state selector takes precedence over the focused border, matching the
pinned reference. A 3px ring at ring/50 appears with keyboard focus.
Clicking the same keyboard-focused internal control retains that ring;
clicking a different internal control removes it. Using only the canvas
DOM element's `:focus-visible` proved insufficient: it can remain true
while pointer focus moves between internal controls. Trusted canvas
keydown/pointerdown events and the actual focused NodeId drive this
fixture-only state. Browser input and activation use the shared Canvas
handlers, including the Space-repeat prevention repair described below.

Mixed fill/dash and disabled dimming remain the existing recipe. The
square checked marker, mixed marker/fill, tiny shadow and edge rasterization
remain visual gaps. This is not complete Checkbox visual parity. No DOM
CSS, shared theme/painter, native root, responsive Sheet, format, shader,
color pipeline or #464 production setting is changed.

## Evidence boundaries

Earlier sandbox attempts with full Chrome for Testing 159.0.8154.59 failed
before CDP startup, and system Chrome was unreadable. A subsequent
**unrestricted system Chrome 158.0.8127.108 host run did reach trusted
input and failed**: the first Space keydown toggled the Checkbox, then a
repeat's unprevented browser default moved internal focus to
`Button: Keyboard focus` before keyup. The host diagnosis reproduced with
both built-in and measured paint and with Metal and SwiftShader launch
settings. Full Chrome input was therefore failing, rather than merely
blocked. Those failed runs establish neither full pixel parity nor a
completed hardware adapter matrix.

The shared Canvas handler now consumes repeated Space while an enabled,
visible Checkbox remains focused. It returns before activation, scroll
handling or rebuilding. Disabled and responsively hidden controls are
excluded; unrelated controls retain ordinary Space handling. The
activation helper continues to decline repeats. A new Wasm regression
covers enabled, disabled, unrelated and directly/ancestor-hidden targets.

The stronger trusted CDP regression fails against the old bundle even in
Headless Shell because the first repeat has `defaultPrevented: false`.
Fresh repaired-bundle captures check the first keydown, three repeats and
keyup individually: one toggle, stable focus and document/control position,
prevented Checkbox keydowns, and no GPU submissions on repeats or release.
A separate trusted repeat on RadioGroup remains unprevented. No pixel or
geometry gate was relaxed.

Full system Chrome 158.0.8127.108 passed all 16 Canvas cases in the
unrestricted host rerun, covering both paints, both text lanes and both
themes on each adapter. The rendered canvas used Apple's non-fallback
Metal 3 adapter and Google's SwiftShader fallback adapter in their
respective runs. Both configured an opaque `bgra8unorm` surface. The DOM
pixel and input checks also passed. Each adapter passed the independent
verifier's 128 screenshot negative controls. The
[repair validation record](repair-validation.json) binds these runs to
the tested source, browser and WASM bundles, with links to the
[Metal captures](https://github.com/mikbry/ui/tree/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-focus/full-chrome-metal) and [SwiftShader captures](https://github.com/mikbry/ui/tree/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-focus/full-chrome-swiftshader).

The initial SwiftShader cross-lane comparison detected a 0.0025 RGB
mean difference for the unchecked dark candidate. Its Canvas crops were
byte-identical. Four pixels in the independently captured shadcn
reference varied by one byte per RGB channel. The verifier now checks
exact Canvas RGBA equality directly across text lanes and independently
recomputes each run's shadcn comparison. All 36 paired Canvas crops per
adapter are byte-identical across the two text lanes.

The Headless Shell results below provide a separate supplementary run
with SwiftShader. They use trusted CDP Tab, Shift-Tab, repeated Space and
pointer input in both themes and text lanes.

The measurement harness now observes the adapter request made by Wasm,
the successful device from that adapter, and that same device configuring
the actual `mikui-canvas` surface. Capability-probe canvases are recorded
separately. This replaces the previous independent `requestAdapter()`
probe, which did not prove which adapter rendered the fixture. The
instrumentation is gated by `checkboxEvidence=1` and does not change any
request options, formats or rendering paths.

Compositor screenshots are required for new palette/geometry claims.
Blank or unavailable compositor paths fail strict live geometry mode;
raw capture differences never substitute for rendered control colors.
Token changes are tested directly in the real walker. Browser results
are display bytes from the observed surface path. They do not establish
native linear8 precision, justify compensating paint tokens for lost
precision, or close #464. Remaining marker/edge/shadow errors are not
attributed to color storage without an isolated measurement.

## Supplementary measured result

Headless Shell 159.0.8154.59, SwiftShader fallback adapter, actual
`bgra8unorm` opaque canvas surface, DPR 1, 1280 × 2400 viewport and 250ms
settling. This is a same-bundle, same-16px-geometry paint comparison. Both
text lanes produce identical Checkbox metrics.

| Theme | Nine-state mean RGB error, legacy → candidate | Focus-unchecked mean error, legacy → candidate |
|---|---:|---:|
| Light | 8.890 → 5.015 | 4.172 → 0.203 |
| Dark | 7.483 → 5.129 | 2.545 → 0.113 |

Unchecked interior display RGB changes from (242,242,240) to (255,255,255)
in light, and (16,16,16) to (21,21,21) in dark, matching the reference's
interior probes. These are authored palette corrections on the observed
encoded-UNORM canvas path, not evidence that native linear8 precision was
fixed. No compensating token offset was introduced. The focused unchecked
crops have zero pixels above the existing 8-byte channel tolerance, but
light's 0.203 mean still exceeds the DOM gate's 0.2 ceiling: full pixel
parity is not claimed. Mixed and disabled errors are unchanged.

Keyboard-focused unchecked/checked boxes have a measured 22px outer halo
extent around their 16px box. The same-control click retains it; pointer
focus to another control returns to a 16px extent. Initial box geometry
and 16px gaps are unchanged. Existing repeat, disabled skipping/click and
state-activation assertions pass with trusted events. Only settled states
are measured; transition-frame parity is not established.

[Light candidate](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-focus/space-repeat-shell/measured-slug/webgpu-light.png) ·
[Dark candidate](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/checkbox-276/canvas-focus/space-repeat-shell/measured-slug/webgpu-dark.png) ·
[fresh per-state summary](space-repeat-shell/summary.json).

## Validation and reproduction

The new walker tests cover light/dark, checked/mixed/disabled combinations,
keyboard/pointer modes, checked-border precedence, exact disabled paint,
16px boxes and unchanged 28px hit regions. A separate focus sequence checks
same-control clicks, different-control clicks, reverse Tab and blur.
The existing native/DOM geometry guards remain in place.

The earlier palette-only locked 46-command matrix passed: 3,433 workspace tests with
13 existing ignored tests, workspace build and strict all-target Clippy,
rustdoc, all three separated backend showcases, native bitmap, package
feature suites, gamepad/Bevy, Wasm test compilation and strict Wasm Clippy.
Its 148 Node-configured WebGPU library tests also passed. The existing
WebGPU smoke passed all 44 checks; reference readiness passed all five
expected outcomes and the computed-style gate found no mismatches. Its four captures passed the strict DOM and canvas geometry gates. Both independent
verifiers passed, with 128 screenshot negative controls each. Browser-configured DOM Wasm suites were compiled. These are historical
checks; they did not detect the later full Chrome input failure.

After the input repair, the same 46 locked commands were rerun, including
workspace tests/build/strict Clippy, separated backend and feature suites,
Wasm compilation and strict Wasm Clippy. The Python parity suite required
the installed Python 3.14 interpreter after Xcode Python library access
failed, including an escalated retry. All 149 Node-configured WebGPU library
tests passed. Fresh DOM and Canvas bundles use the same scoped cache and
profile. All four fresh supplementary Shell captures and both independent
verifiers passed with current source/bundle hashes. The 128 fresh screenshot
negative controls remain strict. The fresh WebGPU smoke passed all 44
checks, reference readiness passed all five expected outcomes, and the
computed-style gate found no mismatches. These browser runs use Headless
Shell with SwiftShader. The separate full Chrome runs above verify the
keyboard and pixel gates on both measured adapters.

All Cargo work uses `--locked`, two jobs, no incremental compilation and
no dev/test/release debug information, in one worktree-scoped target cache.
Native and Wasm compilation are serialized; additional heavy builds are
not started concurrently below 40GiB free. Backend showcases and optional
feature suites are separate. WGPU all-feature GPU integrations are compiled,
not reported as native hardware test execution.

Install the existing locked npm dependencies and build both Wasm packages
as described in the parent report. Select a working full Chrome executable
with `CHROME_BIN`; supply only the flags needed for the measured adapter.
Do not overwrite historical captures.

```sh
for lane in slug bitmap; do
  for paint in legacy measured; do
    CHECKBOX_TEXT="$lane" CHECKBOX_PAINT="$paint" CHECKBOX_GATE=1 \
      CHECKBOX_REQUIRE_GEOMETRY=1 \
      CHECKBOX_OUT="target/checkbox-focus/fresh-host/$paint-$lane" \
      node examples/shadcn-parity/measure-checkbox.mjs
  done
done
node examples/shadcn-parity/verify-checkbox-focus.mjs
node examples/shadcn-parity/verify-checkbox-canvas.mjs --retained
```

The independent verifier defaults to `target/checkbox-focus/fresh-host/`.
Pass an explicit directory to verify another capture matrix. The verifier decodes all
selected filmstrips, recomputes
all DOM/Canvas errors, checks current source/bundle hashes and actual
adapter/device association, preserves the strict DOM gate, checks 16px
boxes and 22px keyboard halo extents, and runs 128 blank/wrong-size/displaced
negative controls. The archived verifier and its historical captures are
unchanged.

No commit, push, public edit or publication was performed. All new tracked
paths and manifests use repository-relative paths.
