# #302: isolated shaping contract and source-cluster proof

## Status

Proposed, advanced after #773 at `1c935503` on 2026-12-12: independent
contracts plus a bounded opt-in CPU Latin shaping adapter. Keep
[#302](https://github.com/mikbry/ui/issues/302) open. The adapter uses optional
HarfRust 0.16.2 under the scoped ADR 0002 amendment. It does not alter
`CompositeTextSystem`'s scalar resolver, `TextSystem`, or backend behavior.
See the [exact scope, dependency audit and validation evidence](../reports/302-opentype-shaping.md).
After #804, the separate bounded CPU Latin/Arabic planner adds per-paragraph
UAX #9 ordering with unicode-bidi 0.3.18, actual RTL shaping and original global
UTF-8 clusters. See the [planner's repertoire, refusal policy and evidence](../reports/302-bidi-shaped-line-planner.md).
After #812, an explicit single-paragraph bridge connects that plan to retained
measurement and guarded WGPU root-scene paint. It shares the Latin guards,
keeps logical UTF-8 ranges, and refuses wrapping/clipping. See the
[bridge scope and executed evidence](../reports/302-bidi-retained-text-bridge.md).
General provider/widget mixed-direction integration remains open.

## Motivation

Ligatures, combining marks and mixed-direction text require a shared shaped
layout so measurement, painting and caret geometry agree. Existing scalar
indexing cannot represent their full source relationships.

## Design sketch

Introduce an independent CPU contract first, with logical UTF-8 source ranges,
resolved face identities and an explicit visual permutation. The executable
prototype and proposed production boundary below describe its limits.

## Scope and prerequisites

This proposal audits the existing pipeline and supplies placement contracts.
The feature-isolated adapter now generates real Latin clusters, ligatures,
and mark placement from registered fonts. Production integration still
requires the completion gates below and coordination with the scalar resolver.

## Out of scope

Changing the active resolver, enabling new scripts in production, claiming
Unicode conformance, or closing #302. Detailed coverage gaps are listed below.

## Dependencies

Public #302, #273 and #698; ADRs 0002 and 0007. Fallback policy revision must
also coordinate with #689. All links and references below are public.

## Audit of the current path

| Area | Evidence in this checkout | Consequence for shaping |
| --- | --- | --- |
| SFNT preparation | `crates/text/src/composite.rs`: `SfntProvider::layout_local` classifies `text.chars()` and folds pair kerning into the preceding advance | cmap plus kerning does not perform ligature substitution, mark attachment, script processing, or bidi analysis. Kerning across a later wrap boundary is explicitly retained today. |
| Shared measurement | `crates/text/src/engine.rs`: `TextEngine::prepare`, `build_layout`, `run_width` | Retains positioned runs and measures glyph right edges. Future logical advance width must be separate from ink bounds: mark placement/negative bearings must not change wrapping or caret advance. |
| Preparation boundary | `crates/text/src/system.rs`: `ShapedGlyph`, `ShapedText`, default `prepare`/`wrap` | Current prepared glyphs describe one source character each, with no direction or positioning offsets. Default preparation can pass through to full layout. Do not silently reinterpret these fields. |
| Wrapping/rich text | `crates/text/src/wrap.rs`; `crates/graphics/src/rich_text.rs::shape_fragment` | Wrapping consumes scalar entries; rich text converts `glyph.cluster` directly into a scalar slot and shapes fragments independently. Both need cluster-aware mapping and context at style boundaries. |
| Paint/fallback | `crates/graphics/src/slug_text.rs` | Positioned glyphs are retained; bitmap fallback uses `fallback_char` or scalar source lookup. One character cannot represent a failed ligature/mark cluster. Synthesized ellipsis already needs an explicit identity rather than a borrowed source cluster. |
| Editing | `crates/core/src/headless/text_edit.rs`; wgpu `components/text_field.rs` and `components/textarea.rs` | Logical edit positions are UTF-8 bytes and movement is scalar based. Backend geometry needs a mapping from legal editing stops to visual positions; shaping-cluster boundaries alone cannot supply grapheme navigation or interior ligature carets. |
| Direction | `LayoutRun` and `LayoutGlyph` in `system.rs` | No embedding level, explicit logical/visual run order, or bidi caret affinity. Reversing the source or sorting glyphs by cluster would destroy source identity. |
| Ownership | ADRs [0002](../architecture/0002-mkui-text-own-the-stack.md) and [0007](../architecture/0007-gpu-resource-ownership-text-vector2d.md) | Text owns CPU analysis, fonts, shaping and layout. Vector code owns outline encoding; wgpu owns GPU upload and ordered submission. Browser DOM and terminal layout have their own capabilities and cannot be claimed to match a new native shaper automatically. |

## Proposed production boundary

1. Retain the exact source string. Analyze paragraph direction/embedding levels,
   grapheme and line-break opportunities. Itemize script, language, style, and
   direction while retaining surrounding shaping context.
2. Resolve fonts for safe shaping spans, shape with explicit script/language,
   direction, features and variations. Preserve glyph IDs, advances, placement
   offsets and complete source ranges. A glyph count need not equal a scalar count.
3. Choose line breaks using advances and safe break boundaries. Reshape affected
   spans when a break changes joining, substitution, or positioning. The existing
   promise that every width only wraps immutable glyphs is insufficient for all
   scripts. Cache paragraph analysis separately from final line shaping.
4. Apply line-specific UAX #9 ordering after break selection. Retain logical runs
   and an explicit visual permutation. Normalize engine-specific pen conventions
   once; never reverse UTF-8, mark attachment order, or glyph IDs in the renderer.
5. Produce one immutable final layout containing runs, glyph positions, advance
   extents, ink bounds, line metrics and caret stops. Both measurement and paint
   consume that object; neither replays shaping or fallback. Eventually expose
   this behind `TextSystem` with an explicit compatibility adapter/version rather
   than changing the meaning of legacy `cluster: u32` in place.

Canonical source identity is a half-open **UTF-8 byte range in the original
string**, checked on character boundaries. Shaping clusters may encompass several
graphemes (`fi`) or several glyphs (`e` plus acute); they are not editing
graphemes. Cluster records own ranges; glyphs reference records. Maintain a source
table for controls/default ignorables even when they emit no ink. Synthetic
ellipsis/hyphen output needs an explicit synthetic origin with an insertion
anchor, never a fake source range or out-of-range byte index. If normalization is
introduced, retain an explicit map back to original bytes. Legacy scalar indices
and web UTF-16 offsets require explicit conversion at their boundaries.

Caret stops must combine UAX #29 boundaries, shaping attachment constraints and
GDEF ligature caret data where available. Define a documented approximation when
font caret data is absent. A logical offset can have two visual locations at a
bidi or line boundary: retain upstream/downstream affinity and line identity.
Hit testing searches visual stops; selection can generate disjoint visual spans.
Do not interpolate carets uniformly per scalar or permit a stop inside a UTF-8
encoding or attached combining sequence. Editing navigation and IME behavior
remain integration work.

## Executable prototype

`crates/text/src/shaping.rs` is a standalone, experimental horizontal contract,
not an implementation of GSUB/GPOS or UAX #9. `ClusterLine::new` consumes supplied
shaping output, validates a complete logical source partition and a visual
permutation, and rejects invalid/nonfinite horizontal metrics. `place` emits one
geometry stream with glyph placement and logical start/end caret edges. Its final
right edge measures advance width; offsets affect paint positions only. Each
cluster retains its resolved `FontId` and render class. Remaining run style,
generation, variation and cache state must be supplied by future production runs.

The unit fixtures deliberately use synthetic IDs and metrics:

- `fi` maps to one supplied glyph, range `0..2`.
- `e\u{301}` maps to a base plus zero-advance mark sharing one range. The mark
  offset changes its position without expanding advance width.
- `aאבz` has logical byte ranges `0..1, 1..3, 3..5, 5..6` and supplied visual
  order `0, 2, 1, 3`. RTL endpoint geometry reverses while source ranges stay
  logical. This proves storage/placement, not bidi resolution.
- Invalid UTF-8 boundaries, source gaps, duplicate/out-of-range visual indices,
  nonfinite/negative advances, empty input, and advancing spaces are exercised.

No script is newly supported in production. The base prototype accepts supplied
horizontal geometry only, uses nonnegative advances, and provides endpoint
carets only. Beyond the bounded opt-in Latin adapter, full bidi (isolates, neutrals, numbers,
brackets, mirroring), internal ligature carets, grapheme segmentation, vertical
text, Arabic/Indic/Khmer processing, emoji ZWJ/variation selection, color glyphs,
line breaking and renderer integration remain pending. Supplied geometry alone
is not a font-driven or visual conformance test. The new adapter's separate
fixtures compare all glyphs and metrics against C++ HarfBuzz and retain original
bytes through normalization; they establish only the stated Latin scope.

## #273 / #698 interoperability

The public #698 description specifies cached **scalar** font selection keyed by
source scalar and unresolved glyph-cache identity. That is a useful compatible
baseline and does not establish cluster coverage. Do not modify its resolver
here or use its scalar success cache as evidence that a sequence shapes correctly.

Future cluster fallback should try the ordered primary/secondary faces for an
entire safe span, retaining context and original source ranges through each
attempt. Prefer one face for a base and its marks. cmap coverage is a prefilter;
shape and inspect missing glyphs and sequence support. Contextual scripts can
require a span larger than one final cluster. If no candidate supports the span,
emit an explicit unsupported result or documented bitmap placeholder policy
retaining the complete source range. A scalar split may remain an explicit
degraded mode, but cannot be reported as successful cluster shaping.

Separate the caches:

- Selection/shaping cache: source sequence **and necessary context**, ordered
  fallback policy and revision, registry identity/revision, requested face and
  generation, script/language/direction, features, size, variations, synthesis,
  and relevant shaping/Unicode version. Include line boundary state when
  reshaping. Coordinate the effective fallback revision with #698 and
  [#689](https://github.com/mikbry/ui/issues/689).
- Outline/raster cache: existing glyph identity with the **resolved** face and
  generation and all outline/raster-affecting state. A glyph ID cannot move
  between faces. Source-cluster position is not outline identity.

When a candidate changes, recompute its metrics and positions before both
measurement and paint. Failed outline extraction of a shaped glyph cannot be
repaired by drawing the first scalar over its old ligature width. Either select
and shape a replacement span before final layout, or paint a defined diagnostic
placeholder inside the retained geometry and report degradation. Do not change
advance widths during paint. Valid empty outlines (notably spaces) preserve
advances and carets and must not trigger missing-glyph fallback. Bitmap remains
the permanent debug provider; its scalar placeholder behavior is a capability
limit, not universal script support.

## Policy and engine comparison

[ADR 0002](../architecture/0002-mkui-text-own-the-stack.md) requires owning the text
pipeline; static CFF decoding and character mapping are now owned by `mikui-text`.
The new scoped amendment permits HarfRust behind the opt-in Latin adapter only.
`deny.toml` still bans `usvg` and `svgtypes` and checks licenses/sources.
The comparison below motivated the engine choice; the measured pinned-engine
audit is now recorded separately in the report linked above.

| Path | Benefit | Cost / policy fit |
| --- | --- | --- |
| No added dependency | Fits current ownership decision and keeps this contract independently testable | Production needs maintained Unicode data, itemization, GSUB/GPOS/GDEF processing, bidi, break safety, fuzzing and broad script tests. A few hard-coded substitutions are not a production path. |
| HarfBuzz | Established shaping reference and useful independent oracle | Native integration/toolchain and license review; does not perform paragraph bidi, font fallback, or line layout. Runtime adoption changes ADR 0002. |
| HarfRust | Rust HarfBuzz port using read-fonts; natural candidate to evaluate alongside existing Skrifa | Still an external shaper under ADR 0002. Requires bidi/layout/fallback around it, conformance review and measured dependency/MSRV/WASM audit. |
| RustyBuzz | Earlier Rust port; useful historical comparison | Upstream now marks it unmaintained/archived and recommends HarfRust. Do not choose it as a new maintained production dependency. |
| Parley / COSMIC Text | Broader layout, bidi and editing capabilities reduce work beyond shaping | Own more of the pipeline and bring broader font/Unicode dependencies. Both current upstream descriptions use HarfRust. They conflict with current stack ownership and need a larger architectural decision. |

Retain the isolated contract and limit the engine adapter to its tested scope.
Do not treat the successful Latin fixtures as production shaping, full Latin
language coverage, paragraph bidi, or safe arbitrary wrapping. The report
measures dependency and target footprint; it makes no broad performance or
script-conformance claim.

## Public authoritative references

Verified online 2026-12-12; these references inform the proposed contract, not a
claim of conformance. Pin exact engine and Unicode versions in future fixtures.

- [OpenType GSUB](https://learn.microsoft.com/en-us/typography/opentype/spec/gsub):
  cmap is not general substitution; ligatures and contextual forms need shaping.
- [OpenType GPOS](https://learn.microsoft.com/en-us/typography/opentype/spec/gpos):
  placement and advances are distinct; mark attachment exceeds pair kerning.
- [OpenType GDEF](https://learn.microsoft.com/en-us/typography/opentype/spec/gdef):
  ligature caret positions are font data.
- [HarfBuzz clusters](https://harfbuzz.github.io/clusters.html): source tracking
  survives glyph merging/splitting; clusters differ from graphemes.
- [HarfBuzz responsibilities](https://harfbuzz.github.io/what-harfbuzz-doesnt-do.html):
  paragraph bidi is a client responsibility.
- [UAX #9, revision 52](https://www.unicode.org/reports/tr9/tr9-52.html):
  paragraph analysis and line-specific bidi ordering.
- [UAX #29, revision 49](https://www.unicode.org/reports/tr29/tr29-49.html):
  grapheme/editing segmentation, distinct from shaping clusters.
- [HarfRust upstream](https://github.com/harfbuzz/harfrust),
  [RustyBuzz upstream](https://github.com/harfbuzz/rustybuzz),
  [Parley upstream](https://github.com/linebender/parley),
  [COSMIC Text upstream](https://github.com/pop-os/cosmic-text): current project
  scope and maintenance statements used in the comparison above.

## Completion gates for #302

After #796, `layout_latin_span` bridges actual HarfRust output to the same
retained-run measurement pass as `TextEngine`. The explicit WGPU shaping gate
adds a preflighted root-scene seam, without installing a `TextSystem` provider.
It accepts only an independent selected-face, unwrapped Latin span, rejects
clipping and scalar repair, and preserves original byte/scalar source ranges.
See the [guarded bridge contract and evidence](../reports/302-latin-textsystem-bridge.md).
The legacy bitmap-only renderer rejects this paint seam deterministically;
its ordinary text provider remains usable.

The bounded production path now uses that shared geometry for opt-in retained
WGPU labels, including plain Text leaves inside nested transparent column
Views. The mixed Latin and Arabic planner retains original UTF-8 byte and
scalar clusters, resolved direction, and visual glyph order. Whole-line face
retry, empty outline handling for spaces, and the ordinary bitmap path are
part of the documented contract. See the [retained host contract and issue
acceptance](../reports/302-retained-view-label.md).

Shaped wrapping, caret and editing semantics, automatic cluster-level font
fallback, and default-provider adoption remain design topics beyond the
supported single-line contract.

## Verification

Run the prototype fixtures with `cargo test --locked -p mikui-text shaping`.
The fixtures supply glyph IDs and visual order directly to exercise the
proposed cluster contract. Run the independent engine fixtures with
`cargo test --locked -p mikui-text --features opentype-shaping --test opentype_shaping`.
The independent mixed-direction fixtures run with
`cargo test --locked -p mikui-text --features opentype-shaping --test bidi_shaping`.
