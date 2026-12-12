# Experimental run planning after #712

`ClusterLine::uniform_runs` advances [#302](https://github.com/mikbry/ui/issues/302)
after [#712](https://github.com/mikbry/ui/pull/712). It partitions validated,
already resolved clusters into borrowed logical runs. A run ends on a change
of `FontId`, render lane or supplied direction, or at a caller-selected,
nonzero cluster count. Runtime font selection and `TextSystem` remain separate.
No dependency, manifest or lockfile change is needed.

The iterator scans O(number of clusters), allocates nothing, and retains exact
UTF-8 byte ranges and original cluster indices. It never rebases source offsets.
Each yielded run is nonempty and contains at most the requested cluster count;
the cap does not bound bytes or glyphs inside an indivisible cluster. Empty
input yields no runs. Empty glyph clusters, multi-glyph clusters and advancing
spaces remain present. Planning does not change placement or visual order.

The caller must supply a span uniform in size, variations, generation, synthesis,
script, language and features before using this planner: these properties are
not represented by `SourceCluster`. Supplied face identity is not verified
against glyph coverage. Logical runs are not visual paint order. Supplied RTL
direction does not constitute bidi analysis or enable RTL ligature substitution.
The cap is an operational limit, not a shaping-safe boundary: it can separate
unshaped ligature components. Context-sensitive shaping, wrapping, fallback,
mark attachment and renderer integration require separate work. No new script
support is claimed, and #302 remains open.

`cargo test --locked -p mikui-text --test shaping_ligature` exercises the
planner against real checked-in Lato Regular, Medium, Bold and Italic fonts,
using the existing independent `ttf-parser` test oracle. The tests apply actual
Latin `liga` lookups before planning `éffi fi fl ` at every cap from one through
the shaped cluster count plus one, and at `usize::MAX`. They verify borrowed
identity, complete source coverage and unchanged geometry without splitting
the font-derived ligatures or the multibyte `é`. A mixed-face fixture independently
crosses face, lane and direction boundaries, retains empty/multi-glyph clusters,
and keeps a supplied nonlogical visual permutation. Lane and direction changes
in that fixture are supplied metadata, not font-derived shaping. A separate
runtime check retains the registered SFNT and bitmap layout outputs and font
registry revision across experimental planning.

## Local validation, 2026-12-12

All gates passed on the equipped Apple Silicon macOS host. Validation waited
for the shared preflight lock and used stable Rust, Command Line Tools, two
Cargo build jobs, and disabled incremental output and debug information.

- Formatting and diff whitespace checks.
- Full locked workspace tests (including doctests), build, strict all-target
  Clippy (`-D warnings`) and strict rustdoc (`--no-deps`). The aggregate excluded
  `console-showcase`, `web-showcase`, `native-showcase` and `mikui-py`, matching
  the host preflight's feature-unification and Python exclusions.
- Each excluded package separately passed tests, build and strict all-target
  Clippy. Python additionally passed 27 embedded tests with
  `--no-default-features --features parity-test,console`.
- WGPU's separate `--no-default-features --all-targets` strict Clippy leg.
- `mikui-text` build and strict Clippy for `wasm32-unknown-unknown`.
- All six `shaping_ligature` integration tests, including the three new planner
  tests, passed both in the focused run and the workspace suite.

Nine existing workspace tests remain ignored (one GPU profiling test and eight
documentation examples). The run did not enable `gpu-tests`, present a GPU
surface, or execute a browser. This isolated CPU planner changes no browser or
renderer path; the wasm gate verifies compilation, not browser execution.
Combining-mark attachment and bidi resolution remain unimplemented here.

Host tooling emitted nonfatal linker-cache write permission warnings, and
debug stripping with `rust-objcopy` warned that `libLLVM.dylib` was unavailable.
Existing unused-workspace-dependency manifest warnings also remain. None caused
a gate failure; strict Rust/Clippy checks passed without adding warning allowances.
`ps` and process termination remained denied even after an escalation attempt;
the shared lock supplied resource coordination. No
HarfBuzz/HarfRust oracle, visual conformance, or complex-script result is claimed.
