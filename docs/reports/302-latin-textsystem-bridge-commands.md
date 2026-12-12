# #302 Latin bridge validation commands

Base `1dd20ee5`, completed locally on 2026-12-13. No commit, push or public
mutation. Cargo commands ran sequentially, with two jobs and two test threads.
Native: Homebrew Rust/Cargo/Clippy 1.100.1. Wasm: rustup stable 1.100.1, with
RUSTC and RUSTDOC pinned to that installation. MSRV: pinned rustup 1.87.0.
Linux GPU: the local `mikui-local-preflight:lavapipe` image, Rust 1.99.0.

Every build/test/check/Clippy command below uses `--locked`. The probe resolves
its separate copied lock offline once before its locked build. No root lock
or dependency version changed. No lint allowance or warning suppression was added.

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 RUST_TEST_THREADS=2
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
export CARGO_PROFILE_DEV_BUILD_OVERRIDE_DEBUG=0 CARGO_PROFILE_TEST_BUILD_OVERRIDE_DEBUG=0
export CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_DEBUG=0
export TMPDIR="$PWD/target/issue302-evidence/tmp"
```

Scopes use separate compatible `target/issue302-native`, `target/issue302-wasm`
and `target/issue302-msrv` caches. The standalone wasm execution probe uses
`target/issue302-probe`. Linux uses a separate named Docker target volume scoped
to this work and Rust 1.99; the public crates.io registry cache is shared.
Target installations prepend their own bin directory to PATH and set RUSTC
and RUSTDOC to the corresponding absolute executables. No RUSTFLAGS lint cap
is used. Initial preliminary checks in a different cache are superseded by
these scoped rows. Timing is observed wall time, not a performance comparison.

## Results and pre-existing limits

The aggregate excludes the three mutually exclusive backend showcases and
macOS's unsupported extension-module Python test configuration. Each showcase
is tested, built and strictly linted separately. Python's supported embedded
`parity-test,console` mode is also tested, built and strictly linted. Optional
Bevy and gamepad examples, bridge backend combinations, no-default renderer,
shaping gate, all-feature CPU packages, release, MSRV and wasm checks are listed.

One early bitmap-only shaping Clippy row failed on an unused test import.
The import was cfg-gated; the same full test/build/strict-Clippy suite passed
again in the final rows. That superseded failure is retained in this ledger.

Two broad checks remain blocked by existing code, reproduced from untouched
public HEAD extracted under ignored `target/issue302-evidence/baseline`:

- GPU-wide `mikui-wgpu --all-features --all-targets` strict Clippy reports
  unused plain pipeline builders and the compiler's new constant-chunk lint
  in existing GPU/capture fixtures. The base's `--features gpu-tests` command
  has the same 29 error messages (including multiplicities). Ordinary and shaping/legacy feature suites pass strict
  Clippy without suppressions. The all-feature GPU test targets build with
  `--no-run`; adapter-specific readbacks execute separately.
- The broad WGPU wasm `cargo test --no-run` builds native-only unit tests,
  producing unresolved native helpers/types and `wgpu::naga` imports on both
  base and changed sources: the same 59 error messages, including multiplicities. Production wasm builds and strict Clippy pass.
  The new bridge integration test compiles for wasm in both default and
  no-default feature lanes, independently of those native-only unit tests.

The four incompatible-backend checks intentionally return 101 with
`enable exactly one primary backend feature`. They are rejection tests.
Compilation of wasm test artifacts is not browser or GPU execution.

## Exact scoped matrix

| Scope | Command | Exit | Seconds |
| --- | --- | ---: | ---: |
| native | `cargo test --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked` | 0 | 134.56 |
| native | `cargo build --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked` | 0 | 4.09 |
| native | `cargo clippy --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --all-targets --locked -- -D warnings` | 0 | 23.5 |
| native | `cargo test -p console-showcase --locked` | 0 | 6.68 |
| native | `cargo build -p console-showcase --locked` | 0 | 0.3 |
| native | `cargo clippy -p console-showcase --all-targets --locked -- -D warnings` | 0 | 3.47 |
| native | `cargo test -p web-showcase --locked` | 0 | 3.94 |
| native | `cargo build -p web-showcase --locked` | 0 | 0.23 |
| native | `cargo clippy -p web-showcase --all-targets --locked -- -D warnings` | 0 | 3.26 |
| native | `cargo test -p native-showcase --locked` | 0 | 17.31 |
| native | `cargo build -p native-showcase --locked` | 0 | 0.62 |
| native | `cargo clippy -p native-showcase --all-targets --locked -- -D warnings` | 0 | 8.7 |
| native | `cargo test -p mikui-core --all-features --locked` | 0 | 3.61 |
| native | `cargo build -p mikui-core --all-features --locked` | 0 | 0.78 |
| native | `cargo clippy -p mikui-core --all-features --all-targets --locked -- -D warnings` | 0 | 1.48 |
| native | `cargo test -p mikui-runtime --all-features --locked` | 0 | 3.88 |
| native | `cargo build -p mikui-runtime --all-features --locked` | 0 | 0.08 |
| native | `cargo clippy -p mikui-runtime --all-features --all-targets --locked -- -D warnings` | 0 | 0.86 |
| native | `cargo test -p mikui-text --all-features --locked` | 0 | 15.74 |
| native | `cargo build -p mikui-text --all-features --locked` | 0 | 0.13 |
| native | `cargo clippy -p mikui-text --all-features --all-targets --locked -- -D warnings` | 0 | 5.17 |
| native | `cargo test -p mikui-web --all-features --locked` | 0 | 14.87 |
| native | `cargo build -p mikui-web --all-features --locked` | 0 | 0.13 |
| native | `cargo clippy -p mikui-web --all-features --all-targets --locked -- -D warnings` | 0 | 5.06 |
| native | `cargo test -p mikui-console --all-features --locked` | 0 | 4.76 |
| native | `cargo build -p mikui-console --all-features --locked` | 0 | 0.11 |
| native | `cargo clippy -p mikui-console --all-features --all-targets --locked -- -D warnings` | 0 | 0.83 |
| native | `cargo test -p mikui-vector2d --all-features --locked` | 0 | 1.35 |
| native | `cargo build -p mikui-vector2d --all-features --locked` | 0 | 0.08 |
| native | `cargo clippy -p mikui-vector2d --all-features --all-targets --locked -- -D warnings` | 0 | 0.39 |
| native | `cargo test -p mikui-vector2d-wgpu --all-features --locked` | 0 | 0.88 |
| native | `cargo build -p mikui-vector2d-wgpu --all-features --locked` | 0 | 0.11 |
| native | `cargo clippy -p mikui-vector2d-wgpu --all-features --all-targets --locked -- -D warnings` | 0 | 0.4 |
| native | `cargo test -p mikui-text --features opentype-shaping --locked` | 0 | 3.19 |
| native | `cargo build -p mikui-text --features opentype-shaping --locked` | 0 | 0.11 |
| native | `cargo clippy -p mikui-text --features opentype-shaping --all-targets --locked -- -D warnings` | 0 | 0.14 |
| native | `cargo test -p mikui-wgpu --features opentype-shaping --locked` | 0 | 43.71 |
| native | `cargo build -p mikui-wgpu --features opentype-shaping --locked` | 0 | 0.12 |
| native | `cargo clippy -p mikui-wgpu --features opentype-shaping --all-targets --locked -- -D warnings` | 0 | 7.51 |
| native | `cargo test -p mikui-wgpu --no-default-features --locked` | 0 | 33.75 |
| native | `cargo build -p mikui-wgpu --no-default-features --locked` | 0 | 0.11 |
| native | `cargo clippy -p mikui-wgpu --no-default-features --all-targets --locked -- -D warnings` | 0 | 2.41 |
| native | `cargo test -p mikui-wgpu --no-default-features --features opentype-shaping --locked` | 0 | 34.64 |
| native | `cargo build -p mikui-wgpu --no-default-features --features opentype-shaping --locked` | 0 | 0.11 |
| native | `cargo clippy -p mikui-wgpu --no-default-features --features opentype-shaping --all-targets --locked -- -D warnings` | 101 | 2.54 |
| native | `cargo test -p mikui-c --no-default-features --features console --locked` | 0 | 5.26 |
| native | `cargo build -p mikui-c --no-default-features --features console --locked` | 0 | 0.14 |
| native | `cargo clippy -p mikui-c --no-default-features --features console --all-targets --locked -- -D warnings` | 0 | 3.44 |
| native | `cargo test -p mikui-c --no-default-features --features web --locked` | 0 | 1.73 |
| native | `cargo build -p mikui-c --no-default-features --features web --locked` | 0 | 0.12 |
| native | `cargo clippy -p mikui-c --no-default-features --features web --all-targets --locked -- -D warnings` | 0 | 1.02 |
| native | `cargo test -p mikui-py --no-default-features --features parity-test,console --locked` | 0 | 9.53 |
| native | `cargo build -p mikui-py --no-default-features --features parity-test,console --locked` | 0 | 2.02 |
| native | `cargo clippy -p mikui-py --no-default-features --features parity-test,console --all-targets --locked -- -D warnings` | 0 | 4.19 |
| native | `cargo test -p mikui --no-default-features --locked` | 0 | 1.43 |
| native | `cargo build -p mikui --no-default-features --locked` | 0 | 0.09 |
| native | `cargo clippy -p mikui --no-default-features --all-targets --locked -- -D warnings` | 0 | 0.28 |
| native | `cargo test -p mikui --no-default-features --features web --locked` | 0 | 2.07 |
| native | `cargo build -p mikui --no-default-features --features web --locked` | 0 | 0.09 |
| native | `cargo clippy -p mikui --no-default-features --features web --all-targets --locked -- -D warnings` | 0 | 0.68 |
| native | `cargo test -p mikui --no-default-features --features console --locked` | 0 | 1.35 |
| native | `cargo build -p mikui --no-default-features --features console --locked` | 0 | 0.09 |
| native | `cargo clippy -p mikui --no-default-features --features console --all-targets --locked -- -D warnings` | 0 | 0.27 |
| native | `cargo test -p mikui --no-default-features --features wgpu --locked` | 0 | 1.64 |
| native | `cargo build -p mikui --no-default-features --features wgpu --locked` | 0 | 0.12 |
| native | `cargo clippy -p mikui --no-default-features --features wgpu --all-targets --locked -- -D warnings` | 0 | 0.33 |
| native | `cargo test -p mikui --no-default-features --features wgpu,slug --locked` | 0 | 2.87 |
| native | `cargo build -p mikui --no-default-features --features wgpu,slug --locked` | 0 | 0.12 |
| native | `cargo clippy -p mikui --no-default-features --features wgpu,slug --all-targets --locked -- -D warnings` | 0 | 1.0 |
| native | `cargo test -p atoms-on-wgpu --no-default-features --locked` | 0 | 1.2 |
| native | `cargo build -p atoms-on-wgpu --no-default-features --locked` | 0 | 0.48 |
| native | `cargo clippy -p atoms-on-wgpu --no-default-features --all-targets --locked -- -D warnings` | 0 | 0.33 |
| native | `cargo test -p atoms-on-wgpu --no-default-features --features slug --locked` | 0 | 1.2 |
| native | `cargo build -p atoms-on-wgpu --no-default-features --features slug --locked` | 0 | 0.57 |
| native | `cargo clippy -p atoms-on-wgpu --no-default-features --features slug --all-targets --locked -- -D warnings` | 0 | 0.33 |
| native | `cargo test -p text --no-default-features --locked` | 0 | 0.36 |
| native | `cargo build -p text --no-default-features --locked` | 0 | 0.18 |
| native | `cargo clippy -p text --no-default-features --all-targets --locked -- -D warnings` | 0 | 0.17 |
| native | `cargo test -p text --no-default-features --features slug --locked` | 0 | 0.51 |
| native | `cargo build -p text --no-default-features --features slug --locked` | 0 | 0.45 |
| native | `cargo clippy -p text --no-default-features --features slug --all-targets --locked -- -D warnings` | 0 | 0.23 |
| native | `cargo test -p vector-showcase --no-default-features --locked` | 0 | 0.57 |
| native | `cargo build -p vector-showcase --no-default-features --locked` | 0 | 0.45 |
| native | `cargo clippy -p vector-showcase --no-default-features --all-targets --locked -- -D warnings` | 0 | 0.24 |
| native | `cargo test -p vector-showcase --no-default-features --features slug --locked` | 0 | 0.61 |
| native | `cargo build -p vector-showcase --no-default-features --features slug --locked` | 0 | 0.54 |
| native | `cargo clippy -p vector-showcase --no-default-features --features slug --all-targets --locked -- -D warnings` | 0 | 0.26 |
| native | `cargo test -p host-embed-wgpu --no-default-features --locked` | 0 | 1.08 |
| native | `cargo build -p host-embed-wgpu --no-default-features --locked` | 0 | 0.59 |
| native | `cargo clippy -p host-embed-wgpu --no-default-features --all-targets --locked -- -D warnings` | 0 | 0.38 |
| native | `cargo test -p native-showcase --no-default-features --features wgpu --locked` | 0 | 1.84 |
| native | `cargo build -p native-showcase --no-default-features --features wgpu --locked` | 0 | 0.45 |
| native | `cargo clippy -p native-showcase --no-default-features --features wgpu --all-targets --locked -- -D warnings` | 0 | 1.05 |
| native | `cargo test -p gamepad-scroll --features game --locked` | 0 | 7.88 |
| native | `cargo build -p gamepad-scroll --features game --locked` | 0 | 0.5 |
| native | `cargo clippy -p gamepad-scroll --features game --all-targets --locked -- -D warnings` | 0 | 5.57 |
| native | `cargo test -p host-embed-bevy --features bevy --locked` | 0 | 77.85 |
| native | `cargo build -p host-embed-bevy --features bevy --locked` | 0 | 2.41 |
| native | `cargo clippy -p host-embed-bevy --features bevy --all-targets --locked -- -D warnings` | 0 | 29.47 |
| native | `cargo test -p mikui-wgpu --all-features --no-run --locked` | 0 | 9.8 |
| native | `cargo test -p mikui-wgpu --no-default-features --features gpu-tests,opentype-shaping --test latin_text_bridge --locked -- --nocapture` | 0 | 2.51 |
| native | `cargo test -p mikui-wgpu --no-default-features --features slug,gpu-tests,opentype-shaping --test latin_text_bridge --locked -- --nocapture` | 0 | 3.71 |
| native | `cargo test -p mikui-wgpu --features gpu-tests --test shaped_run_placement --locked` | 0 | 3.4 |
| wasm | `cargo build -p mikui-text --target wasm32-unknown-unknown --locked` | 0 | 5.6 |
| wasm | `cargo clippy -p mikui-text --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 2.64 |
| wasm | `cargo build -p mikui-text --features opentype-shaping --target wasm32-unknown-unknown --locked` | 0 | 9.23 |
| wasm | `cargo clippy -p mikui-text --features opentype-shaping --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 5.21 |
| wasm | `cargo build -p mikui-core --target wasm32-unknown-unknown --locked` | 0 | 7.68 |
| wasm | `cargo clippy -p mikui-core --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 2.28 |
| wasm | `cargo build -p mikui-web --target wasm32-unknown-unknown --locked` | 0 | 6.94 |
| wasm | `cargo clippy -p mikui-web --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 5.99 |
| wasm | `cargo build -p mikui --no-default-features --features web --target wasm32-unknown-unknown --locked` | 0 | 0.18 |
| wasm | `cargo clippy -p mikui --no-default-features --features web --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 0.18 |
| wasm | `cargo build -p web-showcase --target wasm32-unknown-unknown --locked` | 0 | 1.36 |
| wasm | `cargo clippy -p web-showcase --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 0.78 |
| wasm | `cargo build -p mikui-wgpu --no-default-features --target wasm32-unknown-unknown --locked` | 0 | 9.12 |
| wasm | `cargo clippy -p mikui-wgpu --no-default-features --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 7.54 |
| wasm | `cargo build -p mikui-wgpu --no-default-features --features opentype-shaping --target wasm32-unknown-unknown --locked` | 0 | 13.41 |
| wasm | `cargo clippy -p mikui-wgpu --no-default-features --features opentype-shaping --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 8.29 |
| wasm | `cargo build -p mikui-wgpu --features opentype-shaping --target wasm32-unknown-unknown --locked` | 0 | 1.64 |
| wasm | `cargo clippy -p mikui-wgpu --features opentype-shaping --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 1.36 |
| wasm | `cargo build -p mikui-web --features webgpu --target wasm32-unknown-unknown --locked` | 0 | 8.33 |
| wasm | `cargo clippy -p mikui-web --features webgpu --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 6.99 |
| wasm | `cargo build -p shadcn-parity --features webgpu-canvas --target wasm32-unknown-unknown --locked` | 0 | 8.1 |
| wasm | `cargo clippy -p shadcn-parity --features webgpu-canvas --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 6.54 |
| wasm | `cargo test -p mikui-text --features opentype-shaping --target wasm32-unknown-unknown --no-run --locked` | 0 | 2.84 |
| wasm | `cargo test -p mikui-core --target wasm32-unknown-unknown --no-run --locked` | 0 | 1.79 |
| wasm | `cargo test -p mikui-web --target wasm32-unknown-unknown --no-run --locked` | 0 | 9.24 |
| wasm | `cargo test -p mikui-wgpu --features opentype-shaping --target wasm32-unknown-unknown --no-run --locked` | 101 | 2.02 |
| msrv | `cargo check -p mikui-text --features opentype-shaping --all-targets --locked` | 0 | 8.77 |
| native | `cargo check -p mikui --no-default-features --features web,console --locked` | 101 | 1.88 |
| native | `cargo check -p mikui --no-default-features --features web,wgpu --locked` | 101 | 1.77 |
| native | `cargo check -p mikui --no-default-features --features console,wgpu --locked` | 101 | 3.47 |
| native | `cargo check -p mikui --no-default-features --features web,console,wgpu --locked` | 101 | 0.16 |
| native | `cargo build --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --release --locked` | 0 | 81.54 |
| native | `cargo test -p mikui-text --all-features --locked` | 0 | 8.79 |
| native | `cargo build -p mikui-text --all-features --locked` | 0 | 0.15 |
| native | `cargo clippy -p mikui-text --all-features --all-targets --locked -- -D warnings` | 0 | 1.05 |
| native | `cargo test -p mikui-wgpu --no-default-features --features opentype-shaping --locked` | 0 | 37.56 |
| native | `cargo build -p mikui-wgpu --no-default-features --features opentype-shaping --locked` | 0 | 0.27 |
| native | `cargo clippy -p mikui-wgpu --no-default-features --features opentype-shaping --all-targets --locked -- -D warnings` | 0 | 3.78 |
| native | `cargo test -p mikui-wgpu --features opentype-shaping --locked` | 0 | 37.71 |
| native | `cargo build -p mikui-wgpu --features opentype-shaping --locked` | 0 | 0.13 |
| native | `cargo clippy -p mikui-wgpu --features opentype-shaping --all-targets --locked -- -D warnings` | 0 | 3.13 |
| wasm | `cargo test -p mikui-wgpu --features opentype-shaping --test latin_text_bridge --target wasm32-unknown-unknown --no-run --locked` | 0 | 0.17 |
| wasm | `cargo test -p mikui-wgpu --no-default-features --features opentype-shaping --test latin_text_bridge --target wasm32-unknown-unknown --no-run --locked` | 0 | 0.65 |
| native | `cargo clippy -p mikui-wgpu --all-features --all-targets --locked -- -D warnings` | 101 | 3.38 |
| native-baseline | `cargo clippy --manifest-path target/issue302-evidence/baseline/Cargo.toml -p mikui-wgpu --features gpu-tests --all-targets --locked -- -D warnings` | 101 | 3.47 |
| wasm-baseline | `cargo test --manifest-path target/issue302-evidence/baseline/Cargo.toml -p mikui-wgpu --target wasm32-unknown-unknown --no-run --locked` | 101 | 1.33 |
| native | `cargo test -p mikui-wgpu --no-default-features --features gpu-tests,opentype-shaping --test latin_text_bridge --locked -- --nocapture` | 0 | 1.96 |
| native | `cargo test -p mikui-wgpu --no-default-features --features slug,gpu-tests,opentype-shaping --test latin_text_bridge --locked -- --nocapture` | 0 | 3.52 |
| native | `cargo test -p mikui-wgpu --features gpu-tests --test shaped_run_placement --locked` | 0 | 2.01 |
| native | `cargo test -p mikui-wgpu --all-features --no-run --locked` | 0 | 0.86 |
| native | `cargo clippy -p mikui-wgpu --features opentype-shaping --all-targets --locked -- -D warnings` | 0 | 0.56 |
| wasm | `cargo test -p mikui-wgpu --features opentype-shaping --test latin_text_bridge --target wasm32-unknown-unknown --no-run --locked` | 0 | 0.86 |
| native | `cargo clippy -p mikui-wgpu --no-default-features --features opentype-shaping --all-targets --locked -- -D warnings` | 0 | 0.27 |
| wasm | `cargo test -p mikui-wgpu --no-default-features --features opentype-shaping --test latin_text_bridge --target wasm32-unknown-unknown --no-run --locked` | 0 | 0.41 |

