# #302: bounded mixed-direction shaped paragraph planner after #804

Base `1871af39` (#804). This advances the CPU source-cluster contract without
changing `TextSystem`, shared renderers, feature defaults or the guarded Latin
retained-paint seam. #302's general measurement/paint acceptance remains open.

`mikui-text/opentype-shaping` exposes
`shaping::opentype::bidi::plan_bidi_text(system, source, size, candidates, direction)`.
It returns an immutable `BidiPlan` with the exact source, logical global
`SourceCluster` byte ranges, paragraph metadata, independent shaping runs,
resolved levels and visual-to-logical cluster permutations. `place_paragraph`
reuses `ClusterLine` placement and starts x=0 for each paragraph. Glyphs inside
a cluster retain HarfRust's physical pen order; offsets apply once and advances
alone measure width. RTL source endpoints reverse physically. Font identity,
render lane and glyph/outline validation reuse the existing HarfRust adapter.
No external engine type appears in the API.

## Scripts, ordering and refusal policy

This is one unwrapped line per UAX #9 paragraph, with auto (P2/P3), forced LTR
or forced RTL base direction. Paragraphs stay in original order. Newline, CR
and U+2029 terminate paragraphs according to the bidi dependency; their
original bytes remain in empty clusters. CRLF and blank paragraphs are tested.
A final separator does not synthesize an extra empty paragraph.

The bounded repertoire is:

- Existing Latin adapter source: printable ASCII, U+00A0–U+024F except U+00AD,
  and U+0300–U+036F except U+034F. Latin combining marks need a preceding
  Latin alphabetic base or its marks.
- Arabic letters U+0621–U+063A and U+0640–U+064A, marks U+064B–U+065F and
  U+0670, digits U+0660–U+0669, punctuation U+060C/U+061B/U+061F. Arabic
  marks need a preceding accepted Arabic letter or its marks. Tatweel is
  accepted as an Arabic base. This is a repertoire boundary, not full Arabic
  language support; Hebrew, Persian extensions, Syriac, Indic, CJK and emoji
  remain unsupported.
- Directional marks U+061C/U+200E/U+200F, embeddings/overrides U+202A–U+202E,
  and isolates U+2066–U+2069. They participate in bidi resolution but each
  retains a separate empty source cluster. They interrupt combining-mark base
  context. Unmatched/unclosed bidi controls follow UBA semantics.

The owned `mikui_text::bidi` resolver (Unicode 16.0.0 tables; official
conformance data as checked-in samples plus the full files from a fetched cache) resolves paragraph levels, explicit embeddings/isolation,
weak/neutral characters and bracket pairs. L1 resets levels for the complete
unwrapped paragraph. Script itemization then splits at level changes, controls
and Latin/Arabic changes. Common spaces/punctuation/numbers inherit the
preceding script within the same contiguous level span; leading common uses
the first explicit script there, or Latin. This deliberately small policy
does not implement general Unicode script-extension or rich-text itemization.
Runs use `latn`/`arab`, `und`, default features, static faces, no synthesis.
HarfRust handles mark grouping/attachment (L3) and direction-aware glyph
mirroring (L4). L2 reorders indivisible shaped cluster groups using their
resolved levels. Neither UTF-8 bytes nor text strings are reversed before
shaping. Each paragraph's permutation retains global cluster indices.

The entire original input must be supported. A single unsupported script,
orphan/cross-script mark, ZWJ/ZWNJ, other control, variation selector, tab or
U+2028 line separator returns `UnsupportedSource` before font attempts. That
error does not claim successful bitmap rendering. Callers may explicitly
degrade the whole original input using the existing legacy path.

Arabic letters separated only by formatting controls (and preceding Arabic
marks) also return `UnsupportedSource`: transparent controls can require
joining across the independent shaping buffers. This planner deliberately
supplies no pre/post context across those boundaries. Paragraph separators
reset that check. Controls around independent Arabic/Latin runs are supported;
cross-control Arabic joining needs a separate context contract and fixture.

Candidates are ordered registered SFNT faces. Each candidate must shape and
outline **all paragraphs and all runs**, including a usable U+0020 preflight
that also validates all-control inputs. A failure discards the entire plan and
all of that face's metrics; the next face retries everything. No per-script,
per-scalar or split-mark repair is allowed. Exhaustion is `NoUsableFace`,
distinct from unsupported source. Valid empty space outlines retain advance;
formatting controls/separators have no glyph or advance. The scalar fallback
chain/cache and registry revision remain unchanged.

Caps remain 4096 original UTF-8 bytes, 8 candidates, 16 MiB font bytes,
16384 accepted glyphs across the complete plan, and finite size in `(0, 4096]`
px. Additionally, at most **32 opening ASCII brackets total** (`(`, `[` or
`{`) are accepted across the whole input, even if not nested. This keeps all
accepted bracket sequences below the released bidi engine's 63-opening BD16
stack. The cap was introduced for the former `unicode-bidi` engine's BD16
overflow behavior; the owned resolver implements the 63-entry stack exactly
(pairing stops at the 64th opener) and keeps the cap as an operational bound.
Caps refuse the whole call; they never truncate or cut shaping context.
These are operational bounds, not a real-time or hostile-font memory guarantee.
HarfRust's existing work/allocation budgets and lookup-completeness limitation
remain as documented in the [adapter audit](302-opentype-shaping.md).

## Evidence and limits

The [Amiri fixture provenance and oracle recipe](../../crates/text/tests/fixtures/amiri/README.md)
pins an unmodified, licensed static Arabic/Latin face. Independent C++ HarfBuzz
11.2.1 expectations verify every glyph ID, logical byte cluster, advance,
offset and final position at three sizes for `éffi (سَلَام) 12 z` and
`س(ب) 12 z`. This proves actual contextual Arabic shaping, mark attachment,
Latin ligatures and RTL mirroring through the CPU adapter, with successful
outline extraction. It is not a synthetic cluster reversal fixture.
The first fixture retains 25 original bytes and emits 16 glyphs with 5811
font units of advance; the mirrored fixture retains 11 bytes and emits nine
glyphs with 4918 units. Regenerating both shaping oracles and the ICU corpus
with the pinned independent tools produces byte-identical files.

Independent ICU 76.1 (Unicode 16) expectations cover 33 source/base-direction
combinations with nested isolates/embeddings, overrides, first-strong isolate,
brackets, neutrals, directional marks, numbers, trailing spaces and malformed
control nesting. Tests compare visible cluster order and levels; invisible X9
controls retain identity without imposing a non-normative caret order.

Additional tests verify original global bytes and fresh placement per paragraph,
whole-input Lato-to-Amiri fallback, deliberate corruption of the actual Arabic
contextual glyph outline followed by complete retry, empty/all-control inputs,
source/font/candidate/bracket caps and refusals. The same original Latin
ligature/mark source produces identical clusters and placement through the old
Latin API and the new auto-direction planner. Existing legacy layout and
`TextEngine` wrapping at three widths remain identical; the old Latin seam
continues to reject mixed-direction source.

CPU shape/order plus successful outline extraction is the evidence boundary.
No new GPU/pixel result, bidi widget rendering, font-change cache policy,
line-height aggregation, wrapping/reshaping, rich-text styling, selection,
grapheme caret stops or bidi affinity is claimed. Logical run boundaries and
cluster endpoints are not safe line-break/editing boundaries. The existing
renderer/defaults and scalar-index `TextSystem` contract are unchanged.

## Dependency review

Historical: this planner originally added exactly `unicode-bidi 0.3.18`. It was
replaced by the owned `mikui_text::bidi` resolver, so the optional graph now
adds HarfRust only and `unicode-bidi` is absent from `Cargo.lock`. The default
text graph still excludes shaping dependencies. The pinned Unicode inputs, their
checksums and the generator are documented in
`crates/text/data/unicode-16.0.0/SOURCES.md`. The large `BidiTest.txt` and
`BidiCharacterTest.txt` are not checked in: unmodified samples
(`crates/text/tests/fixtures/bidi_*_sample.txt`) always run, and the full pinned
files run from a cache outside the repository
(`crates/text/tools/fetch_unicode_test_data.sh`). Full run on this branch:
`BidiTest.txt` 770241 cases and `BidiCharacterTest.txt` 91707 cases passed.

See the [exact validation ledger](302-bidi-shaped-line-planner-commands.md) for
locked checks, results, supplemental baselines and remaining platform limits.
