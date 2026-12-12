# Local validation

Environment: Apple M4 Max, macOS, Rust 1.100.1, two Cargo jobs, incremental
compilation disabled, dev/test/release debug symbols disabled. Artifacts reuse
this worktree's established native-cache convention:
`mikui-preflight-cache/native-targets/8472b53a70b58443`.

All Cargo test/build/Clippy commands use `--locked`. The backend-pinned
showcases run separately to respect the bridge's one-backend invariant.

Strict Clippy retains `-D warnings`. With Rust 1.100, the untouched
`crates/wgpu/src/render/capture.rs:375` triggers
`clippy::chunks_exact_to_as_chunks`: its suggested API requires Rust 1.88,
while the workspace declares Rust 1.87. Validation sets `CLIPPY_CONF_DIR` to
a private directory containing `clippy.toml` with `msrv = "1.87"`, matching
that declared minimum. No lint allowance or shared-source edit is used.

The additional `cargo clippy --locked -p mikui-wgpu --all-features
--all-targets -- -D warnings` check fails on three existing `dead_code`
errors: `build_ui_pipeline` (`render/mod.rs:3454`), `build_image_pipeline`
(`render/image.rs:211`), and `build_shadow_pipeline`
(`render/shadow.rs:286`). These helpers are used only by GPU tests; enabling
`gpu-tests` removes their existing allowances in the ordinary library build.
The affected renderer files are unchanged. The CI-style all-feature
`cargo test --locked -p mikui-wgpu --all-features --no-run` check passed.
No suppression was added for this failure.

Direct UI automation was attempted against the interactive executable, but
the local CUA runtime could not read its package configuration due to file
permissions. Trusted OS key/click injection therefore remains unverified.
The separately passing input proof uses owned AppKit NSEvent objects.

Completed on 2026-12-12: 110 checks passed, with the single additional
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
