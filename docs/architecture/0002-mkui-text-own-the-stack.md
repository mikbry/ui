# ADR 0002 — mikui owns the text pipeline

## Status

Accepted (Sprint 2, 2026-05-22). Amended for static CFF decoding in #223
and the bounded opt-in CPU shaping experiment for #302 (2026-12-12).

## Context

Text rendering for a Rust UI framework is a substrate decision — once made, it
is expensive to reverse. The Rust ecosystem offers mature options that any
project facing "render UI text" reaches for:

- `cosmic-text` (shaping + layout, ~40 transitive deps)
- `swash` (font parsing + rasterisation)
- `HarfRust` (HarfBuzz port for shaping)
- `skrifa` (font parsing)
- `fontdb` (font database)
- `glyphon` (`cosmic-text` → `wgpu` atlas adapter)
- `parley` (Linebender layout)
- `fontdue`, `ab_glyph` (pure rasterisers)

mkui's predecessor reference (an earlier internal text-rendering survey)
committed explicitly to a from-scratch text stack — the same architectural
commitment mkui inherits.
External code review (Codex rounds 1-3) proposed adopting `cosmic-text` +
`glyphon`; the operator reversed that direction on 2026-05-21.

## Decision

`mikui-text` owns the text pipeline with the scoped decoding exception below.

- Sprint 2 shipping deliverable: `BitmapTextSystem` — a 5×7 ASCII bitmap
  prototype, ~475 lines. It implements the `TextSystem` trait that backends
  consume.
- Future sprints implement SFNT parsing, glyph outlines, and GPU-side
  rasterisation directly in `mkui-text`.
- Sprint 4+ targets Slug-style direct-GPU outline rendering per external
  review.
- The `BitmapTextSystem` path stays as the permanent debug-fallback and
  visual-regression oracle even after richer rendering ships.

`thiserror` is the deliberate exception, added in Sprint 3 ([#38](https://github.com/mikbry/ui/issues/38)).
It is required for typed error propagation across the trait surface but does
not pull in any text-stack functionality.

Static OpenType CFF support ([#223](https://github.com/mikbry/ui/issues/223))
is owned by mikui. `mikui-text` decodes the CFF 1 container, Type 2
charstrings and the Unicode `cmap` (formats 4 and 12) itself, and returns
unhinted quadratic outlines to the same pipeline as TrueType. Static CFF 1
with Type 2 charstrings is supported: name-keyed and CID-keyed fonts, local
and global subroutines, FDArray/FDSelect, `FontMatrix`, and `endchar`
accented characters. CFF2 and Type 1 charstrings are typed errors. Skrifa
was the earlier provider; `ttf-parser` remains a test-only oracle.

The `mikui-text/opentype-shaping` feature permits **HarfRust 0.16.2** only
behind the standalone `shaping::opentype::shape_latin_span` adapter. This is
an explicitly requested exception for independent, unwrapped Latin spans,
not a change to `TextSystem` or renderer defaults. mikui retains registry
identity, candidate order, whole-span fallback, source mapping, metric
validation, outline validation and placement. No engine types escape the
adapter. `layout_latin_span` and the explicitly forwarded
`mikui-graphics/opentype-shaping` gate permit a guarded measurement/retained-paint
seam for that same selected-face span. It rejects wrapping, clipping and
per-scalar paint repair, and does not install a global provider. See the
[bridge boundary and evidence](../reports/302-latin-textsystem-bridge.md).
The same opt-in feature additionally permits the owned `mikui_text::bidi` UAX #9
resolver (no third-party bidi dependency) for resolution in the standalone CPU-only Latin/Arabic `plan_bidi_text` planner.
It reuses the same font/source-cluster contract, retries a face for the whole
input, and preserves global logical bytes with per-paragraph visual ordering.
Its bounded repertoire and bracket budget are documented in the
[planner policy and evidence](../reports/302-bidi-shaped-line-planner.md).
`mikui_text::bidi` implements P1-P3, X1-X10, W1-W7, N0-N2, I1-I2, L1, L2 and the
L4 mirroring decision from tables generated from the pinned Unicode 16.0.0 data in
`crates/text/data`, and runs the official `BidiTest.txt` and
`BidiCharacterTest.txt`: checked-in samples always, the full pinned files (not in
the repository) from a SHA-256-checked cache filled by
`crates/text/tools/fetch_unicode_test_data.sh`. Planner output is pinned by a snapshot generated with the
former resolver. HarfRust still owns shaping.
The same gate permits `layout_bidi_line` and `mikui-graphics::bidi_text` as a
guarded single-paragraph measurement/retained-paint bridge. It reuses the
Latin seam's spec, outline-extraction and ink/clipping guards, with the
planner's unchanged repertoire, candidate fallback and source identity.
No provider/default changes or general widget integration are permitted. See
the [bounded bridge and executed evidence](../reports/302-bidi-retained-text-bridge.md).
Broader script/language support,
variations, features, break safety and general widget integration still need
separate contracts before expanding scope.
See the [dependency/target audit and evidence](../reports/302-opentype-shaping.md).

## Consequences

- `mkui-text` stays small and reviewable. The round-2 external review named it
  "the new gold standard" for focused responsibility — a single substrate
  concern, no incidental complexity.
- mkui does not get `cosmic-text`'s full Arabic / Devanagari / Khmer / emoji
  shaping for free. That is owned engineering work in future sprints.
- The `TextSystem` trait is the public contract; backends consume that trait,
  not concrete implementations. Swapping the bitmap path for a glyph-outline
  path later is a trait-impl change, not a backend change.
- Build-time and binary size stay bounded — no ~2 MB binary delta from a
  text-stack pull.
- Release cadence is owned. mkui-text does not block on Linebender or pop-os
  release schedules for default layout updates. The opt-in experiment pins
  its engine exactly and needs explicit dependency and oracle review to upgrade.

## Alternatives considered

- **`cosmic-text` + `glyphon`-shaped atlas.** Rejected. Pulls ~40 transitive
  deps and a ~2 MB binary delta. Creates opaque coupling to Linebender / pop-os
  release cadences. Does not fit the "own the stack" commitment that the
  predecessor reference and operator committed to.
- **Platform-native bindings** (CoreText on macOS, DirectWrite on Windows,
  Pango on Linux). Rejected. Three implementations to maintain, per-OS metric
  drift, no WASM option, and a third more surface area to keep in lockstep
  across backends.
- **Pure rasterisers** (`fontdue`, `ab_glyph`). Rejected. No shaping, no
  fallback, no emoji. The current bitmap prototype is already adequate for
  Latin smoke tests; a pure rasteriser would not unlock the future work
  (shaping, fallback chains, GPU outline rendering) that mkui-text needs.
