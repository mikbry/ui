# SegmentedSelect rounded chrome validation (#281)

This bounded follow-up to [#777](https://github.com/mikbry/ui/pull/777) advances
[#281](https://github.com/mikbry/ui/issues/281) from local base `4313e136`.
Only SegmentedSelect's track and selected highlight adopt the existing
`rounded_chrome::emit_rounded_chrome` helper. Each original Quad is constructed
unchanged, then routed independently: finite, positive geometry with a finite
radius/stroke uses Slug; unsupported geometry retains its original Quad. A
highlight consumed by its inset therefore remains a degenerate Quad while a
valid track can still use Slug. The no-Slug lane always emits the original Quads.

Tabs also called this painter. Its bridge now selects a crate-private Quad
entry point into the same shared layout/label pass, preserving Tabs' original
primitives, vertices, colors and focus ring. No other component is ported.
The walker change only teaches its existing cached-selection test to locate
vector highlights. The registered-renderer test checks the existing disabled
alpha factor **0.45**, dimensions, cursor, whole-track hit entry and focus
behavior in both themes. SegmentedSelect currently adds no focus paint of its
own; this port preserves that behavior. No focus helper, shared path builder,
theme, CSS, DOM forced-colors, Checkbox/#776, dependency or lockfile changes
are included. SegmentedSelect has no shadow to migrate.

## Independent expectations

`segmented_select_chrome_tests.rs` retains the pre-port Quad/Text/hit-region
emitter without calling the new entry point or rounded path builders.
The matrix covers light/dark, first/last/out-of-range selection, empty and
single/multiple options, wide/tall/tight geometry, requested radii -2/0/6/100,
stroke widths -1/0/0.25/2/48, and highlight insets -2/0/3/12. Both lanes compare
labels and hit regions exactly; the bitmap lane also compares all primitives
and tessellated vertex bytes exactly.

Slug geometry assertions use independently specified outer tangent points and
closure for both paints, distinct requested track/highlight radii, explicit
clamped radii, selected origins/sizes, border color and outer contour, and the
minimum-one-pixel/half-short-side stroke inset. Zero/negative/non-finite bounds
and NaN/infinite radius/stroke fields retain the unsupported Quad. Tabs' Quad
entry point is also compared against the pre-port oracle exactly.

## Actual GPU execution

| Asserted adapter | Slug focused suite | Bitmap focused suite |
| --- | --- | --- |
| Apple M4 Max, IntegratedGpu, Metal | 13 passed | 11 passed |
| llvmpipe LLVM 15.0.6, Mesa 22.3.6, Cpu, Vulkan | 13 passed | 11 passed |

Every focused run has zero failed or ignored tests. Vulkan asserts both its
backend and CPU adapter type; the local runner pins the Lavapipe ICD and enables
Khronos validation. This is offscreen rendering, not window presentation.

Coverage checks exercise the actual UI and Slug pipelines at 1× and 4× MSAA.
Independent corner/interior probes distinguish negative/zero, radius-6 and
clamped-radius geometry for the track and highlight separately. EmbeddedRenderer
checks light/dark/translucent/disabled/transparent styles, all selected slots
and out-of-range selection, stroke clamps, and normal, single-option, tight
and fully consumed highlights. Real bitmap glyphs and the licensed Abel SFNT
fixture verify visible labels above chrome; selecting the SFNT face must change
the glyph pixels. Bitmap whole frames remain exact against the legacy oracle.

Each adapter/lane captures 240 chrome frame pairs (new and legacy), 64×64 RGBA.
All 240 bitmap pairs per adapter are byte-identical. Metal versus Lavapipe has
maximum channel delta **1** across all 240 frames in each lane, for both new
and legacy chrome. These captures omit labels; the separate real-glyph test
compares same-adapter label ink (channel tolerance 2) and requires exact whole
frames without Slug. The before/after chrome grid was visually reviewed.

## Isolated build settings and evidence

All Cargo test/build/check/Clippy/tree commands use `--locked`. Native builds
use the existing preflight wrapper's per-worktree target:

```sh
CARGO_TARGET_DIR="$PREFLIGHT_CACHE/native-targets/34aa9b6ada35eae7"
CARGO_BUILD_JOBS=2
CARGO_INCREMENTAL=0
CARGO_PROFILE_DEV_DEBUG=0
CARGO_PROFILE_TEST_DEBUG=0
CARGO_PROFILE_DEV_STRIP=none
CARGO_PROFILE_TEST_STRIP=none
```

The native runner holds the established exclusive `gate.lock`. Lavapipe uses
the existing cached image, registry volumes and per-worktree `/target` volume,
also with two jobs, debug and incremental disabled and the same strip settings.
No release profile or extra target/profile variant was created. Host Rust/Cargo
is 1.100.1; the cached Linux image uses 1.99.0.

Ignored local evidence is in `target/segmented-validation/`: `env`, `run.py`,
`results.json`, individual command logs, `final.py`, `final-results.json`,
`final-*.log`, `verified-results.json`, `vulkan`, `lavapipe-final.log`, the four raw-frame directories,
`compare.py`, `comparison.json`, `comparison.log` and `grid.png`.

## Locked workspace, separate showcases and feature suites

All commands in the following matrix returned 0, except the four intentional
backend conflicts which returned 101 with their required diagnostic. The
final cached rerun repeated workspace test/build/strict Clippy and both
standalone WGPU suites after correcting the new test expectations. All 50
matrix entries satisfy their exit and diagnostic/dependency assertions;
`verified-results.json` combines initial results with these final reruns.
Workspace commands include
`mikui-py`; only the three mutually incompatible showcases are excluded and
then tested, built and linted separately. No release build is duplicated.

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

cargo test -p mikui-wgpu --locked
cargo build -p mikui-wgpu --locked
cargo clippy -p mikui-wgpu --locked --all-targets -- -D warnings
cargo test -p mikui-wgpu --no-default-features --locked
cargo build -p mikui-wgpu --no-default-features --locked
cargo clippy -p mikui-wgpu --no-default-features --locked --all-targets -- -D warnings
cargo test -p native-showcase --no-default-features --features wgpu --locked
cargo build -p native-showcase --no-default-features --features wgpu --locked
cargo clippy -p native-showcase --no-default-features --features wgpu --locked --all-targets -- -D warnings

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

cargo check -p mikui --no-default-features --locked
for features in web console wgpu web,console web,wgpu console,wgpu web,console,wgpu; do
  cargo check -p mikui --no-default-features --features "$features" --locked
done
cargo tree -p native-showcase --locked
cargo tree -p native-showcase --no-default-features --features wgpu --locked
git diff --check
```

The four conflicting backend combinations must exit 101 with the intended
`enable exactly one primary backend feature` diagnostic. Both dependency trees
are checked: default contains `mikui-vector2d-wgpu`, bitmap omits it.
`mikui-wgpu --all-features` is compile-only, matching the established feature
matrix; actual touched-component GPU execution uses these commands:

```sh
# Native Metal:
MIKUI_SEGMENTED_GPU_BACKEND=metal cargo test -p mikui-wgpu --features gpu-tests,slug --locked --lib components::segmented_select -- --nocapture
MIKUI_SEGMENTED_GPU_BACKEND=metal cargo test -p mikui-wgpu --no-default-features --features gpu-tests --locked --lib components::segmented_select -- --nocapture
# Inside the local Lavapipe runner:
cargo test -p mikui-wgpu --no-default-features --features gpu-tests --locked --lib components::segmented_select -- --nocapture
cargo test -p mikui-wgpu --features gpu-tests,slug --locked --lib components::segmented_select -- --nocapture
```

Readback capture sets `MIKUI_SEGMENTED_READBACK_DIR` to a separate directory for
each adapter/lane. `python3 target/segmented-validation/compare.py` checks frame
counts, exact bitmap frames and the cross-adapter maximum delta.

## Corrective reruns and supplemental lint

An early focused test expected the helper to remove a consumed border's inner
contour; the established builder keeps a degenerate contour. Its expectation
was corrected without changing the helper. The first Linux compile exposed
missing imports in the new bridge test. The first standalone Slug and bitmap
suites then caught that test's incorrect 0.5 disabled-opacity expectation; the
original production factor is 0.45. Both the oracle and GPU fixture were
corrected. The final reruns retain the original behavior and do not relax an
existing assertion or add a lint allowance.

The two additional GPU-feature strict lint commands returned **101** in both
lanes, matching the pre-existing failures documented for Badge/#777:

```sh
cargo clippy -p mikui-wgpu --locked --all-targets --features gpu-tests -- -D warnings
cargo clippy -p mikui-wgpu --locked --all-targets --features gpu-tests --no-default-features -- -D warnings
```

They report `dead_code` for `build_ui_pipeline`, `build_image_pipeline` and
`build_shadow_pipeline`, plus `clippy::chunks_exact_to_as_chunks` in unchanged
`render/capture.rs`, `render/embedded.rs`, `render/offscreen.rs` and, with Slug,
`render/slug_gpu.rs`, `render/sfnt_slug_gpu.rs` and `render/slug_reference_parity.rs`.
Neither run reports a diagnostic in the changed files. These are failed
supplemental checks, not passing required CI Clippy results. Their full logs
are `supplemental-gpu-clippy-slug.log` and
`supplemental-gpu-clippy-bitmap.log`; no unrelated renderer fix or allowance
was introduced.

No commit, push, private ref, issue, comment, tracker update or other public
state write was made.