## Actual GPU execution

Metal commands appear in the matrix above. Both feature lanes assert a Metal
adapter; the observed device was **Apple M4 Max**. The Linux commands below
assert Vulkan and CPU device type, with the Lavapipe ICD selected explicitly.

```sh
export VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.aarch64.json
export VK_ICD_FILENAMES="$VK_DRIVER_FILES"
export XDG_RUNTIME_DIR=/tmp CARGO_TARGET_DIR=/target
cargo test -p mikui-wgpu --no-default-features --features gpu-tests,opentype-shaping --test latin_text_bridge --locked -- --nocapture
cargo test -p mikui-wgpu --no-default-features --features slug,gpu-tests,opentype-shaping --test latin_text_bridge --locked -- --nocapture
cargo test -p mikui-wgpu --features gpu-tests --test shaped_run_placement --locked
```

Docker uses the public checkout mounted read-only as `/workspace`, working
directory `/workspace`, the separate target volume at `/target`, and the
public registry cache at `/usr/local/cargo/registry`. It uses an empty local
Docker config, without credential mounts. The same two-job/debug=0/nonincremental
settings apply. The image's actual adapter and test summaries are recorded below.

```text
Latin bridge adapter: AdapterInfo { name: "llvmpipe (LLVM 15.0.6, 128 bits)", vendor: 65541, device: 0, device_type: Cpu, device_pci_bus_id: "", driver: "llvmpipe", driver_info: "Mesa 22.3.6 (LLVM 15.0.6)", backend: Vulkan, subgroup_min_size: 4, subgroup_max_size: 4, transient_saves_memory: Some(false), limit_bucket: None }
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.12s
Latin bridge adapter: AdapterInfo { name: "llvmpipe (LLVM 15.0.6, 128 bits)", vendor: 65541, device: 0, device_type: Cpu, device_pci_bus_id: "", driver: "llvmpipe", driver_info: "Mesa 22.3.6 (LLVM 15.0.6)", backend: Vulkan, subgroup_min_size: 4, subgroup_max_size: 4, transient_saves_memory: Some(false), limit_bucket: None }
Latin bridge adapter: AdapterInfo { name: "llvmpipe (LLVM 15.0.6, 128 bits)", vendor: 65541, device: 0, device_type: Cpu, device_pci_bus_id: "", driver: "llvmpipe", driver_info: "Mesa 22.3.6 (LLVM 15.0.6)", backend: Vulkan, subgroup_min_size: 4, subgroup_max_size: 4, transient_saves_memory: Some(false), limit_bucket: None }
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.42s
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.91s
```

