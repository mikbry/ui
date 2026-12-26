# Experimental run planning and mark fixtures after #712

After #804, `opentype::bidi::plan_bidi_text` adds an opt-in CPU-only
Latin/Arabic paragraph planner with real RTL shaping, UAX #9 levels/order and
global original UTF-8 byte clusters. See the
[bounded repertoire, whole-input fallback and evidence](../../../../docs/reports/302-bidi-shaped-line-planner.md).
The earlier contracts and historical validation below retain their own scope;
the new planner does not widen the Latin renderer seam or enable defaults.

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

## Opt-in measurement and renderer fixture after #751

`crates/graphics/tests/shaped_run_placement.rs` connects the supplied mark geometry
to the existing consumers through a **test-only** `TextSystem` implementation.
It uses the same four checked-in Lato faces and independently verified pinned
anchors as `shaping_marks`, at 40px, 56px line height, DPR 1 and no hinting on
`é e + U+0301 é + U+0301` with spaces.
This is supplied attachment geometry, not a GPOS decoder, automatic feature
selection, a general shaper, or HarfBuzz parity. #302 remains open.

The adapter accepts just its supplied single-line source and fixed spec, with
logical-order LTR clusters, one face and the Slug lane. `uniform_runs` bounds
each output run without splitting clusters. The original UTF-8 byte ranges and
explicit directions remain in `ClusterLine`; conversion to each legacy
`LayoutGlyph::cluster` scalar start is explicit. Both glyphs of a mark cluster
carry that same scalar start. These runs must not enter scalar wrapping,
rich-text source indexing or editing.

The fixture converts y-down supplied offsets to the legacy painter's y-up
offset convention once. It leaves `x_px` at the unoffset pen so `TextEngine`
measures advances even when ink is far outside the logical width. The engine's
retained runs pass directly to `Primitive::PositionedText`, `place_slug_run`
and `EmbeddedRenderer`; painting does not reshape or select a face.

Before accepting any run, the adapter verifies every glyph's outline and Slug
extraction. Only a cmap-verified U+0020 may have an empty outline; its advance
is retained and the existing renderer's bitmap-space fallback paints no ink.
RTL, supplied visual reordering, mixed faces/lanes, bitmap input, missing glyphs,
empty glyph lists and non-space empty outlines reject the entire adaptation.
Unsupported source/spec or a width narrower than the advance extent likewise
delegates the complete original input to the normal scalar `CompositeTextSystem`
before measurement or paint. This is deterministic compatibility fallback,
not newly supported RTL or whole-cluster font fallback. Extraction is preflighted
again on layout in this small fixture; no production cache/performance claim is
made. The production trait, preparation/wrapping contracts, C/DOM/headless APIs,
font selection and #204 preference host are unchanged. No dependency is added.

The CPU tests cover all seven run caps across all four faces, original source
mapping, zero-advance marks, retained measurement, cache reuse, actual Slug pen
origins and unchanged normal layout/registry state. Adversarial ink offsets
verify advance-only width. Rejection cases compare complete fallback runs with
normal scalar layout, including narrow-width wrapping.

The opt-in GPU test renders the **measured runs** through the real embedded
renderer and reads RGBA bytes back. It requires Metal on macOS, Vulkan with a
CPU adapter (Lavapipe) elsewhere, and fails if the adapter is unavailable. It
compares byte-exact frames with a separate reference whose zero-offset glyph
origins come directly from font advances and anchor equations. All run caps
must paint the same frame. The test compares automatic PositionedText
expansion with explicit SlugGlyph placement. The [independent oracle](../../../graphics/tests/shaped_run_placement_oracle.md)
checks width and cluster geometry against audited font-table values. Adding
one pixel to the trailing space fails the width check while preserving the
RGBA frame. Visible ink, differences from scalar layout, and negative controls
for omitted, reversed and doubled offsets guard the measured placement. The
proof covers the fixed Lato fixture.

```sh
cargo test --locked -p mikui-text --test shaping_marks
cargo test --locked -p mikui-graphics --test shaped_run_placement
cargo test --locked -p mikui-graphics --features gpu-tests --test shaped_run_placement shaped_marks_renderer_readback_matches_explicit_glyph_placement -- --exact --nocapture
```

### Placement-fixture validation, 2026-12-12

Passed on Apple Silicon macOS with stable Rust, Command Line Tools, one Cargo
target directory, two build jobs, debug information disabled and incremental
compilation disabled:

- Locked full workspace tests (including doctests), build, strict all-target
  Clippy (`-D warnings`) and strict rustdoc (`--no-deps`). The aggregate excludes
  the three backend showcases and Python, checked separately.
- Separate tests, builds and strict all-target Clippy for `console-showcase`,
  `web-showcase`, `native-showcase` and `mikui-py`; Python's interpreter-linked
  `--no-default-features --features parity-test,console` tests also pass.
