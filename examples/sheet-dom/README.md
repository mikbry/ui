# Owned DOM Sheet

A Sheet-only public recipe for #583 using `mikui_web::sheet::WebSheet` and
ordinary editable DOM content. See [the Sheet contract](../../docs/sheet.md)
for the three entry points, SSR/input scope, lifecycle and acceptance matrix.

From the repository root:

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
wasm-pack build examples/sheet-dom --target web --dev --out-dir ../../target/sheet-dom-pkg -- --locked
node examples/sheet-dom/check.mjs
```

Requires the Rust WASM target, matching wasm-bindgen/wasm-pack, Node 22+ and
Chrome. `CHROME_BIN` overrides the executable; `CHROME_EXTRA_ARGS` supplies
optional launch flags. `node examples/sheet-dom/check.mjs --serve` serves the
manual fixture on loopback. Keep the Rust owners alive while mounted.

The checker exercises trusted pointer/keyboard input, all four edges, named
modal accessibility, background inertness, Tab/Shift+Tab wrap, outside press
without click-through, Escape and Close, focus restore, disabled/absent/removed
triggers, small viewport clamping/scroll, reopen and drop/listener/ARIA cleanup.
Generated evidence stays under `target/sheet-dom-browser/`.
Traversal checks compare a plain native dialog with Sheet using trusted Tab
and Shift+Tab: summaries, editing hosts/inheritance, nested explicit stops,
disabled fieldsets, hidden/inert targets and positive tabindex order/ties.

## Bounded shadcn comparison (#276, after #767)

The optional comparison reuses this WASM recipe and the browser launch/server
in `check.mjs`. It does not import or modify the shared Checkbox parity harness.
It mounts the actual pinned public shadcn Sheet in a separate page with identical
panel labels, Name/Ada input, action, disabled button and 1000px content.
The comparison now opts into the horizontal responsive host presentation
described below. The default public `WebSheet` and the original fixture URL
keep their fixed extents, text Close and host focus outline. Archived upstream
theme variables and body colors give both panes the same palette.

```sh
# Use the Cargo environment above, including the two-job/no-debug limits.
npm ci --prefix examples/sheet-dom/reference
node examples/sheet-dom/reference/build.mjs
wasm-pack build examples/sheet-dom --target web --dev --no-opt --out-dir ../../target/sheet-dom-pkg -- --locked
node examples/sheet-dom/check.mjs
node examples/sheet-dom/check.mjs --responsive
node examples/sheet-dom/check.mjs --parity
```

The comparison covers left/right, light/dark, 800×600 and 360×480 at DPR 1.
It measures viewport/panel/Close/title rectangles, overflow and actual wheel
scrolling, computed colors/borders/padding/focus treatment, and screenshot
samples of panel, scrim, inner border and the focused Close ring. Trusted Tab
and Shift+Tab check both complete focus cycles, Enter opens/reopens, Escape
and pointer Close dismiss and restore the opener. It checks named modal AX,
background exclusion, identical panel labels and trusted input records.
Placement, paired panel/Close dimensions, colors and the complete keyboard
focused Close crop are asserted. Enter and Space activate Close and restore
the opener; open instances resize across 639/640px, 511/512px and 240px.
Panel and tall-host body scrolling are measured separately. Other visual
differences remain reported without a whole-panel pixel-equality claim.
Screenshots are taken after the reference's opening animation settles.

Evidence is written to `target/sheet-parity/`: `report.json`, full screenshots
and Close crops. The report stays `RUNNING` unless all cases and browser-error
checks pass. See the [measured report](../../docs/reports/sheet-276/README.md)
and [reference provenance](reference/README.md). With `--serve`, `/reference?side=left`
and `/reference?side=right` expose the compiled reference for manual inspection.

## Responsive horizontal host presentation

Open `/?presentation=responsive` with `--serve` to opt in. Left/right panels
use 75% of the layout viewport, capped at 384px at viewport widths of 640px
and above, matching the pinned Sheet. The host calls `WebSheet::set_extent`
initially and on resize; it retains/removes its resize listener with the
owners. `set_extent` uses the existing headless extent validation/clamping and
refreshes the open overlay bounds without an open/close transition.

The optional presentation gives the same owned native Close button a 16px
X icon, a visually hidden “Close” name, 16px top/right offsets, the themed
2px keyboard focus ring with a 2px background offset, and the reference's
single inner-edge border. Close stays first in DOM/focus order. The panel
keeps its 24px content padding and `overflow:auto`; body scrolling stays host
owned. Top/bottom, disabled/absent examples and public defaults are unchanged.

See the [follow-up measurements and validation](../../docs/reports/sheet-276/responsive/README.md).

### Hermetic full Chrome delivery

`--inline-resources` is an explicit alternate delivery mode for environments
that cannot navigate loopback HTTP. It loads the fixture's actual HTML/CSS,
compiled reference bundle and compiled Rust WASM using data URLs. Only loader
URLs/WASM initialization change; markup, styles and interaction cases are the
same. The query stays available to both fixtures. This requires the built
reference even for the semantic smoke. Reports identify delivery, browser
product, binary SHA-256 and launch flags; there is no automatic browser fallback.

The recorded full Chrome for Testing run used this mode, single-process input
and compositor operation, and disabled vsync/site isolation. A separate
full Chrome 158 multiprocess run passed all cases over loopback HTTP.

```sh
mkdir -p target/tmp
export MAC_CHROMIUM_TMPDIR="$PWD/target/tmp"
# Set CHROME_BIN to a full Chrome executable, not chrome-headless-shell.
export CHROME_EXTRA_ARGS='--no-sandbox --single-process --in-process-gpu --disable-gpu-vsync --disable-frame-rate-limit --disable-site-isolation-trials'
node examples/sheet-dom/check.mjs --inline-resources
node examples/sheet-dom/check.mjs --responsive --inline-resources
node examples/sheet-dom/check.mjs --parity --inline-resources
```
