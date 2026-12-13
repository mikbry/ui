# Locked validation of the disposable CPU attribution fixture

All 84 matrix commands completed on the report's Metal Mac with the existing
lockfile and unchanged Rust sources. Workspace all-target tests, workspace
doctests, release all-target build and strict all-target Clippy passed.
Console/web/native showcases and feature suites ran as separate commands.

The initial matrix had 82 passes and two failures. The Python parity lane
passed on retry with a linkable installed Python interpreter. Thus 83 of 84
matrix lanes pass after retry; supplemental renderer all-features Clippy
remains failed on existing source diagnostics. That failure is retained, not
waived or reported as green. No warning allowances, lint fixes, dependency or
lockfile changes were made.

Every Cargo build/test/Clippy command used two jobs, disabled incremental
compilation and disabled dev/test/release debug information:

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
```

A scoped normal-source Cargo target directory was used for the matrix and
the Python retry. Probe builds used a different target directory. `RUSTFLAGS`,
`CARGO_ENCODED_RUSTFLAGS` and the handheld-profile override were unset.
`WGPU_BACKEND=metal` was set. Compilation, validation and the interpreter retry
all ended before the measured capture phase.

## Failures and retry

The first Python parity invocation selected the default Xcode Python 3.9.
Linking failed because access to its framework library was denied in this
session. The unchanged locked command was rerun with `PYO3_PYTHON` selecting
the installed, readable Homebrew Python 3.14.3. It passed, including live
interpreter binding smoke tests. The interpreter choice was an environment
change only. The validation driver respects a caller's `PYO3_PYTHON` selection;
choose a linkable interpreter when reproducing this lane.

Supplemental `mikui-wgpu --all-features --all-targets` strict Clippy returned
101. It reported dead code in `build_ui_pipeline` (`render/mod.rs:3458`),
`build_image_pipeline` (`render/image.rs:211`) and `build_shadow_pipeline`
(`render/shadow.rs:286`), plus `clippy::chunks_exact_to_as_chunks` diagnostics
in `app_contrast_tests.rs`, `app_plain_font_tests.rs`, `render/capture.rs`,
`render/embedded.rs`, `render/offscreen.rs`, `render/slug_gpu.rs`,
`render/sfnt_slug_gpu.rs` and `render/slug_reference_parity.rs`.
These are unchanged files in HEAD. The same dead-code/chunk-conversion
categories were documented by the [prior stage validation](../validation.md),
with additional existing feature tests present in the current revision.
The ordinary workspace and bitmap-only strict Clippy gates passed.

Manifest unused-dependency and SDK temporary-cache warnings were visible in
the local raw logs; diagnostics were not suppressed. Full Cargo/linker logs,
executables, temporary directories and machine-specific paths stay local.

## Scope and evidence checks

The full `gpu-tests` feature lane was compiled with `--no-run`; its broad
suite targets the existing Vulkan CPU-adapter runner. Focused shadow,
backdrop and precision correctness suites actually ran on Metal in both text
lanes. Both resolve-compat lanes passed on `Apple M4 Max / Metal`. Bevy,
controller, host input-coordinate and showcase Slug/bitmap feature gates also
passed. These tests are outside the measured intervals. Existing platform
guards, ignored profiles and synthetic input do not establish Windows, live
controller, windowed Bevy or browser runtime acceptance.

Four separately built optimized host test executables passed the actual Metal
fixture in 20 fresh processes. The complete evidence and 19 intentionally
corrupted variants were checked by `check.py`: valid data was accepted and
every corrupted variant was rejected. Cases cover missing/duplicate sidecars,
phase/stage errors, nonfinite/negative/excess durations, instrumented controls,
missing frames, backend/adapter/resource mismatch, failed or incomplete order,
wrong build optimization/features and identical anchor/probe identities.
Both drivers also refused an occupied advisory gate before creating output
or starting Cargo. All five preparation scripts syntax-checked.

The existing stage parser was reused unchanged. The preserved disposable copy
was compared against all tracked files: only the intended renderer and host
profile files differ, and both equal the current generator's output exactly.
The checkout's `Cargo.lock`, `crates` and `examples` have no diff from HEAD.
The measurement load-visibility limitation remains explicit in
[results](results.md); test success does not remove it. Physical minimum-spec
and Windows acceptance remain open.

## Source identity

Revision: `e5f4197b427b765f3140dbde9bdca06bb76f2ed8`.
The capture driver writes the original and instrumented hashes and the generated patch to its local output directory. Original SHA-256 values follow.

| Repository-relative source | SHA-256 |
| --- | --- |
| `crates/wgpu/src/render/embedded.rs` | `f81beaa74669c144883b27d2279c3218094d556384097e80c455d24a680c0fbc` |
| `examples/host-embed-wgpu/src/profile.rs` | `6a4a6c8094ea62456fbb1c247254a462d1079796e6c481b542a4d6b6cf752aea` |
| `Cargo.lock` | `c3af52535d871429bed48779c2fb02ba40bfd6db11d50cf80e1061c0af7b98ae` |
| `examples/host-embed-wgpu/src/main.rs` | `10d99c069d8938f642961eb542bb89d5bd7b12380fc5fad81f1b3fb3f5a1c142` |
| `crates/vector2d-wgpu/src/lib.rs` | `0996a5a99a9f4edafd1e49412f67a9e02068c0db358b16f5490ad44502de406f` |

## Complete command matrix

Initial exits are retained below. Lane 18's successful interpreter retry follows
the matrix. Aggregate workspace exclusions preserve the backend-feature and
macOS Python splits; separate invocations preserve bitmap/Slug coverage.

| Lane | Initial exit | Command |
| ---: | ---: | --- |
| 1 | 0 | `cargo fmt --all -- --check` |
| 2 | 0 | `cargo test --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --all-targets` |
| 3 | 0 | `cargo test --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --doc` |
| 4 | 0 | `cargo build --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --release --all-targets` |
| 5 | 0 | `cargo clippy --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --all-targets -- -D warnings` |
| 6 | 0 | `cargo test --locked -p console-showcase --all-targets` |
| 7 | 0 | `cargo build --locked -p console-showcase --all-targets` |
| 8 | 0 | `cargo clippy --locked -p console-showcase --all-targets -- -D warnings` |
| 9 | 0 | `cargo test --locked -p web-showcase --all-targets` |
| 10 | 0 | `cargo build --locked -p web-showcase --all-targets` |
| 11 | 0 | `cargo clippy --locked -p web-showcase --all-targets -- -D warnings` |
| 12 | 0 | `cargo test --locked -p native-showcase --all-targets` |
| 13 | 0 | `cargo build --locked -p native-showcase --all-targets` |
| 14 | 0 | `cargo clippy --locked -p native-showcase --all-targets -- -D warnings` |
| 15 | 0 | `cargo test --locked -p mikui-py --all-targets` |
| 16 | 0 | `cargo build --locked -p mikui-py --all-targets` |
| 17 | 0 | `cargo clippy --locked -p mikui-py --all-targets -- -D warnings` |
| 18 | 101 | `cargo test --locked -p mikui-py --no-default-features --features parity-test,console` |
| 19 | 0 | `cargo test --locked -p mikui-core --all-features` |
| 20 | 0 | `cargo test --locked -p mikui-runtime --all-features` |
| 21 | 0 | `cargo test --locked -p mikui-text --all-features` |
| 22 | 0 | `cargo test --locked -p mikui-web --all-features` |
| 23 | 0 | `cargo test --locked -p mikui-console --all-features` |
| 24 | 0 | `cargo test --locked -p mikui-vector2d --all-features` |
| 25 | 0 | `cargo test --locked -p mikui-vector2d-wgpu --all-features` |
| 26 | 0 | `cargo test --locked -p mikui-wgpu --all-features --no-run` |
| 27 | 101 | `cargo clippy --locked -p mikui-wgpu --all-features --all-targets -- -D warnings` |
| 28 | 0 | `cargo test --locked -p mikui-wgpu --all-targets --no-default-features` |
| 29 | 0 | `cargo build --locked -p mikui-wgpu --all-targets --no-default-features` |
| 30 | 0 | `cargo clippy --locked -p mikui-wgpu --all-targets --no-default-features -- -D warnings` |
| 31 | 0 | `cargo test --locked -p host-embed-wgpu --all-targets --no-default-features` |
| 32 | 0 | `cargo build --locked -p host-embed-wgpu --all-targets --no-default-features --release` |
| 33 | 0 | `cargo clippy --locked -p host-embed-wgpu --all-targets --no-default-features -- -D warnings` |
| 34 | 0 | `cargo test --locked -p host-embed-wgpu --all-targets --features game,resolution-probe` |
| 35 | 0 | `cargo build --locked -p host-embed-wgpu --all-targets --features game,resolution-probe --release` |
| 36 | 0 | `cargo clippy --locked -p host-embed-wgpu --all-targets --features game,resolution-probe -- -D warnings` |
| 37 | 0 | `cargo test --locked -p mikui --no-default-features` |
| 38 | 0 | `cargo clippy --locked -p mikui --no-default-features --all-targets -- -D warnings` |
| 39 | 0 | `cargo test --locked -p mikui --no-default-features --features console` |
| 40 | 0 | `cargo clippy --locked -p mikui --no-default-features --features console --all-targets -- -D warnings` |
| 41 | 0 | `cargo test --locked -p mikui --no-default-features --features web` |
| 42 | 0 | `cargo clippy --locked -p mikui --no-default-features --features web --all-targets -- -D warnings` |
| 43 | 0 | `cargo test --locked -p mikui --no-default-features --features wgpu` |
| 44 | 0 | `cargo clippy --locked -p mikui --no-default-features --features wgpu --all-targets -- -D warnings` |
| 45 | 0 | `cargo test --locked -p mikui --no-default-features --features wgpu,slug` |
| 46 | 0 | `cargo clippy --locked -p mikui --no-default-features --features wgpu,slug --all-targets -- -D warnings` |
| 47 | 0 | `cargo test --locked -p mikui-c --no-default-features --features console` |
| 48 | 0 | `cargo test --locked -p mikui-c --no-default-features --features web` |
| 49 | 0 | `cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests --lib shadow_vertex_accounting -- --nocapture --test-threads=1` |
| 50 | 0 | `cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests --lib render::backdrop:: -- --nocapture --test-threads=1` |
| 51 | 0 | `cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests --lib precision_gpu -- --nocapture --test-threads=1` |
| 52 | 0 | `cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests,slug --lib shadow_vertex_accounting -- --nocapture --test-threads=1` |
| 53 | 0 | `cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests,slug --lib render::backdrop:: -- --nocapture --test-threads=1` |
| 54 | 0 | `cargo test --locked -p mikui-wgpu --no-default-features --features gpu-tests,slug --lib precision_gpu -- --nocapture --test-threads=1` |
| 55 | 0 | `cargo run --locked -p host-embed-wgpu --example resolve-compat --no-default-features` |
| 56 | 0 | `cargo run --locked -p host-embed-wgpu --example resolve-compat` |
| 57 | 0 | `cargo test --locked -p host-embed-bevy --all-targets --features bevy` |
| 58 | 0 | `cargo build --locked -p host-embed-bevy --all-targets --features bevy` |
| 59 | 0 | `cargo clippy --locked -p host-embed-bevy --all-targets --features bevy -- -D warnings` |
| 60 | 0 | `cargo test --locked -p gamepad-scroll --all-targets --features game` |
| 61 | 0 | `cargo build --locked -p gamepad-scroll --all-targets --features game` |
| 62 | 0 | `cargo clippy --locked -p gamepad-scroll --all-targets --features game -- -D warnings` |
| 63 | 0 | `cargo test --locked -p atoms-on-wgpu --all-targets --features slug` |
| 64 | 0 | `cargo build --locked -p atoms-on-wgpu --all-targets --features slug` |
| 65 | 0 | `cargo clippy --locked -p atoms-on-wgpu --all-targets --features slug -- -D warnings` |
| 66 | 0 | `cargo test --locked -p atoms-on-wgpu --all-targets --no-default-features` |
| 67 | 0 | `cargo build --locked -p atoms-on-wgpu --all-targets --no-default-features` |
| 68 | 0 | `cargo clippy --locked -p atoms-on-wgpu --all-targets --no-default-features -- -D warnings` |
| 69 | 0 | `cargo test --locked -p text --all-targets --features slug` |
| 70 | 0 | `cargo build --locked -p text --all-targets --features slug` |
| 71 | 0 | `cargo clippy --locked -p text --all-targets --features slug -- -D warnings` |
| 72 | 0 | `cargo test --locked -p text --all-targets --no-default-features` |
| 73 | 0 | `cargo build --locked -p text --all-targets --no-default-features` |
| 74 | 0 | `cargo clippy --locked -p text --all-targets --no-default-features -- -D warnings` |
| 75 | 0 | `cargo test --locked -p vector-showcase --all-targets --features slug` |
| 76 | 0 | `cargo build --locked -p vector-showcase --all-targets --features slug` |
| 77 | 0 | `cargo clippy --locked -p vector-showcase --all-targets --features slug -- -D warnings` |
| 78 | 0 | `cargo test --locked -p vector-showcase --all-targets --no-default-features` |
| 79 | 0 | `cargo build --locked -p vector-showcase --all-targets --no-default-features` |
| 80 | 0 | `cargo clippy --locked -p vector-showcase --all-targets --no-default-features -- -D warnings` |
| 81 | 0 | `cargo test --locked -p host-embed-wgpu --all-targets --features game,input-coordinate-probe` |
| 82 | 0 | `cargo build --locked -p host-embed-wgpu --all-targets --features game,input-coordinate-probe` |
| 83 | 0 | `cargo clippy --locked -p host-embed-wgpu --all-targets --features game,input-coordinate-probe -- -D warnings` |
| 84 | 0 | `cargo clippy --locked -p mikui-text --all-targets --features opentype-shaping -- -D warnings` |

Python parity retry, exit **0**, with Homebrew Python 3.14.3 selected by
`PYO3_PYTHON`:

```sh
cargo test --locked -p mikui-py --no-default-features --features parity-test,console
```

After completing the [local capture](README.md#reproduce), validate the
same result directory from the repository root:

```sh
study=docs/reports/embedded-budget-230/stage-attribution/cpu-preparation
capture=.cpu-attribution-local/capture-new
python3 "$study/summarize.py" "$capture" > "$capture/summary.json"
python3 "$study/check.py" "$capture"
```

The verifier accepts the complete evidence and rejects 19 deliberately
corrupted variants. The generated JSON, patch and frame logs stay local.
