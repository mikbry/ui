# #302 exact validation command ledger

Base `1c935503`, macOS aarch64, completed 2026-12-13. Commands ran sequentially;
Cargo jobs and Rust test threads were capped at two. Native Cargo/Rust/Clippy:
Homebrew 1.100.1. Final wasm: rustup stable 1.100.1, with its installed wasm std.
Final MSRV: compiler and Cargo pinned to rustup 1.87.0.

All rows use this environment, from the repository root:

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 RUST_TEST_THREADS=2
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
export CARGO_PROFILE_DEV_BUILD_OVERRIDE_DEBUG=0 CARGO_PROFILE_TEST_BUILD_OVERRIDE_DEBUG=0
export CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_DEBUG=0
export TMPDIR="$PWD/target/issue302-evidence/tmp"
```

The scope column sets `CARGO_TARGET_DIR="$PWD/target/issue302-<scope>"`.
`native` retains the initial Homebrew PATH. `wasm-rustup` prepends the directory
of `rustup which --toolchain stable rustc` to PATH and sets RUSTC to that exact
path and RUSTDOC to its sibling `rustdoc`. `msrv-pinned` does the same for
`--toolchain 1.87.0`. Initial `wasm` and `msrv` attempts did not pin RUSTC.
The cache's `.rustc_info.json` confirms that the initial msrv attempt used
1.100.1 and the final pinned attempt used 1.87.0. These caches were not mixed.

Raw logs, full literal environments/absolute paths, and elapsed seconds are
retained in ignored `target/issue302-evidence/{results,extra-results}.json`
and the per-command `.log` files named there. The table preserves executable,
argument order and flags. Durations are observed wall time, not benchmarks.

## Initial matrix and environmental failures

All native rows and the license audit succeeded. The 17 wasm failures are
E0463 (missing core/std in Homebrew's installation). The two `--bins` frontend
Clippy rows skipped absent targets; both were replaced by real `--lib` checks.
The initial MSRV row is not accepted as MSRV proof because PATH shadowed rustc.
These superseded attempts are retained here rather than counted as passing proof.

| Scope | Command | Exit | Seconds |
| --- | --- | --- | --- |
| native | `cargo test --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked` | 0 | 120.1 |
| native | `cargo build --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked` | 0 | 2.87 |
| native | `cargo clippy --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked --all-targets -- -D warnings` | 0 | 21.3 |
| native | `cargo test -p console-showcase --locked` | 0 | 5.21 |
| native | `cargo build -p console-showcase --locked` | 0 | 0.27 |
| native | `cargo clippy -p console-showcase --locked --all-targets -- -D warnings` | 0 | 3.48 |
| native | `cargo test -p web-showcase --locked` | 0 | 4.0 |
| native | `cargo build -p web-showcase --locked` | 0 | 1.87 |
| native | `cargo clippy -p web-showcase --locked --all-targets -- -D warnings` | 0 | 3.4 |
| native | `cargo test -p native-showcase --locked` | 0 | 18.3 |
| native | `cargo build -p native-showcase --locked` | 0 | 0.79 |
| native | `cargo clippy -p native-showcase --locked --all-targets -- -D warnings` | 0 | 9.92 |
| native | `cargo test -p mikui-core --all-features --locked` | 0 | 4.44 |
| native | `cargo clippy -p mikui-core --all-features --all-targets --locked -- -D warnings` | 0 | 1.37 |
| native | `cargo test -p mikui-runtime --all-features --locked` | 0 | 4.7 |
| native | `cargo clippy -p mikui-runtime --all-features --all-targets --locked -- -D warnings` | 0 | 0.86 |
| native | `cargo test -p mikui-text --all-features --locked` | 0 | 10.53 |
| native | `cargo clippy -p mikui-text --all-features --all-targets --locked -- -D warnings` | 0 | 0.88 |
| native | `cargo test -p mikui-web --all-features --locked` | 0 | 24.16 |
| native | `cargo clippy -p mikui-web --all-features --all-targets --locked -- -D warnings` | 0 | 4.8 |
| native | `cargo test -p mikui-console --all-features --locked` | 0 | 3.78 |
| native | `cargo clippy -p mikui-console --all-features --all-targets --locked -- -D warnings` | 0 | 0.81 |
| native | `cargo test -p mikui-vector2d --all-features --locked` | 0 | 1.76 |
| native | `cargo clippy -p mikui-vector2d --all-features --all-targets --locked -- -D warnings` | 0 | 0.47 |
| native | `cargo test -p mikui-vector2d-wgpu --all-features --locked` | 0 | 1.0 |
| native | `cargo clippy -p mikui-vector2d-wgpu --all-features --all-targets --locked -- -D warnings` | 0 | 0.47 |
| native | `cargo test -p mikui-text --features opentype-shaping --locked` | 0 | 2.97 |
| native | `cargo build -p mikui-text --features opentype-shaping --locked` | 0 | 0.11 |
| msrv | `rustup run 1.87.0 cargo check -p mikui-text --features opentype-shaping --all-targets --locked` | 0 | 8.22 |
| native | `cargo test -p mikui-wgpu --all-features --no-run --locked` | 0 | 6.84 |
| native | `cargo test -p mikui-wgpu --no-default-features --locked` | 0 | 38.34 |
| native | `cargo build -p mikui-wgpu --no-default-features --locked` | 0 | 0.16 |
| native | `cargo clippy -p mikui-wgpu --no-default-features --locked --all-targets -- -D warnings` | 0 | 3.06 |
| native | `cargo test -p mikui-c --no-default-features --features console --locked` | 0 | 6.32 |
| native | `cargo build -p mikui-c --no-default-features --features console --locked` | 0 | 0.14 |
| native | `cargo clippy -p mikui-c --no-default-features --features console --locked --all-targets -- -D warnings` | 0 | 3.85 |
| native | `cargo test -p mikui-c --no-default-features --features web --locked` | 0 | 2.09 |
| native | `cargo build -p mikui-c --no-default-features --features web --locked` | 0 | 0.2 |
| native | `cargo clippy -p mikui-c --no-default-features --features web --locked --all-targets -- -D warnings` | 0 | 1.16 |
| native | `cargo test -p mikui --no-default-features --features web --locked` | 0 | 2.27 |
| native | `cargo build -p mikui --no-default-features --features web --locked` | 0 | 0.09 |
| native | `cargo clippy -p mikui --no-default-features --features web --locked --all-targets -- -D warnings` | 0 | 0.68 |
| native | `cargo test -p mikui --no-default-features --features console --locked` | 0 | 1.86 |
| native | `cargo build -p mikui --no-default-features --features console --locked` | 0 | 0.09 |
| native | `cargo clippy -p mikui --no-default-features --features console --locked --all-targets -- -D warnings` | 0 | 0.25 |
| native | `cargo test -p mikui --no-default-features --features wgpu --locked` | 0 | 1.82 |
| native | `cargo build -p mikui --no-default-features --features wgpu --locked` | 0 | 0.12 |
| native | `cargo clippy -p mikui --no-default-features --features wgpu --locked --all-targets -- -D warnings` | 0 | 0.33 |
| native | `cargo test -p mikui --no-default-features --features wgpu,slug --locked` | 0 | 3.89 |
| native | `cargo build -p mikui --no-default-features --features wgpu,slug --locked` | 0 | 0.14 |
| native | `cargo clippy -p mikui --no-default-features --features wgpu,slug --locked --all-targets -- -D warnings` | 0 | 1.1 |
| native | `cargo test -p mikui --no-default-features --locked` | 0 | 3.22 |
| native | `cargo build -p mikui --no-default-features --locked` | 0 | 0.1 |
| native | `cargo clippy -p mikui --no-default-features --locked --all-targets -- -D warnings` | 0 | 0.25 |
| native | `cargo test -p atoms-on-wgpu --no-default-features --features slug --locked` | 0 | 2.26 |
| native | `cargo build -p atoms-on-wgpu --no-default-features --features slug --locked` | 0 | 0.57 |
| native | `cargo clippy -p atoms-on-wgpu --no-default-features --features slug --locked --all-targets -- -D warnings` | 0 | 0.35 |
| native | `cargo test -p text --no-default-features --features slug --locked` | 0 | 0.61 |
| native | `cargo build -p text --no-default-features --features slug --locked` | 0 | 0.51 |
| native | `cargo clippy -p text --no-default-features --features slug --locked --all-targets -- -D warnings` | 0 | 0.25 |
| native | `cargo test -p vector-showcase --no-default-features --features slug --locked` | 0 | 1.04 |
| native | `cargo build -p vector-showcase --no-default-features --features slug --locked` | 0 | 0.68 |
| native | `cargo clippy -p vector-showcase --no-default-features --features slug --locked --all-targets -- -D warnings` | 0 | 0.31 |
| native | `cargo test -p atoms-on-wgpu --no-default-features --locked` | 0 | 2.14 |
| native | `cargo build -p atoms-on-wgpu --no-default-features --locked` | 0 | 0.74 |
| native | `cargo clippy -p atoms-on-wgpu --no-default-features --locked --all-targets -- -D warnings` | 0 | 0.52 |
| native | `cargo test -p text --no-default-features --locked` | 0 | 0.46 |
| native | `cargo build -p text --no-default-features --locked` | 0 | 0.27 |
| native | `cargo clippy -p text --no-default-features --locked --all-targets -- -D warnings` | 0 | 0.27 |
| native | `cargo test -p vector-showcase --no-default-features --locked` | 0 | 0.7 |
| native | `cargo build -p vector-showcase --no-default-features --locked` | 0 | 0.8 |
| native | `cargo clippy -p vector-showcase --no-default-features --locked --all-targets -- -D warnings` | 0 | 0.31 |
| native | `cargo test -p host-embed-wgpu --no-default-features --locked` | 0 | 1.52 |
| native | `cargo build -p host-embed-wgpu --no-default-features --locked` | 0 | 0.89 |
| native | `cargo clippy -p host-embed-wgpu --no-default-features --locked --all-targets -- -D warnings` | 0 | 0.51 |
| native | `cargo test -p native-showcase --no-default-features --features wgpu --locked` | 0 | 2.98 |
| native | `cargo build -p native-showcase --no-default-features --features wgpu --locked` | 0 | 0.65 |
| native | `cargo clippy -p native-showcase --no-default-features --features wgpu --locked --all-targets -- -D warnings` | 0 | 1.32 |
| native | `cargo test -p gamepad-scroll --features game --locked` | 0 | 9.79 |
| native | `cargo build -p gamepad-scroll --features game --locked` | 0 | 0.54 |
| native | `cargo clippy -p gamepad-scroll --features game --locked --all-targets -- -D warnings` | 0 | 5.94 |
| native | `cargo test -p host-embed-bevy --features bevy --locked` | 0 | 92.44 |
| native | `cargo build -p host-embed-bevy --features bevy --locked` | 0 | 3.51 |
| native | `cargo clippy -p host-embed-bevy --features bevy --locked --all-targets -- -D warnings` | 0 | 39.34 |
| wasm | `cargo build -p mikui-text --target wasm32-unknown-unknown --locked` | 101 | 2.02 |
| wasm | `cargo clippy -p mikui-text --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 101 | 0.18 |
| wasm | `cargo build -p mikui-text --features opentype-shaping --target wasm32-unknown-unknown --locked` | 101 | 0.99 |
| wasm | `cargo clippy -p mikui-text --features opentype-shaping --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 101 | 0.3 |
| wasm | `cargo build -p mikui-core --target wasm32-unknown-unknown --locked` | 101 | 1.54 |
| wasm | `cargo clippy -p mikui-core --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 101 | 0.2 |
| wasm | `cargo build -p mikui-web --target wasm32-unknown-unknown --locked` | 101 | 0.22 |
| wasm | `cargo clippy -p mikui-web --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 101 | 0.35 |
| wasm | `cargo build -p mikui --no-default-features --features web --target wasm32-unknown-unknown --locked` | 101 | 1.56 |
| wasm | `cargo clippy -p mikui --no-default-features --features web --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 101 | 0.28 |
| wasm | `cargo build -p web-showcase --target wasm32-unknown-unknown --locked` | 101 | 1.68 |
| wasm | `cargo clippy -p web-showcase --target wasm32-unknown-unknown --bins --locked -- -D warnings` | 0 | 0.2 |
| wasm | `cargo build -p mikui-wgpu --no-default-features --target wasm32-unknown-unknown --locked` | 101 | 0.84 |
| wasm | `cargo clippy -p mikui-wgpu --no-default-features --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 101 | 0.34 |
| wasm | `cargo build -p mikui-web --features webgpu --target wasm32-unknown-unknown --locked` | 101 | 0.24 |
| wasm | `cargo clippy -p mikui-web --features webgpu --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 101 | 0.37 |
| wasm | `cargo build -p shadcn-parity --features webgpu-canvas --target wasm32-unknown-unknown --locked` | 101 | 0.31 |
| wasm | `cargo clippy -p shadcn-parity --features webgpu-canvas --target wasm32-unknown-unknown --bins --locked -- -D warnings` | 0 | 0.29 |
| wasm | `cargo test -p mikui-text --features opentype-shaping --target wasm32-unknown-unknown --no-run --locked` | 101 | 0.25 |
| native | `cargo deny --all-features --locked check licenses` | 0 | 0.79 |

