# Subtree cache translation diagnostic (#253)

Decision, 2026-12-12: retain the production cache's exact-position policy.
This diagnostic measures cache reuse and output equality while the production
cache keeps its exact-position policy. [#230](https://github.com/mikbry/ui/issues/230)
tracks representative macOS and Windows CPU, GPU and memory acceptance. The
CPU-only fixture measures the walker and tests the translation hypothesis.


There is a measurable opportunity: changing a header's height forces every
following row to miss despite unchanged revisions, sizes and ambient colors.
However, even Quad/Text/PositionedText-only rows fail exact hit-geometry
equality under naive translation. Fractional touch-target strip coordinates
are computed in a different floating-point order. Widening the production
cache on matching keys alone would violate the requested equality contract.

## Fixture and reproducible counters

`cache_probe.rs` is a private `cfg(test)` walker child module, so it can
inspect real cache entries without adding public counters, flags or host
startup hooks. Production code changes only by declaring this test module.
No renderer, canvas events, parity browser, core startup, dependency or feature
definition changes are required.

The tree is a 32px header followed by either 8 HUD rows or 32 inspector rows.
Each 40px row contains a background View, an actionable default Button and a
status Text. The viewport is 960 x 1440 logical pixels; all rows fit. Text
uses the deterministic bitmap text system in both the default Slug-enabled
build and the explicit no-default-features build. This is representative of
the walker workload, not of font shaping, GPU rendering, glass, overlays or
an entire application. There are `1 + 3 * rows` walked nodes excluding Root.

```sh
cargo test --locked -p mikui-graphics --lib walker::cache_probe -- --nocapture --test-threads=1
cargo test --locked -p mikui-graphics --no-default-features --lib walker::cache_probe -- --nocapture --test-threads=1
```

Counters are asserted, not timing thresholds. `walked` counts nodes actually
dispatched; `reused` counts subtree roots spliced, not descendants saved.
Both paths still run full-tree layout and leaf measurement before painting.

| Frame | 8 rows: walked / reused | 32 rows: walked / reused |
| --- | ---: | ---: |
| Cold | 25 / 0 | 97 / 0 |
| Warm | 0 / 9 | 0 / 33 |
| One same-width button label edit | 2 / 9 | 2 / 33 |
| Header grows 32 to 64px | 25 / 0 | 97 / 0 |
| Header shrinks 64 to 32px | 25 / 0 | 97 / 0 |
| Light to dark theme, no tree mutation | 25 / 0 | 97 / 0 |
| External hover plus `mark_dirty()` | 25 / 0 | 97 / 0 |
| Settled after hover | 0 / 9 | 0 / 33 |
| Uncached, each frame | 25 / 0 | 97 / 0 |

Outputs contain respectively 33/129 primitives, 24/96 hit entries and 25/97
layout records. The multiple hits per button include its synthetic touch
padding strips. Full `WalkOutput` equality against an uncached walk is asserted
at every production frame, including primitive payload/order, action IDs,
hit order/radii/clips, layouts and scroll maps. Additional hit-test samples
compare node/action/value-rect results at each hit's center and origin and
outside the scene. The existing `tests/windowed_cache_probe.rs` independently
covers nonempty scroll maps, clipping, mounted identities and cache decisions
for 100 and 10,000 logical rows; it remains unchanged.

## Counterfactual and rejecting evidence

The test snapshots real row cache entries before a header edit, then performs
the actual cached walk and compares against the uncached result. Its offline
translator replaces only key origin, requires every other key field to match,
and only moves Quad/Text rects, PositionedText origins, plain hits and layouts.
It rejects every other primitive and hits with clip/value-rect metadata.
This is a counterfactual using the *after-walk* key as an oracle, not a usable
cache admission algorithm or a measured performance optimization. Theme,
epoch and other global invalidation still belong to the production cache.

| Move | Key-matching rows | Trial primitives | Exactly equal rows | Different hit rects |
| --- | ---: | ---: | ---: | ---: |
| Grow, 8 rows | 8 | 32 | 7 | 1 |
| Shrink, 8 rows | 8 | 32 | 6 | 2 |
| Grow, 32 rows | 32 | 128 | 31 | 1 |
| Shrink, 32 rows | 32 | 128 | 30 | 2 |

All translated primitives and layouts equal the new output exactly. The full
translated hit list deliberately does **not**: for example, a bottom padding
strip freshly recomputed at y=140.01 can become y=140.01001 when its old
coordinate is translated by 32px. `touch_target_padding_strips` adds a 0.01px
inset after computing the new button bottom; translation instead adds the
delta after the old inset. f32 addition is not associative. The diagnostic
pins the one/two mismatches and never relaxes equality with an epsilon.
It makes no claim that these tiny differences change an actual scene click.
They already violate the stronger complete input-geometry equality required
for admission, and clipping/transform correctness is not proven here.

The hypothetical maximum saving would be 24/96 walk decisions per moving
frame, while full layout, cache pruning and output copying still remain.
It is not a measured time saving. Custom caching and zero-copy splicing are
not investigated or broadened in this slice.

Rejection checks separately cover changed subtree revision, width, inherited
foreground/background, blend space, disabled-layer capability, clipping and
unsupported transform markers. Theme changes flush all entries and visibly
change the scene. Hover uses the documented host contract: change external
state and call `tree.mark_dirty()`, which flushes by epoch. The test does not
pretend the walker observes arbitrary external state itself.

A separate stateful Custom leaf changes its fill via `Rc<Cell<bool>>` without
changing any tree revision or calling `mark_dirty()`. Both it and its parent
remain uncached (2 walked); a static sibling is reused (1). Its output exactly
matches an uncached walk and visibly changes, preserving the conservative
external-state boundary.

## CPU timing method

```sh
cargo test --locked --release -p mikui-graphics --lib walker::cache_probe::profile_translation_workload -- --ignored --nocapture --test-threads=1
```

The ignored profile measures actual cached and uncached calls, including
full-tree layout, allocation, painting and cache capture/splicing. Mutations,
output destruction and full equality checks are outside the timed interval.
Each scenario primes the cache, discards 20 pairs, records 101 pairs and
alternates cached/uncached execution order. Sorted sample indices 50 and 95
are reported as p50/p95. Warm, alternating same-width label edits and alternating
header grow/shrink are separate scenarios. The offline translator is never
timed or presented as a speedup. Run timing after other validation has stopped.

Hardware for this local run: Apple M4 Max Mac Studio, 14 CPU cores, 36 GB RAM,
macOS 15.7.3 (24G419; Darwin 24.6.0), aarch64; rustc 1.100.1, Cargo 1.100.1, release
profile. This exceeds #230's modest-desktop target and supplies no Windows,
GPU-time, GPU-memory, upload-byte or embedded-renderer measurement.

Three default-feature runs and one no-default-features run passed all 726
paired output comparisons per run (6 scenarios x 121 pairs), recording 606
timed pairs after warm-up per run. Timings below are microseconds. Other
validation had stopped; background machine load was not controlled.

| Lane / run | Rows | Scenario | Cached p50 | Cached p95 | Uncached p50 | Uncached p95 |
| --- | ---: | --- | ---: | ---: | ---: | ---: |
| default / 1 | 8 | warm | 25.958 | 38.375 | 26.417 | 48.667 |
| default / 1 | 8 | label-edit | 29.833 | 42.250 | 29.375 | 32.208 |
| default / 1 | 8 | grow-shrink | 35.833 | 37.917 | 30.166 | 32.083 |
| default / 1 | 32 | warm | 95.000 | 102.667 | 98.000 | 106.000 |
| default / 1 | 32 | label-edit | 103.625 | 157.458 | 105.291 | 150.083 |
| default / 1 | 32 | grow-shrink | 131.084 | 160.459 | 107.667 | 130.792 |
| default / 2 | 8 | warm | 25.792 | 29.375 | 26.500 | 29.667 |
| default / 2 | 8 | label-edit | 30.250 | 32.834 | 30.084 | 32.875 |
| default / 2 | 8 | grow-shrink | 36.750 | 41.125 | 30.417 | 34.583 |
| default / 2 | 32 | warm | 95.042 | 105.167 | 98.417 | 109.667 |
| default / 2 | 32 | label-edit | 102.875 | 113.584 | 105.083 | 110.750 |
| default / 2 | 32 | grow-shrink | 130.875 | 145.000 | 105.958 | 124.458 |
| default / 3 | 8 | warm | 28.500 | 70.042 | 28.708 | 72.875 |
| default / 3 | 8 | label-edit | 29.292 | 31.167 | 29.666 | 31.541 |
| default / 3 | 8 | grow-shrink | 35.958 | 37.833 | 30.042 | 31.917 |
| default / 3 | 32 | warm | 108.083 | 237.875 | 111.250 | 252.958 |
| default / 3 | 32 | label-edit | 118.250 | 121.250 | 120.041 | 124.625 |
| default / 3 | 32 | grow-shrink | 144.000 | 149.416 | 119.792 | 124.708 |
| bitmap / 1 | 8 | warm | 25.417 | 81.042 | 26.500 | 33.959 |
| bitmap / 1 | 8 | label-edit | 29.958 | 37.125 | 30.000 | 54.875 |
| bitmap / 1 | 8 | grow-shrink | 36.583 | 38.958 | 30.417 | 32.875 |
| bitmap / 1 | 32 | warm | 94.083 | 100.209 | 98.459 | 102.959 |
| bitmap / 1 | 32 | label-edit | 103.916 | 110.833 | 103.792 | 110.000 |
| bitmap / 1 | 32 | grow-shrink | 126.625 | 133.500 | 105.917 | 111.667 |

The 32-row warm medians improve by about 3 microseconds in each default
run, while moving-frame cached medians are 130.875–144.000 microseconds versus
105.958–119.792 uncached. This measures the existing cache, including its
miss/capture cost. It does not isolate a production translator or establish
a statistically significant general speedup. Whole-tree layout remains in
both paths, so walk-decision savings cannot be treated as equivalent CPU savings.

## Follow-up decision

Do not promote this translator. A future measured production slice should
first establish the #230 baseline and show that moving-row paint work matters
in the host's frame budget. Exact reuse would then need either a proven
restricted arithmetic domain or reconstruction of derived hit geometry from
untranslated source geometry, alongside global invalidation, clip/transform
and real-font coverage. This diagnostic supplies a small reproducible workload,
an upper-bound opportunity count and a concrete equality counterexample for
that decision; it does not expand unrelated renderer work.


## Validation record

All 34 main matrix commands passed. The supplemental matrix passed 33 of 34;
its one exception is the GPU-feature strict Clippy invocation described below.
Exact command arguments, exit codes, durations and raw logs are retained in
`target/issue253-validation/` (ignored build artifacts): `results.json`,
`extra-results.json`, `profile-results.json`, `probe-default.log`,
`probe-bitmap.log`, `profile-{default,bitmap}-*.log` and per-check logs.
The report above preserves the measured values independently of those artifacts.

The full workspace test, all-target build and strict Clippy commands passed:

```sh
cargo fmt --all -- --check
cargo test --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py
cargo build --locked --workspace --all-targets --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py
cargo clippy --locked --workspace --all-targets --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py -- -D warnings
```

The backend-pinned showcases cannot be unified in one Cargo invocation.
Each of `console-showcase`, `web-showcase`, `native-showcase` and `mikui-py`
also passed separate `cargo test --locked -p <package>`,
`cargo build --locked -p <package> --all-targets` and
`cargo clippy --locked -p <package> --all-targets -- -D warnings` commands.
Thus the Python exclusion from the aggregate macOS command leaves no package
unvalidated. Python interpreter tests additionally passed with
`--no-default-features --features parity-test,console`.

Feature checks completed:

| Packages / configuration | Checks | Result |
| --- | --- | --- |
| mikui-graphics, defaults (Slug) | Workspace tests/build/strict Clippy; focused diagnostic | Passed |
| mikui-graphics, `--no-default-features` | Full tests, all-target strict Clippy; focused diagnostic | Passed |
| mikui-graphics, `--all-features` | `cargo test --locked -p mikui-graphics --all-features --no-run` | Passed |
| core, runtime, text, web, console, vector2d, vector2d-wgpu | Separate `cargo test --locked -p <package> --all-features` | Passed |
| mikui bridge | Separate no-default tests for no backend, web, console, wgpu, wgpu+slug | Passed |
| mikui-c | Separate no-default tests with web and console | Passed |
| atoms-on-wgpu, text, vector-showcase | Tests/build/all-target strict Clippy, each with Slug and with no defaults | Passed |
| native-showcase | Tests/build/all-target strict Clippy with no defaults + wgpu | Passed |
| host-embed-wgpu | Tests/build/all-target strict Clippy with no defaults | Passed |
| gamepad-scroll `--features game` | Tests/build/all-target strict Clippy | Passed |
| host-embed-bevy `--features bevy` | Tests/build/all-target strict Clippy | Passed |
| mikui-graphics, `--all-features` | All-target strict Clippy | Failed in unchanged renderer files |
| Release CPU profile | Three default runs, one bitmap run | Passed |

The supplemental failure is reproducible with:

```sh
cargo clippy --locked -p mikui-graphics --all-features --all-targets -- -D warnings
```

Diagnostics point only at unchanged renderer code: unused `build_ui_pipeline`,
`build_image_pipeline`, `build_shadow_pipeline`, and Rust 1.100.1's
`chunks_exact_to_as_chunks` lint in capture, embedded/offscreen and Slug GPU
acceptance files. None points at the diagnostic. The same issue is already
recorded in `docs/studies/embedded-glass-250/README.md`. No warning allowance or
out-of-scope renderer edit was added. Default workspace and bitmap strict
Clippy passed without suppressions.

GPU acceptance **execution** was not attempted: the offscreen suite's contract
selects Vulkan and requires a CPU adapter (Lavapipe), while this local machine
is a native Metal host. All-feature test binaries compiled; this is not GPU
acceptance or #230 budget evidence. Native package-aware tests, including their
existing macOS structural checks, completed. Existing manifest (`ratatui`)
and xcrun temporary-cache warnings did not fail the successful commands.
No browser parity work or global startup changes were performed.
