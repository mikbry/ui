# Local validation

The change is isolated to `generic_dialog`, its separate example/recipe, API
and fixture regressions, PTY harness and Dialog documentation. The only common
Console edits register the module and example in separate nearby sections.
Sheet, alert/confirm, Drawer, retained Checkbox and broad Console focus paths
are unchanged. No dependencies or lockfile changes were needed. No commit,
push or public tracker changes were performed.

Every Cargo test/build/Clippy command used `--locked`, two Cargo build jobs,
incremental compilation off, dev/test debug symbols off and the scoped
`target/generic-dialog-console/native` directory. Backend-pinned showcases
and feature combinations ran in separate invocations. Strict Clippy kept
`-D warnings`; an ignored target-local configuration sets MSRV to the declared
Rust 1.87, with no source lint allowances added.

The initial 73-command matrix passed 72 commands. Passing groups:

- Full workspace all-target tests, build and strict all-target Clippy, excluding
  only the three mutually incompatible backend-pinned showcases; workspace
  doctests also passed. Python remained included in the workspace checks.
- Separate Console, web and native showcase all-target tests/build/strict
  Clippy, including the native bitmap configuration.
- Core, runtime, text, web, Console, vector and vector-WGPU all-feature,
  all-target tests/build/strict Clippy.
- WGPU all-feature test compilation (`--no-run`) and all-target build; bitmap
  all-target tests/build/strict Clippy. GPU-test execution is not claimed.
- Separate C Console/web and bridge none/Console/web/WGPU/WGPU+Slug
  all-target tests/build/strict Clippy.
- Linked Python parity/Console, gamepad and Bevy feature suites, each with
  all-target tests/build/strict Clippy.

The additional WGPU all-feature strict Clippy check fails on three existing
`dead_code` errors: `build_ui_pipeline` (`render/mod.rs:3458`),
`build_image_pipeline` (`render/image.rs:211`) and `build_shadow_pipeline`
(`render/shadow.rs:286`). These unchanged helpers and the same all-feature
failure are already recorded by the existing Console Dropdown validation.
No renderer edits or warning suppressions were introduced. Workspace strict
Clippy and the separate WGPU bitmap strict Clippy pass.

The final workspace and all-feature Console tests/build/strict Clippy are
rerun after the last lifecycle fixes; their exact command logs and results
are in `target/generic-dialog-console/logs/` and `results-final.json`.
The original matrix commands/results are in `results.json` in that directory.

The new regressions cover live focus and exact generations, initially
ineligible programmatic capture, empty panel fallback, Tab wrapping,
ordinary activation without confirmation, typed explicit control reasons,
duplicate/stale/cross-owner/remount requests, nested/foreign topmost routing,
covered removal, reentry key tails, descendant-consumed/modified keys,
shutdown focus validation against the final surviving stack and bounded
grapheme-cell painting through tiny/maximum viewport dimensions. Separate
fixture regressions exercise host action/reentry ordering, foreign dismissal,
covered unmount and disabled/removed/empty/blurred/resize behavior.

## Actual PTY status

**Acceptance remains unproven in this environment.** Python syntax checks pass,
but real PTY allocation fails with `PermissionError: [Errno 1] Operation not
permitted`, both normally and after an escalated execution request. The terminal
runner's own PTY allocation is also denied. No canned transcript or in-process
test is counted as actual terminal evidence.

The seven real-PTY scenarios and reproduction command are ready in the
[README](README.md#verification). Host execution is required to establish
topmost routing, focus restoration, typed reasons, dismissal/reentry and
termios/cursor/focus-reporting restoration with actual terminal bytes. The
harness writes ANSI transcripts and final screens to the requested artifact
directory on a host run, and checks normal, active nested shutdown, deliberate
I/O-error and panic exits plus fresh state on the same PTY.
