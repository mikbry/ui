# Owned DOM Dialog and Drawer (#597, #583)

`mikui_web::dialog::WebDialog` projects the shared headless Dialog policy shipped
in #816 into a native modal `<dialog>`. This focused host shows arbitrary content,
explicit Cancel/Confirm, nested opening, close reasons and synchronous reentry.
The existing Sheet, Date Picker, AlertDialog and shared renderer keep their APIs
and default styles. Native and Console Generic Dialog remain separate work.

Pass one shared `WebDialogLayer` per document, its host `OverlayStack` and a DOM
identity callback. The callback returns an existing host NodeId when registered,
otherwise a new generational identity disjoint from all surrounding overlay IDs.
The example uses a reserved monotonic range. Keep owners alive while mounted;
content is transferred and detached on Drop. Call `open_from` for the actual
opener, or `open` to capture current focus. `generation` plus `request_close`
rejects stale asynchronous work. Close notifications run after state/focus commit
and may reopen; callbacks should capture owners weakly. See [the full contract](../../docs/dialog.md#bounded-owned-dom-projection).

Build from repository root with the installed Rust WASM target and lockfile-matched
wasm-bindgen 0.2.130:

```sh
export CARGO_TARGET_DIR="$PWD/target/dialog-dom-build"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
cargo build --locked -p dialog-dom --target wasm32-unknown-unknown
wasm-bindgen "$CARGO_TARGET_DIR/wasm32-unknown-unknown/debug/dialog_dom.wasm" --target web --out-dir target/dialog-dom-pkg --out-name dialog_dom
node examples/dialog-dom/check.mjs
```

If the active system compiler lacks WASM std, use the installed rustup compiler
(`PATH="$HOME/.cargo/bin:$PATH"`) for that build. Alternatively use `wasm-pack build
examples/dialog-dom --target web --dev --out-dir ../../target/dialog-dom-pkg -- --locked`
with an absolute scoped target directory. Node 22+ and Chrome are needed for checks;
there are no npm dependencies. `CHROME_BIN`/`CHROME_EXTRA_ARGS` override the browser.
`node examples/dialog-dom/check.mjs --serve` prints a manual loopback URL.

The harness launches a temporary headless Chrome profile, serves only allowlisted
fixture resources and generated WASM, uses bounded readiness/CDP timeouts and
cleans up browser/socket/server on failure. Native keyboard and pointer interaction
assertions use trusted CDP input; deliberate host API/mutation checks are separate.
It checks Tab boundaries, modal isolation, headings/descriptions in Chrome AX,
Escape/editor/held-key transitions, backdrop gesture ownership, explicit reasons,
actual and invalidated openers, topmost foreign overlays, controlled reentry and
stale generations, live focus repair, empty fallback, viewport bounds and teardown.
Fixture-only listener and observer accounting verifies registration removal,
including retained old DOM. Local report, failure details and screenshot live in
`target/dialog-dom-browser/`. [Validation evidence](../../docs/reports/dialog-dom-597/README.md).

The same Chrome runner covers `mikui_web::drawer::WebDrawer` with the owned
Dialog in one layer. It checks accessible naming, focus entry and wraparound,
explicit and Escape dismissal, mixed-modal stacking and focus restoration,
all four edges, resize, grip-only pointer capture, inward and outward release,
transient coverage and reopen cancellation, and owned teardown. See the
[Drawer API and gesture contract](../../docs/drawer.md#dom-projection).
