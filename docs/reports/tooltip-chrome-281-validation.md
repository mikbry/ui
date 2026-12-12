# Tooltip chrome: PR #758 fix-round evidence

Validated on 2026-12-12 against public [issue #281](https://github.com/mikbry/ui/issues/281)
and the exact [PR #758](https://github.com/mikbry/ui/pull/758) diff at
`b5168e4c4b979f64e308903da17aa7150121000e`. Both the checkout and public
PR head matched that SHA before edits. The production Tooltip implementation
is unchanged by this round.

All Cargo build/check/test/lint commands use `--locked`. The existing worktree
`target` directory is the only build target directory, including Linux's
`aarch64-unknown-linux-gnu` subdirectory. Invocations run sequentially with:

```sh
export CARGO_TARGET_DIR="$PWD/target"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
```

The host toolchain is Rust/Cargo 1.100.1 on Apple Silicon macOS. The Linux
Lavapipe image uses Rust/Cargo 1.99.0. Fresh command transcripts and exit
statuses are in `target/tooltip-validation/round2/`; `run.py` records the
host commands in `results.json` and `run.log`, and `linux.sh` records the
Linux GPU commands. These local artifacts are ignored by Git.

## Independent effective-radius expectations

`tooltip_chrome_uses_the_effective_radius` checks every outer contour tangent
point, contour closure, and the border's shared outer contour. Its explicit
requested/effective-radius pairs do not call the rounded-chrome or Card path
builders to construct expectations:

| Bubble size | Requested radii | Expected effective radii |
| --- | --- | --- |
| 48 × 24 | -2, 0, 6, 100 | 0, 0, 6, 12 |
| 24 × 48 | -2, 0, 6, 100 | 0, 0, 6, 12 |
| 20 × 20 | -2, 0, 6, 100 | 0, 0, 6, 10 |

`tooltip_gpu_radius_clamps_at_1x_and_4x_msaa` independently probes rendered
pixels for both rectangular orientations at 1× and 4× MSAA. With origin
(8, 8), opaque blue fill and transparent border, the expected alpha values
are:

| Requested radius | Alpha at (8, 8) | Alpha at (10, 10) |
| --- | --- | --- |
| -2 | 255 | 255 |
| 0 | 255 | 255 |
| 6 | 0 | 255 |
| 100, clamped to 12 | 0 | 0 |

Interior blue and exterior transparency are also asserted. These expectations
do not derive from the legacy renderer or the emitted vector path. The
existing legacy primitive/triangle oracle remains active in the bitmap lane.

### Hard-coded-radius mutation

Temporarily replacing only Tooltip's `CornerRadii::all(style.corner_radius)`
with `CornerRadii::all(6.0)` produced both expected failures (exit 101):

```text
$ cargo test -p mikui-wgpu --locked --lib tooltip_chrome_uses_the_effective_radius -- --nocapture
assertion `left == right` failed: requested radius -2, effective 0, 48x24
  left: Vec2 { x: 6.0, y: 0.0 }
 right: Vec2 { x: 0.0, y: 0.0 }
test result: FAILED. 0 passed; 1 failed

$ MIKUI_TOOLTIP_GPU_BACKEND=metal cargo test -p mikui-wgpu --locked --features gpu-tests,slug --lib tooltip_gpu_radius_clamps -- --nocapture
assertion `left == right` failed: radius -2, 1x, Size { width: 48.0, height: 24.0 }
  left: 0
 right: 255
test result: FAILED. 0 passed; 1 failed
```

The mutation was restored before all passing validation runs.

## Required feature gates

The commands and expected diagnostic come from `.github/workflows/ci.yml`'s
`mikui-backend-matrix` and `mikui-examples` jobs.

```sh
cargo check -p mikui --no-default-features --locked
# Repeat for each feature/combination below:
cargo check -p mikui --no-default-features --features "$features" --locked
```

| Features | Observed exit | Assertion |
| --- | --- | --- |
| None | 0 | Valid no-backend configuration |
| web | 0 | Valid single backend |
| console | 0 | Valid single backend |
| wgpu | 0 | Valid single backend |
| web,console | 101 | Intended diagnostic present |
| web,wgpu | 101 | Intended diagnostic present |
| console,wgpu | 101 | Intended diagnostic present |
| web,console,wgpu | 101 | Intended diagnostic present |

Each conflict was run twice, matching CI's capture followed by a second
failure check. Every conflict produced:

```text
error: mikui: enable exactly one primary backend feature: `web`, `console`, or `wgpu`
   --> crates/mikui/src/lib.rs:111:1
error: could not compile `mikui` (lib) due to 1 previous error
```

Both native-showcase tree commands exited 0; their complete output was
captured and checked for the same `mikui-vector2d-wgpu` dependency sentinel
used by CI:

```text
$ cargo tree -p native-showcase --locked
native-showcase v0.10.0 (.../examples/native-showcase)
│   └── mikui-wgpu v0.10.0 (.../crates/wgpu)
│       ├── mikui-vector2d-wgpu v0.10.0 (.../crates/vector2d-wgpu)

$ cargo tree -p native-showcase --no-default-features --features wgpu --locked
native-showcase v0.10.0 (.../examples/native-showcase)
│   └── mikui-wgpu v0.10.0 (.../crates/wgpu)
```

The default graph contains `mikui-vector2d-wgpu`; the bitmap graph has zero
occurrences while retaining `mikui-wgpu`. This establishes Slug ON/OFF from
resolved dependencies, independently of cached build output.

The four corresponding workflow shell blocks were also extracted verbatim
and executed, including their `grep` assertions and conflict exit checks:

```text
valid-backends 0
conflicting-backends 0
native-slug-on 0
native-slug-off 0
```

See `configured_gates.py`, `ci-*.sh`, `ci-*.log`, and
`configured-gates-results.json` in the local artifact directory.

## Locked workspace, separate showcases, and feature tests

All of the following returned exit 0. No lint allowance was added.

```sh
cargo fmt --all -- --check

# Each aggregate command excludes the three mutually incompatible showcases.
excludes="--exclude console-showcase --exclude web-showcase --exclude native-showcase"
cargo test --workspace $excludes --locked
cargo build --workspace $excludes --locked
cargo build --workspace $excludes --release --locked
cargo clippy --workspace $excludes --all-targets --locked -- -D warnings

for package in console-showcase web-showcase native-showcase; do
  cargo test -p "$package" --locked
  cargo build -p "$package" --locked
  cargo build -p "$package" --release --locked
  cargo clippy -p "$package" --all-targets --locked -- -D warnings
done

cargo test -p native-showcase --no-default-features --features wgpu --locked
cargo build -p native-showcase --no-default-features --features wgpu --locked
cargo clippy -p native-showcase --no-default-features --features wgpu --all-targets --locked -- -D warnings

cargo test -p mikui-wgpu --locked
cargo build -p mikui-wgpu --locked
cargo clippy -p mikui-wgpu --all-targets --locked -- -D warnings
cargo test -p mikui-wgpu --no-default-features --locked
cargo build -p mikui-wgpu --no-default-features --locked
cargo clippy -p mikui-wgpu --no-default-features --all-targets --locked -- -D warnings
```

The workspace includes `mikui-py`; the macOS CI workspace exclusion of that
crate was not needed for these local runs. Feature-matrix commands also all
returned exit 0:

```sh
for package in mikui-core mikui-runtime mikui-text mikui-web mikui-console mikui-vector2d mikui-vector2d-wgpu; do
  cargo test -p "$package" --all-features --locked
done
cargo test -p mikui-wgpu --all-features --no-run --locked
cargo test -p mikui --no-default-features --locked
for features in web console wgpu wgpu,slug; do
  cargo test -p mikui --no-default-features --features "$features" --locked
done
for features in console web; do
  cargo test -p mikui-c --no-default-features --features "$features" --locked
done
```

`mikui-wgpu --all-features` is compile-only here, matching the configured
feature-matrix leg. The actual GPU execution for the touched code is below.

## Actual GPU execution in both lanes

Each run selects a real adapter and executes the entire `components::tooltip`
suite, including the new pixel assertions at both sample counts. There are
no skipped tests in these focused runs.

```sh
# macOS host:
export MIKUI_TOOLTIP_GPU_BACKEND=metal
cargo test -p mikui-wgpu --features gpu-tests,slug --lib components::tooltip --locked -- --nocapture
cargo test -p mikui-wgpu --no-default-features --features gpu-tests --lib components::tooltip --locked -- --nocapture

# Linux container, same mounted target directory and build settings:
export CARGO_TARGET_DIR=/repo/target
export VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.aarch64.json
export XDG_RUNTIME_DIR=/tmp
export VK_LAYER_PATH=/usr/share/vulkan/explicit_layer.d
export VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation
export VK_LOADER_LAYERS_ENABLE='*validation*'
export RUST_LOG=wgpu_hal=debug,wgpu_core=info
export LP_NUM_THREADS=2 RUST_TEST_THREADS=1
cargo test -p mikui-wgpu --target aarch64-unknown-linux-gnu --no-default-features --features gpu-tests --lib components::tooltip --locked -- --nocapture
cargo test -p mikui-wgpu --target aarch64-unknown-linux-gnu --features gpu-tests,slug --lib components::tooltip --locked -- --nocapture
```

| Actual adapter | Slug suite | Bitmap suite |
| --- | --- | --- |
| Apple M4 Max, IntegratedGpu, Metal | 14 passed; 0 failed; 0 ignored | 13 passed; 0 failed; 0 ignored |
| llvmpipe (LLVM 15.0.6, 128 bits), Mesa 22.3.6, Cpu, Vulkan | 14 passed; 0 failed; 0 ignored | 13 passed; 0 failed; 0 ignored |

The Linux harness asserts both Vulkan and CPU adapter type. The loader trace
from `VK_LOADER_DEBUG=layer vulkaninfo --summary` also confirmed validation
layer activation, with exit 0 and no missing-layer diagnostic:

```text
DEBUG | LAYER:    Loading layer library libVkLayer_khronos_validation.so
INFO | LAYER:     Insert instance layer "VK_LAYER_KHRONOS_validation" (libVkLayer_khronos_validation.so)
INFO | LAYER:     Inserted device layer "VK_LAYER_KHRONOS_validation" (libVkLayer_khronos_validation.so)
Confirmed: VK_LAYER_KHRONOS_validation is active for gpu-offscreen (vulkaninfo instance).
```

## Supplemental GPU strict lint, separate from required CI Clippy

The required native strict Clippy invocations above passed. The configured
CI Clippy job does not enable `gpu-tests`; CI compiles that feature in its
feature matrix and executes it in `gpu-offscreen`.

These additional strict lint invocations still returned exit 101:

```sh
cargo clippy -p mikui-wgpu --features gpu-tests,slug --all-targets --locked -- -D warnings
cargo clippy -p mikui-wgpu --no-default-features --features gpu-tests --all-targets --locked -- -D warnings
```

They report existing diagnostics in unchanged renderer files:

- `dead_code`: `build_ui_pipeline` (`render/mod.rs:3454`),
  `build_image_pipeline` (`render/image.rs:211`), and `build_shadow_pipeline`
  (`render/shadow.rs:286`).
- `clippy::chunks_exact_to_as_chunks`: `render/capture.rs`,
  `render/embedded.rs`, `render/offscreen.rs`, and, with Slug,
  `render/slug_gpu.rs`, `render/sfnt_slug_gpu.rs`, and
  `render/slug_reference_parity.rs`.

The supplemental runs produced no Tooltip diagnostics. Their full output
is retained as `optional-gpu-clippy-slug.log` and
`optional-gpu-clippy-bitmap.log`; these failures are not counted as passing
required CI checks.

No commits, pushes, new issues, or comments were made. No alternate agents
were used. Manifests, the lockfile, and production rendering code are unchanged.
