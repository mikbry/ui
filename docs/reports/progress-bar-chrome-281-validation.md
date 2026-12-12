# ProgressBar chrome qualification (#281)

This bounded follow-up starts at public [#788](https://github.com/mikbry/ui/pull/788),
merge `5a56c8daf756b04cdf27d7afae2e649bb97656b1`, and advances public
[#281](https://github.com/mikbry/ui/issues/281). ProgressBar already adopted
`rounded_chrome::emit_rounded_chrome` in public
[#691](https://github.com/mikbry/ui/pull/691), merge `e43b4f51325244a724fc15670e358a8862ff4923`.
The production painter and shared helper therefore require no further port.
This change documents and qualifies that existing feature gate, with a
component-specific independent oracle and real GPU execution.

Only ProgressBar documentation, its test-module registration, the new
`progress_bar_chrome_tests.rs` / `progress_bar_gpu.rs` tests, and this report
change. ProgressBar has no shadow, label, focus paint, or hit region. The tests
place surrounding text above chrome to check compositor ordering; no label
or interaction is added to ProgressBar. No Slider, display, theme, geometry
helper, renderer, dependency, lockfile, showcase, or workflow change is included.

## Independent expectations and preserved fallbacks

The oracle emits the original track Quad and, only for clamped progress
strictly greater than zero, an unbordered fill Quad. It calls neither the
production painter nor a rounded path builder. Light/dark tests cover radii
-2/0/6/100, stroke widths -1/0/0.25/2/48, wide/tall/tight/zero/negative tracks,
and progress -infinity/-0.5/-0/0/0.001/0.25/0.5/1/1.5/infinity/NaN.
Without Slug, primitives and tessellated vertex bytes match exactly.

Slug geometry checks independently assert tangent points, arc controls,
closure, local y-up coordinates, placement/scale/colors, separate track/fill
radius clamps, and the inset border's matching outer contour and opposite
inner winding, including a consumed hole. The minimum border width remains
one pixel, capped at half the shorter side. Transparent track fill with a
visible border uses the existing border-only path; invisible paints are omitted.

The existing ProgressBar helper's fallback differs from the later
SegmentedSelect wrapper: nonpositive/nonfinite bounds or origins are omitted
with Slug, while the no-Slug lane retains its original Quads. Nonfinite style
values keep their existing `max`/`min` behavior (NaN/negative-infinite radius
becomes zero, positive infinity clamps; NaN/negative-infinite stroke becomes
one pixel, positive infinity clamps). NaN progress still paints only the
track. These behaviors are explicitly tested without changing the helper.
Nonfinite geometry is checked structurally; GPU geometry is finite.

## GPU execution

The focused suite uses the actual UI and Slug pipelines at 1× and 4× MSAA,
with independent corner, inset, interior and exterior pixel expectations.
Track and fill are isolated to ensure each uses its own effective radius.
A separate color probe asserts proportional intermediate fill, full-width
flush fill, minimum inset border, and track-before-fill ordering.

The EmbeddedRenderer matrix covers seven paint styles (light, dark,
translucent, fully transparent, border-only track, unstroked track, invisible
fill), nine track geometries (wide, tall, tight, zero width, zero height,
both zero, negative width, negative height, subpixel placement), eight
progress cases (below/zero/tiny/quarter/half/full/above/NaN), and five border
widths. Each adapter/lane captures 2,520 new/legacy 64×64 RGBA frame pairs.
No-Slug whole frames must be byte-identical. Rounded coverage has a bounded
area difference, with independent pixel probes for exact geometry/paint
semantics rather than requiring Slug's antialiased edge pixels to equal the
legacy SDF edge pixels.

Real bitmap glyphs and the licensed Abel SFNT fixture check surrounding text
above chrome at zero, half and full progress in both themes and with
translucent paints. SFNT selection must change glyph ink; clearing the selected
font must restore the exact bitmap fallback ink. Glyph pixels compare against
the legacy chrome on the same adapter (channel tolerance 2); without Slug,
whole text-plus-chrome frames remain exact.

| Asserted adapter | Slug focused suite | Bitmap focused suite |
| --- | --- | --- |
| Apple M4 Max, IntegratedGpu, Metal | 9 passed | 12 passed |
| llvmpipe LLVM 15.0.6, Mesa 22.3.6, Cpu, Vulkan | 9 passed | 12 passed |

Every focused run has zero failed or ignored tests. The Vulkan loader trace
confirms insertion of `VK_LAYER_KHRONOS_validation` at instance and device
creation. These runs exercise bitmap text, actual selected SFNT outlines, and
missing-font bitmap fallback as applicable to each feature configuration.

All **5,040** no-Slug new/legacy frame pairs across both adapters are
byte-identical. Metal versus Lavapipe differs by at most **1** channel value
for all 2,520 new Slug frames. The legacy SDF renderer differs across adapters
by at most **2**, in both feature configurations; the exact bitmap lane retains
that same baseline difference. The first comparison script assumed a global
one-value limit and failed on the legacy `subpixel-tiny-0--1` frame: two blue
channel samples at (8,10) and (8,18) were 40 on Metal and 42 on Lavapipe. Both
new bitmap frames exactly matched their own adapter's legacy frame. The final
comparison records each renderer's measured limit separately, checks a global
maximum of 2 and a new-Slug maximum of 1, and retains exact no-Slug equality.
No existing test assertion was relaxed. The before/after chrome grid was
visually reviewed: each pair shows legacy then Slug; columns are zero,
quarter, half and full progress, with one paint style per row.

## Reproducible local validation

No AGENTS.md was present in the worktree or its ancestor directories. Provenance
is limited to the public checkout and public #281/#691/#788. Operational cache
wrappers supply only local build settings. No private implementation or ref is
used. All work remains local: no commit, push, issue, comment, or public edit.

Ignored evidence lives in `target/progress-validation/`: `env.json`, `run.py`,
`focused.json`, `metal.json`, `full.json`, their `*-results.json` and individual
command logs, `vulkan.sh`, `vulkan-run.log`, `vulkan-info.log`, the four raw-frame
directories, and `compare.py` / `comparison.json` / `grid.png`.
`verify.py` asserts the matrix outcomes, feature sentinels, adapter/test
counts, validation layer activation, mutation results, and frame limits;
`verified-results.json` records those checked results.

Native Cargo runs hold the established exclusive `gate.lock`, use Rust/Cargo
1.100.1,
and use the worktree-scoped compatible target cache:

```sh
CARGO_TARGET_DIR="$PREFLIGHT_CACHE/native-targets/9997e3302120be18"
CARGO_BUILD_JOBS=2
CARGO_INCREMENTAL=0
CARGO_PROFILE_DEV_DEBUG=0
CARGO_PROFILE_TEST_DEBUG=0
CARGO_PROFILE_RELEASE_DEBUG=0
CARGO_PROFILE_DEV_STRIP=none
CARGO_PROFILE_TEST_STRIP=none
```

Lavapipe uses Rust/Cargo 1.99.0 and runs after native compilation under the same
gate, using the existing
cached image and registry volumes, worktree-scoped target volume
`mikui-local-preflight-target-9997e3302120be18`, and identical build/profile
settings. The runner pins the Lavapipe ICD, enables Khronos validation,
limits the container to two CPUs, sets `LP_NUM_THREADS=2`, and runs GPU tests
serially. The tests assert Metal or Vulkan as requested, and require a CPU
adapter on Vulkan. Execution is offscreen, without window presentation.

```sh
# Native Metal, each with a separate MIKUI_PROGRESS_READBACK_DIR:
MIKUI_PROGRESS_GPU_BACKEND=metal cargo test -p mikui-wgpu --locked --features gpu-tests,slug --lib components::progress_bar -- --nocapture
MIKUI_PROGRESS_GPU_BACKEND=metal cargo test -p mikui-wgpu --locked --no-default-features --features gpu-tests --lib components::progress_bar -- --nocapture
# Inside the local Lavapipe runner:
cargo test -p mikui-wgpu --locked --no-default-features --features gpu-tests --lib components::progress_bar -- --nocapture
cargo test -p mikui-wgpu --locked --features gpu-tests,slug --lib components::progress_bar -- --nocapture
python3 target/progress-validation/compare.py
```

The complete matrix retains `mikui-py` and separates all three mutually
incompatible showcases:

```sh
cargo fmt --all -- --check
cargo test --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase
cargo build --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase
cargo clippy --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --all-targets -- -D warnings
cargo build --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --release
for package in console-showcase web-showcase native-showcase; do
  cargo test -p "$package" --locked
  cargo build -p "$package" --locked
  cargo clippy -p "$package" --locked --all-targets -- -D warnings
  cargo build -p "$package" --locked --release
done
# For each of: mikui-wgpu default, mikui-wgpu --no-default-features,
# and native-showcase --no-default-features --features wgpu:
cargo test -p "$package" $lane --locked
cargo build -p "$package" $lane --locked
cargo clippy -p "$package" $lane --locked --all-targets -- -D warnings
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

The four backend conflicts must exit 101 with the intended
`enable exactly one primary backend feature` diagnostic. Dependency trees
must include `mikui-vector2d-wgpu` with default features and omit it in the
bitmap configuration. The WGPU all-features leg is compile-only, matching CI;
actual GPU execution uses the focused adapter-specific commands above.

All **52** required matrix entries met their expected outcomes: **48** exited
0, and the four deliberate conflicting backend configurations exited 101
with the required diagnostic. Both dependency sentinels were asserted.
Workspace and separate showcase debug/release builds, tests, strict Clippy,
standalone Slug/bitmap WGPU suites, and the feature suites passed. No lint
allowance or unrelated fix was added.

## Mutation check and supplemental GPU-feature lint

Temporarily hard-coding both ProgressBar requested radii to 6 instead of
`style.corner_radius` made the independent contour test and real Metal GPU
radius test fail, each with exit 101. The contour test expected the radius -2
case's first tangent at x=0 and received x=6; the GPU test expected alpha 255
at (8,8) and received zero. Both tests passed after byte-exact restoration of
the original source. See `mutation.py`, `mutation-results.json`, and the four
`mutated-radius-*` / `restored-radius-*` logs. The production function still
matches the public base exactly.

As supplemental checks outside the required CI matrix, both of these commands
returned **101**, rather than passing:

```sh
cargo clippy -p mikui-wgpu --locked --features gpu-tests,slug --all-targets -- -D warnings
cargo clippy -p mikui-wgpu --locked --no-default-features --features gpu-tests --all-targets -- -D warnings
```

Diagnostics are confined to unchanged code: `dead_code` for
`build_ui_pipeline`, `build_image_pipeline`, and `build_shadow_pipeline`,
and `clippy::chunks_exact_to_as_chunks` in `render/capture.rs`,
`render/embedded.rs`, `render/offscreen.rs`, and, with Slug,
`app_plain_font_tests.rs`, `render/slug_gpu.rs`, `render/sfnt_slug_gpu.rs`,
and `render/slug_reference_parity.rs`. These are existing failures in the
public base, including the plain-font tests added by public #785. Neither
invocation reports a diagnostic in the changed files. Full output and failed
statuses are retained in `supplemental-gpu-clippy-*.log` and
`supplemental-results.json`; they are not counted as passing required checks.
