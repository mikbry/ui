# WebGPU canvas MenuList keyboard (#601)

This follows the native MenuList work shipped in #738. Opt-in `mikui-web`
`webgpu` canvas now admits a MenuList with an effective enabled row as one
composite Tab stop, including handlerless menus. Empty, all-disabled,
whole-disabled and hidden menus are skipped. DOM and native input paths are
unchanged; DOM MenuList support remains separate work under #601.

Up/Down run the shared core navigation delegate before ancestor ScrollArea
input. They wrap, skip disabled rows, and accept held repeats. Tab/Shift+Tab
and navigation scroll the effective enabled selected row through every
ancestor ScrollArea, using unclipped layout, theme row metrics, and the
existing border-inset, innermost-first scroll loop. Missing, invalid or
disabled raw selections use the same enabled fallback as rendering and
activation. Navigation refreshes layout and content limits before scrolling,
including item growth since the previous frame.

Enter/Space/NumpadEnter reuse the shared `KeyboardActivation` release state
machine. Navigation cancels a held activation. Selection/ordered-item edits,
selected-row disable, whole disable, hide, detach, removal/generation
replacement, kind change, Tab, Escape, pointer input, blur and modal changes
retain cancellation through projection and release validation. Handlers stay
live until release; handlerless release still stores selection. As in the
shared native state machine, edits restored before any observation do not
record a transition history. ConfirmDialog
keeps first priority, and a tree AlertDialog blocks background MenuList input
and arrow scrolling. Modifier/composition filters and canvas Tab exits remain
in place.

## Isolated regression

`crates/web/src/canvas_menu_list_tests.rs` is compiled only into Wasm unit
tests. It exports a small fixture with inert menus, a handlerless menu, a
ten-row MenuList inside nested short ScrollAreas, and a separate 80-row
windowed mode. It provides test-only live edits and state inspection without
adding a production tree-mutation API or changing showcase fixtures.

`crates/web/tests/menu_list_keyboard.mjs` drives that fixture with trusted
WebDriver keys. It checks Tab/Shift+Tab and page exits, enabled fallback,
nested row visibility in both wrap directions, repeat/default prevention,
physical release ownership, cancellation/recovery, live handlers, modal
priority, item growth and windowed eviction/reuse. The existing Toggle
companion uses the same extracted `webgpu_fixture_runner.mjs` and now requests
a real repeat event explicitly. Synthetic composition events only supplement the trusted-key
checks. The existing MenuList pointer and Toggle browser tests remain separate
regressions.

Build the Wasm unit-test binary and generate a browser module (use a
`wasm-bindgen` CLI matching `Cargo.lock`):

```sh
CARGO_BUILD_JOBS=2 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 \
CARGO_INCREMENTAL=0 cargo test --locked -p mikui-web --features webgpu \
  --target wasm32-unknown-unknown --lib --no-run
wasm-bindgen --target web --out-name fixture --out-dir target/menu-keyboard-fixture \
  <mikui_web-unit-test.wasm>
node crates/web/tests/menu_list_keyboard.mjs target/menu-keyboard-fixture
```

The shared runner accepts `CHROMEDRIVER_REMOTE`, `CHROME_BIN`,
`CHROME_EXTRA_ARGS`, and `CHROME_DEBUGGER_ADDRESS` for an existing test browser.
It requires an actual WebGPU adapter and asserts keyboard events are trusted.

## Validation

All Cargo checks used `--locked`, two build jobs, disabled incremental
compilation, and zero local debug symbols in dev/test/release profiles.
The three backend showcases were tested, built and linted separately to
preserve the workspace's one-primary-backend feature contract.

| Check | Result |
| --- | --- |
| Full workspace tests and doctests, excluding only the three separated showcases | Passed |
| Workspace release build and all-target strict Clippy (`-D warnings`) | Passed |
| Console, native and web showcases: separate tests, release builds and strict Clippy | Passed |
| Compatible package all-feature tests; WGPU all-feature test compilation | Passed |
| WGPU bitmap tests/strict Clippy; C and bridge backend feature tests; native showcase bitmap | Passed |
| Strict workspace rustdoc | Passed |
| Wasm canvas all-target strict Clippy; web showcase Wasm release build/strict Clippy | Passed |
| Wasm unit tests | All 148 passed |
| Trusted MenuList keyboard fixture, including both directions across 80 windowed rows | Passed in Chrome 159.0.8154.59 with SwiftShader WebGPU |
| MenuList pointer; Toggle synthetic and trusted keyboard regressions | Passed on the same real WebGPU browser |

Browser validation used an attached, single-process headless Chrome with its
bundled SwiftShader adapter because this host restricted multiprocess browser
launch and hardware GPU access. All keyboard gestures in the new companion
were trusted browser input; repeat uses CDP's real `autoRepeat` flag because
another WebDriver key-down alone did not set it. Composition and pointer
cancellation also have explicit synthetic supplemental checks.
