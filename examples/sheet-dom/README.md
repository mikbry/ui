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
The existing Mikui geometry, chrome and host focus CSS remain unchanged.
Only the archived upstream theme variables and body colors are applied at
measurement time to exercise both themes with the same palette.

```sh
# Use the Cargo environment above, including the two-job/no-debug limits.
npm ci --prefix examples/sheet-dom/reference
node examples/sheet-dom/reference/build.mjs
wasm-pack build examples/sheet-dom --target web --dev --no-opt --out-dir ../../target/sheet-dom-pkg -- --locked
node examples/sheet-dom/check.mjs
node examples/sheet-dom/check.mjs --parity
```

The comparison covers left/right, light/dark, 800×600 and 360×480 at DPR 1.
It measures viewport/panel/Close/title rectangles, overflow and actual wheel
scrolling, computed colors/borders/padding/focus treatment, and screenshot
samples of panel, scrim, inner border and the focused Close ring. Trusted Tab
and Shift+Tab check both complete focus cycles, Enter opens/reopens, Escape
and pointer Close dismiss and restore the opener. It checks named modal AX,
background exclusion, identical panel labels and trusted input records.
Placement, dimensions and interactions are asserted; visual differences are
reported, without a pixel-equality gate or changes to the production design.
Screenshots are taken after the reference's opening animation settles.

Evidence is written to `target/sheet-parity/`: `report.json`, full screenshots
and Close crops. The report stays `RUNNING` unless all cases and browser-error
checks pass. See the [measured report](../../docs/reports/sheet-276/README.md)
and [reference provenance](reference/README.md). With `--serve`, `/reference?side=left`
and `/reference?side=right` expose the compiled reference for manual inspection.
