# Validation of the #230 stage experiment

All commands ran locally on the report's Apple Silicon Mac with the existing
lockfile. Of 62 validation invocations, 61 passed; the sole failure was the
pre-existing supplemental all-features renderer Clippy failure detailed below.
Workspace tests, doctests, release all-target build and strict all-target
Clippy passed, as did each separate showcase and host feature lane.
Every Cargo build/test/Clippy invocation used:

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
```

The two ignored release profiles ran alone before validation, with
`WGPU_BACKEND=metal` and `--test-threads=1`. Both passed; all 244 same-frame
timestamp pairs advanced. The standard-library parser reproduced the [historical
summary](../../measurement-history.md#replay-the-hud-captures) from both extracted rows and full Cargo logs. Negative inputs rejected
missing/duplicate frames, incorrect phase labels, CPU/byte sum errors,
nonfinite timings, stale ticks, mismatched GPU durations, unavailable HUD data,
and unexpected warm Slug geometry uploads. The previous #745 parser still
passes its original 366 rows.

The workspace all-target test passed 3,312 tests (three ignored); workspace
doctests passed 11 (eight ignored). The opt-in GPU profiles remain ignored in
normal test invocations. Platform tests preserve their existing conditional
skip/no-op behavior. Native web builds/tests are not browser/Wasm runtime
acceptance. Controller feature tests use synthetic input.

Aggregate workspace commands separate `console-showcase`, `web-showcase` and
`native-showcase` because their bridge backend features are mutually exclusive.
They also exclude macOS Python, following the existing CI split, and check it
separately. Feature-specific commands retain separate invocations to avoid
feature unification hiding the bitmap path or mixing bridge backends.

The full `gpu-tests` suite targets a Vulkan CPU adapter, so its all-feature
lane is compiled, not executed on this Metal host. The focused shadow,
backdrop and precision tests and resolve-compat example support Metal; their
results below are correctness checks, outside the profile intervals.
Each backdrop lane passed 20 tests and retained three existing ignored tests.
Shadow accounting and precision each passed one Metal test per text lane.
Both resolve-compat lanes passed all nine cases on `Apple M4 Max / Metal`.
The optional Bevy tests passed 49 cases; these do not constitute a windowed
Bevy performance capture or live controller acceptance.

## Source identity

Base revision: `ebf7fa6acc1fea1c1aeffb9cee30d3f72e02c5b4`.
SHA-256 of the capture sources, using repository-relative names:

```text
5bb92abea8887d70ce00e988a17041d7de883ab1cc8bb9969dcbd1501df6f617  Cargo.lock
0a96f593d12a8ecd3ffffefbec052708a595037248d38870f9c6eb7b9418bf60  examples/host-embed-wgpu/src/main.rs
6a4a6c8094ea62456fbb1c247254a462d1079796e6c481b542a4d6b6cf752aea  examples/host-embed-wgpu/src/profile.rs
c9d39752c6f2fa9ed70ee44e8e146fa9fcbd3d1569f1e166c288b0416ebbcdd3  crates/wgpu/src/render/embedded.rs
0996a5a99a9f4edafd1e49412f67a9e02068c0db358b16f5490ad44502de406f  crates/vector2d-wgpu/src/lib.rs
```

The lockfile and renderer sources are unchanged. Rust changes are limited to
the new test-only host module and its `#[cfg(test)]` declaration. Raw Cargo
logs stay local; the evidence artifacts contain only repository-relative
references, hardware configuration and measurement rows.

## Commands

