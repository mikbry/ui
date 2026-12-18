# Validation for the exact-position Custom diagnostic

All commands ran with `CARGO_BUILD_JOBS=2`, `CARGO_INCREMENTAL=0`, and
`CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0`,
`CARGO_PROFILE_RELEASE_DEBUG=0`. Release captures finished before the validation
matrix started; no builds/tests ran concurrently with the timing captures.

65 of 66 matrix commands passed. The full locked workspace tests (including
doctests), all-target build and all-target strict Clippy passed. Console, web,
native and Python packages were tested/built/linted separately to preserve the
bridge's one-backend invariant and macOS Python link setup. No excluded package
was left untested. The Python interpreter-linked feature tests also passed.
The bitmap tests/build/strict Clippy and the per-package feature matrix passed,
including opt-in gamepad and Bevy test/build/strict Clippy. The four new normal
probe tests passed in both release feature lanes as well as the full suites.

The supplemental failure is:

```sh
cargo clippy --locked -p mikui-graphics --all-features --all-targets -- -D warnings
```

It returns 101 on unchanged renderer files: unused `build_ui_pipeline`
(`render/mod.rs:3454`), `build_image_pipeline` (`render/image.rs:211`),
`build_shadow_pipeline` (`render/shadow.rs:286`), and the
`chunks_exact_to_as_chunks` lint in capture, embedded/offscreen and Slug GPU
acceptance files. None points at the new diagnostic or registry/walker hooks.
These are the same categories already recorded in the public
[#230 validation](../../../../docs/reports/embedded-budget-230/validation.md).
No suppression or unrelated renderer edit was added. Existing manifest and SDK
cache/linker warnings did not fail the successful lanes.

`mikui-graphics --all-features` test binaries compiled (`--no-run`). GPU acceptance
execution was not attempted: that suite requires Vulkan/CPU Lavapipe, whereas
this host provides Metal. Native tests retain their existing environment
skip/no-op behavior. No windowed Bevy/gamepad interaction, browser runtime,
visual/pixel acceptance, GPU performance or representative Windows acceptance
is inferred from these commands. The diagnostic proves complete CPU walk output
equality; it does not claim an end-to-end rendering budget improvement.

Raw logs, exact command arrays, exit codes and durations remain in ignored
`target/issue253-custom/`. The timing/counter evidence needed for the decision
is also retained in the adjacent tracked results file without filesystem paths.

## Matrix command results

| Exit | Command |
| ---: | --- |
| 0 | `cargo fmt --all -- --check` |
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
| 0 | `cargo test --locked -p mikui-graphics --no-default-features` |
| 0 | `cargo build --locked -p mikui-graphics --no-default-features --all-targets` |
| 0 | `cargo clippy --locked -p mikui-graphics --no-default-features --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p mikui-core --all-features` |
| 0 | `cargo test --locked -p mikui-runtime --all-features` |
| 0 | `cargo test --locked -p mikui-text --all-features` |
| 0 | `cargo test --locked -p mikui-web --all-features` |
| 0 | `cargo test --locked -p mikui-console --all-features` |
| 0 | `cargo test --locked -p mikui-vector2d --all-features` |
| 0 | `cargo test --locked -p mikui-vector2d-wgpu --all-features` |
| 0 | `cargo test --locked -p mikui-graphics --all-features --no-run` |
| 0 | `cargo test --locked -p mikui --no-default-features` |
| 0 | `cargo test --locked -p mikui --no-default-features --features web` |
| 0 | `cargo test --locked -p mikui --no-default-features --features console` |
| 0 | `cargo test --locked -p mikui --no-default-features --features wgpu` |
| 0 | `cargo test --locked -p mikui --no-default-features --features wgpu,slug` |
| 0 | `cargo test --locked -p mikui-c --no-default-features --features web` |
| 0 | `cargo test --locked -p mikui-c --no-default-features --features console` |
| 0 | `cargo test --locked -p mikui-py --no-default-features --features parity-test,console` |
| 0 | `cargo test --locked -p atoms-on-wgpu --features slug` |
| 0 | `cargo build --locked -p atoms-on-wgpu --features slug --all-targets` |
| 0 | `cargo clippy --locked -p atoms-on-wgpu --features slug --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p atoms-on-wgpu --no-default-features` |
| 0 | `cargo build --locked -p atoms-on-wgpu --no-default-features --all-targets` |
| 0 | `cargo clippy --locked -p atoms-on-wgpu --no-default-features --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p text --features slug` |
| 0 | `cargo build --locked -p text --features slug --all-targets` |
| 0 | `cargo clippy --locked -p text --features slug --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p text --no-default-features` |
| 0 | `cargo build --locked -p text --no-default-features --all-targets` |
| 0 | `cargo clippy --locked -p text --no-default-features --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p vector-showcase --features slug` |
| 0 | `cargo build --locked -p vector-showcase --features slug --all-targets` |
| 0 | `cargo clippy --locked -p vector-showcase --features slug --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p vector-showcase --no-default-features` |
| 0 | `cargo build --locked -p vector-showcase --no-default-features --all-targets` |
| 0 | `cargo clippy --locked -p vector-showcase --no-default-features --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p native-showcase --no-default-features --features wgpu` |
| 0 | `cargo build --locked -p native-showcase --no-default-features --features wgpu --all-targets` |
| 0 | `cargo clippy --locked -p native-showcase --no-default-features --features wgpu --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p host-embed-wgpu --no-default-features` |
| 0 | `cargo build --locked -p host-embed-wgpu --no-default-features --all-targets` |
| 0 | `cargo clippy --locked -p host-embed-wgpu --no-default-features --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p gamepad-scroll --features game` |
| 0 | `cargo build --locked -p gamepad-scroll --features game --all-targets` |
| 0 | `cargo clippy --locked -p gamepad-scroll --features game --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p host-embed-bevy --features bevy` |
| 0 | `cargo build --locked -p host-embed-bevy --features bevy --all-targets` |
| 0 | `cargo clippy --locked -p host-embed-bevy --features bevy --all-targets -- -D warnings` |
| 101 | `cargo clippy --locked -p mikui-graphics --all-features --all-targets -- -D warnings` |

## Release command results

Each profile invocation was a fresh test process. All six profile runs passed
3,852 triplet equality/counter comparisons each; the two focused correctness
runs each passed four tests and retained the explicitly ignored profile.

| Exit | Command |
| ---: | --- |
| 0 | `cargo test --locked --release -p mikui-graphics --lib walker::custom_cache_probe --no-run` |
| 0 | `cargo test --locked --release -p mikui-graphics --lib walker::custom_cache_probe -- --nocapture --test-threads=1` |
| 0 | `cargo test --locked --release -p mikui-graphics --lib walker::custom_cache_probe::profile_exact_separator -- --ignored --nocapture --test-threads=1` |
| 0 | `cargo test --locked --release -p mikui-graphics --lib walker::custom_cache_probe::profile_exact_separator -- --ignored --nocapture --test-threads=1` |
| 0 | `cargo test --locked --release -p mikui-graphics --lib walker::custom_cache_probe::profile_exact_separator -- --ignored --nocapture --test-threads=1` |
| 0 | `cargo test --locked --release -p mikui-graphics --no-default-features --lib walker::custom_cache_probe --no-run` |
| 0 | `cargo test --locked --release -p mikui-graphics --no-default-features --lib walker::custom_cache_probe -- --nocapture --test-threads=1` |
| 0 | `cargo test --locked --release -p mikui-graphics --no-default-features --lib walker::custom_cache_probe::profile_exact_separator -- --ignored --nocapture --test-threads=1` |
| 0 | `cargo test --locked --release -p mikui-graphics --no-default-features --lib walker::custom_cache_probe::profile_exact_separator -- --ignored --nocapture --test-threads=1` |
| 0 | `cargo test --locked --release -p mikui-graphics --no-default-features --lib walker::custom_cache_probe::profile_exact_separator -- --ignored --nocapture --test-threads=1` |
