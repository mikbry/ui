# Ordinary Panel chrome qualification (#281)

This bounded follow-up advances public [#281](https://github.com/mikbry/ui/issues/281)
from public base `c344946a67e5f418873d6c85207c4b6dc3af292a`.
Final validation completed on 2026-12-13.
Ordinary non-glass Panel paint adopts the existing
`rounded_chrome::emit_rounded_chrome` helper. Its direct `titled_panel`,
`dialog` and `titled_dialog` callers share that paint. The original Shadow
is emitted first, with every authored field unchanged. Dialog's existing
full-viewport dimming Quad remains before the shadow; title Text remains
after the chrome, with its original style, alignment and returned body rect.

Finite positive whole-pixel bounds, finite radius and thickness, and finite colors with
alpha in [0, 1] qualify for Slug when either surface or border is visible.
The shared helper supplies the existing half-short-side radius clamp,
minimum one-pixel stroke and inset clamp, including a fully consumed inner
contour. Fractional bounds, fully invisible paint and unsupported paint retain the original Quad
at its original index. Negative finite radius and thickness use the existing
clamps. Slug does not replace or recolor the authored surface or shadow.
Without Slug, the original Shadow and Quad remain exact.

Glass paint, including its Solid fallback, retains its original primitives
in both lanes. No renderer, geometry helper, theme, dependency, lockfile,
showcase, workflow, layout, state or input production code changes are included.
[#250](https://github.com/mikbry/ui/issues/250) backdrop work and
[#464](https://github.com/mikbry/ui/issues/464) renderer precision work remain
outside this change. Existing Popover, MenuRows, InfoList and ToastHistory callers inherit the same
Panel paint. Their other paint, state and layout code is unchanged.
The existing Dialog, Popover and host-demo paint-inspection tests recognize the shared
panel chrome in either lane, retaining their original order, width and alignment
assertions.

## Independent evidence

`panel_chrome_tests.rs` builds the pre-port Shadow/Quad/Text/scrim scene without
calling production panel paint or rounded path builders. Both themes, custom
opaque/translucent surfaces, colored directional shadows, the authored dark
halo, fill-only, border-only and invisible chrome cover all four panel forms.
Returned layout, title primitives, non-chrome triangles, paint placement and
order are checked independently. The bitmap lane compares full primitive
sequences and vertex bytes exactly.

The path oracle spells out all four outer cubic arcs and the reverse-wound
inner contour, including controls, tangents, closure, bounds, y-up placement,
colors and scale. Rectangular orientations and a square exercise negative,
zero, ordinary and oversized radii, and negative, zero, subpixel, ordinary
and oversized thicknesses. Unsupported geometry and paint use bit comparisons,
including signed zero and a noncanonical NaN payload. Each fractional origin
or size field independently requires the original Quad; authored coordinates
are preserved without snapping.

`panel_gpu.rs` requires real Metal or Vulkan, with a CPU adapter required for
Vulkan; adapter absence is a test failure. The matrix contains seven styles,
nine geometries, four shared panel forms and four clip modes: 1,008 actual/
legacy frame pairs per adapter/lane. Additional captures cover the chromatic
shadow and dark halo. No-Slug comparisons require exact whole-frame RGBA.
Slug coverage comparisons allow the established antialiasing difference;
independent color and geometry probes prevent area-only acceptance.

Real UI and Slug pipelines run at 1× and 4× MSAA for independent radius,
minimum thickness, collapsed inset, fill-only, border-only and premultiplied
RGBA expectations. Ordered EmbeddedRenderer tests cover scrims, shadows,
titles, clips, later Quads and tiny geometry followed by another visible
panel. Removing a shadow or title must visibly change its frame; removing
invisible chrome must change no bytes. An empty clip must clear all ink,
and an unclipped positive control must contain ink.

## Fractional-bound qualification

The first real-adapter matrix exposed a Slug fractional-edge discrepancy in
72 frames. At pixel (23, 39) of the dark, untitled fractional panel, Metal's
Slug output was `[22, 22, 22, 118]` and Lavapipe's was `[19, 19, 19, 99]`.
Both legacy controls at that pixel were `[22, 22, 22, 118]`. The full legacy
matrix differed by at most 2/255 across adapters; unqualified Slug reached
19/255. The raw before-qualification frames and diagnosis are retained in
`target/panel-validation/before-qualification/`.

This change therefore qualifies whole-pixel bounds for the shared Slug path.
Fractional bounds retain the complete original Quad, including fractional
origins and dimensions. No coordinate rounding or renderer change is involved.
The focused GPU matrix now requires exact actual/legacy RGBA for subpixel and
fractionally thin bounds in both feature lanes, in addition to the complete
no-Slug identity requirement. The final cross-adapter comparison retains its
original 2/255 limit for every channel of every actual and legacy frame.

## Execution

All Cargo compilation, test, build and lint commands use `--locked`, two
build jobs, no incremental compilation and no dev/test/release debug info.
Native and Linux caches are separately scoped and use compatible toolchains.
The shared exclusive build gate defers concurrent heavy builds while disk
headroom is below 40 GiB. Linux pins the Lavapipe ICD, enables Khronos
validation, and limits both CPUs and `LP_NUM_THREADS` to two. GPU tests run
serially. Raw readbacks and complete command/status records live in the
ignored `target/panel-validation/` directory.

```sh
# Each Metal lane uses its own MIKUI_PANEL_READBACK_DIR.
MIKUI_PANEL_GPU_BACKEND=metal cargo test -p mikui-wgpu --locked --features gpu-tests,slug --lib components::panel -- --nocapture --test-threads=1
MIKUI_PANEL_GPU_BACKEND=metal cargo test -p mikui-wgpu --locked --no-default-features --features gpu-tests --lib components::panel -- --nocapture --test-threads=1
# Lavapipe runs both same feature lanes with the default Vulkan selection.
```

The full locked matrix separates console-showcase, web-showcase and
native-showcase from the aggregate workspace invocation. It runs tests,
all-target debug builds, strict all-target Clippy and release builds for the
workspace and each showcase; standalone Slug/bitmap WGPU and native bitmap
test/build/strict-Clippy suites; all-feature core/runtime/text/web/console/
vector suites; WGPU all-features compile-only tests; valid bridge and C
feature tests; all eight bridge backend configurations; and both native
Slug dependency sentinels. Four deliberately conflicting bridge configurations
must exit 101 with the intended diagnostic. Formatting and whitespace are
checked separately. No lint allowance is added.

The native toolchain is Rust/Cargo 1.100.1; the cached Linux image uses
Rust/Cargo 1.99.0. All invocations use these profile settings:

```sh
export CARGO_TARGET_DIR="$PWD/target"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
cargo fmt --all -- --check
cargo test --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase
cargo build --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --all-targets
cargo clippy --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --all-targets -- -D warnings
cargo build --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --release
for package in console-showcase web-showcase native-showcase; do
  cargo test -p "$package" --locked
  cargo build -p "$package" --locked --all-targets
  cargo clippy -p "$package" --locked --all-targets -- -D warnings
  cargo build -p "$package" --locked --release
done
# Test/build/strict-Clippy for mikui-wgpu default and --no-default-features,
# and native-showcase --no-default-features --features wgpu, separately.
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
cargo test -p host-embed-wgpu --locked
cargo test -p host-embed-wgpu --no-default-features --locked
git diff --check
```

## Completed GPU results

| Asserted adapter | Slug focused suite | Bitmap focused suite |
| --- | --- | --- |
| Apple M4 Max, IntegratedGpu, Metal | 12 passed | 12 passed |
| llvmpipe LLVM 15.0.6, Mesa 22.3.6, Cpu, Vulkan | 12 passed | 12 passed |

All four runs have zero failed or ignored tests. The loader trace confirms
Khronos validation at instance and device creation. Each adapter/feature run retains 1,010
actual/legacy frame pairs: the 1,008-case matrix and two authored-shadow/title
controls. All **2,020** no-Slug pairs across both adapters are byte-identical.
Each Slug lane has 736 byte-identical legacy pairs; the remaining pairs retain
the established vector-versus-legacy antialiasing difference. All **4,040** cross-adapter
comparisons of actual and legacy frames across both lanes differ by at most
**2/255** per channel between Metal and Lavapipe. No existing pixel assertion or the
cross-adapter comparison limit was relaxed.

The raw-frame contact sheet was visually reviewed after unpremultiplication
for display. Each pair shows legacy then the final implementation, with
separate rows for each style and ordinary, titled, tight and fractional-dialog
columns. Assertions operate on the original premultiplied bytes.

## Mutation and lint qualification

Temporarily replacing only the chrome radius with 1, replacing only its
thickness with 1, and removing only the whole-pixel eligibility guard each
made the independent structural test and real Metal GPU test fail (six
expected exits of 101, with actual test failures rather than compile errors).
The fractional mutation fails the exact legacy RGBA assertion. The radius
and thickness mutations fail independent geometry and pixel expectations.
The original `panel.rs` was restored byte for byte; the SHA-256 restoration
record is in `restored-source.json`. Both restored Metal lanes then passed
all 12 focused tests again. No mutation remains.

The supplemental GPU-feature strict lint commands returned **101**, not
success, on the final source:

```sh
cargo clippy -p mikui-wgpu --locked --features gpu-tests,slug --all-targets -- -D warnings
cargo clippy -p mikui-wgpu --locked --no-default-features --features gpu-tests --all-targets -- -D warnings
```

Diagnostics are confined to unchanged public-base sources: `dead_code` for
`build_ui_pipeline`, `build_image_pipeline` and `build_shadow_pipeline`, and
`clippy::chunks_exact_to_as_chunks` in the renderer capture/embedded/offscreen
and app contrast tests; Slug additionally reports that lint in the app plain
font tests and Slug/SFNT/reference-parity GPU tests. These are the existing
GPU-feature lint baseline also documented by the prior #281 ports. Neither
command reports a diagnostic in any changed file. No lint allowance or
renderer fix was added, and these failed supplemental commands are not
counted as passing strict checks. Nonfatal manifest, SDK cache-location and
optional stripping-tool warnings remain in native logs with their actual
exit statuses.

No AGENTS.md is present in the worktree or its ancestors. Sources and issue
context are public. All changes remain local, with no commit, push or public
state edit.

## Final matrix and scope verification

All **54** final matrix entries met their expected outcomes: **50** exited 0,
and the four deliberately conflicting backend configurations exited 101 with
the intended diagnostic. Both dependency sentinels passed. Workspace and
separate showcase tests, all-target builds, release builds, strict Clippy,
standalone Slug/bitmap WGPU and native bitmap suites, the feature suites,
and both host-demo feature lanes passed on the final qualified source.
Formatting and whitespace checks passed after byte-exact mutation restoration.
The failed supplemental GPU-feature lint commands above remain separately
qualified and are not included among these successful strict checks.

The first broad runs identified the host demo and Popover's Quad-only paint
inspections. Those tests now recognize the shared path while retaining their
original geometry assertions; the complete matrix was rerun on the final
source. The shadow-capture filenames were corrected to keep both translucent
styles distinct. No paint color or existing pixel expectation was changed to
make those checks pass.

The final verifier checks every matrix outcome, adapter/test/frame count,
validation-layer activation, mutation failure and restoration hash, the full
RGBA comparisons, and the exact changed-file set. Glass function bodies,
Dialog/Popover/host-demo production code, the shared rounded helper, shadow
emitter, renderer, walker, input router, theme, manifests and lockfile retain
their public-base bytes. The report contains no private filesystem paths.

The ignored evidence directory contains `qualified-full-run.log`, individual
command logs, `full-qualified-results.json`, `full-results-final.json`,
`qualified-gpu-run.log`, `gpu-results.json`, the four final raw-frame
directories, `comparison.json`, `grid.png`, the before-qualification frames,
`qualified-finish-run.log`, `mutation-results.json`, `restored-source.json`,
`supplemental-results.json`, and `verified-results.json`. The run, comparison,
mutation and verification scripts are retained alongside those artifacts.
No process, commit, push or public state edit is left pending.
