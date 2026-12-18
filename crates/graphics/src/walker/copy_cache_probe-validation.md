# Cached-slice copy probe validation (#253)

The 65 required matrix commands passed: locked workspace tests, all-target build
and strict Clippy; isolated showcase/Python lanes; explicit bitmap/Slug and
backend feature tests; gamepad and Bevy feature lanes; GPU-feature compile-only
tests. Formatting passed. Both focused correctness commands and all eight
release build/profile commands also passed. All six fresh profile processes
completed exact output/cache/replay comparisons.

Every Cargo invocation used one repository-local `target/`, two build jobs,
`CARGO_INCREMENTAL=0`, and debug information `0` for dev, test and release.
Profiles completed before the validation matrix started. No existing translation,
Custom admission, host, TextSystem or renderer timing test was executed; existing
manual profiles remained ignored. New timings isolate recorded copy operations.

The additional strict all-features GPU Clippy command returned 101 on unchanged
renderer sources, matching the categories already recorded by
[#761](https://github.com/mikbry/ui/pull/761)'s
[validation](custom_cache_probe-validation.md):

- Unused `build_ui_pipeline` (`render/mod.rs:3454`), `build_image_pipeline`
  (`render/image.rs:211`) and `build_shadow_pipeline` (`render/shadow.rs:286`).
- `chunks_exact_to_as_chunks` in `render/capture.rs`, `render/embedded.rs`,
  `render/offscreen.rs`, `render/slug_gpu.rs`, `render/sfnt_slug_gpu.rs`, and
  `render/slug_reference_parity.rs` GPU acceptance code.

No diagnostic points into the new probe/recorder; no suppression, TextSystem edit
or renderer edit was added. The reproduction runner preserves this nonzero exit
instead of hiding it. Existing Cargo manifest and macOS SDK cache/linker warnings
are retained in logs and did not fail the successful lanes.

GPU tests were compiled, not executed: their Vulkan/CPU Lavapipe runtime is not
available on this Metal host. Native tests retain their environment skip/no-op
behavior. The separate Python parity lane passed under the existing macOS cfg
boundaries. No browser runtime, live Bevy/gamepad/window interaction, pixel
acceptance, representative Windows hardware, GPU budget or memory residency is
inferred from successful compilation/CPU tests.

Exact argv arrays, exit codes, durations and raw Cargo logs remain in ignored
`target/issue253-copy/{focused,profile,validate}-results.json` and corresponding
per-command `.log` files. The portable counter/timing evidence is preserved in
[results](copy_cache_probe-results.txt), with interpretation and commands in the
[report](copy_cache_probe.md). The runner is standard-library Python and executes
all commands sequentially without committing, pushing or publishing externally.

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
| 0 | `cargo test --locked -p mikui-graphics --no-default-features --all-targets` |
| 0 | `cargo build --locked -p mikui-graphics --no-default-features --all-targets` |
| 0 | `cargo clippy --locked -p mikui-graphics --no-default-features --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p atoms-on-wgpu --features slug --all-targets` |
| 0 | `cargo build --locked -p atoms-on-wgpu --features slug --all-targets` |
| 0 | `cargo clippy --locked -p atoms-on-wgpu --features slug --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p atoms-on-wgpu --no-default-features --all-targets` |
| 0 | `cargo build --locked -p atoms-on-wgpu --no-default-features --all-targets` |
| 0 | `cargo clippy --locked -p atoms-on-wgpu --no-default-features --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p text --features slug --all-targets` |
| 0 | `cargo build --locked -p text --features slug --all-targets` |
| 0 | `cargo clippy --locked -p text --features slug --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p text --no-default-features --all-targets` |
| 0 | `cargo build --locked -p text --no-default-features --all-targets` |
| 0 | `cargo clippy --locked -p text --no-default-features --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p vector-showcase --features slug --all-targets` |
| 0 | `cargo build --locked -p vector-showcase --features slug --all-targets` |
| 0 | `cargo clippy --locked -p vector-showcase --features slug --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p vector-showcase --no-default-features --all-targets` |
| 0 | `cargo build --locked -p vector-showcase --no-default-features --all-targets` |
| 0 | `cargo clippy --locked -p vector-showcase --no-default-features --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p native-showcase --no-default-features --features wgpu --all-targets` |
| 0 | `cargo build --locked -p native-showcase --no-default-features --features wgpu --all-targets` |
| 0 | `cargo clippy --locked -p native-showcase --no-default-features --features wgpu --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p host-embed-wgpu --no-default-features --all-targets` |
| 0 | `cargo build --locked -p host-embed-wgpu --no-default-features --all-targets` |
| 0 | `cargo clippy --locked -p host-embed-wgpu --no-default-features --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p gamepad-scroll --features game --all-targets` |
| 0 | `cargo build --locked -p gamepad-scroll --features game --all-targets` |
| 0 | `cargo clippy --locked -p gamepad-scroll --features game --all-targets -- -D warnings` |
| 0 | `cargo test --locked -p host-embed-bevy --features bevy --all-targets` |
| 0 | `cargo build --locked -p host-embed-bevy --features bevy --all-targets` |
| 0 | `cargo clippy --locked -p host-embed-bevy --features bevy --all-targets -- -D warnings` |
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
| 101 | `cargo clippy --locked -p mikui-graphics --all-features --all-targets -- -D warnings` |

## Focused and release command results

| Exit | Command |
| ---: | --- |
| 0 | `cargo test --locked -p mikui-graphics --lib walker::copy_cache_probe -- --nocapture --test-threads=1` |
| 0 | `cargo test --locked -p mikui-graphics --no-default-features --lib walker::copy_cache_probe -- --nocapture --test-threads=1` |
| 0 | `cargo test --locked --release -p mikui-graphics --lib walker::copy_cache_probe --no-run` |
| 0 | `cargo test --locked --release -p mikui-graphics --no-default-features --lib walker::copy_cache_probe --no-run` |
| 0 | `cargo test --locked --release -p mikui-graphics --lib walker::copy_cache_probe::profile_copy_component -- --ignored --nocapture --test-threads=1` |
| 0 | `cargo test --locked --release -p mikui-graphics --lib walker::copy_cache_probe::profile_copy_component -- --ignored --nocapture --test-threads=1` |
| 0 | `cargo test --locked --release -p mikui-graphics --lib walker::copy_cache_probe::profile_copy_component -- --ignored --nocapture --test-threads=1` |
| 0 | `cargo test --locked --release -p mikui-graphics --no-default-features --lib walker::copy_cache_probe::profile_copy_component -- --ignored --nocapture --test-threads=1` |
| 0 | `cargo test --locked --release -p mikui-graphics --no-default-features --lib walker::copy_cache_probe::profile_copy_component -- --ignored --nocapture --test-threads=1` |
| 0 | `cargo test --locked --release -p mikui-graphics --no-default-features --lib walker::copy_cache_probe::profile_copy_component -- --ignored --nocapture --test-threads=1` |
