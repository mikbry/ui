# #302 retained bidi bridge validation

Public base `0090bae3` (#812), locally validated on 2026-12-13. No commit,
push or public mutation. No readable `AGENTS.md` was found in the checkout
or its ancestors; package exclusions follow checked-in CI. No default provider,
feature, component, locale/wrapping policy or dependency/lockfile changed.

## Scope and reproducibility

All Cargo test/build/check/Clippy/rustdoc commands below use `--locked`.
Native and Wasm compiler/Cargo/Clippy are rustup stable **1.100.1**; MSRV uses
rustup **1.87.0**. PATH, RUSTC and RUSTDOC select the same toolchain explicitly.
Linux GPU execution uses the local `mikui-local-preflight:lavapipe` image,
Rust **1.99.0**, with the public checkout mounted read-only at `/workspace`.

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 RUST_TEST_THREADS=2
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
export CARGO_PROFILE_DEV_BUILD_OVERRIDE_DEBUG=0 CARGO_PROFILE_TEST_BUILD_OVERRIDE_DEBUG=0
export CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_DEBUG=0
```

Task-scoped CARGO_TARGET_DIR values are `target/issue302-retained-native`,
`target/issue302-retained-wasm`, and `target/issue302-retained-msrv`.
All heavy commands execute serially, including while free disk is below
40 GiB. No other worktree/target/cache is removed. Linux uses its separate
`mikui-issue302-bidi-retained-rust199-target` volume and existing public Cargo
registry/git caches, with two container CPUs and no credential mounts.
Rustdoc additionally sets `RUSTDOCFLAGS="-D warnings"`.

Raw logs stay in `target/issue302-retained-evidence/<row>-<scope>.log`;
`commands.jsonl` records commands, status and elapsed time. Timings are local
observations, not benchmarks. Existing unused-dependency manifest messages,
macOS SDK/linker cache messages and the rust-objcopy missing-LLVM-runtime
warning remain in successful logs. No warning suppression was added.

## Independent evidence

The checked-in unmodified Amiri font has SHA-256
`ab391c4147d054c48976e98322ad0eefe1427aa0e0502a12a4c75d80a70cfcd7`, matching
its [provenance and independent C++ HarfBuzz/ICU recipes](../../crates/text/tests/fixtures/amiri/README.md).
No oracle/font bytes changed. Tests use every glyph/cluster/advance/offset in
the two retained HarfBuzz fixtures and all 33 ICU direction cases.

The [implementation report](302-bidi-retained-text-bridge.md) documents exact
source, direction, space/control, fallback and drawing boundaries. In particular,
bitmap readback proves visible whole-source degradation, not Arabic shaping.
Neither this work nor the Wasm probe claims browser GPU or general widget parity.

## Results

- Aggregate workspace: **3473 passed, 13 ignored**; development/release builds
  and strict all-target Clippy pass. As in macOS CI, Python is excluded from
  aggregation. The three mutually exclusive showcases pass tests/build/strict
  Clippy in separate package commands.
- All-feature text: **220 passed**. Shaping-enabled WGPU: **1418 passed,
  6 ignored** with Slug and **1330 passed, 6 ignored** without default features;
  both supported configurations also pass build and strict all-target Clippy.
- Compatible all-feature core/runtime/web/console/vector suites, optional Bevy
  and gamepad, and the supported Python `parity-test,console` configuration
  pass tests/build/strict Clippy separately.
- Rust **1.87.0** checks the aggregate workspace, all text targets with shaping,
  and all WGPU targets with shaping in both text lanes. Stable native/Wasm
  production builds/strict Clippy and portable bridge test compilation pass.
- Strict feature-enabled text/WGPU rustdoc passes. Dependency trees confirm
  that HarfRust/unicode-bidi remain absent from default text dependencies.
  Formatting, tracked/new-file whitespace and public-source scope checks pass.

## Exact optional baseline

The broad GPU-enabled `mikui-wgpu --all-features --all-targets` strict Clippy
command fails with **29** existing diagnostics: three unused pipeline builders
and constant-size chunk calls in renderer/capture/GPU fixtures. No allowance,
warning suppression or unrelated fix was added. All-feature test targets compile
with `--no-run`; actual GPU execution uses the focused bridge fixtures below.

Untouched public #812 was extracted with `git archive HEAD` into the ignored
`target/issue302-retained-evidence/base`. Rows 88/89 use the identical command,
toolchain and build environment, with only the base manifest path differing.
Sorted collections of message, diagnostic code and every primary relative
file/line/column are **identical**, including duplicate diagnostics. Both
collections have SHA-256
`2b89137af0577d3c76d5f0272a5d570f1fe354aecb861e06a97dd8e827338c16`.
The [historical diagnostic dump](measurement-history.md) lists all 29 entries.
The supported non-GPU shaping Clippy suites pass in rows 25/28.

Earlier rows 2/4 were test-source compile mistakes (`TextLayout` lacks equality;
the scene field is `viewport`); both were corrected before final suites. They
are superseded by passing rows 20/23/26 and final Metal rows 80/81.

## Actual Metal and Lavapipe execution

For current native builds, add `--features winit` to both commands below
to include the retained host tests in `bidi_text_bridge`. The commands and
results here describe the original revision.

Rows 80/81 execute the final fixtures on **Metal / Apple M4 Max** with asserted
backend identity. Linux repeats both commands below using the separate target
volume, explicit Lavapipe ICD, read-only public checkout and empty Docker config:

```sh
export VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.aarch64.json
export VK_ICD_FILENAMES="$VK_DRIVER_FILES"
export XDG_RUNTIME_DIR=/tmp CARGO_TARGET_DIR=/target
cargo test -p mikui-wgpu --no-default-features --features gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture
cargo test -p mikui-wgpu --no-default-features --features slug,gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture
```

Both Linux commands return **0**. Observed adapter:

```text
name: llvmpipe (LLVM 15.0.6, 128 bits)
backend: Vulkan; device_type: Cpu
driver: llvmpipe; driver_info: Mesa 22.3.6 (LLVM 15.0.6)
```

Per backend, the bitmap-only lane passes **2 bidi + 2 Latin tests**; the Slug
lane passes **4 bidi + 4 Latin tests**. Bidi GPU comparisons cover two sources
at 31.25/62.5 px, each through guarded retained and direct consumers, against
independently positioned reference glyphs: **8 positive byte-exact RGBA
comparisons per backend**. Offset removal/reversal/doubling must change both
consumers' pixels; wrong visual order and legacy scalar geometry must differ.
Both lanes paint visible whole-source bitmap degradation. The unchanged Latin
fixtures additionally verify vertical mark offsets and 120 positive comparisons
per backend at four pinned faces and fifteen retained partition caps.

Raw Linux logs are `lavapipe-gpu-tests-opentype-shaping.log` and
`lavapipe-slug-gpu-tests-opentype-shaping.log` in the ignored evidence directory.

## Executed Wasm retained entry

`python3 docs/reports/302-bidi-bridge-probe.py` generates an isolated cdylib
consumer, copies the workspace lockfile and prunes its consumer graph with
`cargo metadata --offline`. Both release builds then use `--locked`, the same
two-job/debug=0/nonincremental environment, and the scoped Wasm target.
The consumer directly pins already-locked wasm-bindgen **0.2.130**. Its matching
CLI (official published release, retained only under ignored evidence) processes
normal Node bindings before execution. No imports are stubbed and no GPU/browser
runtime is claimed by this CPU/root-scene probe.

```sh
export WASM_BINDGEN_CLI=/path/to/wasm-bindgen-0.2.130
python3 docs/reports/302-bidi-bridge-probe.py
```

The script builds `wasm32-unknown-unknown` with and without `slug`, processes
both with `wasm-bindgen --target nodejs`, and invokes twelve runtime-selected
exports in **Node 22.14.0**. Both lanes return the independently expected values
within 0.0001; cluster IDs/ranges/counts/refusals are exact. Export meanings,
in order, are: advance width, glyph count, ffi byte start/end, attached-mark
glyph ID, mark scalar start, mark x offset, first Arabic pen x, fitting-width
refusal, preserved invisible control slots, complete Amiri fallback, and
visible guarded-paint glyph count (Slug) or deterministic renderer refusal (bitmap).

bitmap: `[133.65301513671875, 16, 2, 5, 94, 8, -4.875999927520752, 40.50300216674805, 1, 2, 1, 1]`

slug: `[133.65301513671875, 16, 2, 5, 94, 8, -4.875999927520752, 40.50300216674805, 1, 2, 1, 13]`

The final script returns **0** and records actual/expected values in
`target/issue302-retained-evidence/wasm-execution.json`. Logs are
`wasm-probe-final.log`. The earlier raw-instantiation attempt required WGPU's
normal wasm-bindgen processing; the corrected script uses the real generated
bindings. Workspace code and feature/dependency defaults did not change.

## Exact Cargo command matrix

| Row | Scope | Command | Exit | Seconds |
| ---: | --- | --- | ---: | ---: |
| 1 | native | `cargo test -p mikui-wgpu --features opentype-shaping --test latin_text_bridge --locked` | 0 | 30.97 |
| 2 | native | `cargo test -p mikui-text --features opentype-shaping --test bidi_layout --locked` | 101 | 7.84 |
| 3 | native | `cargo test -p mikui-text --features opentype-shaping --test bidi_layout --locked` | 0 | 1.44 |
| 4 | native | `cargo test -p mikui-wgpu --features opentype-shaping --test bidi_text_bridge --locked` | 101 | 3.23 |
| 5 | native | `cargo test -p mikui-wgpu --no-default-features --features slug,gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture` | 0 | 5.9 |
| 6 | native | `cargo test -p mikui-wgpu --no-default-features --features gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture` | 0 | 2.69 |
| 7 | native | `cargo test --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked` | 0 | 110.12 |
| 8 | native | `cargo build --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked` | 0 | 3.13 |
| 9 | native | `cargo build --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --release --locked` | 0 | 91.65 |
| 10 | native | `cargo clippy --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --all-targets --locked -- -D warnings` | 0 | 24.14 |
| 11 | native | `cargo test -p console-showcase --locked` | 0 | 5.43 |
| 12 | native | `cargo build -p console-showcase --locked` | 0 | 0.23 |
| 13 | native | `cargo clippy -p console-showcase --all-targets --locked -- -D warnings` | 0 | 3.44 |
| 14 | native | `cargo test -p web-showcase --locked` | 0 | 4.2 |
| 15 | native | `cargo build -p web-showcase --locked` | 0 | 0.21 |
| 16 | native | `cargo clippy -p web-showcase --all-targets --locked -- -D warnings` | 0 | 3.1 |
| 17 | native | `cargo test -p native-showcase --locked` | 0 | 9.79 |
| 18 | native | `cargo build -p native-showcase --locked` | 0 | 0.49 |
| 19 | native | `cargo clippy -p native-showcase --all-targets --locked -- -D warnings` | 0 | 8.56 |
| 20 | native | `cargo test -p mikui-text --all-features --locked` | 0 | 8.87 |
| 21 | native | `cargo build -p mikui-text --all-features --locked` | 0 | 0.08 |
| 22 | native | `cargo clippy -p mikui-text --all-features --all-targets --locked -- -D warnings` | 0 | 5.0 |
| 23 | native | `cargo test -p mikui-wgpu --features opentype-shaping --locked` | 0 | 37.37 |
| 24 | native | `cargo build -p mikui-wgpu --features opentype-shaping --locked` | 0 | 0.16 |
| 25 | native | `cargo clippy -p mikui-wgpu --features opentype-shaping --all-targets --locked -- -D warnings` | 0 | 7.85 |
| 26 | native | `cargo test -p mikui-wgpu --no-default-features --features opentype-shaping --locked` | 0 | 36.52 |
| 27 | native | `cargo build -p mikui-wgpu --no-default-features --features opentype-shaping --locked` | 0 | 0.11 |
| 28 | native | `cargo clippy -p mikui-wgpu --no-default-features --features opentype-shaping --all-targets --locked -- -D warnings` | 0 | 2.58 |
| 29 | native | `cargo test -p mikui-core --all-features --locked` | 0 | 3.32 |
| 30 | native | `cargo build -p mikui-core --all-features --locked` | 0 | 0.78 |
| 31 | native | `cargo clippy -p mikui-core --all-features --all-targets --locked -- -D warnings` | 0 | 1.38 |
| 32 | native | `cargo test -p mikui-runtime --all-features --locked` | 0 | 4.06 |
| 33 | native | `cargo build -p mikui-runtime --all-features --locked` | 0 | 0.09 |
| 34 | native | `cargo clippy -p mikui-runtime --all-features --all-targets --locked -- -D warnings` | 0 | 0.89 |
| 35 | native | `cargo test -p mikui-web --all-features --locked` | 0 | 15.55 |
| 36 | native | `cargo build -p mikui-web --all-features --locked` | 0 | 0.13 |
| 37 | native | `cargo clippy -p mikui-web --all-features --all-targets --locked -- -D warnings` | 0 | 4.68 |
| 38 | native | `cargo test -p mikui-console --all-features --locked` | 0 | 4.89 |
| 39 | native | `cargo build -p mikui-console --all-features --locked` | 0 | 0.1 |
| 40 | native | `cargo clippy -p mikui-console --all-features --all-targets --locked -- -D warnings` | 0 | 0.8 |
| 41 | native | `cargo test -p mikui-vector2d --all-features --locked` | 0 | 1.22 |
| 42 | native | `cargo build -p mikui-vector2d --all-features --locked` | 0 | 0.07 |
| 43 | native | `cargo clippy -p mikui-vector2d --all-features --all-targets --locked -- -D warnings` | 0 | 0.33 |
| 44 | native | `cargo test -p mikui-vector2d-wgpu --all-features --locked` | 0 | 0.75 |
| 45 | native | `cargo build -p mikui-vector2d-wgpu --all-features --locked` | 0 | 0.09 |
| 46 | native | `cargo clippy -p mikui-vector2d-wgpu --all-features --all-targets --locked -- -D warnings` | 0 | 0.33 |
| 47 | native | `cargo test -p gamepad-scroll --features game --locked` | 0 | 8.1 |
| 48 | native | `cargo build -p gamepad-scroll --features game --locked` | 0 | 0.38 |
| 49 | native | `cargo clippy -p gamepad-scroll --features game --all-targets --locked -- -D warnings` | 0 | 5.38 |
| 50 | native | `cargo test -p host-embed-bevy --features bevy --locked` | 0 | 77.84 |
| 51 | native | `cargo build -p host-embed-bevy --features bevy --locked` | 0 | 1.39 |
| 52 | native | `cargo clippy -p host-embed-bevy --features bevy --all-targets --locked -- -D warnings` | 0 | 30.1 |
| 53 | native | `cargo test -p mikui-py --no-default-features --features parity-test,console --locked` | 0 | 10.7 |
| 54 | native | `cargo build -p mikui-py --no-default-features --features parity-test,console --locked` | 0 | 2.08 |
| 55 | native | `cargo clippy -p mikui-py --no-default-features --features parity-test,console --all-targets --locked -- -D warnings` | 0 | 3.71 |
| 56 | msrv | `cargo check -p mikui-text --features opentype-shaping --all-targets --locked` | 0 | 8.75 |
| 57 | wasm | `cargo build -p mikui-text --target wasm32-unknown-unknown --locked` | 0 | 5.92 |
| 58 | wasm | `cargo clippy -p mikui-text --target wasm32-unknown-unknown --locked -- -D warnings` | 0 | 2.88 |
| 59 | wasm | `cargo build -p mikui-text --all-features --target wasm32-unknown-unknown --locked` | 0 | 8.9 |
| 60 | wasm | `cargo clippy -p mikui-text --all-features --target wasm32-unknown-unknown --locked -- -D warnings` | 0 | 4.7 |
| 61 | wasm | `cargo build -p mikui-web --target wasm32-unknown-unknown --locked` | 0 | 13.34 |
| 62 | wasm | `cargo clippy -p mikui-web --target wasm32-unknown-unknown --locked -- -D warnings` | 0 | 6.88 |
| 63 | wasm | `cargo build -p mikui-web --features webgpu --target wasm32-unknown-unknown --locked` | 0 | 10.28 |
| 64 | wasm | `cargo clippy -p mikui-web --features webgpu --target wasm32-unknown-unknown --locked -- -D warnings` | 0 | 7.32 |
| 65 | wasm | `cargo build -p mikui-wgpu --no-default-features --target wasm32-unknown-unknown --locked` | 0 | 7.91 |
| 66 | wasm | `cargo clippy -p mikui-wgpu --no-default-features --target wasm32-unknown-unknown --locked -- -D warnings` | 0 | 6.97 |
| 67 | wasm | `cargo build -p mikui-wgpu --no-default-features --features opentype-shaping --target wasm32-unknown-unknown --locked` | 0 | 14.64 |
| 68 | wasm | `cargo clippy -p mikui-wgpu --no-default-features --features opentype-shaping --target wasm32-unknown-unknown --locked -- -D warnings` | 0 | 8.33 |
| 69 | wasm | `cargo build -p mikui-wgpu --features opentype-shaping --target wasm32-unknown-unknown --locked` | 0 | 1.42 |
| 70 | wasm | `cargo clippy -p mikui-wgpu --features opentype-shaping --target wasm32-unknown-unknown --locked -- -D warnings` | 0 | 1.11 |
| 71 | wasm | `cargo build -p mikui --no-default-features --features web --target wasm32-unknown-unknown --locked` | 0 | 0.18 |
| 72 | wasm | `cargo clippy -p mikui --no-default-features --features web --target wasm32-unknown-unknown --locked -- -D warnings` | 0 | 0.2 |
| 73 | wasm | `cargo build -p web-showcase --target wasm32-unknown-unknown --locked` | 0 | 1.32 |
| 74 | wasm | `cargo clippy -p web-showcase --target wasm32-unknown-unknown --locked -- -D warnings` | 0 | 0.79 |
| 75 | wasm | `cargo test -p mikui-text --all-features --target wasm32-unknown-unknown --no-run --locked` | 0 | 3.14 |
| 76 | wasm | `cargo test -p mikui-wgpu --features opentype-shaping --test bidi_text_bridge --test latin_text_bridge --target wasm32-unknown-unknown --no-run --locked` | 0 | 0.48 |
| 77 | wasm | `cargo test -p mikui-wgpu --no-default-features --features opentype-shaping --test bidi_text_bridge --test latin_text_bridge --target wasm32-unknown-unknown --no-run --locked` | 0 | 0.33 |
| 78 | native | `cargo test -p mikui-wgpu --all-features --no-run --locked` | 0 | 8.94 |
| 79 | native | `cargo clippy -p mikui-wgpu --all-features --all-targets --locked -- -D warnings` | 101 | 3.55 |
| 80 | native | `cargo test -p mikui-wgpu --no-default-features --features gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture` | 0 | 3.07 |
| 81 | native | `cargo test -p mikui-wgpu --no-default-features --features slug,gpu-tests,opentype-shaping --test bidi_text_bridge --test latin_text_bridge --locked -- --nocapture` | 0 | 5.41 |
| 82 | msrv | `cargo check --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked` | 0 | 31.08 |
| 83 | msrv | `cargo check -p mikui-wgpu --features opentype-shaping --all-targets --locked` | 0 | 13.47 |
| 84 | msrv | `cargo check -p mikui-wgpu --no-default-features --features opentype-shaping --all-targets --locked` | 0 | 2.23 |
| 85 | native | `cargo doc -p mikui-text -p mikui-wgpu --features opentype-shaping --no-deps --locked` | 0 | 1.62 |
| 86 | native | `cargo tree -p mikui-text --locked` | 0 | 0.06 |
| 87 | native | `cargo tree -p mikui-text --features opentype-shaping --locked` | 0 | 0.06 |
| 88 | native | `cargo clippy -p mikui-wgpu --all-features --all-targets --message-format=json --locked -- -D warnings` | 101 | 3.18 |
| 89 | native | `cargo clippy --manifest-path target/issue302-retained-evidence/base/Cargo.toml -p mikui-wgpu --all-features --all-targets --message-format=json --locked -- -D warnings` | 101 | 3.98 |
