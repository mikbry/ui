# Standard Badge Slug chrome validation (#281)

Only the existing standard Badge atom's production chrome changes. It reuses
`rounded_chrome::emit_rounded_chrome`, following the Tooltip (#758) and
CounterChip (#740) ports. The original Quad is retained without Slug and for
unsupported geometry. Label emission and theme resolution are unchanged.
Existing test helpers now recognize vector Badge chrome: the walker
paint-order test, host example projected-label bounds test, and geometry-parity
measurement. The existing six-badge fixture row test measures emitted label
boxes plus their original padding, preserving its row-width threshold and
including transparent variants. The parity helper reads the actual contour tangent for painted
radii; Ghost/Link retain their configured-radius checks and assert no chrome.
Every parity expected value and known gap is unchanged.

The original Badge change (#35) already provided six variants, despite the
old module comment listing four. All six (`Default`, `Destructive`, `Outline`,
`Secondary`, `Ghost`, `Link`) and both sizes are preserved. No new variant,
shadow, accessibility behavior, CSS, dependency, or lockfile change is included.
This is one component of the still-open #281 tracker.

## Independent expectations and actual readbacks

The pre-port oracle reconstructs the original Quad and Text emission without
calling Badge or a rounded path builder. Bitmap builds compare primitives,
tessellated vertex bytes, and complete rendered frames exactly. Slug builds
compare label primitives/vertices, label pixels, paint colors, outline inset,
transparent chrome, and coverage against that oracle.

Both size tokens are tested with requested radii -2, 0, 6, and 100 while the
other size's token is set to a distinct value to catch incorrect size selection. Explicit
effective radii are 0, 0, 6, and half the shorter side: 11 for 48×22 and 22×48,
10 for 20×20, and 7 for 48×14. All outer-contour tangent points and closure are
asserted exactly, including the outline's outer contour. GPU checks independently
probe square, radius-6, and clamped corners at 1× and 4× MSAA. Corner alpha
assertions remain exact; no existing constraint or tolerance was relaxed.

Chrome readbacks cover light, dark, and translucent tokens, widths 0, 0.25, 2,
and 48 (including the minimum stroke and half-short-side clamp). Outline has
an empty interior unless its inset consumes it; Ghost and Link have no painted
chrome. Real bitmap glyphs and the licensed Abel SFNT fixture are rendered
through EmbeddedRenderer, checking label placement, glyph ink, and paint order.
Selecting the SFNT face must change glyph pixels, proving actual Slug routing.

| Actual adapter | Slug focused suite | Bitmap focused suite |
| --- | --- | --- |
| Apple M4 Max, IntegratedGpu, Metal | 10 passed | 10 passed |
| llvmpipe LLVM 15.0.6, Mesa 22.3.6, Cpu, Vulkan | 10 passed | 10 passed |

No focused test was skipped. Vulkan tests assert both Vulkan backend and CPU
adapter type; the local runner pins Lavapipe and requests Khronos validation.
This is offscreen Metal hardware and software Vulkan, not window presentation.

Direct 64×64 RGBA comparisons include old/new output, all six variants, both
sizes, and three themes. The bitmap builds yield 72 frame pairs; Slug builds
with both bitmap and SFNT text yield 144. Metal/Lavapipe maximum channel delta
is 1 outside glyph ink. Full bitmap frames also differ by at most 1. SFNT glyph
edges differ by up to 29 on both the legacy and new chrome paths; cross-backend
SFNT output is therefore not byte-identical. Same-backend captured label ink
has maximum delta 0 for all 216 old/new pairs; no-Slug whole frames are exact.
Same-backend label assertions and exact no-Slug frame equality pass. The before/after SFNT grid was visually
reviewed for all six variants and both sizes.

## Local preflight environment

Validation uses the existing local preflight cache, per-worktree native target
directory, and cached Lavapipe image/volumes. The initial complete preflight and
first corrective rerun used its exclusive `gate.lock`. After repeated queue
starvation, the final cached workspace rerun ran serially with one build job
and `RUST_TEST_THREADS=2`, using the same isolated native target directory. Host
Rust/Cargo is 1.100.1; the Linux image uses 1.99.0. Native commands use:

```sh
export PATH="$(dirname "$(rustup which --toolchain stable cargo)"):$PATH"
worktree_key=$(pwd -P | shasum -a 256 | cut -c1-16)
export CARGO_TARGET_DIR="$PREFLIGHT_CACHE/native-targets/$worktree_key"
export TMPDIR="$PREFLIGHT_CACHE/tmp"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_PROFILE_DEV_STRIP=none CARGO_PROFILE_TEST_STRIP=none
export DEVELOPER_DIR=/Library/Developer/CommandLineTools
export SDKROOT=/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk
export CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER=/Library/Developer/CommandLineTools/usr/bin/clang
export GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=core.excludesFile GIT_CONFIG_VALUE_0=/dev/null
```

The final cached workspace rerun and standalone Slug test override
`CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=2`; other settings remain as shown.
`PREFLIGHT_CACHE` denotes the existing host-local cache directory. Transcripts,
exit codes, raw RGBA frames, comparison JSON, and the before/after grid remain
outside the repository in its `badge-281-validation` directory.

## Exact validation commands

All commands in the following block ultimately exited 0, except the four
intentional conflicting-backend checks, which exited 101 with their required
diagnostic. The full workspace includes `mikui-py`; only the three mutually
incompatible showcases are excluded and each is tested, built, and linted
separately. The final workspace test/build/strict Clippy, format, and diff
checks all passed. `mikui-wgpu --all-features` is compile-only, matching the
existing feature matrix; actual Badge GPU execution is recorded below.

```sh
cargo fmt --all -- --check
cargo test --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase
cargo build --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase
cargo clippy --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --all-targets -- -D warnings

for package in console-showcase web-showcase native-showcase; do
  cargo test -p "$package" --locked
  cargo build -p "$package" --locked
  cargo clippy -p "$package" --locked --all-targets -- -D warnings
done

cargo test --locked -p mikui-wgpu
cargo build --locked -p mikui-wgpu
cargo clippy --locked -p mikui-wgpu --all-targets -- -D warnings
cargo test --locked -p mikui-wgpu --no-default-features
cargo build --locked -p mikui-wgpu --no-default-features
cargo clippy --locked -p mikui-wgpu --no-default-features --all-targets -- -D warnings
cargo test --locked -p native-showcase --no-default-features --features wgpu
cargo build --locked -p native-showcase --no-default-features --features wgpu
cargo clippy --locked -p native-showcase --no-default-features --features wgpu --all-targets -- -D warnings

for package in mikui-core mikui-runtime mikui-text mikui-web mikui-console mikui-vector2d mikui-vector2d-wgpu; do
  cargo test -p "$package" --all-features --locked
done
cargo test -p mikui-wgpu --all-features --no-run --locked
cargo test -p mikui --locked --no-default-features
for features in web console wgpu wgpu,slug; do
  cargo test -p mikui --locked --no-default-features --features "$features"
done
for features in console web; do
  cargo test -p mikui-c --no-default-features --features "$features" --locked
done

cargo check -p mikui --locked --no-default-features
for features in web console wgpu; do
  cargo check -p mikui --locked --no-default-features --features "$features"
done
for features in web,console web,wgpu console,wgpu web,console,wgpu; do
  cargo check -p mikui --locked --no-default-features --features "$features"
done
cargo tree -p native-showcase --locked
cargo tree -p native-showcase --locked --no-default-features --features wgpu

git diff --check
```

The four conflicting backend checks must exit 101 with the intended
`enable exactly one primary backend feature` diagnostic. All four checks
returned that expected failure. The default native-showcase tree contains
`mikui-vector2d-wgpu`; the bitmap tree omits it. Both tree checks exited 0.

Additional focused helper checks, all exit 0:

```sh
cargo test -p mikui-wgpu --locked --lib components::badge
cargo test --locked -p mikui-wgpu --test shadcn_token_parity
cargo test --locked -p mikui-wgpu --no-default-features --test shadcn_token_parity
cargo test --locked -p shadcn-parity --lib badges_row
```

Actual GPU execution (each command exited 0):

```sh
# Native host:
MIKUI_BADGE_GPU_BACKEND=metal cargo test -p mikui-wgpu --locked --features gpu-tests,slug --lib components::badge -- --nocapture
MIKUI_BADGE_GPU_BACKEND=metal cargo test -p mikui-wgpu --locked --no-default-features --features gpu-tests --lib components::badge -- --nocapture

# Inside the existing local Lavapipe runner (CARGO_TARGET_DIR=/target):
cargo test -p mikui-wgpu --no-default-features --features gpu-tests --locked --lib components::badge -- --nocapture
cargo test -p mikui-wgpu --features gpu-tests,slug --locked --lib components::badge -- --nocapture
```

The local runner sets `VK_ICD_FILENAMES` to its `lvp_icd*.json`,
`VK_LAYER_PATH=/usr/share/vulkan/explicit_layer.d`,
`VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation`,
`VK_LOADER_LAYERS_ENABLE='*validation*'`, and `XDG_RUNTIME_DIR=/tmp/mikui-vulkan`.
Raw frame capture sets `MIKUI_BADGE_READBACK_DIR` to a separate local evidence
directory. Additional glyph-only capture commands, each with exit 0:

```sh
# Native host:
MIKUI_BADGE_GPU_BACKEND=metal cargo test -p mikui-wgpu --locked --features gpu-tests,slug --lib badge_gpu_real_glyphs -- --nocapture
# Inside the local Lavapipe runner:
cargo test -p mikui-wgpu --no-default-features --features gpu-tests --locked --lib badge_gpu_real_glyphs -- --nocapture
cargo test -p mikui-wgpu --features gpu-tests,slug --locked --lib badge_gpu_real_glyphs -- --nocapture
```

Final full focused runs also capture the frames.
`python3 "$PREFLIGHT_CACHE/badge-281-validation/compare.py"` exits 0 and checks
the frame counts, cross-adapter differences, exact label ink, and exact bitmap
old/new frames; its output is in `comparison.log`.

Supplemental strict GPU lint commands (exit 101 in both lanes):

```sh
cargo clippy -p mikui-wgpu --locked --all-targets --features gpu-tests -- -D warnings
cargo clippy -p mikui-wgpu --locked --all-targets --features gpu-tests --no-default-features -- -D warnings
```

These supplemental commands still report pre-existing `dead_code` for
`build_ui_pipeline`, `build_image_pipeline`, and `build_shadow_pipeline`, plus
`clippy::chunks_exact_to_as_chunks` in unchanged `render/capture.rs`,
`render/embedded.rs`, `render/offscreen.rs`, and, with Slug,
`render/slug_gpu.rs`, `render/sfnt_slug_gpu.rs`, and
`render/slug_reference_parity.rs`. No allowance or unrelated renderer edit
was added. A new test's redundant theme clone was corrected before the final
lint rerun.

Initial attempts exposed a bitmap test calling the Slug-only font API and
old test helpers assuming Badge emitted a Quad; these were corrected before
final validation. The first two workspace test attempts and first standalone Slug test
returned 101 for those helpers. Their final reruns are reported separately
from the remaining supplemental lint failures.

No commit, push, issue, comment, tracker update, or other public write was made.
