# #302 bidi planner validation commands

Base `1871af39` (#804), completed locally on 2026-12-13. No commit, push or
public mutation. No renderer source or default feature changed. No readable
`AGENTS.md` was found in the accessible checkout/ancestors; checked-in CI
provides the package/target exclusions used below.

## Final evidence

- Locked aggregate workspace tests: **3447 passed, 13 ignored**, no failures;
  dev/release build and strict all-target Clippy pass. The three mutually
  exclusive showcases are tested, built and strictly linted separately.
- All-feature text: **217 passed**, including six new planner tests and 33
  independent ICU source/base-direction cases. Final text and both Slug and
  bitmap-only shaping tests/build/strict Clippy pass after review corrections.
- Compatible optional-feature CPU/web/vector suites, Bevy, gamepad and the
  supported embedded-Python `parity-test,console` mode pass test/build/Clippy.
  Python is excluded from macOS aggregate commands as in repository CI.
- Rust **1.87.0** checks all text targets with shaping. Rust **1.100.1** runs
  native/Wasm checks. Production Wasm builds/strict Clippy pass for text with
  and without shaping, DOM/WebGPU, bitmap WGPU, opt-in WGPU, bridge web and
  web-showcase. All shaping text tests and the Latin bridge tests in both
  renderer configurations compile for Wasm. These are compile checks, not
  browser or GPU execution.
- Strict feature-enabled text rustdoc and all-feature license audit pass.
  Default/feature dependency trees verify that bidi/shaping remain opt-in.
  Formatting, tracked/new-file whitespace and source-path checks pass.
- Independent ICU 76.1 / C++ HarfBuzz 11.2.1 oracle regeneration is byte-identical.

## Scope and environment

All compilation/test/build/Clippy commands use `--locked`. Lock preparation
alone used offline metadata resolution: exactly unicode-bidi 0.3.18 was added;
no existing package version changed. Native and Wasm compiler/Cargo/Clippy are
rustup stable 1.100.1. MSRV is rustup 1.87.0. PATH, RUSTC and RUSTDOC select the
matching toolchain explicitly; no Homebrew/rustup compiler mixing.

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 RUST_TEST_THREADS=2
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
export CARGO_PROFILE_DEV_BUILD_OVERRIDE_DEBUG=0 CARGO_PROFILE_TEST_BUILD_OVERRIDE_DEBUG=0
export CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_DEBUG=0
```

Automatically selected task scopes are `target/issue302-bidi-native`,
`target/issue302-bidi-wasm` and `target/issue302-bidi-msrv`; each is supplied
through CARGO_TARGET_DIR. Commands run serially, including early heavy jobs
while free disk was below 40 GiB. No other worktree or target was cleared.
The rustdoc row additionally sets `RUSTDOCFLAGS="-D warnings"`.

Raw logs remain in `target/issue302-bidi-evidence/<row>-<scope>.log`, with
zero-padded row numbers; `commands.jsonl` records commands/status/timing.
These are observed local timings, not performance benchmarks. Existing Cargo
unused-dependency manifest warnings, host SDK/linker cache warnings and a
rust-objcopy missing-LLVM-runtime warning remain in logs; successful commands
still return zero. No warning suppression or lint allowance was added.

## Exact supplemental baselines

Untouched public #804 was extracted with `git archive HEAD` into the ignored
evidence scope, then checked using the same toolchains/environment and
compatible dependency caches. Rows 53/76 and 73/77 match exactly as sorted
collections of error headers plus primary source locations, including
multiplicities. [All 88 diagnostic entries and their SHA-256 fingerprints](302-bidi-shaped-line-planner-baselines.txt)
are retained without machine paths.

- GPU-wide `mikui-wgpu --all-features --all-targets` strict Clippy: **29**
  identical diagnostics on changed/base source. Three unused pipeline builders
  and existing constant-chunk GPU/capture fixtures. All-feature GPU targets
  compile with `--no-run`; GPU execution is outside this CPU planner scope.
- Broad WGPU Wasm test compilation: **59** identical diagnostics on changed/base
  source, from native-only unit-test helpers/types and `wgpu::naga` imports.
  Production Wasm and the targeted Latin bridge test builds pass separately.

Earlier rows 17/20 failed on one new unused import; it was removed and final
rows 80/83 pass. Row 72 named a nonexistent test target; corrected rows 74/75
compile `latin_text_bridge`. Those superseded command/source issues remain
visible below. No new failure remains in the final supported checks.

## Exact command matrix

| Row | Scope | Command | Exit | Seconds |
| ---: | --- | --- | ---: | ---: |
| 1 | native | `cargo test -p mikui-text --features opentype-shaping --locked` | 0 | 19.03 |
| 2 | native | `cargo test --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked` | 0 | 125.17 |
| 3 | native | `cargo test -p mikui-text --features opentype-shaping --test bidi_shaping --locked` | 0 | 1.0 |
| 4 | native | `cargo build --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked` | 0 | 6.77 |
| 5 | native | `cargo clippy --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --all-targets --locked -- -D warnings` | 0 | 23.57 |
| 6 | native | `cargo test -p console-showcase --locked` | 0 | 5.59 |
| 7 | native | `cargo build -p console-showcase --locked` | 0 | 0.23 |
| 8 | native | `cargo clippy -p console-showcase --all-targets --locked -- -D warnings` | 0 | 3.18 |
| 9 | native | `cargo test -p web-showcase --locked` | 0 | 4.17 |
| 10 | native | `cargo build -p web-showcase --locked` | 0 | 0.21 |
| 11 | native | `cargo clippy -p web-showcase --all-targets --locked -- -D warnings` | 0 | 3.17 |
| 12 | native | `cargo test -p native-showcase --locked` | 0 | 16.88 |
| 13 | native | `cargo build -p native-showcase --locked` | 0 | 0.43 |
| 14 | native | `cargo clippy -p native-showcase --all-targets --locked -- -D warnings` | 0 | 8.11 |
| 15 | native | `cargo test -p mikui-text --all-features --locked` | 0 | 8.57 |
| 16 | native | `cargo build -p mikui-text --all-features --locked` | 0 | 0.07 |
| 17 | native | `cargo clippy -p mikui-text --all-features --all-targets --locked -- -D warnings` | 101 | 4.51 |
| 18 | native | `cargo test -p mikui-wgpu --features opentype-shaping --locked` | 0 | 44.3 |
| 19 | native | `cargo build -p mikui-wgpu --features opentype-shaping --locked` | 0 | 0.14 |
| 20 | native | `cargo clippy -p mikui-wgpu --features opentype-shaping --all-targets --locked -- -D warnings` | 101 | 4.62 |
| 21 | native | `cargo test -p mikui-wgpu --no-default-features --features opentype-shaping --locked` | 0 | 34.4 |
| 22 | native | `cargo build -p mikui-wgpu --no-default-features --features opentype-shaping --locked` | 0 | 2.16 |
| 23 | native | `cargo clippy -p mikui-wgpu --no-default-features --features opentype-shaping --all-targets --locked -- -D warnings` | 0 | 3.23 |
| 24 | native | `cargo test -p mikui-core --all-features --locked` | 0 | 3.64 |
| 25 | native | `cargo build -p mikui-core --all-features --locked` | 0 | 0.78 |
| 26 | native | `cargo clippy -p mikui-core --all-features --all-targets --locked -- -D warnings` | 0 | 1.38 |
| 27 | native | `cargo test -p mikui-runtime --all-features --locked` | 0 | 3.89 |
| 28 | native | `cargo build -p mikui-runtime --all-features --locked` | 0 | 0.07 |
| 29 | native | `cargo clippy -p mikui-runtime --all-features --all-targets --locked -- -D warnings` | 0 | 0.78 |
| 30 | native | `cargo test -p mikui-web --all-features --locked` | 0 | 14.17 |
| 31 | native | `cargo build -p mikui-web --all-features --locked` | 0 | 0.13 |
| 32 | native | `cargo clippy -p mikui-web --all-features --all-targets --locked -- -D warnings` | 0 | 4.75 |
| 33 | native | `cargo test -p mikui-console --all-features --locked` | 0 | 4.4 |
| 34 | native | `cargo build -p mikui-console --all-features --locked` | 0 | 0.09 |
| 35 | native | `cargo clippy -p mikui-console --all-features --all-targets --locked -- -D warnings` | 0 | 0.78 |
| 36 | native | `cargo test -p mikui-vector2d --all-features --locked` | 0 | 1.26 |
| 37 | native | `cargo build -p mikui-vector2d --all-features --locked` | 0 | 0.07 |
| 38 | native | `cargo clippy -p mikui-vector2d --all-features --all-targets --locked -- -D warnings` | 0 | 0.35 |
| 39 | native | `cargo test -p mikui-vector2d-wgpu --all-features --locked` | 0 | 0.81 |
| 40 | native | `cargo build -p mikui-vector2d-wgpu --all-features --locked` | 0 | 0.1 |
| 41 | native | `cargo clippy -p mikui-vector2d-wgpu --all-features --all-targets --locked -- -D warnings` | 0 | 0.37 |
| 42 | native | `cargo test -p gamepad-scroll --features game --locked` | 0 | 8.37 |
| 43 | native | `cargo build -p gamepad-scroll --features game --locked` | 0 | 0.4 |
| 44 | native | `cargo clippy -p gamepad-scroll --features game --all-targets --locked -- -D warnings` | 0 | 5.62 |
| 45 | native | `cargo test -p host-embed-bevy --features bevy --locked` | 0 | 76.1 |
| 46 | native | `cargo build -p host-embed-bevy --features bevy --locked` | 0 | 1.4 |
| 47 | native | `cargo clippy -p host-embed-bevy --features bevy --all-targets --locked -- -D warnings` | 0 | 29.53 |
| 48 | native | `cargo test -p mikui-py --no-default-features --features parity-test,console --locked` | 0 | 9.81 |
| 49 | native | `cargo build -p mikui-py --no-default-features --features parity-test,console --locked` | 0 | 2.1 |
| 50 | native | `cargo clippy -p mikui-py --no-default-features --features parity-test,console --all-targets --locked -- -D warnings` | 0 | 3.66 |
| 51 | native | `cargo build --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --release --locked` | 0 | 96.43 |
| 52 | native | `cargo test -p mikui-wgpu --all-features --no-run --locked` | 0 | 11.12 |
| 53 | native | `cargo clippy -p mikui-wgpu --all-features --all-targets --locked -- -D warnings` | 101 | 5.82 |
| 54 | msrv | `cargo check -p mikui-text --all-features --all-targets --locked` | 0 | 9.76 |
| 55 | wasm | `cargo build -p mikui-text --target wasm32-unknown-unknown --locked` | 0 | 7.51 |
| 56 | wasm | `cargo clippy -p mikui-text --target wasm32-unknown-unknown --all-targets --locked -- -D warnings` | 0 | 3.07 |
| 57 | wasm | `cargo build -p mikui-text --features opentype-shaping --target wasm32-unknown-unknown --locked` | 0 | 8.68 |
| 58 | wasm | `cargo clippy -p mikui-text --features opentype-shaping --target wasm32-unknown-unknown --all-targets --locked -- -D warnings` | 0 | 5.33 |
| 59 | wasm | `cargo build -p mikui-web --target wasm32-unknown-unknown --locked` | 0 | 14.05 |
| 60 | wasm | `cargo clippy -p mikui-web --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 7.02 |
| 61 | wasm | `cargo build -p mikui-web --features webgpu --target wasm32-unknown-unknown --locked` | 0 | 11.32 |
| 62 | wasm | `cargo clippy -p mikui-web --features webgpu --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 7.69 |
| 63 | wasm | `cargo build -p mikui-wgpu --no-default-features --target wasm32-unknown-unknown --locked` | 0 | 9.52 |
| 64 | wasm | `cargo clippy -p mikui-wgpu --no-default-features --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 9.91 |
| 65 | wasm | `cargo build -p mikui-wgpu --features opentype-shaping --target wasm32-unknown-unknown --locked` | 0 | 16.05 |
| 66 | wasm | `cargo clippy -p mikui-wgpu --features opentype-shaping --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 9.08 |
| 67 | wasm | `cargo build -p web-showcase --target wasm32-unknown-unknown --locked` | 0 | 1.62 |
| 68 | wasm | `cargo clippy -p web-showcase --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 1.23 |
| 69 | wasm | `cargo build -p mikui --no-default-features --features web --target wasm32-unknown-unknown --locked` | 0 | 0.2 |
| 70 | wasm | `cargo clippy -p mikui --no-default-features --features web --target wasm32-unknown-unknown --lib --locked -- -D warnings` | 0 | 0.24 |
| 71 | wasm | `cargo test -p mikui-text --features opentype-shaping --target wasm32-unknown-unknown --no-run --locked` | 0 | 4.08 |
| 72 | wasm | `cargo test -p mikui-wgpu --features opentype-shaping --test latin_textsystem_bridge --target wasm32-unknown-unknown --no-run --locked` | 101 | 0.12 |
| 73 | wasm | `cargo test -p mikui-wgpu --features opentype-shaping --target wasm32-unknown-unknown --no-run --locked` | 101 | 2.62 |
| 74 | wasm | `cargo test -p mikui-wgpu --features opentype-shaping --test latin_text_bridge --target wasm32-unknown-unknown --no-run --locked` | 0 | 0.33 |
| 75 | wasm | `cargo test -p mikui-wgpu --no-default-features --features opentype-shaping --test latin_text_bridge --target wasm32-unknown-unknown --no-run --locked` | 0 | 2.39 |
| 76 | baseline-native | `cargo clippy -p mikui-wgpu --all-features --all-targets --locked -- -D warnings` | 101 | 5.79 |
| 77 | baseline-wasm | `cargo test -p mikui-wgpu --features opentype-shaping --target wasm32-unknown-unknown --no-run --locked` | 101 | 2.55 |
| 78 | native | `cargo test -p mikui-text --all-features --locked` | 0 | 15.47 |
| 79 | native | `cargo build -p mikui-text --all-features --locked` | 0 | 0.08 |
| 80 | native | `cargo clippy -p mikui-text --all-features --all-targets --locked -- -D warnings` | 0 | 1.57 |
| 81 | native | `cargo test -p mikui-wgpu --features opentype-shaping --locked` | 0 | 41.4 |
| 82 | native | `cargo build -p mikui-wgpu --features opentype-shaping --locked` | 0 | 0.61 |
| 83 | native | `cargo clippy -p mikui-wgpu --features opentype-shaping --all-targets --locked -- -D warnings` | 0 | 4.54 |
| 84 | native | `cargo test -p mikui-wgpu --no-default-features --features opentype-shaping --locked` | 0 | 39.71 |
| 85 | native | `cargo build -p mikui-wgpu --no-default-features --features opentype-shaping --locked` | 0 | 0.17 |
| 86 | native | `cargo clippy -p mikui-wgpu --no-default-features --features opentype-shaping --all-targets --locked -- -D warnings` | 0 | 2.75 |
| 87 | native | `cargo test --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked` | 0 | 98.73 |
| 88 | native | `cargo build --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked` | 0 | 0.59 |
| 89 | native | `cargo clippy --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --all-targets --locked -- -D warnings` | 0 | 0.5 |
| 90 | native | `cargo doc -p mikui-text --all-features --no-deps --locked` | 0 | 0.44 |
| 91 | native | `cargo deny --all-features --locked check licenses` | 0 | 0.84 |
| 92 | native | `cargo tree -p mikui-text --edges normal,build --locked` | 0 | 0.07 |
| 93 | native | `cargo tree -p mikui-text --features opentype-shaping --edges normal,build --locked` | 0 | 0.08 |
