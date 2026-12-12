# Selectable DOM contrast palette — #204

The [multi-mount fix round](multi-mount-fix.md) records the follow-up to PR #750
at head `8a0f0c646477d32e06d5d495214c48fa1c9ca25e`, including shared live-document
preferences, both reporter regressions and fresh validation. The original
palette measurements below remain the baseline styling evidence.

## Result and boundary

Measured on 2026-12-12 from public base
`9419e3da74da7a96662eeca239b4153656659fc8`, after the [#707 audit](https://github.com/mikbry/ui/pull/707)
and [#729 forced-colors selection fix](https://github.com/mikbry/ui/pull/729).
This implements one reversible **application-level DOM** palette using
`WebApp`, its saved theme preferences and the existing CSS token vocabulary.
It does not modify shared semantics/accessibility projection, native adapters,
WGPU/console themes, or shadcn parity fixtures. The pending
[#741 native projection](https://github.com/mikbry/ui/pull/741) remains independent.

`WebApp::set_contrast_mode(High)` selects the optional
[`HIGH_CONTRAST_CSS`](../../../crates/web/high-contrast.css) recipe; `Standard`
restores the selected light/dark and accent choices. Missing/corrupt preferences
start in Standard. The independent `mikui-contrast-mode` preference survives
reload; blocked browser storage still permits in-memory switching. Existing
`styles.css` and theme defaults are unchanged. Applications explicitly install
both recipes and their own Button variant CSS; the renderer installs none.
See the [public integration recipe](../../../crates/web/README.md#selectable-application-contrast-204).

The palette intent is **at least 7:1 text** and **3:1 boundaries/focus** for
this measured control inventory. Black surfaces and fully opaque foregrounds,
borders and focus avoid backdrop-dependent alpha. The ordinary dark input's
30% fill is replaced with opaque black. Disabled controls retain native disabled
behavior and use legible gray text, an opaque dark surface, and a dashed border
for Button/TextField. Selected disabled segments retain an underline. Keyboard
focus uses a solid yellow outline separate from the pink invalid border.
Browser forced-color adjustment remains enabled.

## Visible rendered proof

Real toolkit Card, Button, TextField and SegmentedSelect controls, mounted
through the ordinary DOM backend. The visible toggle calls the Rust `WebApp`
setter and exposes its state with `aria-pressed`. These are browser screenshots,
not generated illustrations or hand-drawn component approximations.

Standard light:

![Standard light application](light-1-standard.png)

Selected high contrast, with keyboard focus and text selection in the invalid field:

![Selected high-contrast palette](light-1-high.png)

Also retained: [standard dark](dark-1-standard.png),
[high contrast over dark preference](dark-1-high.png),
[2× host zoom](light-2-high.png), [hover](light-1-hover.png),
[pressed](light-1-pressed.png) and [changed selection](light-1-selected.png).

## Measured states and colors

Chromium headless **159.0.8154.59**, macOS arm64; actual viewport 1280×1050,
DPR 1. Host CSS zoom 1, 1.5 and 2. Fifty snapshots cover both stored light/dark
modes, standard → high → standard, plus reload and emulated forced colors.
For each mode/zoom case the probe tests idle, hover, pressed, keyboard Button
focus, keyboard invalid-field focus/text selection, selected segment, and
restoration. Font family and every inventoried control's rectangle remain
identical across the contrast toggle at the same zoom.

Ratios below use WCAG relative luminance of the browser-resolved opaque sRGB
colors. They describe full-coverage foregrounds, not antialiased glyph-edge
pixels. Screenshot decoding independently verifies actual black Card/input
paint, dark disabled-input paint, Button state fills, and yellow focus-outline
pixels at each zoom. It also finds painted yellow text-selection pixels inside
the focused input, away from its outline. All pixel comparisons passed.

| Measured content/state | Foreground / actual fill | Ratio |
| --- | --- | ---: |
| Card text, normal and invalid field text, unselected segment | `#fff` / `#000` | 21.00:1 |
| Muted supporting text and field placeholder | `#ddd` / `#000` | 15.46:1 |
| Primary idle/pressed text, selected segment, text selection | `#000` / `#ff0` | 19.56:1 |
| Enabled Button hover text | `#fff` / `#202020` | 16.29:1 |
| Disabled Button, field and selected segment text | `#ddd` / `#202020` | 12.00:1 |
| Card/control boundary against adjacent black surface | `#aaa` / `#000` | 9.04:1 |
| Invalid field border against black surface | `#ff9a9a` / `#000` | 10.34:1 |
| Keyboard outline against adjacent black surface | `#ff0` / `#000` | 19.56:1 |

The disabled boundary also contrasts 7.01:1 with its own `#202020` fill.
Primary yellow fills contrast 19.56:1 with the adjacent black surface. Selection
and focus are independently visible. Trusted CDP pointer/keyboard input drives
the toggle and actual callbacks; native disabled Button activation stays blocked
and keyboard traversal skips disabled controls. Selecting either enabled segment
moves the existing `aria-checked` state and visible fill together. Browser AX
inspection records control names, disabled/invalid/checked states; it is not a
hardware screen-reader listening session.

Removing only the optional palette stylesheet while still selecting High is a
negative control: the same rendered-palette assertion fails. Thus a class or
stored preference alone does not count as success. Reload restores High, and
returning to Standard restores the exact prior computed foreground, fill,
border, opacity and font for every inventoried element. Separate Wasm tests
also change light/dark and accent choices while High is selected and verify
those choices after restoring Standard, plus malformed and denied storage.

Forced-colors emulation with High active preserves UA color adjustment and
#729's selected-segment underline. This emulation is a compatibility check,
not a claim that the authored RGB palette survives forced colors or that all
Windows high-contrast controls were tested.

## Scale scope

There is no DOM `WebApp::set_ui_scale` API. The browser evidence exercises the
host's actually applied CSS zoom: rendered rectangles and input hit coordinates
grow together, selection and keyboard focus remain reachable, and the same
contrast pairs pass at 1×/1.5×/2×. This is **not** a substitute for #179's
native combined OS/UI-scale contract.

The full native workspace and bitmap-lane suites execute the existing
`set_ui_scale_*`, logical viewport, redraw and scaled hit-testing regressions,
including a physical-coordinate hit test after `set_ui_scale(2.0)`. They pass
unchanged. No native high-contrast palette is implemented or claimed, and no
new native scale acceptance bar is introduced.

## Reproduction and retained data

From the repository root:

```sh
wasm-pack build examples/web-recipe-smoke --target web --out-dir ../../target/contrast-pkg --dev -- --locked
node examples/web-recipe-smoke/check-contrast.mjs
```

Set `CHROME_BIN` for another Chromium binary. This host used the official
[Chrome for Testing distribution](https://googlechromelabs.github.io/chrome-for-testing/)
with `CHROME_EXTRA_ARGS="--single-process --in-process-gpu --no-sandbox"` because
the host tool environment restricts macOS multiprocess bootstrap and installed
application frameworks. The real browser still renders the DOM and handles
trusted CDP input. It uses no npm dependency and sends no application data to a
remote browser. A loopback server and temporary profile are closed on completion.

The full generated measurements and all 14 screenshots are under
`target/contrast-probe`. A compact [measurement record](measurements.json), eight
selected captures, and [source hashes](source-sha256.json) are retained here.
The measurement record includes computed ratios, screenshot pixel samples,
selection pixel counts, viewport/zoom and the negative-control result.

## Local validation

The final validation manifest lists exact commands and exit statuses in
[validation.json](validation.json). All commands use locked dependencies where
Cargo supports them. Aggregate commands exclude `console-showcase`,
`web-showcase`, `native-showcase` and `mikui-py`; each is tested, built and
strictly linted separately to avoid unifying mutually exclusive primary backends.

- Workspace tests including doctests, workspace build, strict all-target Clippy,
  formatting, and strict no-dependency rustdoc.
- Separate test/build/strict all-target Clippy for all three backend-pinned
  showcases and default Python bindings; native-showcase's bitmap mode also
  tested/built/linted separately.
- Feature tests: core/runtime/text/web/console/vector crates with all compatible
  features; WGPU default and bitmap; C console/web; bridge no backend,
  console, web, WGPU bitmap and WGPU Slug. WGPU all-features is compile-only
  (`--no-run`): its GPU suite requires the separate Vulkan/Lavapipe gate.
- Wasm DOM and WebGPU library builds/strict Clippy, web-showcase Wasm build/lint,
  plus strict Wasm **all-target** Clippy for the DOM backend and this fixture.
- **144 real-browser Wasm DOM tests passed**, including both new contrast tests
  and existing default-theme regressions. **Seven Node Wasm tests passed** in
  their intended windowless environment. Existing ignored doctests remain ignored.
- The standalone Chromium palette probe passed all 50 states, screenshot pixels,
  zoom and restoration checks, forced-color compatibility and negative control.

For Wasm, `WASM_BINDGEN_TEST_ONLY_WEB=1` runs the browser-marked integration suites;
windowless library tests run separately under Node. This restricted host used
an explicitly started local ChromeDriver attached to managed headless test tabs,
avoiding the driver's blocked system temporary-directory and process-kill paths.
Those setup details are harness constraints, not product changes. Host Cargo
logs contain an existing unused-workspace-dependency warning for `ratatui`;
strict source Clippy still exits zero.

## Acceptance still open

This advances [#204](https://github.com/mikbry/ui/issues/204)'s selectable palette
acceptance for the named DOM inventory. It does not certify every component or
P0 screen. Descendant token overrides, consumer Button variants, arbitrary
opacity/transforms, textured/translucent backdrops, other controls (including
Textarea despite its reusable recipe rules), and WGPU/console palettes need
separate evidence. Automatic OS preference following and a plain-font toggle
are not added.

No physical VoiceOver navigation/listening, Windows/NVDA, Linux/AT-SPI, native
platform attachment, all-P0-screen inventory, live Retina, or cross-backend
palette/scale rendering acceptance is established. Keep hardware screen-reader
acceptance and native integration open in [#605](https://github.com/mikbry/ui/issues/605),
and keep #204 open for its remaining screen-reader/plain-font requirements.
