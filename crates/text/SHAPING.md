# Experimental ligature operation for #302

`shaping::ligature::LigatureLookup` advances the supplied-data `ClusterLine`
prototype from #700 with one actual font-driven substitution operation. It is
public and experimental. No `TextSystem`, resolver, renderer, or production
fallback path calls it. The scalar primary/secondary/bitmap policy from #698
continues unchanged; #302 remains incomplete.

The caller supplies one selected GSUB Lookup table, its resolved `SfntFace`,
`FontId`, and render class. The decoder accepts type 4 LigatureSubst format 1,
Coverage formats 1/2, and one type 7 extension wrapper around type 4. It rejects
nonzero lookup flags rather than silently ignoring GDEF filtering/mark skipping.
Offsets, counts, coverage ordering, and glyph bounds are checked; a byte-length
budget bounds expansion through aliased offsets. No dependency was added:
existing `SfntFace` supplies cmap/hmtx/units-per-em and the existing test-only
`ttf-parser` reads GSUB independently. General shaping is absent from the current
SFNT pair-kerning path, but these components suffice for this isolated operation.

Apply the lookup to one logical-order, single-face LTR span **before** kerning or
other positioning. Input clusters contain at most one glyph, with zero offsets;
empty clusters remain source-preserving barriers. Multi-glyph clusters, RTL,
visual reordering, and mixed faces/render classes are rejected. Existing merged
source ranges may be inputs to a later explicitly selected lookup. Within one
lookup, font subtable and ligature order determine the first match; consumed
input is skipped and replacements are not revisited. Each replacement owns the
union of the consumed contiguous UTF-8 byte ranges and gets its own face's hmtx
advance at the requested size, with zero offsets. Measurement, paint positions,
and endpoint carets then use the existing `ClusterLine::place` geometry. Errors
leave the input intact. No internal ligature caret positions are synthesized.

## Tested fonts and script limits

The checked-in static **Lato Regular, Medium, Bold, and Italic** fixtures exercise
their Latin default-language `liga` lookups on `fi`, `fl`, `ff`, `ffi`, `ffl`,
`office`, spaces, empty input, and `éffi fi fl` (including multibyte source
prefixes). The tests independently read the selected lookups using `ttf-parser`,
compare replacement glyph IDs and hmtx advances, and check byte ranges, resolved
identity, placement, width, and endpoint geometry. Font provenance, hashes, and
OFL licenses are already recorded in `tests/fixtures/lato/PROVENANCE.md`.
Synthetic full lookup tables additionally test Coverage 1/2, ordered alternatives
and subtables, non-revisiting replacements, empty-cluster barriers, malformed
data/truncation, unsupported flags, and invalid input/metrics.

This is lookup/metric parity, **not** an independent HarfBuzz shaping result,
visual conformance, automatic feature selection, or complete Latin shaping.
The real-font tests cover the selected Lato Latin ligature operations only.
**No complex script is newly covered**: Arabic joining, Devanagari/other Indic
reordering, Khmer, combining-mark GPOS attachment, Hebrew/Arabic bidi, emoji
ZWJ/variation sequences, color fonts, and vertical text remain unsupported by
this operation. #700's supplied mark and mixed-direction fixtures remain useful
contract tests, but do not become font-derived shaping tests through this work.
No additional font families or font downloads were needed.

Script/language itemization, feature scheduling, GDEF filtering, contextual
GSUB, GPOS, paragraph/line bidi, normalization, safe wrapping and reshaping,
cluster fallback, missing/empty-outline decisions, caret affinity, and renderer
integration remain later work under the production boundary in
`docs/proposals/0002-text-shaping.md`. This operation does not choose a fallback
face or repair a missing glyph during paint.

## Verification

Run `cargo test --locked -p mikui-text --test shaping_ligature` for the
font-derived and adversarial lookup tests, and `cargo test --locked -p mikui-text`
for the contract, fallback, outline, and existing text regressions.

The binary format and ordered substitution semantics follow the public
[OpenType GSUB specification](https://learn.microsoft.com/en-us/typography/opentype/spec/gsub#lookuptype-4-ligature-substitution-subtable).
