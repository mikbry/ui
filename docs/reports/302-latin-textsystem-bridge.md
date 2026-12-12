# #302: guarded Latin measurement and retained paint after #796

Base: `1dd20ee5` (#796). Local work only. No commit, push, issue/PR edits,
font-selection change, or default-provider change. No `AGENTS.md` was found in
this checkout, its ancestors, or the corresponding main checkout/ancestors.
Only public repository sources, public dependencies, and local build tools
participate in the implementation and evidence.

## Boundary and why this remains an integration seam

`mikui-text/opentype-shaping` now exposes `layout_latin_span`. It invokes the
actual HarfRust adapter on the **selected registered face**, once for the
entire original span. It does not try alternate faces or reuse scalar fallback
geometry. `ClusterLine::uniform_runs` partitions the completed shaping at a
nonzero cluster cap; the cap never splits or reshapes a cluster. The provider's
single-space layout supplies baseline/leading metrics only, after validating
that it is exactly one run from that same face and lane.

`LatinLayout` retains the exact source, complete byte/scalar ranges, and
immutable measured runs. `TextLayout::from_runs` exposes the same advance-only
measurement pass that `TextEngine` uses. There is one bridge conversion from
original byte cluster to original scalar range: each glyph gets that cluster's
scalar **start**, never its glyph ordinal or a run-relative index. The full
half-open range remains available for ligatures and internally normalized
sequences. This is not an intra-ligature caret or editing map.

Positions retain an unoffset pen in `x_px`, an advance in `x_advance_px`, and
separate ink offsets. HarfRust y-up positions were already converted to y-down
by #796; the bridge converts the y-down offset to the legacy run's y-up offset
in one place. The existing painter adds x offset and subtracts y offset once.
Offsets never contribute to logical width. Run origins preserve the completed
line's pen, including advancing spaces and preceding run caps.

`mikui-wgpu/opentype-shaping` explicitly forwards the shaping gate without
enabling Slug. `latin_text::prepare_latin_text` adds extraction preflight and
returns `GuardedLatinText`, bound to an immutable `Arc<CompositeTextSystem>`.
A root `Scene` from this object paints the measured geometry through existing
`Primitive::PositionedText` expansion. Only verified single U+0020 inkless
glyphs are removed from paint runs; their advances stay in measured runs. Any
other empty outline or extraction failure rejects the complete span before
any scene is returned. Per-scalar bitmap repair is never used for a shaped
cluster. At least one visible glyph is required by the paint seam.

This is deliberately **not a global TextSystem implementation or widget
switch**. The existing contracts do not safely admit one:

- `TextSystem::layout` returns runs without a rejection result.
- `ShapedText` describes scalar glyphs and cannot retain mark offsets.
- Width-dependent callers may wrap, truncate, align, or prepare separate words.
- `place_slug_run` can repair an extraction failure one scalar at a time.
- The bitmap-only renderer cannot rasterize SFNT glyphs or apply these offsets.
- Logical advances/line height do not enclose all mark or ligature ink.

The seam rejects all supplied widths, including fitting widths, and every
`max_lines`. It also rejects non-start alignment, hinting, nonzero generation,
variation, synthesis, invalid size/line metrics, empty source, unavailable
selected faces, and all sources outside #796's bounded independent LTR Latin
repertoire. Multi-script, RTL, hard breaks, controls, orphan marks, and fallback
geometry have deterministic errors. Both mixed-direction and Greek inputs are
negative controls, not supported shaping claims.

The WGPU seam rejects every supplied clip, including a generously sized clip.
Its scene builder checks positioned outline ink against the root surface with
two logical pixels of coverage/snap slack. The supported rendering scope is
identity transform and DPR=1, using the associated system. It is an isolated
root scene, not permission to insert its primitives into arbitrary clipping,
transform, DPI, editable, wrapped, or multi-style widget scopes. No windowed or
DOM widget is opted in. The no-default-features renderer returns `Renderer`
before shaping; callers can explicitly degrade the entire original request
through the unchanged legacy/bitmap provider.

## Independent evidence

The four checked-in Lato styles and C++ HarfBuzz 11.2.1 `.shaping.txt` files
from #796 are reused, without regenerating expectations from HarfRust. Source:
`éffi fi fl q\u{301} é\u{301} e\u{301} `.

The text tests check IDs, original byte/scalar mapping, offsets, advances,
baseline, ascent, descent, run counts, line count, and measured width at 11,
23, and 62.5 px, for caps 1 through 15. Baseline expectations use independent
ttf-parser hhea metrics. A broken actual `ffi` outline rejects the bridge.
Style/wrapping rejection, unchanged revisions and legacy layout, and explicit
whole-request bitmap degradation are checked separately.

The WGPU fixture reads baseline metrics directly from the raw SFNT hhea table,
independently of `SfntFace`, provider template layout, and actual shaping.
Reference glyph IDs, source starts, advances, and offsets come exclusively from
the pinned C++ oracle. Every reference visible glyph gets a separate run with
zero offsets and its independently calculated physical origin. Actual Slug
origins are also checked against plain numeric coordinates, without invoking
the placement code to construct expected origins.

GPU comparisons use 62.5/2000 = 1/32 exactly, keeping integer font-unit geometry
and translated origins dyadic. No rounding, snapping, actual-run geometry, or
relaxed pixel tolerance is used to manufacture agreement. Actual measured runs
and retained scenes must match independent reference readback byte for byte;
direct Slug primitives are checked separately at all four faces and caps 1..15.

Each face has 13 source clusters and 15 shaped glyphs. Independent totals:

| Face | Advance in font units | Width at 62.5 px | Raised mark offset, x/y-up units |
| --- | ---: | ---: | --- |
| Regular | 11449 | 357.78125 | -128 / 392 |
| Medium | 11461 | 358.15625 | -130 / 394 |
| Bold | 11514 | 359.8125 | -134 / 399 |
| Italic | 10506 | 328.3125 | -125 / 392 |

Negative controls remove, reverse, or double offsets in both retained and
direct paint; each must change pixels. Legacy scalar layout must also produce
different pixels. Corrupting the final inkless space's advance preserves the
entire image but increases measured width by exactly one pixel; the independent
geometry assertion rejects it. A source-cluster-only mutation is independently
rejected despite unchanged pixels. The earlier #773 supplied-mark geometry and
independent controls are preserved and executed separately. Its exact-frame
comparison helper is shared with the new fixture, without changing its byte
tolerance or constructing geometry in that helper. This
keeps supplied placement evidence distinct from actual engine output and its
normalization behavior.

## Validation

Actual Metal (Apple M4 Max) and Vulkan CPU Lavapipe (llvmpipe, Mesa 22.3.6)
passed both renderer feature lanes. Each backend checks 120 positive actual
shaping readbacks plus the 56 preserved #773 supplied-placement cases and
the independent negative controls. The aggregate workspace log records 3429
passing tests, including doctests; the final all-feature text suite passes 211.
Locked builds, release, separated showcases, CPU feature suites, strict normal
and shaping/legacy Clippy, and the 1.87 MSRV check pass. Production wasm
builds/strict Clippy and focused bridge test-artifact builds pass in both
renderer feature lanes. Node executes the core bridge and verifies all six
exported results against independent width/mapping/offset expectations.

Two broader checks remain blocked by existing code: GPU-wide all-feature
strict Clippy and the broad WGPU wasm unit-test build. The changed checkout
and an untouched public HEAD archive have identical multisets of 29 and 59
error messages, respectively. No warning suppression or unrelated renderer/test
repair was added. These failures are recorded alongside the successful focused
checks, rather than represented as passing full-GPU lint or wasm unit suites.

Exact commands, toolchains, environments, exits, and limits are in
[the command ledger](302-latin-textsystem-bridge-commands.md). Raw local logs
are retained under ignored `target/issue302-evidence`. Wasm checks compile Rust
artifacts; they do not claim browser GPU execution. Bitmap-only GPU validation
proves deterministic shaped-seam rejection and visible legacy bitmap text;
it does not claim that SFNT shaped glyphs can paint through a bitmap rasterizer.