- Separate tests, builds and strict all-target Clippy with
  `--no-default-features` for `mikui-graphics`, `text`, `atoms-on-wgpu`,
  `vector-showcase` and `host-embed-wgpu`, plus the C binding's separate
  `--no-default-features --features web` configuration.
- Wasm library builds and strict Clippy for `mikui-text`, bitmap-only
  `mikui-graphics`, `mikui-web --features webgpu` and `mikui --features web` with
  default features disabled. All text test binaries compile with `--no-run`;
  the new renderer fixture also checks for Wasm. These are compilation gates,
  not browser execution.
- Existing font-backed mark and ligature fixtures; the three new CPU tests
  selected individually with `--exact`; the new renderer readback test selected
  with `--exact` on an Apple M4 Max Metal adapter. All four faces and every cap
  from one through seven agree byte-for-byte with the reference placement.

The workspace retains eleven existing ignored tests (three manual profiles and
eight documentation examples). No new ignore or warning allowance was added.
Existing unused-dependency manifest warnings, host linker-cache permission
warnings and the host `rust-objcopy` missing-LLVM-library warning persist. The
focused GPU build also reports the existing unused plain-pipeline helpers.
These warnings did not fail the completed gates. Lavapipe and browser execution
were not run on this host. Production shaping acceptance in #302 remains open.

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
  `mikui-graphics`, `text`, `atoms-on-wgpu`, `vector-showcase` and `host-embed-wgpu`.
- C binding tests, build and strict all-target Clippy with
  `--no-default-features --features web`.
- `wasm32-unknown-unknown` library builds and strict Clippy for `mikui-text`,
  bitmap-only `mikui-graphics`, `mikui-web --features webgpu` and the
  `mikui --no-default-features --features web` bridge. All text test binaries,
  including the new fixture, additionally compile for Wasm with `--no-run`.

The full workspace retains nine existing ignored tests. Existing renderer
regressions for extraction-time bitmap fallback and synthesized ellipsis pass.
No `gpu-tests` feature, GPU presentation or browser execution was added to this
validation. Wasm results are compilation checks. Existing unused-dependency
manifest and host linker-cache permission warnings persist; no warning allowance
was added. No acceptance item in #302 is marked complete by these fixtures.

## Owned OpenType shaper (#276)

`shaping::owned::shape_span` is a dependency-free CPU shaper for one
independent, unwrapped Latin or Arabic directional span. It normalizes against
the face's cmap (decomposing a base only when marks follow, recomposing marks
the font maps, Arabic mark ordering), assigns Arabic joining forms, mirrors RTL
brackets, then runs GSUB (types 1, 2, 4, 5, 6) and GPOS (types 1, 2, 3, 4, 6,
7, 8) lookups under GDEF classes and lookup flags, and returns the same
`ClusterLine` as the opt-in HarfRust adapter. Any other reachable lookup kind,
variable font, glyph 0 or missing outline fails the whole candidate face.

No `TextSystem`, bidi planner or renderer calls it; HarfRust stays the active
provider until exact fixture evidence and normal-entry RTL verification permit
a cutover.

Evidence, all on the real pinned Lato (four faces) and Amiri fonts:

- `cargo test -p mikui-text --test owned_shaping`: glyph IDs, original byte
  clusters, advances and offsets equal the checked-in HarfBuzz 11.2.1 oracles.
- `cargo test -p mikui-text --lib shaping::owned::coverage`: every lookup the
  plan can reach in those fonts has an implemented kind.
- `cargo test -p mikui-text --features opentype-shaping --test owned_vs_harfrust`:
  identical output to HarfRust over Latin pairs/triples/random strings with
  ligatures and marks, Arabic letter pairs, triples, marks and random runs,
  and identical whole-span fallback decisions.

`generate_normalize_data.py` regenerates the Unicode canonical data from the
standard library `unicodedata`.

## Shaped labels

`CompositeTextSystem::enable_bidi_labels` sends labels with right-to-left text
through the bidi planner. It differs from the public `plan_bidi_text`,
`plan_wrapped_bidi_text` and `layout_bidi_line`, which shape the whole input with
one face:

- Faces are chosen by coverage, as a browser reads a font list: each base
  character and its marks take the first of the primary and its fallback chain
  that maps them. If none maps them, the first that the shaper can compose or
  substitute them in is taken. Joined Arabic letters stay in one face as far as
  one face has them.
- One `LayoutRun` for each stretch of one face, in visual order. Baseline, ascent
  and descent are the primary face's.
- The repertoire also holds Hebrew letters, geresh and gershayim, U+066B, U+066C,
  the Persian digits U+06F0 to U+06F9, U+2010 to U+2015, U+2018 to U+201F, U+2022
  and U+2026.
- A wrapped label breaks after spaces, after hyphens and dashes, and before em
  dashes, following UAX #14 (Unicode 16) for these characters.