## Final target, compiler and compatibility checks

Every row passed its expectation. The four backend-conflict rows intentionally
return 101 and contain `enable exactly one primary backend feature`. The wasm
suite compiles Rust test artifacts with `--no-run`; it does not claim browser
or GPU execution. The footprint probe separately executes the adapter in Node.

| Scope | Command | Exit | Seconds |
| --- | --- | --- | --- |
| wasm-rustup | `cargo build -p mikui-text --target wasm32-unknown-unknown --locked` | 0 | 7.76 |
| wasm-rustup | `cargo clippy -p mikui-text --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 3.39 |
| wasm-rustup | `cargo build -p mikui-text --features opentype-shaping --target wasm32-unknown-unknown --locked` | 0 | 11.65 |
| wasm-rustup | `cargo clippy -p mikui-text --features opentype-shaping --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 6.04 |
| wasm-rustup | `cargo build -p mikui-core --target wasm32-unknown-unknown --locked` | 0 | 7.74 |
| wasm-rustup | `cargo clippy -p mikui-core --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 2.32 |
| wasm-rustup | `cargo build -p mikui-web --target wasm32-unknown-unknown --locked` | 0 | 7.23 |
| wasm-rustup | `cargo clippy -p mikui-web --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 7.56 |
| wasm-rustup | `cargo build -p mikui --no-default-features --features web --target wasm32-unknown-unknown --locked` | 0 | 0.29 |
| wasm-rustup | `cargo clippy -p mikui --no-default-features --features web --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 0.26 |
| wasm-rustup | `cargo build -p web-showcase --target wasm32-unknown-unknown --locked` | 0 | 1.68 |
| wasm-rustup | `cargo clippy -p web-showcase --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 0.91 |
| wasm-rustup | `cargo build -p mikui-wgpu --no-default-features --target wasm32-unknown-unknown --locked` | 0 | 10.37 |
| wasm-rustup | `cargo clippy -p mikui-wgpu --no-default-features --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 7.72 |
| wasm-rustup | `cargo build -p mikui-web --features webgpu --target wasm32-unknown-unknown --locked` | 0 | 8.01 |
| wasm-rustup | `cargo clippy -p mikui-web --features webgpu --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 7.21 |
| wasm-rustup | `cargo build -p shadcn-parity --features webgpu-canvas --target wasm32-unknown-unknown --locked` | 0 | 8.27 |
| wasm-rustup | `cargo clippy -p shadcn-parity --features webgpu-canvas --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 7.09 |
| wasm-rustup | `cargo test -p mikui-text --features opentype-shaping --target wasm32-unknown-unknown --no-run --locked` | 0 | 3.06 |
| wasm-rustup | `cargo clippy -p mikui-text --features opentype-shaping --target wasm32-unknown-unknown --all-targets --locked -- -D warnings` | 0 | 1.29 |
| wasm-rustup | `cargo test -p mikui-core --target wasm32-unknown-unknown --no-run --locked` | 0 | 1.67 |
| wasm-rustup | `cargo test -p mikui-web --target wasm32-unknown-unknown --no-run --locked` | 0 | 9.16 |
| msrv-pinned | `cargo check -p mikui-text --features opentype-shaping --all-targets --locked` | 0 | 10.21 |
| native | `cargo check -p mikui --no-default-features --features web,console --locked` | 101 | 1.52 |
| native | `cargo check -p mikui --no-default-features --features web,wgpu --locked` | 101 | 1.95 |
| native | `cargo check -p mikui --no-default-features --features console,wgpu --locked` | 101 | 4.1 |
| native | `cargo check -p mikui --no-default-features --features web,console,wgpu --locked` | 101 | 0.19 |
| native | `cargo test -p mikui-py --no-default-features --features parity-test,console --locked` | 0 | 12.77 |
| native | `cargo build -p mikui-py --no-default-features --features parity-test,console --locked` | 0 | 2.16 |
| native | `cargo clippy -p mikui-py --no-default-features --features parity-test,console --locked --all-targets -- -D warnings` | 0 | 3.97 |
| native | `cargo build --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --release --locked` | 0 | 87.45 |
| native | `cargo fmt --all -- --check` | 0 | 1.94 |
| native | `git diff --check` | 0 | 0.06 |

## Dependency preparation and independent oracle

The optional dependency was added and the root lock was resolved with
`cargo metadata --format-version 1`, then all validation above used `--locked`.
`cargo update -p once_cell --precise 1.21.3` and
`cargo update -p quote --precise 1.0.40` both returned 101: the engine's
transitive requirements exclude those prior versions. The report lists the
only two existing package updates and eight new package versions.

```sh
cargo info harfrust@0.16.2
cargo fetch --locked
python3 crates/text/tests/fixtures/lato/generate_shaping_oracle.py
cargo tree -p mikui-text --edges normal,build --locked
cargo tree -p mikui-text --features opentype-shaping --edges normal,build --locked
cargo tree -p mikui-text --target wasm32-unknown-unknown --features opentype-shaping --edges normal,build --locked
cargo metadata --locked --format-version 1 --features mikui-text/opentype-shaping
```

The oracle generator requires `hb-shape (HarfBuzz) 11.2.1`; its exact subprocess
arguments are checked in beside the fonts. No shaping-engine output is used
to generate its own expectations. The native all-feature text suite passed
209 tests, including the four new engine integration tests. The aggregate
workspace test log reports 3370 passing tests (including doctests).

The aggregate rows exclude the three mutually exclusive backend showcases and
mikui-py as required by the macOS CI matrix. Each showcase is tested, built and
linted separately. Python is additionally tested, built and linted in the
supported embedded-Python `--no-default-features --features parity-test,console`
mode. GPU-feature tests are compiled with `--no-run`; no new GPU integration
or GPU-rendering claim is made.

## Executed linked-consumer footprint and target smoke

```sh
python3 docs/reports/302-shaping-footprint.py
```

The script pins the rustup stable installation for cargo/rustc/rustdoc, uses
`CARGO_TARGET_DIR="$PWD/target/issue302-footprint"`, the same two-job/debug=0/
nonincremental settings, and `CARGO_PROFILE_RELEASE_STRIP=none`. It creates an
independent workspace under `target/issue302-evidence/footprint-probe`, copies
the root lock, resolves that probe's lock offline once, then builds locked.
Native exports run through Python ctypes; wasm exports run through Node
22.14.0 with no imports. Both targets must agree, and their additional shaped
width must match the independent C++ HarfBuzz advance oracle.

An earlier optional stripping attempt exposed a missing libLLVM dependency
for this installation's rust-objcopy. The final measurements deliberately use
unstripped artifacts, with debug=0 and no stripping failure or size claim based
on the broken tool. This affects the measurement method, not engine validation.

The exact generated Cargo/Node argument lists follow (repository-absolute
paths are rendered relative to the repository root). Their full literal forms,
including PATH/RUSTC/RUSTDOC, are in `target/issue302-evidence/footprint.json`.
All return 0:

```sh
cargo metadata --manifest-path target/issue302-evidence/footprint-probe/Cargo.toml --format-version 1 --offline
cargo build --manifest-path target/issue302-evidence/footprint-probe/Cargo.toml --release --locked
cargo build --manifest-path target/issue302-evidence/footprint-probe/Cargo.toml --release --locked --features shaping
cargo build --manifest-path target/issue302-evidence/footprint-probe/Cargo.toml --release --locked --target wasm32-unknown-unknown
node -e 'const fs=require('"'"'fs'"'"'); WebAssembly.instantiate(fs.readFileSync(process.argv[1]),{}).then(r=>console.log(r.instance.exports.shape_probe(23)))' target/issue302-evidence/footprint-off.wasm
cargo build --manifest-path target/issue302-evidence/footprint-probe/Cargo.toml --release --locked --target wasm32-unknown-unknown --features shaping
node -e 'const fs=require('"'"'fs'"'"'); WebAssembly.instantiate(fs.readFileSync(process.argv[1]),{}).then(r=>console.log(r.instance.exports.shape_probe(23)))' target/issue302-evidence/footprint-on.wasm
```

| Target | Gate | Bytes | Gzip bytes | Export result at 23 px |
| --- | --- | ---: | ---: | ---: |
| aarch64-apple-darwin | off | 1314296 | 598507 | 133.23899841308594 |
| aarch64-apple-darwin | on | 2748920 | 1147162 | 264.9024963378906 |
| wasm32-unknown-unknown | off | 2560022 | 772251 | 133.23899841308594 |
| wasm32-unknown-unknown | on | 3842340 | 1160969 | 264.9024963378906 |

The exported function always consumes legacy layout; with the gate it adds
`ClusterLine::place()`'s final advance. Its additional 131.6635 px is checked
against the pinned 11449 font-unit HarfBuzz total. No font payload is omitted
from the off variant. Gzip uses Python's default compression level with mtime=0.
These are release consumer artifacts without LTO tuning; no performance or
renderer-size inference is claimed. Warm repeat timings are in the raw JSON.
