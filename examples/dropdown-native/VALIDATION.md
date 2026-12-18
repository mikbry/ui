# Local validation

Environment: Apple M4 Max, macOS, Rust 1.100.1, two Cargo jobs, incremental
compilation disabled, dev/test/release debug symbols disabled. Artifacts reuse
this worktree's established native-cache convention:
`mikui-preflight-cache/native-targets/8472b53a70b58443`.

All Cargo test/build/Clippy commands use `--locked`. The backend-pinned
showcases run separately to respect the bridge's one-backend invariant.

Strict Clippy retains `-D warnings`. With Rust 1.100, the untouched
`crates/graphics/src/render/capture.rs:375` triggers
`clippy::chunks_exact_to_as_chunks`: its suggested API requires Rust 1.88,
while the workspace declares Rust 1.87. Validation sets `CLIPPY_CONF_DIR` to
a private directory containing `clippy.toml` with `msrv = "1.87"`, matching
that declared minimum. No lint allowance or shared-source edit is used.

The additional `cargo clippy --locked -p mikui-graphics --all-features
--all-targets -- -D warnings` check fails on three existing `dead_code`
errors: `build_ui_pipeline` (`render/mod.rs:3454`), `build_image_pipeline`
(`render/image.rs:211`), and `build_shadow_pipeline`
(`render/shadow.rs:286`). These helpers are used only by GPU tests; enabling
`gpu-tests` removes their existing allowances in the ordinary library build.
The affected renderer files are unchanged. The CI-style all-feature
`cargo test --locked -p mikui-graphics --all-features --no-run` check passed.
No suppression was added for this failure.

Direct UI automation was attempted against the interactive executable, but
the local CUA runtime could not read its package configuration due to file
permissions. Trusted OS key/click injection therefore remains unverified.
The separately passing input proof uses owned AppKit NSEvent objects.

Initial validation on 2026-12-12: 110 checks passed, with the single additional
WGPU `gpu-tests` strict-Clippy failure described above. Passing checks:

- Workspace all-target tests/build/strict Clippy, doctests, and documentation
  with `RUSTDOCFLAGS="-D warnings"`.
- Console, web, and native showcases separately; native bitmap opt-out.
- Core/runtime/text/web/console/vector/vector-WGPU all-feature suites.
- WGPU all-feature test compilation and bitmap tests/build/strict Clippy.
- C web/console and bridge none/web/console/WGPU/WGPU+Slug feature suites.
- Default Python in the workspace plus linked Python parity tests/build/Clippy.
- Gamepad and Bevy feature suites; Slug and bitmap atoms/text/vector/host examples.
- Dropdown Slug and bitmap: all 11 regressions, all-target builds, strict Clippy.
- Dropdown Metal acceptance in both modes: Apple M4 Max, three owned AppKit
  windows per mode, real pixel readback, trigger focus-ring pixels, disabled
  rows, highlight movement, panel removal, flipped placement, and teardown.
- WASM bitmap WGPU and web WebGPU library builds/strict Clippy.
- Formatting and `git diff --check`.

The interactive surface smoke also passed three normal MSAA redraws.
GPU tests whose upstream harness requires Vulkan/Lavapipe were compiled;
the recipe's explicit acceptance binary performed the actual Metal work.

The commands above reproduce the recorded local checks and capture the
terminal and Metal results in the caller's chosen output directory.

## Review fix round

Base: `c2d72a7c7890782e9b2d064f3b41c8e3202e0262` (PR #789).
Before the fixes, fresh locked library tests in both Slug and bitmap modes
failed the arrow-then-Tab and missing-release-after-blur regressions
(12 passed, 2 failed per mode). The fixes synchronize the router when opening
or navigating a menu and reset held identities on blur. Repeat verdicts stay
claimed until release or a fresh press.

The recipe now has 15 behavioral regressions, including forward/backward Tab
after arrow movement, pointer-open focus and repeated arrows, missing Enter
and Space releases across blur, repeated/duplicate presses, and physical
activation identities with no logical content. The owned-AppKit-object
acceptance also checks arrow-then-Tab and the missing-release/repeat sequences
in each of its three windows per mode.

The recipe has no composition target. Neither physical input nor IME
composition is established by these checks. Existing host IME routing is
unchanged; no preedit, commit, or candidate-window behavior is claimed.

Fresh logs and command results are retained locally under
`target/dropdown-native-merged/fix-round/`; the initial evidence remains in
its parent directory. The same compatible target cache, two-job limit,
disabled incremental compilation/debug symbols, locked Cargo commands,
separate showcase invocations, and MSRV Clippy configuration apply.

Fresh rerun completed on 2026-12-13: all 110 matrix checks passed, including
all 15 recipe regressions, builds, strict Clippy, and Metal/AppKit acceptance
in both lanes. The additional normal-window smoke passed three MSAA redraws;
final formatting and diff checks also passed. The additional WGPU all-feature
strict Clippy recheck reproduced exactly the same three existing `dead_code`
errors listed above. No renderer changes or lint suppressions were added.

The first WASM attempt used the Homebrew compiler, which lacked the WASM
standard library (`E0463`). Both WASM builds and strict Clippy checks then
passed using the installed rustup toolchain and target, with the same Rust
1.100.1 compiler version. Both attempts remain in the local evidence.

## Nested Dropdown

Run the grouped showcase's Dropdown selector with `--window-smoke` for
three presented surface frames in each text mode. The count advances after a
successful surface submission and present.

```sh
cargo run --locked -p native-showcase -- --component=dropdown --window-smoke
cargo run --locked -p native-showcase --no-default-features --features wgpu -- --component=dropdown --window-smoke
```

The existing acceptance binary now also checks opening and dismissing
the child with owned AppKit key objects, selecting a child leaf using
owned pointer objects, and reading back child chrome, label, and highlight
pixels. Its Slug run compares the same scene with bitmap text to verify
that the Slug font is actually selected.

The resize regression models `RedrawRequested` updating the app's viewport
before `Resized` arrives. With the old host behavior the pending release
confirmed the armed child leaf at its previous position. The updated host
rebuilds the dropdown at the new viewport before the release, keeps the child
open, and accepts a fresh click on the moved row across a same-size redraw.

### PR #1029 resize and presentation verification

Base: `e0dd40153b85d7fc1522bea9c1641e3188475e63`. On 2026-12-14, the new
resize regression failed against the original event handling by returning
the stale child action. The fixed Slug and bitmap recipe suites each passed
25 tests, including the resize regression and the zero-frame exit check.

Locked workspace all-target tests, doctests, builds, and strict Clippy
passed with the backend-pinned showcases run separately. The all-target
tests passed on the host, including the WGPU presentation-counter regression
and the existing AppKit titlebar and vibrancy tests. Cargo emitted existing
unused-dependency manifest warnings.

Both Metal readback commands reported `AdapterUnavailable` in the sandbox.
Both grouped window commands stalled during AppKit startup with notification
and XPC connection errors and were stopped. Approval requests to rerun
outside the sandbox failed. Successful Metal readback and native window
presents for this revision still require a GUI-enabled Metal session.