The Slug-enabled bridge readback test covers 4 faces × 15 caps × 2 consumers =
120 positive byte-exact RGBA comparisons per backend, against independently
positioned zero-offset reference glyphs. Offset removal/reversal/doubling must
change pixels in both consumers; legacy scalar layout must differ. An extra
final-space advance leaves pixels unchanged but fails independent geometry.
The bitmap-only lane checks deterministic bridge rejection and actual visible
bitmap paint. The separate #773 fixture preserves its supplied geometry and checks its mark
controls and 56 positive readback cases per backend.

## Executed wasm bridge

Regenerate and execute this consumer with
`python3 docs/reports/302-latin-bridge-probe.py`.

A separate cdylib consumer depends only on `mikui-text` with the shaping gate,
uses the same pinned Lato Regular font and original source, calls the actual
`layout_latin_span`, and consumes width, glyph count, source mapping, raised-mark
offset and width-rejection result through six runtime-selected exports.

```sh
cargo metadata --manifest-path target/issue302-evidence/bridge-probe/Cargo.toml --format-version 1 --offline
cargo build --manifest-path target/issue302-evidence/bridge-probe/Cargo.toml --release --locked --target wasm32-unknown-unknown
node -e 'WebAssembly.instantiate(require("fs").readFileSync(process.argv[1]),{}).then(r=>console.log(JSON.stringify(Array.from({length:6},(_,i)=>r.instance.exports.probe(i)))))' target/issue302-probe/wasm32-unknown-unknown/release/latin_bridge_probe.wasm
```

Export results: `[131.6634979248047, 15, 1, 20, 4.507999897003174, 1]`. Independent expectations: `[131.6635, 15, 1, 20, 4.508, 1]`; all agree within 0.0001. No imports or browser/GPU execution are involved.

Final `cargo fmt --all -- --check` and `git diff --check` pass. Raw command logs, matrix JSON, probe sources/lock and readback assertions remain local under ignored `target/issue302-evidence`.
