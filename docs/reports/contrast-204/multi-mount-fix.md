# PR #750: shared contrast preference

Every `WebApp` in a live document now references one contrast selection. The
first app initializes it from storage, defaulting to Standard for missing,
unknown or unreadable values. Later apps use the current value, including
after every app is dropped. Neither the body class nor a later storage read
replaces that value. Mounting, theme-mode changes and accent changes apply and
save the active contrast preference. Storage remains best-effort; constructor
and mount do not save defaults. A new document reads persisted preferences
again. High and Standard remain reversible.

The existing Chrome fixture now creates a second real `WebApp` at its own root.
It checks A and B constructed in Standard, A selecting High, then independently
B mounting or B selecting Dark. Each sequence checks the body, both getters,
storage and a real reload. It also checks accent changes, reversal/reload,
missing/corrupt/explicit saved values, stale storage, inaccessible/absent
storage, failed reads/writes, and recovery with both default and explicit values.
The Wasm regression additionally drops every app while storage is denied and
verifies that a new app still observes High.

The original palette, painted pixels, light/dark × 1/1.5/2 host zoom,
pointer/keyboard interaction, selection, restoration, and forced-colors checks
still run. CSS, shared DOM/live-text rendering and worker recipes are unchanged.

Validation uses **two Cargo jobs**, locked dependencies, and separate
backend-pinned showcases/Python bindings. The [historical validation
record](../measurement-history.md) lists all 48 successful
workspace/showcase/feature/Wasm test, build, strict Clippy and rustdoc commands.
The browser-marked Wasm suites passed **144 tests** and the windowless Node
suite passed **7**. The Chrome palette/multi-mount probe passed using the same
cached real Chrome-for-Testing fixture. Rebuilding the original-head `app.rs`
against the new fixture reproduced both failures independently: mounting B
removed the body selection, and B's Dark setter persisted `standard` over
`high`. Final source was restored exactly before the successful browser runs.

The full 98-state fixture passed with Chrome for Testing 159.0.8154.59
and independently with the installed Chrome 158.0.8127.108 on macOS,
both in headless mode. The same fixture checked the served HTML, CSS and
Wasm through CDP pointer, keyboard, reload and pixel assertions. Local
browser logs are under `target/contrast-fix-validation/`.

Reproduce the fixture with:

```sh
CARGO_BUILD_JOBS=2 wasm-pack build examples/web-recipe-smoke --target web --out-dir ../../target/contrast-pkg --dev -- --locked
node examples/web-recipe-smoke/check-contrast.mjs
# Keep the actual fixture available for an interactive host-browser check:
node examples/web-recipe-smoke/check-contrast.mjs --serve
```

Set `CHROME_BIN` and `CHROME_EXTRA_ARGS` for a test Chrome executable. For a
prebuilt negative-control package, `CONTRAST_PKG_DIR` overrides the fixture's
Wasm package directory. The negative-control package and all transient browser
profiles are under ignored `target/`.
