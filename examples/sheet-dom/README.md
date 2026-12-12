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
