# Local validation

## Nested Dropdown

The Console example passed all ten Rust tests and all five real PTY
scenarios on Apple Silicon macOS. The nested scenario sent terminal escape
sequences to the built example and checked:

- Arrow, Enter and Space navigation and leaf activation, disabled-row
  skipping, child-first Escape, and return to the View row with Left.
- Separate root and View action identities, with a single dispatch on
  leaf activation and focus restored to the prior host control.
- Live resize between side-by-side and compact layouts, preservation of the
  current child highlight, and dismissal below 28×9 without reopening.
- Tab and terminal focus-loss dismissal, idle silence with View open, and
  terminal restoration after exit. The existing scenarios also verify
  reentry and terminal restoration after a deliberate error.

## Original flat Dropdown

Base: `4d0fd3f2` (native WGPU Dropdown #789), 2026-12-13. No AGENTS.md was
present in the worktree or inspected ancestor locations. This change stays
in the Console example, its tests and documentation; MenuList is unchanged.
No commit, push or public tracker edit was performed.

macOS / Apple Silicon, Rust 1.100.1. Every Cargo test/build/Clippy command
used `--locked`, at most two Cargo build jobs, incremental compilation off,
and dev/test/release debug symbols off. Validation used a worktree-scoped
cache seeded from compatible cached artifacts. Native and WASM artifacts
remain separated by target; backend-pinned showcases ran in separate
invocations to preserve the bridge's one-backend invariant.

Strict Clippy retained `-D warnings`. An ignored local `clippy.toml` set
`msrv = "1.87"`, matching the workspace's declared minimum and avoiding
suggestions for newer standard-library APIs. No source lint allowance was
added. Full command lines, individual logs and machine-readable results are
under the ignored `target/dropdown-console/` directory.

Passing checks:

- Workspace all-target tests, build, strict all-target Clippy, release build,
  doctests, and documentation with `RUSTDOCFLAGS="-D warnings"`.
- Console, web and native showcases: separate all-target tests/build/strict
  Clippy, plus the native bitmap configuration.
- Core, runtime, text, web, Console, vector and vector-WGPU: package-specific
  all-feature/all-target tests/build/strict Clippy.
- WGPU all-feature test compilation (`--no-run`); bitmap all-target
  tests/build/strict Clippy. GPU-test execution is not claimed.
- C console/web and bridge none/console/web/WGPU/WGPU+Slug: separate
  all-target tests/build/strict Clippy.
- Linked Python parity/console, gamepad and Bevy feature suites:
  all-target tests/build/strict Clippy.
- Atoms, text, vector showcase, host embedding and native Dropdown: both
  Slug and bitmap all-target tests/build/strict Clippy.
- WASM bitmap WGPU, web WebGPU, web showcase and DOM Dropdown: library
  builds and strict Clippy with the installed rustup WASM target.
- All eight Console Dropdown regressions, including disabled navigation,
  selection, actual prior host focus (including absence), Escape/Tab/blur,
  modifier/release/repeat guards, deferred reentrant opening, independent
  owners, covered-owner routing/cleanup and emitted cell bounds through
  zero/tiny/maximum terminal dimensions.
- Final formatting, Python syntax, and tracked/new-file whitespace checks.

The initial formatting check was corrected and the final check passed.
The additional `cargo clippy --locked -p mikui-graphics --all-features
--all-targets -- -D warnings` check fails on the same three existing
`dead_code` errors recorded by #789: `build_ui_pipeline`
(`render/mod.rs:3454`), `build_image_pipeline` (`render/image.rs:211`), and
`build_shadow_pipeline` (`render/shadow.rs:286`). These unchanged helpers
are used only by GPU tests; enabling `gpu-tests` removes their ordinary
library allowances. No unrelated renderer fix or suppression was added.

## Real terminal validation

The independent macOS host rerun passed all four PTY scenarios against
the final recipe and harness sources.

- Selection and restoration of the prior host focus.
- Dismissal, disabled-trigger and disabled-row input, and silence while idle
  with the menu open or closed.
- Action reentry, viewport resize, and fresh state with a reused PTY.
- Deliberate I/O error and restoration of raw mode, cursor, and focus reporting.

The initial agent sandbox denied PTY allocation. The host rerun executed
the actual compiled binary in a PTY. The [README](README.md#verification)
contains the reproduction commands. Menu nesting and any remaining backend
projections stay open under #597.
