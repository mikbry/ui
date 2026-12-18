# Local validation

The validation used base `26e63f8a` (Console Dropdown #800) on December 13, 2026.
The recipe, its registration, tests and documentation are scoped to Console.

macOS / Apple Silicon, Rust 1.100.1. Cargo checks use `--locked`, two build
jobs, incremental compilation off and dev/test/release debug symbols off.
A worktree-scoped native cache was seeded with compatible cached artifacts;
WASM uses its own cache and the installed rustup stable toolchain consistently.
Backend-pinned showcases run in separate invocations to preserve the bridge's
one-backend invariant. Strict Clippy retains `-D warnings`; an ignored local
configuration pins Clippy's
MSRV to the workspace's declared Rust 1.87. No source allowance was added.
Full commands, per-check logs and JSON results are retained under the ignored
`target/toast-console/` directory.

## Code and feature checks

The ten final Console Toast regressions pass, including nested host action
reentry, stale IDs, absolute/batched deadlines, capacity eviction, read/compact
semantics, prior host stops, original-survivor cursor recovery, terminal blur,
viewport suspension, observation silence, independent owners and sanitized,
grapheme/cell-bounded output through zero/tiny/maximum sizes and output errors.

The additional `mikui-graphics --all-features --all-targets` strict Clippy check
fails on three existing `dead_code` errors: `build_ui_pipeline`
(`render/mod.rs:3458`), `build_image_pipeline` (`render/image.rs:211`) and
`build_shadow_pipeline` (`render/shadow.rs:286`). The same failures were
recorded by #800. These helpers are unchanged; no renderer fix or suppression
was added. All-feature test compilation passes; GPU-test execution is not
claimed.

Of the 117 matrix checks, all pass except that existing WGPU all-feature
Clippy check. Passing checks include:

- Workspace all-target tests/build/strict Clippy, release build, doctests and
  documentation with `RUSTDOCFLAGS="-D warnings"`. Aggregate invocations
  exclude the three mutually exclusive showcases and macOS Python package.
- Separate all-target tests/build/strict Clippy for Console, web and native
  showcases, the native bitmap configuration, and Python's default configuration.
- Core, runtime, text, web, Console, vector and vector-WGPU package-specific
  all-feature/all-target tests/build/strict Clippy.
- WGPU all-feature test compilation and bitmap all-target tests/build/strict
  Clippy.
- Separate C console/web and bridge none/console/web/WGPU/WGPU+Slug all-target
  tests/build/strict Clippy.
- Linked Python parity/console, gamepad and Bevy feature suites: all-target
  tests/build/strict Clippy.
- Atoms, text, vector showcase, host embedding and native Dropdown: both Slug
  and bitmap all-target tests/build/strict Clippy.
- WASM bitmap WGPU and web WebGPU library builds/strict Clippy, plus web
  showcase and DOM Dropdown WASM builds/strict Clippy. An initial mixed
  Homebrew/rustup Clippy invocation could not load a host procedural macro;
  rerunning with the consistent rustup toolchain and separate cache passed.
- Formatting, Python syntax, tracked/new-file whitespace and private-path
  checks. No dependency or lockfile changed.

A final workspace all-target test/build/strict Clippy rerun also passed after
the nested action reentry regression was added. Final formatting, Python
syntax and whitespace checks passed.

## Real macOS terminal proof

All four scenarios passed twice in an unrestricted macOS PTY using the
final executable and harness. The run covered keyboard browsing, action
reentry, expiry without keyboard input, idle output silence, bounded
stacking and resize, fresh state on the same terminal, and normal and
error-path restoration of termios, cursor visibility and focus reporting.

The sandbox denied PTY allocation. The initial unrestricted run showed
that sending Escape and x together encoded Alt-X. The final harness sends
Escape separately, verifies that browsing ends, and checks that x leaves
the host view idle. Both final runs verify the executable and harness
hashes, and the harness fails if it cannot allocate a real terminal.

Reproduce from the worktree:

```sh
cargo build --locked -p mikui-console --example toast
python3 crates/console/tests/toast_pty.py target/debug/examples/toast target/toast-console/pty
```

The [README](README.md#verification) describes the terminal assertions.
Spoken terminal accessibility and OS accessibility integration remain outside
this recipe’s evidence.
