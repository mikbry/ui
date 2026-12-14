# #302 ordinary retained label validation

Public base `9a27cc62` (#823), validated on 2026-12-13. No commits, pushes,
public mutations or private refs. User port 8000 was untouched. No readable
`AGENTS.md` was found in the checkout or its ancestors. Defaults, dependencies,
lockfile, fonts and independent oracles are unchanged.

## Reproduction

All Cargo test/build/check/Clippy/doc commands use `--locked`. The aggregate
workspace excludes the three mutually exclusive backend showcases and, following
macOS CI, Python. Each showcase and the supported Python configuration execute
separately. Compatible all-feature crates and backend/feature combinations also
execute separately; the exact commands appear below.

Native/Wasm stable is Rust **1.100.1**; MSRV is **1.87.0**. PATH, RUSTC and
RUSTDOC select the same toolchain explicitly. Node is **22.14.0**, with matching
wasm-bindgen **0.2.130** Node bindings. Linux uses the existing local
`mikui-local-preflight:lavapipe` image, Rust **1.99.0**, with no image pull or
container network, no credential mounts, and a read-only public source mount.

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 RUST_TEST_THREADS=2
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
export CARGO_PROFILE_DEV_BUILD_OVERRIDE_DEBUG=0 CARGO_PROFILE_TEST_BUILD_OVERRIDE_DEBUG=0
export CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_DEBUG=0
```

Heavy commands run serially. CARGO_TARGET_DIR values are scoped to this task:
`target/issue302-label-native`, `target/issue302-label-msrv`, and
`target/issue302-label-wasm`. Linux uses the distinct
`mikui-issue302-label-rust199-target` volume, two CPUs/two Cargo jobs, and the
existing public registry/git caches. Docker configuration is an empty local
task directory. No other worktree or cache is removed. Rustdoc additionally
uses `RUSTDOCFLAGS="-D warnings"`.

Raw final logs, `commands.jsonl`, probe outputs and the preserved prior log
remain under ignored `target/issue302-label-evidence/`. Repeated log names hold
the latest attempt; the command journal retains every exit status. Timings are
local observations, not benchmarks. Existing manifest messages, macOS SDK/linker
cache messages and the missing rust-objcopy LLVM-runtime warning remain visible
in successful build/test logs. No existing warning is suppressed to pass checks.

## Results

- Aggregate workspace: **3506 passed, 13 ignored**. Development/release
  builds and strict all-target workspace Clippy pass.
- Text all features: **220 passed**. Shaping-enabled WGPU: **1425 passed,
  6 ignored** with Slug; **1334 passed, 6 ignored** with bitmap-only.
  Both configurations pass build and strict all-target Clippy. The ordinary
  bitmap configuration also passes the full separated test/build/Clippy suite.
- All three separated showcases, compatible all-feature core/runtime/web/console/
  vector crates, optional gamepad/Bevy, Python `parity-test,console`, both C
  backends, every supported bridge backend combination, and Slug/bitmap example
  configurations pass their test/build/strict all-target Clippy commands.
- Rust **1.87.0** checks the aggregate workspace and all text/WGPU targets with
  shaping, including both WGPU text lanes. Stable Wasm production build/strict
  Clippy and portable bridge/text test compilation pass. Strict text/WGPU
  rustdoc and formatting pass.

## Actual GPU execution

For current native builds, add `--features winit` to both commands below
to include the retained host tests in `bidi_text_bridge`. The commands and
results here describe the original revision.

Final Metal runs assert **Metal / Apple M4 Max**. Linux runs select the explicit
Lavapipe ICD, assert Vulkan/CPU, and observe **llvmpipe (LLVM 15.0.6, 128 bits),
Mesa 22.3.6**. Both lanes return 0 on both backends:

```sh
export VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.aarch64.json
export VK_ICD_FILENAMES="$VK_DRIVER_FILES" XDG_RUNTIME_DIR=/tmp
cargo test -p mikui-wgpu --no-default-features --features gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture
cargo test -p mikui-wgpu --no-default-features --features slug,gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture
```

Per backend, Slug passes **13 tests** (9 bidi, 4 Latin); bitmap-only
passes **5 tests** (3 bidi, 2 Latin). Ordinary-label GPU positives add six
byte-exact independent-reference comparisons per backend at 14/24/36px across
two mixed/mirrored sources. Offset removal/reversal/doubling must change pixels.
The existing guarded retained/direct and Latin comparisons also run. Both lanes
paint visible whole-source bitmap degradation through both the original bridge
control and the new ordinary-label fallback. This does not claim Arabic bitmap
shaping, general widget support, or broader visual-language coverage.

## Executed ordinary entry in Node/Wasm

[The probe](302-retained-label-probe.py) generates a standalone cdylib consumer
under ignored evidence, copies and prunes the workspace lockfile with offline
metadata, then builds each lane in release mode with `--locked`. It uses real
wasm-bindgen Node bindings, with no stubbed imports. No browser/GPU is claimed.

```sh
WASM_BINDGEN_CLI=/path/to/wasm-bindgen-0.2.130 python3 docs/reports/302-retained-label-probe.py
```

It checks actual Label and Body Text entry, complete ordinary fallback, original
accessibility identity/bounds, invisible control mapping, and independent pinned
mixed advance/mark values. Both Node executions return 0. Slug returns
`[81.35400390625, 16, -2.9680001735687256, 1, 1, 1]`;
bitmap-only returns `[1, 1, 1, 1]` for its complete fallback assertions.

## Exact optional GPU Clippy baseline

The broad GPU-enabled `mikui-wgpu --all-features --all-targets` strict Clippy
command retains **29 existing diagnostics**. An untouched `git archive HEAD`
copy of public #823 is checked with the identical command/toolchain/environment.
Sorted diagnostic code, message and primary relative file/line/column are
**identical**, including duplicates; SHA-256 `9e839e9a7240666307cda07c130ab40e20344f9ab3c457f51edcc4826b83c3af`.
The normalized diagnostic entries stay in the local validation directory. The
recorded SHA-256 is `1d66a3bcbf1439dc691bd28961cc061339ebe50ec9a200301ed1f35428f1f27d`.
No unrelated renderer/fixture lint changes are included. All-feature test targets
compile with `--no-run`; supported non-GPU shaping strict suites pass above.

The prior two ordinary-label failures are superseded by final Metal/Lavapipe,
Node/Wasm and full shaping suites. The retained identity guard compares concrete
data addresses without trait-object vtables. Intermediate fixture failures used
20px instead of ordinary 21px leading, or unsupported test color tokens; these
were corrected to existing supported typography. Unknown styles remain refused.

The first Lavapipe Slug readback differed in three bytes by at most one channel
level. Its ordinary-size reference summed integer font-unit positions before
scaling, reassociating f32 arithmetic relative to the retained contract. The
reference now accumulates the independently pinned scaled advances and places
absolute zero-offset glyphs in the contract's arithmetic order. Exact CPU
origins and byte-exact GPU comparisons pass on both backends; the original raw
font-unit geometry assertions remain. No production placement, scope or pixel
tolerance changed. Affected native suites, Metal, all-target Rust 1.87 and Wasm
bridge compilation were rerun after this test-only correction.

## Command journal

Every row below records the actual command, scope and exit status, including
superseded development failures and the identical optional baseline failures.
Final raw logs use `<name>.log` in the evidence directory. The first failing
Lavapipe Slug log is separately retained as `lavapipe-slug-first.log`.

| # | Name | Scope | Command | Exit | Seconds |
|---|---|---|---|---:|---:|
| 1 | focused-slug | native | `cargo test -p mikui-wgpu --no-default-features --features slug,gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture` | 101 | 26.87 |
| 2 | debug-label | native | `cargo test -p mikui-wgpu --features opentype-shaping --test bidi_text_bridge normal_label_entry --locked -- --nocapture` | 101 | 3.2 |
| 3 | focused-slug | native | `cargo test -p mikui-wgpu --no-default-features --features slug,gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture` | 0 | 6.91 |
| 4 | focused-bitmap | native | `cargo test -p mikui-wgpu --no-default-features --features gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture` | 0 | 3.52 |
| 5 | focused-slug | native | `cargo test -p mikui-wgpu --no-default-features --features slug,gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture` | 101 | 3.91 |
| 6 | focused-slug | native | `cargo test -p mikui-wgpu --no-default-features --features slug,gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture` | 101 | 2.12 |
| 7 | focused-slug | native | `cargo test -p mikui-wgpu --no-default-features --features slug,gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture` | 0 | 4.63 |
| 8 | focused-bitmap | native | `cargo test -p mikui-wgpu --no-default-features --features gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture` | 0 | 3.25 |
| 9 | workspace-test | native | `cargo test --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked` | 0 | 122.98 |
| 10 | workspace-build | native | `cargo build --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked` | 0 | 4.24 |
| 11 | workspace-release | native | `cargo build --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --release --locked` | 0 | 106.0 |
| 12 | workspace-clippy | native | `cargo clippy --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --all-targets --locked -- -D warnings` | 0 | 21.91 |
| 13 | console-showcase-test | native | `cargo test -p console-showcase --locked` | 0 | 7.47 |
| 14 | console-showcase-build | native | `cargo build -p console-showcase --locked` | 0 | 0.28 |
| 15 | console-showcase-clippy | native | `cargo clippy -p console-showcase --all-targets --locked -- -D warnings` | 0 | 3.68 |
| 16 | web-showcase-test | native | `cargo test -p web-showcase --locked` | 0 | 4.33 |
| 17 | web-showcase-build | native | `cargo build -p web-showcase --locked` | 0 | 0.22 |
| 18 | web-showcase-clippy | native | `cargo clippy -p web-showcase --all-targets --locked -- -D warnings` | 0 | 3.48 |
| 19 | native-showcase-test | native | `cargo test -p native-showcase --locked` | 0 | 10.43 |
| 20 | native-showcase-build | native | `cargo build -p native-showcase --locked` | 0 | 0.46 |
| 21 | native-showcase-clippy | native | `cargo clippy -p native-showcase --all-targets --locked -- -D warnings` | 0 | 6.49 |
| 22 | mikui-core-all-test | native | `cargo test -p mikui-core --all-features --locked` | 0 | 5.29 |
| 23 | mikui-core-all-build | native | `cargo build -p mikui-core --all-features --locked` | 0 | 0.91 |
| 24 | mikui-core-all-clippy | native | `cargo clippy -p mikui-core --all-features --all-targets --locked -- -D warnings` | 0 | 1.6 |
| 25 | mikui-runtime-all-test | native | `cargo test -p mikui-runtime --all-features --locked` | 0 | 5.52 |
| 26 | mikui-runtime-all-build | native | `cargo build -p mikui-runtime --all-features --locked` | 0 | 0.09 |
| 27 | mikui-runtime-all-clippy | native | `cargo clippy -p mikui-runtime --all-features --all-targets --locked -- -D warnings` | 0 | 0.97 |
| 28 | mikui-text-all-test | native | `cargo test -p mikui-text --all-features --locked` | 0 | 19.16 |
| 29 | mikui-text-all-build | native | `cargo build -p mikui-text --all-features --locked` | 0 | 0.12 |
| 30 | mikui-text-all-clippy | native | `cargo clippy -p mikui-text --all-features --all-targets --locked -- -D warnings` | 0 | 6.13 |
| 31 | mikui-web-all-test | native | `cargo test -p mikui-web --all-features --locked` | 0 | 22.72 |
| 32 | mikui-web-all-build | native | `cargo build -p mikui-web --all-features --locked` | 0 | 0.25 |
| 33 | mikui-web-all-clippy | native | `cargo clippy -p mikui-web --all-features --all-targets --locked -- -D warnings` | 0 | 6.0 |
| 34 | mikui-console-all-test | native | `cargo test -p mikui-console --all-features --locked` | 0 | 6.29 |
| 35 | mikui-console-all-build | native | `cargo build -p mikui-console --all-features --locked` | 0 | 0.17 |
| 36 | mikui-console-all-clippy | native | `cargo clippy -p mikui-console --all-features --all-targets --locked -- -D warnings` | 0 | 1.65 |
| 37 | mikui-vector2d-all-test | native | `cargo test -p mikui-vector2d --all-features --locked` | 0 | 1.67 |
| 38 | mikui-vector2d-all-build | native | `cargo build -p mikui-vector2d --all-features --locked` | 0 | 0.08 |
| 39 | mikui-vector2d-all-clippy | native | `cargo clippy -p mikui-vector2d --all-features --all-targets --locked -- -D warnings` | 0 | 0.41 |
| 40 | mikui-vector2d-wgpu-all-test | native | `cargo test -p mikui-vector2d-wgpu --all-features --locked` | 0 | 1.12 |
| 41 | mikui-vector2d-wgpu-all-build | native | `cargo build -p mikui-vector2d-wgpu --all-features --locked` | 0 | 0.1 |
| 42 | mikui-vector2d-wgpu-all-clippy | native | `cargo clippy -p mikui-vector2d-wgpu --all-features --all-targets --locked -- -D warnings` | 0 | 0.4 |
| 43 | wgpu-slug-test | native | `cargo test -p mikui-wgpu --features opentype-shaping --locked` | 0 | 39.23 |
| 44 | wgpu-slug-build | native | `cargo build -p mikui-wgpu --features opentype-shaping --locked` | 0 | 0.21 |
| 45 | wgpu-slug-clippy | native | `cargo clippy -p mikui-wgpu --features opentype-shaping --all-targets --locked -- -D warnings` | 0 | 4.19 |
| 46 | wgpu-bitmap-test | native | `cargo test -p mikui-wgpu --no-default-features --features opentype-shaping --locked` | 0 | 38.46 |
| 47 | wgpu-bitmap-build | native | `cargo build -p mikui-wgpu --no-default-features --features opentype-shaping --locked` | 0 | 0.19 |
| 48 | wgpu-bitmap-clippy | native | `cargo clippy -p mikui-wgpu --no-default-features --features opentype-shaping --all-targets --locked -- -D warnings` | 0 | 2.89 |
| 49 | wgpu-bitmap-default-test | native | `cargo test -p mikui-wgpu --no-default-features --locked` | 0 | 36.56 |
| 50 | wgpu-bitmap-default-build | native | `cargo build -p mikui-wgpu --no-default-features --locked` | 0 | 0.13 |
| 51 | wgpu-bitmap-default-clippy | native | `cargo clippy -p mikui-wgpu --no-default-features --all-targets --locked -- -D warnings` | 0 | 3.44 |
| 52 | gamepad-scroll-test | native | `cargo test -p gamepad-scroll --features game --locked` | 0 | 8.62 |
| 53 | gamepad-scroll-build | native | `cargo build -p gamepad-scroll --features game --locked` | 0 | 0.37 |
| 54 | gamepad-scroll-clippy | native | `cargo clippy -p gamepad-scroll --features game --all-targets --locked -- -D warnings` | 0 | 5.79 |
| 55 | host-embed-bevy-test | native | `cargo test -p host-embed-bevy --features bevy --locked` | 0 | 84.73 |
| 56 | host-embed-bevy-build | native | `cargo build -p host-embed-bevy --features bevy --locked` | 0 | 1.7 |
| 57 | host-embed-bevy-clippy | native | `cargo clippy -p host-embed-bevy --features bevy --all-targets --locked -- -D warnings` | 0 | 34.33 |
| 58 | python-test | native | `cargo test -p mikui-py --no-default-features --features parity-test,console --locked` | 0 | 11.64 |
| 59 | python-build | native | `cargo build -p mikui-py --no-default-features --features parity-test,console --locked` | 0 | 2.31 |
| 60 | python-clippy | native | `cargo clippy -p mikui-py --no-default-features --features parity-test,console --all-targets --locked -- -D warnings` | 0 | 3.93 |
| 61 | c-console-test | native | `cargo test -p mikui-c --no-default-features --features console --locked` | 0 | 5.8 |
| 62 | c-console-build | native | `cargo build -p mikui-c --no-default-features --features console --locked` | 0 | 0.22 |
| 63 | c-console-clippy | native | `cargo clippy -p mikui-c --no-default-features --features console --all-targets --locked -- -D warnings` | 0 | 3.75 |
| 64 | c-web-test | native | `cargo test -p mikui-c --no-default-features --features web --locked` | 0 | 1.98 |
| 65 | c-web-build | native | `cargo build -p mikui-c --no-default-features --features web --locked` | 0 | 0.13 |
| 66 | c-web-clippy | native | `cargo clippy -p mikui-c --no-default-features --features web --all-targets --locked -- -D warnings` | 0 | 1.2 |
| 67 | bridge-web-test | native | `cargo test -p mikui --no-default-features --features web --locked` | 0 | 2.69 |
| 68 | bridge-web-build | native | `cargo build -p mikui --no-default-features --features web --locked` | 0 | 0.14 |
| 69 | bridge-web-clippy | native | `cargo clippy -p mikui --no-default-features --features web --all-targets --locked -- -D warnings` | 0 | 0.83 |
| 70 | bridge-console-test | native | `cargo test -p mikui --no-default-features --features console --locked` | 0 | 2.1 |
| 71 | bridge-console-build | native | `cargo build -p mikui --no-default-features --features console --locked` | 0 | 0.1 |
| 72 | bridge-console-clippy | native | `cargo clippy -p mikui --no-default-features --features console --all-targets --locked -- -D warnings` | 0 | 0.47 |
| 73 | bridge-wgpu-test | native | `cargo test -p mikui --no-default-features --features wgpu --locked` | 0 | 2.16 |
| 74 | bridge-wgpu-build | native | `cargo build -p mikui --no-default-features --features wgpu --locked` | 0 | 0.12 |
| 75 | bridge-wgpu-clippy | native | `cargo clippy -p mikui --no-default-features --features wgpu --all-targets --locked -- -D warnings` | 0 | 0.48 |
| 76 | bridge-wgpu-slug-test | native | `cargo test -p mikui --no-default-features --features wgpu,slug --locked` | 0 | 3.12 |
| 77 | bridge-wgpu-slug-build | native | `cargo build -p mikui --no-default-features --features wgpu,slug --locked` | 0 | 0.12 |
| 78 | bridge-wgpu-slug-clippy | native | `cargo clippy -p mikui --no-default-features --features wgpu,slug --all-targets --locked -- -D warnings` | 0 | 1.24 |
| 79 | bridge-none-test | native | `cargo test -p mikui --no-default-features --locked` | 0 | 1.31 |
| 80 | bridge-none-build | native | `cargo build -p mikui --no-default-features --locked` | 0 | 0.08 |
| 81 | bridge-none-clippy | native | `cargo clippy -p mikui --no-default-features --all-targets --locked -- -D warnings` | 0 | 0.25 |
| 82 | atoms-on-wgpu-slug-test | native | `cargo test -p atoms-on-wgpu --features slug --locked` | 0 | 1.27 |
| 83 | atoms-on-wgpu-slug-build | native | `cargo build -p atoms-on-wgpu --features slug --locked` | 0 | 0.42 |
| 84 | atoms-on-wgpu-slug-clippy | native | `cargo clippy -p atoms-on-wgpu --features slug --all-targets --locked -- -D warnings` | 0 | 0.38 |
| 85 | atoms-on-wgpu-bitmap-test | native | `cargo test -p atoms-on-wgpu --no-default-features --locked` | 0 | 1.82 |
| 86 | atoms-on-wgpu-bitmap-build | native | `cargo build -p atoms-on-wgpu --no-default-features --locked` | 0 | 0.49 |
| 87 | atoms-on-wgpu-bitmap-clippy | native | `cargo clippy -p atoms-on-wgpu --no-default-features --all-targets --locked -- -D warnings` | 0 | 0.35 |
| 88 | text-slug-test | native | `cargo test -p text --features slug --locked` | 0 | 0.54 |
| 89 | text-slug-build | native | `cargo build -p text --features slug --locked` | 0 | 0.4 |
| 90 | text-slug-clippy | native | `cargo clippy -p text --features slug --all-targets --locked -- -D warnings` | 0 | 0.25 |
| 91 | text-bitmap-test | native | `cargo test -p text --no-default-features --locked` | 0 | 0.37 |
| 92 | text-bitmap-build | native | `cargo build -p text --no-default-features --locked` | 0 | 0.18 |
| 93 | text-bitmap-clippy | native | `cargo clippy -p text --no-default-features --all-targets --locked -- -D warnings` | 0 | 0.17 |
| 94 | vector-showcase-slug-test | native | `cargo test -p vector-showcase --features slug --locked` | 0 | 0.65 |
| 95 | vector-showcase-slug-build | native | `cargo build -p vector-showcase --features slug --locked` | 0 | 0.5 |
| 96 | vector-showcase-slug-clippy | native | `cargo clippy -p vector-showcase --features slug --all-targets --locked -- -D warnings` | 0 | 0.28 |
| 97 | vector-showcase-bitmap-test | native | `cargo test -p vector-showcase --no-default-features --locked` | 0 | 0.59 |
| 98 | vector-showcase-bitmap-build | native | `cargo build -p vector-showcase --no-default-features --locked` | 0 | 0.4 |
| 99 | vector-showcase-bitmap-clippy | native | `cargo clippy -p vector-showcase --no-default-features --all-targets --locked -- -D warnings` | 0 | 0.28 |
| 100 | wgpu-all-compile | native | `cargo test -p mikui-wgpu --all-features --no-run --locked` | 0 | 9.73 |
| 101 | fmt | native | `cargo fmt --all -- --check` | 0 | 2.18 |
| 102 | final-metal-slug | native | `cargo test -p mikui-wgpu --no-default-features --features slug,gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture` | 0 | 6.12 |
| 103 | final-metal-bitmap | native | `cargo test -p mikui-wgpu --no-default-features --features gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture` | 0 | 3.65 |
| 104 | strict-doc | native | `cargo doc -p mikui-text -p mikui-wgpu --features opentype-shaping --no-deps --locked` | 0 | 0.96 |
| 105 | msrv-workspace | msrv | `cargo check --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked` | 0 | 37.13 |
| 106 | msrv-mikui-text-shaping | msrv | `cargo check -p mikui-text --features opentype-shaping --all-targets --locked` | 0 | 8.84 |
| 107 | msrv-mikui-wgpu-slug | msrv | `cargo check -p mikui-wgpu --features opentype-shaping --all-targets --locked` | 0 | 17.58 |
| 108 | msrv-mikui-wgpu-bitmap | msrv | `cargo check -p mikui-wgpu --no-default-features --features opentype-shaping --all-targets --locked` | 0 | 2.76 |
| 109 | wasm-text-build | wasm | `cargo build -p mikui-text --target wasm32-unknown-unknown --locked` | 0 | 6.81 |
| 110 | wasm-text-clippy | wasm | `cargo clippy -p mikui-text --target wasm32-unknown-unknown --locked -- -D warnings` | 0 | 2.94 |
| 111 | wasm-text-all-build | wasm | `cargo build -p mikui-text --all-features --target wasm32-unknown-unknown --locked` | 0 | 10.58 |
| 112 | wasm-text-all-clippy | wasm | `cargo clippy -p mikui-text --all-features --target wasm32-unknown-unknown --locked -- -D warnings` | 0 | 5.38 |
| 113 | wasm-web-build | wasm | `cargo build -p mikui-web --target wasm32-unknown-unknown --locked` | 0 | 12.76 |
| 114 | wasm-web-clippy | wasm | `cargo clippy -p mikui-web --target wasm32-unknown-unknown --locked -- -D warnings` | 0 | 7.0 |
| 115 | wasm-webgpu-build | wasm | `cargo build -p mikui-web --features webgpu --target wasm32-unknown-unknown --locked` | 0 | 10.75 |
| 116 | wasm-webgpu-clippy | wasm | `cargo clippy -p mikui-web --features webgpu --target wasm32-unknown-unknown --locked -- -D warnings` | 0 | 7.07 |
| 117 | wasm-wgpu-bitmap-build | wasm | `cargo build -p mikui-wgpu --no-default-features --target wasm32-unknown-unknown --locked` | 0 | 7.71 |
| 118 | wasm-wgpu-bitmap-clippy | wasm | `cargo clippy -p mikui-wgpu --no-default-features --target wasm32-unknown-unknown --locked -- -D warnings` | 0 | 7.04 |
| 119 | wasm-wgpu-bitmap-shaping-build | wasm | `cargo build -p mikui-wgpu --no-default-features --features opentype-shaping --target wasm32-unknown-unknown --locked` | 0 | 12.96 |
| 120 | wasm-wgpu-bitmap-shaping-clippy | wasm | `cargo clippy -p mikui-wgpu --no-default-features --features opentype-shaping --target wasm32-unknown-unknown --locked -- -D warnings` | 0 | 7.69 |
| 121 | wasm-wgpu-slug-shaping-build | wasm | `cargo build -p mikui-wgpu --features opentype-shaping --target wasm32-unknown-unknown --locked` | 0 | 1.49 |
| 122 | wasm-wgpu-slug-shaping-clippy | wasm | `cargo clippy -p mikui-wgpu --features opentype-shaping --target wasm32-unknown-unknown --locked -- -D warnings` | 0 | 1.12 |
| 123 | wasm-bridge-web-build | wasm | `cargo build -p mikui --no-default-features --features web --target wasm32-unknown-unknown --locked` | 0 | 0.22 |
| 124 | wasm-bridge-web-clippy | wasm | `cargo clippy -p mikui --no-default-features --features web --target wasm32-unknown-unknown --locked -- -D warnings` | 0 | 0.26 |
| 125 | wasm-web-showcase-build | wasm | `cargo build -p web-showcase --target wasm32-unknown-unknown --locked` | 0 | 1.37 |
| 126 | wasm-web-showcase-clippy | wasm | `cargo clippy -p web-showcase --target wasm32-unknown-unknown --locked -- -D warnings` | 0 | 0.8 |
| 127 | wasm-text-test-compile | wasm | `cargo test -p mikui-text --all-features --target wasm32-unknown-unknown --no-run --locked` | 0 | 3.31 |
| 128 | wasm-wgpu-slug-test-compile | wasm | `cargo test -p mikui-wgpu --features opentype-shaping --test bidi_text_bridge --test latin_text_bridge --target wasm32-unknown-unknown --no-run --locked` | 0 | 0.69 |
| 129 | wasm-wgpu-bitmap-test-compile | wasm | `cargo test -p mikui-wgpu --no-default-features --features opentype-shaping --test bidi_text_bridge --test latin_text_bridge --target wasm32-unknown-unknown --no-run --locked` | 0 | 0.37 |
| 130 | node-wasm-label | wasm | `/opt/homebrew/bin/python3 docs/reports/302-retained-label-probe.py` | 0 | 50.85 |
| 131 | lavapipe-bitmap | linux | `docker run --rm --pull never --network none --cpus 2 --memory 8g --mount type=bind,src=${PWD},dst=/workspace,readonly --mount type=volume,src=mikui-issue302-label-rust199-target,dst=/target --mount type=volume,src=mikui-local-preflight-registry,dst=/usr/local/cargo/registry --mount type=volume,src=mikui-local-preflight-cargo-git,dst=/usr/local/cargo/git -w /workspace -e CARGO_TARGET_DIR=/target -e CARGO_BUILD_JOBS=2 -e CARGO_INCREMENTAL=0 -e RUST_TEST_THREADS=2 -e VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.aarch64.json -e VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.aarch64.json -e XDG_RUNTIME_DIR=/tmp -e CARGO_NET_OFFLINE=true -e CARGO_PROFILE_DEV_DEBUG=0 -e CARGO_PROFILE_DEV_BUILD_OVERRIDE_DEBUG=0 -e CARGO_PROFILE_TEST_DEBUG=0 -e CARGO_PROFILE_TEST_BUILD_OVERRIDE_DEBUG=0 -e CARGO_PROFILE_RELEASE_DEBUG=0 -e CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_DEBUG=0 mikui-local-preflight:lavapipe cargo test -p mikui-wgpu --no-default-features --features gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture` | 0 | 31.82 |
| 132 | lavapipe-slug | linux | `docker run --rm --pull never --network none --cpus 2 --memory 8g --mount type=bind,src=${PWD},dst=/workspace,readonly --mount type=volume,src=mikui-issue302-label-rust199-target,dst=/target --mount type=volume,src=mikui-local-preflight-registry,dst=/usr/local/cargo/registry --mount type=volume,src=mikui-local-preflight-cargo-git,dst=/usr/local/cargo/git -w /workspace -e CARGO_TARGET_DIR=/target -e CARGO_BUILD_JOBS=2 -e CARGO_INCREMENTAL=0 -e RUST_TEST_THREADS=2 -e VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.aarch64.json -e VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.aarch64.json -e XDG_RUNTIME_DIR=/tmp -e CARGO_NET_OFFLINE=true -e CARGO_PROFILE_DEV_DEBUG=0 -e CARGO_PROFILE_DEV_BUILD_OVERRIDE_DEBUG=0 -e CARGO_PROFILE_TEST_DEBUG=0 -e CARGO_PROFILE_TEST_BUILD_OVERRIDE_DEBUG=0 -e CARGO_PROFILE_RELEASE_DEBUG=0 -e CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_DEBUG=0 mikui-local-preflight:lavapipe cargo test -p mikui-wgpu --no-default-features --features slug,gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture` | 101 | 4.75 |
| 133 | lavapipe-bitmap | linux | `docker run --rm --pull never --network none --cpus 2 --memory 8g --mount type=bind,src=${PWD},dst=/workspace,readonly --mount type=volume,src=mikui-issue302-label-rust199-target,dst=/target --mount type=volume,src=mikui-local-preflight-registry,dst=/usr/local/cargo/registry --mount type=volume,src=mikui-local-preflight-cargo-git,dst=/usr/local/cargo/git -w /workspace -e CARGO_TARGET_DIR=/target -e CARGO_BUILD_JOBS=2 -e CARGO_INCREMENTAL=0 -e RUST_TEST_THREADS=2 -e VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.aarch64.json -e VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.aarch64.json -e XDG_RUNTIME_DIR=/tmp -e CARGO_NET_OFFLINE=true -e CARGO_PROFILE_DEV_DEBUG=0 -e CARGO_PROFILE_DEV_BUILD_OVERRIDE_DEBUG=0 -e CARGO_PROFILE_TEST_DEBUG=0 -e CARGO_PROFILE_TEST_BUILD_OVERRIDE_DEBUG=0 -e CARGO_PROFILE_RELEASE_DEBUG=0 -e CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_DEBUG=0 mikui-local-preflight:lavapipe cargo test -p mikui-wgpu --no-default-features --features gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture` | 0 | 2.07 |
| 134 | lavapipe-slug | linux | `docker run --rm --pull never --network none --cpus 2 --memory 8g --mount type=bind,src=${PWD},dst=/workspace,readonly --mount type=volume,src=mikui-issue302-label-rust199-target,dst=/target --mount type=volume,src=mikui-local-preflight-registry,dst=/usr/local/cargo/registry --mount type=volume,src=mikui-local-preflight-cargo-git,dst=/usr/local/cargo/git -w /workspace -e CARGO_TARGET_DIR=/target -e CARGO_BUILD_JOBS=2 -e CARGO_INCREMENTAL=0 -e RUST_TEST_THREADS=2 -e VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.aarch64.json -e VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.aarch64.json -e XDG_RUNTIME_DIR=/tmp -e CARGO_NET_OFFLINE=true -e CARGO_PROFILE_DEV_DEBUG=0 -e CARGO_PROFILE_DEV_BUILD_OVERRIDE_DEBUG=0 -e CARGO_PROFILE_TEST_DEBUG=0 -e CARGO_PROFILE_TEST_BUILD_OVERRIDE_DEBUG=0 -e CARGO_PROFILE_RELEASE_DEBUG=0 -e CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_DEBUG=0 mikui-local-preflight:lavapipe cargo test -p mikui-wgpu --no-default-features --features slug,gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture` | 0 | 5.38 |
| 135 | wgpu-slug-test | native | `cargo test -p mikui-wgpu --features opentype-shaping --locked` | 0 | 27.28 |
| 136 | wgpu-slug-build | native | `cargo build -p mikui-wgpu --features opentype-shaping --locked` | 0 | 0.19 |
| 137 | wgpu-slug-clippy | native | `cargo clippy -p mikui-wgpu --features opentype-shaping --all-targets --locked -- -D warnings` | 0 | 0.47 |
| 138 | wgpu-bitmap-test | native | `cargo test -p mikui-wgpu --no-default-features --features opentype-shaping --locked` | 0 | 25.57 |
| 139 | wgpu-bitmap-build | native | `cargo build -p mikui-wgpu --no-default-features --features opentype-shaping --locked` | 0 | 0.11 |
| 140 | wgpu-bitmap-clippy | native | `cargo clippy -p mikui-wgpu --no-default-features --features opentype-shaping --all-targets --locked -- -D warnings` | 0 | 0.3 |
| 141 | wgpu-all-compile | native | `cargo test -p mikui-wgpu --all-features --no-run --locked` | 0 | 0.7 |
| 142 | fmt | native | `cargo fmt --all -- --check` | 0 | 2.01 |
| 143 | final-metal-slug | native | `cargo test -p mikui-wgpu --no-default-features --features slug,gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture` | 0 | 4.06 |
| 144 | final-metal-bitmap | native | `cargo test -p mikui-wgpu --no-default-features --features gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture` | 0 | 1.32 |
| 145 | strict-doc | native | `cargo doc -p mikui-text -p mikui-wgpu --features opentype-shaping --no-deps --locked` | 0 | 1.23 |
| 146 | msrv-mikui-wgpu-slug | msrv | `cargo check -p mikui-wgpu --features opentype-shaping --all-targets --locked` | 0 | 0.7 |
| 147 | msrv-mikui-wgpu-bitmap | msrv | `cargo check -p mikui-wgpu --no-default-features --features opentype-shaping --all-targets --locked` | 0 | 0.23 |
| 148 | wasm-wgpu-slug-test-compile | wasm | `cargo test -p mikui-wgpu --features opentype-shaping --test bidi_text_bridge --test latin_text_bridge --target wasm32-unknown-unknown --no-run --locked` | 0 | 0.86 |
| 149 | wasm-wgpu-bitmap-test-compile | wasm | `cargo test -p mikui-wgpu --no-default-features --features opentype-shaping --test bidi_text_bridge --test latin_text_bridge --target wasm32-unknown-unknown --no-run --locked` | 0 | 0.35 |
| 150 | optional-gpu-clippy | native | `cargo clippy -p mikui-wgpu --all-features --all-targets --message-format=json --locked -- -D warnings` | 101 | 3.42 |
| 151 | optional-gpu-clippy-base | native | `cargo clippy --manifest-path target/issue302-label-evidence/public-base/Cargo.toml -p mikui-wgpu --all-features --all-targets --message-format=json --locked -- -D warnings` | 101 | 3.32 |