Supplemental `mikui-wgpu --all-features --all-targets` strict Clippy returned
101, reproducing the [#745 validation](../validation.md) failure:

- Dead-code diagnostics for `build_ui_pipeline` (`render/mod.rs:3454`),
  `build_image_pipeline` (`render/image.rs:211`) and `build_shadow_pipeline`
  (`render/shadow.rs:286`) in the non-test library.
- `clippy::chunks_exact_to_as_chunks` in `render/capture.rs:375` and GPU tests
  in `embedded.rs`, `offscreen.rs`, `slug_gpu.rs`, `sfnt_slug_gpu.rs` and
  `slug_reference_parity.rs`.

Every diagnostic source matches HEAD byte-for-byte. No warning allowances,
dependency changes or out-of-scope lint fixes were added. Existing manifest
and macOS SDK temporary-cache warnings appear in Cargo logs; they did not
fail the successful lanes.


| Exit | Command |
| ---: | --- |
| 0 | `cargo fmt --all -- --check` |
| 0 | `cargo test --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --all-targets` |
| 0 | `cargo test --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --doc` |
| 0 | `cargo build --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --release --all-targets` |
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
| 0 | `cargo test --locked -p mikui-wgpu --all-targets --no-default-features` |
| 0 | `cargo build --locked -p mikui-wgpu --all-targets --no-default-features` |
| 0 | `cargo clippy --locked -p mikui-wgpu --all-targets --no-default-features -- -D warnings` |
| 0 | `cargo test --locked -p host-embed-wgpu --all-targets --no-default-features` |
| 0 | `cargo build --locked -p host-embed-wgpu --all-targets --no-default-features --release` |
| 0 | `cargo clippy --locked -p host-embed-wgpu --all-targets --no-default-features -- -D warnings` |
| 0 | `cargo test --locked -p host-embed-wgpu --all-targets --features game,resolution-probe` |
| 0 | `cargo build --locked -p host-embed-wgpu --all-targets --features game,resolution-probe --release` |
| 0 | `cargo clippy --locked -p host-embed-wgpu --all-targets --features game,resolution-probe -- -D warnings` |
| 0 | `cargo test --locked -p mikui --no-default-features` |
| 0 | `cargo clippy --locked -p mikui --no-default-features --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p mikui --no-default-features --features console` |
| 0 | `cargo clippy --locked -p mikui --no-default-features --features console --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p mikui --no-default-features --features web` |
| 0 | `cargo clippy --locked -p mikui --no-default-features --features web --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p mikui --no-default-features --features wgpu` |
| 0 | `cargo clippy --locked -p mikui --no-default-features --features wgpu --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p mikui --no-default-features --features wgpu,slug` |
| 0 | `cargo clippy --locked -p mikui --no-default-features --features wgpu,slug --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p mikui-c --no-default-features --features console` |
| 0 | `cargo test --locked -p mikui-c --no-default-features --features web` |
| 0 | `cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests --lib shadow_vertex_accounting -- --nocapture --test-threads=1` |
| 0 | `cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests --lib render::backdrop:: -- --nocapture --test-threads=1` |
| 0 | `cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests --lib precision_gpu -- --nocapture --test-threads=1` |
| 0 | `cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests,slug --lib shadow_vertex_accounting -- --nocapture --test-threads=1` |
| 0 | `cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests,slug --lib render::backdrop:: -- --nocapture --test-threads=1` |
| 0 | `cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests,slug --lib precision_gpu -- --nocapture --test-threads=1` |
| 0 | `cargo run --locked -p host-embed-wgpu --example resolve-compat --no-default-features` |
| 0 | `cargo run --locked -p host-embed-wgpu --example resolve-compat` |
| 0 | `cargo test --locked -p host-embed-bevy --all-targets --features bevy` |
| 0 | `cargo build --locked -p host-embed-bevy --all-targets --features bevy` |
| 0 | `cargo clippy --locked -p host-embed-bevy --all-targets --features bevy -- -D warnings` |
| 0 | `cargo test --locked -p gamepad-scroll --all-targets --features game` |
| 0 | `cargo build --locked -p gamepad-scroll --all-targets --features game` |
| 0 | `cargo clippy --locked -p gamepad-scroll --all-targets --features game -- -D warnings` |
