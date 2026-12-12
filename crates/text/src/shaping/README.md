# Experimental run planning and mark fixtures after #712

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

## Font-backed supplied mark geometry after #732

`UniformRun::scalar_range` explicitly converts a run's UTF-8 bytes to a
half-open scalar range in the **original line**, including a multibyte prefix
and every scalar of a merged cluster. It counts the source prefix and run on
demand; repeated queries are not a cached source index. It does not adapt
multi-scalar clusters to the production scalar wrapper or editor.

`tests/shaping_marks.rs` adds a font-backed prerequisite fixture using the
existing four Lato files and test-only `ttf-parser`. Pinned anchors from GPOS
lookup 4, reached through the Latin default-language `mark` feature, supply
`e + U+0301` and `é + U+0301` placement. The reader independently checks those
anchor coordinates and the face's cmap/hmtx data. The fixture explicitly
supplies cluster grouping and attachment offsets; it is **not a GPOS decoder
or an independent shaping-engine result**. Each mark has zero hmtx advance.
The second pair exercises a nonzero vertical adjustment. Anchor coincidence,
advance-only width, original byte/scalar ranges, bitmap prefix, advancing
empty-outline spaces, and indivisible clusters are checked at every cap from
one through eight. No font files, dependencies or manifests are added.

A separate normal `TextSystem` regression uses Abel as primary and Lato as
secondary. The acute falls through to bitmap before configuring the chain,
then to the outlined secondary; the base remains in Abel. This is existing
scalar fallback, not successful whole-cluster fallback. An unsupported emoji
retains bitmap identity and rasterization. Spaces retain valid empty outlines
and advances. `TextEngine` measurement and retained runs agree with direct
layout at unbounded and two wrapped widths.

Inspection of the normal measurement/paint path confirms the integration
boundary: `SfntProvider::layout_local` selects scalars and folds kerning into
advances; `TextEngine` measures positioned run edges; `place_slug_run` adds
the legacy x offset and subtracts its y offset at paint time. Experimental
`place` already applies offsets and uses y-down coordinates. A future adapter
must convert conventions exactly once. `ShapedGlyph`, scalar wrapping and
paint-time scalar fallback cannot silently consume these merged clusters.
The experimental fixture leaves runtime layout and registry revision intact.
No bidi resolution, new language coverage, production mark attachment,
cluster fallback, wrapping integration or HarfBuzz parity is claimed.

This is deliberately a prerequisite for common shaping: the fixture establishes
font-backed attachment geometry and source conversion before changing the
legacy preparation, wrapping and paint contracts together. #302's production
acceptance items remain open.

Run the new fixtures with
`cargo test --locked -p mikui-text --test shaping_marks`.
Anchor alignment follows the public
[OpenType mark-to-base contract](https://learn.microsoft.com/en-us/typography/opentype/spec/gpos#lookuptype-4-mark-to-base-attachment-positioning-subtable).

## Run-planner validation, 2026-12-12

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

## Mark-fixture validation, 2026-12-12

Passed locally on Apple Silicon macOS with stable Rust, Command Line Tools,
two build jobs, no incremental output or debug information, and the shared
host validation gate:

- Formatting, whitespace checks, and both focused mark regressions.
- Locked full workspace tests (including doctests), build, strict all-target
  Clippy (`-D warnings`), and strict rustdoc (`--no-deps`). The aggregate
  excludes the three backend showcases and Python, which are checked separately.
- Separate tests, builds and strict all-target Clippy for `console-showcase`,
  `web-showcase`, `native-showcase` and `mikui-py`; Python's separate
  `--no-default-features --features parity-test,console` suite also passes.
- Tests, builds and strict all-target Clippy with `--no-default-features` for
  `mikui-wgpu`, `text`, `atoms-on-wgpu`, `vector-showcase` and `host-embed-wgpu`.
- C binding tests, build and strict all-target Clippy with
  `--no-default-features --features web`.
- `wasm32-unknown-unknown` library builds and strict Clippy for `mikui-text`,
  bitmap-only `mikui-wgpu`, `mikui-web --features webgpu` and the
  `mikui --no-default-features --features web` bridge. All text test binaries,
  including the new fixture, additionally compile for Wasm with `--no-run`.

The full workspace retains nine existing ignored tests. Existing renderer
regressions for extraction-time bitmap fallback and synthesized ellipsis pass.
No `gpu-tests` feature, GPU presentation or browser execution was added to this
validation. Wasm results are compilation checks. Existing unused-dependency
manifest and host linker-cache permission warnings persist; no warning allowance
was added. No acceptance item in #302 is marked complete by these fixtures.
