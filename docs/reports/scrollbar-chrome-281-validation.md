# Scrollbar chrome qualification (#281)

This bounded follow-up advances public [#281](https://github.com/mikbry/ui/issues/281)
from public base `4a707ed1` ([#794](https://github.com/mikbry/ui/pull/794)).
Only Scrollbar's track and thumb paint adopt the existing
`rounded_chrome::emit_rounded_chrome` helper. Each original Quad is constructed
unchanged and routed independently. Visible, finite, positive geometry uses
Slug with the original requested width/2 radius, clamped to half the shorter
side. Invisible paints and unsupported geometry retain their original Quads
in their original positions. Without Slug, the two original Quads remain exact.

ScrollArea continues to own layout, viewport, state, hit testing, focus and
its fixed walker dispatch. Its production code and the walker's production
code are unchanged. Only their existing paint-inspection tests recognize the
new thumb primitive. No CSS, theme token, geometry helper, renderer, dependency,
lockfile, showcase or workflow changes are included. Scrollbar has no shadow,
label or focus paint of its own.

The authored transparent track remains a Quad, preserving the existing
[#759](https://github.com/mikbry/ui/pull/759) fixture's track-free control
without editing that fixture. Invisible thumb colors remain caller-owned;
paint performs no state or color substitution. Track precedes thumb, and
later triangle draws retain their order.

## Independent expectations

`scrollbar_chrome_tests.rs` retains the pre-port two-Quad emitter without
calling production paint or rounded path builders. Both themes, opaque and
translucent overrides, fully invisible paints, negative/NaN alpha, top/middle/
bottom/full thumbs, independently sized endpoints, wide/tall/subpixel/offscreen
bounds, zero/negative/nonfinite geometry, and separate tiny endpoints are
covered. No-Slug primitives and tessellated vertex bytes compare exactly. Every
fallback Quad field is also compared by float bits, including signed zero
and a noncanonical NaN payload; formatting alone is not the equality oracle.
Slug assertions independently specify all four cubic arcs, tangent endpoints,
closure, local y-up coordinates, bounds, transform, placement, colors and
independent radius clamps. Invalid track or thumb geometry cannot suppress its
valid sibling. Nonfinite geometry is checked structurally; GPU inputs are finite.

Caller coverage passes ScrollState through ScrollArea at fitting, nearly
fitting, long and very long content lengths, three viewport heights and four
requested offsets. Paint retains state and returned regions, and the original
transparent track geometry/order. Existing walker corner-clearance, clipping,
focus and scroll-state tests remain part of the full suites.

## GPU execution and validation

Results are recorded after execution in the ignored `target/scrollbar-validation/`
evidence directory. The dedicated GPU tests assert the requested Metal or
Vulkan adapter, requiring a CPU adapter for Vulkan. Missing adapters fail;
these tests do not skip. Coverage uses the real UI and Slug pipelines at 1×
and 4× MSAA. EmbeddedRenderer checks rounded masks, nested/fractional scissors,
PopClip, track-before-thumb compositing, later triangle draws and independent
visible siblings next to tiny endpoints.

The frame matrix is six styles × fourteen track/thumb geometry pairs × four
clip modes: 336 new/legacy RGBA frame pairs per adapter/lane. No-Slug frames
must be byte-identical. Rounded coverage uses an area bound because Slug and
the legacy SDF use different antialiasing algorithms; independent pixel probes
assert geometry, clips, paint colors and order. Cross-adapter readbacks are
compared separately. Transparent-track controls require exact whole-frame
identity after removing the track, equal interior/backdrop probes, and positive
opaque track controls. Themed thumb ink is probed on a chromatic translucent
backdrop; a white thumb over white can correctly have no visible contrast.

Native uses Rust/Cargo 1.100.1 (Clippy 0.1.100); the cached Linux image
uses Rust/Cargo 1.99.0. Native and Linux builds use two jobs, no incremental
compilation, dev/test/
release debug info off and worktree-scoped target caches. The main native and Lavapipe runs used the established exclusive build gate;
disk started below 40 GiB. Final checks began with 52.4 GiB of headroom, using the same scoped caches and a guard against duplicate work.
Concurrent heavy validation was deferred while headroom was below 40 GiB.
The cached Lavapipe image pins its ICD, enables Khronos validation, limits the
container to two CPUs and uses `LP_NUM_THREADS=2`. GPU tests run serially.

```sh
# Native Metal, each with a separate MIKUI_SCROLLBAR_READBACK_DIR:
MIKUI_SCROLLBAR_GPU_BACKEND=metal cargo test -p mikui-wgpu --locked --features gpu-tests,slug --lib components::scrollbar -- --nocapture --test-threads=1
MIKUI_SCROLLBAR_GPU_BACKEND=metal cargo test -p mikui-wgpu --locked --no-default-features --features gpu-tests --lib components::scrollbar -- --nocapture --test-threads=1
# Lavapipe, using the same two feature configurations:
cargo test -p mikui-wgpu --locked --features gpu-tests,slug --lib components::scrollbar -- --nocapture --test-threads=1
cargo test -p mikui-wgpu --locked --no-default-features --features gpu-tests --lib components::scrollbar -- --nocapture --test-threads=1
# Existing #759 Metal recording, fixture unchanged:
cargo run --locked -p scrollbar-track-audit -- examples/scrollbar-track-audit/native-metal.json
cargo run --locked -p scrollbar-track-audit --no-default-features -- examples/scrollbar-track-audit/native-metal.json
```

The full locked matrix includes Python and separates the three mutually
incompatible showcases:

```sh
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
# For each of: mikui-wgpu default, mikui-wgpu --no-default-features,
# and native-showcase --no-default-features --features wgpu:
cargo test -p "$package" $lane --locked
cargo build -p "$package" $lane --locked --all-targets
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

The four deliberately conflicting backend configurations must exit 101 with
the intended `enable exactly one primary backend feature` diagnostic. Default
native-showcase must include `mikui-vector2d-wgpu`, while its bitmap lane must
omit it. WGPU all-features is compile-only, matching CI; actual adapter execution
uses the focused commands above.

No AGENTS.md is present in the worktree or its ancestors. Work uses public
checkout sources and the existing public #281/#759 evidence. Build wrappers
supply operational settings only. All changes remain local; no commit, push,
issue, comment or other public state edit is made.


| Asserted adapter | Slug focused suite | Bitmap focused suite |
| --- | --- | --- |
| Apple M4 Max, IntegratedGpu, Metal | 10 passed | 11 passed |
| llvmpipe LLVM 15.0.6, Mesa 22.3.6, Cpu, Vulkan | 10 passed | 11 passed |

All four focused runs have zero failed or ignored tests. The Vulkan loader
trace confirms insertion of `VK_LAYER_KHRONOS_validation` at instance and
device creation. All **672** no-Slug new/legacy frame pairs across both
adapters are byte-identical. Metal versus Lavapipe differs by at most **1**
channel value for all new and legacy frames in this matrix. The unchanged
#759 fixture passes both Metal configurations against its recording:
**48** readbacks retain exact full-frame track/control identity. The
premultiplied raw-frame contact sheet was visually reviewed after
unpremultiplication for display; each pair shows legacy then Slug, with
separate rows for each style and top/middle/bottom/wide/differently-sized
geometry columns. Raw-frame assertions use the original bytes.

The first compile caught a mistaken test field name (`fill_rule` instead of
`fill`), which was corrected. An initial GPU control assumed that every themed
thumb must differ from every backdrop; the dark theme's translucent white
thumb correctly equals a white backdrop. That new control was corrected to
probe themed ink on a chromatic backdrop and use an opaque red track as a
positive control on every backdrop. Production colors were not changed, and no existing pixel assertion
was relaxed.

## Final matrix and mutation results

All **52** required matrix entries met their expected outcomes: **48** exited
0, and the four deliberate conflicting backend configurations exited 101
with the required diagnostic. Both dependency sentinels passed. Workspace
and separate showcase tests, debug/release builds, strict Clippy, standalone
Slug/bitmap WGPU suites and the feature suites passed. Seven debug build
entries were additionally rerun with `--all-targets`; the final matrix selects
these stronger successful results. The final focused Metal and Lavapipe runs
include the strengthened signed-zero/NaN bit assertions. Formatting and
whitespace checks passed after restoration. No lint allowance or unrelated
fix was added.

Temporarily setting both requested radii to 1 instead of each endpoint's
width/2 caused the independent structural test and real Metal rounding test
to exit 101. The structural test caught the transparent track's authored
radius changing from 4 to 1. The GPU test expected transparent corner RGBA
`[0,0,0,0]` and received `[0,0,222,222]`. After byte-exact restoration of
`scrollbar.rs`, both tests exited 0. No mutation remains in the source.

As supplemental checks, these two GPU-feature strict lint commands returned
**101**, not success:

```sh
cargo clippy -p mikui-wgpu --locked --features gpu-tests,slug --all-targets -- -D warnings
cargo clippy -p mikui-wgpu --locked --no-default-features --features gpu-tests --all-targets -- -D warnings
```

Diagnostics are confined to unchanged public-base files: `dead_code` for
`build_ui_pipeline`, `build_image_pipeline`, and `build_shadow_pipeline`, and
`clippy::chunks_exact_to_as_chunks` in `render/capture.rs`, `render/embedded.rs`,
`render/offscreen.rs`, and `app_contrast_tests.rs`; Slug also reports that lint
in `app_plain_font_tests.rs`, `render/slug_gpu.rs`, `render/sfnt_slug_gpu.rs`, and
`render/slug_reference_parity.rs`. These are the established renderer lint
baseline documented by earlier #281 ports, plus the same lint in public
#793's contrast tests. Neither run reports a diagnostic in any changed file.
These failed supplemental commands are not counted as passing required checks.
Native builds also retain nonfatal manifest, Xcode cache-location and optional
stripping-tool warnings; their actual exit statuses are recorded.

The ignored evidence directory contains `env.sh`, `gated`, `run.py`,
`full-results.json`, the seven `all-targets-results.json` entries,
`full-results-final.json`, `metal-results.json`, `vulkan.sh`, `vulkan-run.log`,
`vulkan-info.log`, the four raw-frame directories, individual command logs,
`compare.py` / `comparison.json`, `grid.py` / `grid.png`, `mutation.py` /
`mutation-results.json`, and `supplemental-results.json` with both failed
Clippy logs. `finish.py` coordinates final checks; `verify.py` asserts matrix
outcomes, adapter/test/frame counts, validation-layer activation, #759 controls,
mutation outcomes, and unchanged ScrollArea/walker production and shared
rounded helper sources. `verified-results.json` records those checked results.
