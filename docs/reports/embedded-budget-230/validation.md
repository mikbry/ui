# Validation for the #230 evidence capture

All commands ran on the same macOS host after the three release captures.
No Rust source, dependency, lockfile, renderer/cache behavior, or test suite
was changed. The evidence parser is the only new executable code.

The full workspace test, all-target build, and strict all-target Clippy passed.
Aggregate commands exclude the three mutually exclusive backend showcase
packages and macOS Python, following the CI package separation. Each excluded
package separately passed all-target tests/build/strict Clippy. Python also
passed its interpreter-linked `parity-test,console` tests. The native web
checks do not establish browser or Wasm runtime acceptance.

The workspace retained one ignored GPU performance test (explicitly executed
for all three release captures) and eight existing ignored doctests. Focused
backdrop runs retained their existing ignored glass performance probe; they
are correctness checks, not additional HUD timing samples. Native platform
checks retain their existing environment-dependent skip/no-op behavior.

## Supplemental GPU Clippy failure

`cargo clippy --locked -p mikui-wgpu --all-features --all-targets -- -D warnings`
returned 101. The normal workspace and no-default-feature strict Clippy lanes
passed. The supplemental diagnostics are in unchanged source:

- Dead-code diagnostics for `build_ui_pipeline` (`render/mod.rs:3450`),
  `build_image_pipeline` (`render/image.rs:211`), and `build_shadow_pipeline`
  (`render/shadow.rs:286`) in the non-test library.
- `clippy::chunks_exact_to_as_chunks` in `render/capture.rs:375` and GPU tests
  in `embedded.rs`, `offscreen.rs`, `slug_gpu.rs`, `sfnt_slug_gpu.rs`, and
  `slug_reference_parity.rs`.

These are also documented in the earlier [glass capture](../../studies/embedded-glass-250/README.md).
No warning allowances or unrelated source edits were added. Cargo also emits
existing unused-manifest-dependency and SDK temporary-cache warnings; those
did not fail the successful lanes below. Raw build logs remain local because
they contain private filesystem paths.

## Scope of GPU validation

The full `gpu-tests` suite was compiled, not executed: its shared offscreen
harness requires Vulkan / a CPU Lavapipe adapter. The shadow-accounting,
backdrop, and precision modules explicitly support Metal and passed on this
Mac in both bitmap and Slug feature configurations. Shadow checks measured
816 bytes on each of two frames, with zero triangle bytes, and verified reset.
The two resolve-compat runs passed all nine cases each and printed:

```text
resolve_compat adapter="Apple M4 Max" backend=Metal device_type=IntegratedGpu
```

These focused offscreen checks support instrumentation correctness, not Windows
or representative hardware budget acceptance. No physical controller was
used for the controller feature tests, and Bevy feature checks do not imply
that a windowed Bevy scene was profiled.

## Evidence checks

`python3 docs/reports/embedded-budget-230/summarize.py` passed on all 366 rows.
Running it against the three original complete Cargo logs produced identical
JSON (`cmp` passed). Temporary negative inputs confirmed rejection of a
missing frame, an incorrect UI byte sum, a warm geometry upload, and a GPU
duration inconsistent with its raw timestamp pair. No new Rust tests were
needed. Artifact path/privacy checks, source hashes and `git diff --check`
were checked separately.

## Command results

Each row records the actual command and exit status; all Cargo invocations
use the existing lockfile. Only the supplemental GPU Clippy command failed.
The [report](README.md#reproduce-and-inspect) explains how to capture new frames
and recover the original rows.

| Exit | Command |
| ---: | --- |
| 0 | `cargo test --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py` |
| 0 | `cargo build --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --all-targets` |
| 0 | `cargo clippy --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p console-showcase --all-targets` |
| 0 | `cargo build --locked -p console-showcase --all-targets` |
| 0 | `cargo clippy --locked -p console-showcase --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p web-showcase --all-targets` |
| 0 | `cargo build --locked -p web-showcase --all-targets` |
| 0 | `cargo clippy --locked -p web-showcase --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p native-showcase --all-targets` |
| 0 | `cargo build --locked -p native-showcase --all-targets` |
| 0 | `cargo clippy --locked -p native-showcase --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p mikui-py --all-targets` |
| 0 | `cargo build --locked -p mikui-py --all-targets` |
| 0 | `cargo clippy --locked -p mikui-py --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p mikui-py --no-default-features --features parity-test,console` |
| 0 | `cargo test --locked -p mikui-core --all-features` |
| 0 | `cargo test --locked -p mikui-runtime --all-features` |
| 0 | `cargo test --locked -p mikui-text --all-features` |
| 0 | `cargo test --locked -p mikui-web --all-features` |
| 0 | `cargo test --locked -p mikui-console --all-features` |
| 0 | `cargo test --locked -p mikui-vector2d --all-features` |
| 0 | `cargo test --locked -p mikui-vector2d-wgpu --all-features` |
| 0 | `cargo test --locked -p mikui-wgpu --all-features --no-run` |
| 101 | `cargo clippy --locked -p mikui-wgpu --all-features --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p mikui-wgpu --no-default-features --all-targets` |
| 0 | `cargo clippy --locked -p mikui-wgpu --no-default-features --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p mikui-c --no-default-features --features console` |
| 0 | `cargo test --locked -p mikui-c --no-default-features --features web` |
| 0 | `cargo test --locked -p mikui --no-default-features` |
| 0 | `cargo test --locked -p mikui --no-default-features --features console` |
| 0 | `cargo test --locked -p mikui --no-default-features --features web` |
| 0 | `cargo test --locked -p mikui --no-default-features --features wgpu` |
| 0 | `cargo test --locked -p mikui --no-default-features --features wgpu,slug` |
| 0 | `cargo test --locked -p host-embed-wgpu --all-targets --features game` |
| 0 | `cargo build --locked -p host-embed-wgpu --all-targets --features game` |
| 0 | `cargo clippy --locked -p host-embed-wgpu --all-targets --features game -- -D warnings` |
| 0 | `cargo test --locked -p host-embed-wgpu --all-targets --no-default-features` |
| 0 | `cargo build --locked -p host-embed-wgpu --all-targets --no-default-features` |
| 0 | `cargo clippy --locked -p host-embed-wgpu --all-targets --no-default-features -- -D warnings` |
| 0 | `cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests --lib shadow_vertex_accounting -- --nocapture --test-threads=1` |
| 0 | `cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests --lib render::backdrop:: -- --nocapture --test-threads=1` |
| 0 | `cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests --lib precision_gpu -- --nocapture --test-threads=1` |
| 0 | `cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests,slug --lib shadow_vertex_accounting -- --nocapture --test-threads=1` |
| 0 | `cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests,slug --lib render::backdrop:: -- --nocapture --test-threads=1` |
| 0 | `cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests,slug --lib precision_gpu -- --nocapture --test-threads=1` |
| 0 | `cargo run --locked -p host-embed-wgpu --example resolve-compat --no-default-features` |
| 0 | `cargo run --locked -p host-embed-wgpu --example resolve-compat` |
| 0 | `cargo test --locked -p host-embed-bevy --features bevy --all-targets` |
| 0 | `cargo build --locked -p host-embed-bevy --features bevy --all-targets` |
| 0 | `cargo clippy --locked -p host-embed-bevy --features bevy --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p gamepad-scroll --features game --all-targets` |
| 0 | `cargo clippy --locked -p gamepad-scroll --features game --all-targets -- -D warnings` |
