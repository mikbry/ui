# Independent Lato placement oracle

`shaped_run_placement.rs` uses the exact string `é e\u{301} é\u{301} `
(including the final U+0020), at 40 px for CPU measurement/geometry and at
62.5 px for exact GPU readback. Its `EXPECTED` constants are **not**
inputs to `FixtureSystem::new`. That adapter continues to read the production
`SfntFace` and build a `ClusterLine`; assertions compare its output with the
separately audited constants below. No general shaping behavior is implied.

## Provenance

Reproduce from the repository root (Python standard library only):

```sh
python3 crates/graphics/tests/shaped_run_placement_oracle.py
```

Audited directly from the four bundled `crates/text/tests/fixtures/lato/*.ttf`
files with the adjacent standalone Python `struct` big-endian SFNT reader, without calling
`SfntFace`, `ClusterLine`, the fixture adapter or any layout/measurement code.
The reader follows the SFNT table directory, `head.unitsPerEm`, the Windows
Unicode BMP format-4 `cmap`, `hhea.numberOfHMetrics` and `hmtx` long metrics.
For attachment it follows GPOS lookup index 4's type-9 extension to type-4
MarkBasePos format 1, resolves format-1/2 coverage, then reads the format-1
base/mark anchors. These agree with the independent `ttf-parser` checks of the
Latin `mark` feature in `crates/text/tests/shaping_marks.rs`.

SHA-256 of the audited bytes:

| Face | SHA-256 |
| --- | --- |
| Regular | `d636e4683231f931eda222d588e944d082bfd3bdba02f928bee461c0f185b251` |
| Medium | `d3ac182a6833e005745dd75679fbad081c0b12535df4e93ad8ed57817a31a338` |
| Bold | `8a0aace75d33794eece4b28187bfc1df0bbd2888b5d8a56e01788c8d65d16be1` |
| Italic | `e399c44efe1387100531d26c7e4800c5d12251b890d6654a3098c7c679cb1786` |

All faces have 2000 units/em. Values below are font units; y is up for anchors.

| Face | IDs (é, space, e, acutecomb) | hmtx advances (same order) | e anchor | é anchor | mark anchor | Total advance |
| --- | --- | --- | --- | --- | --- | --- |
| Regular | 2256, 2, 59, 1577 | 1056, 512, 1056, 0 | (560,1120) | (528,1512) | (-400,1120) | 4704 = 94.08 px |
| Medium | 2256, 2, 59, 1577 | 1059, 505, 1059, 0 | (561,1120) | (529,1514) | (-400,1120) | 4692 = 93.84 px |
| Bold | 2256, 2, 59, 1577 | 1068, 486, 1068, 0 | (565,1120) | (534,1519) | (-400,1120) | 4662 = 93.24 px |
| Italic | 2026, 2, 59, 1582 | 957, 468, 957, 0 | (583,1120) | (496,1512) | (-336,1120) | 4275 = 85.50 px |

Total advance is `2*advance(é) + advance(e) + 3*advance(space)`.
The mark's pen follows its base advance, so its relative x offset is
`base_anchor.x - mark_anchor.x - base_advance`; its y-down offset is
`mark_anchor.y - base_anchor.y`. The pinned mark offsets for e/é are respectively:
Regular (-96,0)/(-128,-392), Medium (-98,0)/(-130,-394),
Bold (-103,0)/(-134,-399), Italic (-38,0)/(-125,-392).
Multiply by 40/2000 = 0.02 to convert to pixels. The legacy LayoutGlyph y
convention negates the y-down offset once.

The fixture's explicit grouping (not a font-table result) partitions UTF-8 bytes
as `[0,2), [2,3), [3,6), [6,7), [7,11), [11,12)` and Unicode scalar indices as
`[0,1), [1,2), [2,4), [4,5), [5,7), [7,8)`. Eight glyphs belong to logical
clusters `0,1,2,2,3,4,4,5`. The expected physical pen is accumulated solely
from the pinned advances, independent of actual placement and run splitting.

## Negative control and real GPU proof

All four faces and caps 1 through 7 check the pinned measurement and glyph
geometry. A negative control adds 1 px to only the final space's advance and
calls the **same assertion** as the positive test, requiring a caught failure.
The actual TextEngine width must increase by exactly 1 px. The real GPU test
also requires byte-identical RGBA before/after that mutation at every face/cap
in each lane: invisible trailing ink cannot validate logical width.

The GPU test retains the legacy PositionedText expansion consumer and also
submits `place_slug_run` results directly as SlugGlyph primitives. Both placement
lanes render on the real Slug GPU backend: the SFNT provider deliberately has
no CPU bitmap rasterizer. Nonempty readback and GPU upload counters verify
actual rendering in both paths. Each placement lane compares
against a zero-offset, single-glyph reference positioned from the audited
constants. Lost, reversed and doubled attachment offsets must change pixels
at every face/cap in both lanes.

## Exact GPU input boundary

The 40 px oracle remains independent and retains its original numeric checks.
GPU parity uses 62.5 px instead: with the audited 2000 units/em, its scale is
exactly `1/32` px per font unit. The integer advances and anchors, run splits,
font-metric baseline and scene translation therefore yield exactly representable
binary coordinates throughout this bounded fixture. Before rendering, the test
requires **exact** equality of all five visible glyph origins against the
independently accumulated font-unit reference, plus exact total advance. It
neither snaps coordinates nor feeds actual placement values into the reference.
RGBA comparison still requires zero differing bytes; there is no pixel tolerance.
The GPU widths are Regular 147, Medium 146.625, Bold 145.6875 and Italic
133.59375 px; the original four 40 px width pins remain in `EXPECTED`.

Why this matters: at head `d6a8011f50726160245e521cec3eb0e0d5ea1fce`,
real Lavapipe (Mesa 22.3.6 / LLVM 15.0.6, aarch64) first fails on Bold,
cap 1, legacy PositionedText, and reproduces across all caps 1..7 in both
placement lanes. Exactly one pixel `(84,54)` differs: actual
`[85,85,85,255]`, reference `[112,112,112,255]` (three bytes, maximum
channel delta 27). Regular, Medium and Italic remain byte-identical.
Readback is the existing `Rgba8Unorm` target in `EncodedUnorm` mode: 256 x 128
pixels, 131072 RGBA bytes, 1024-byte rows (already 256-byte aligned). Only RGB
changes; alpha stays 255. This is coverage/color output, not row padding or a
channel-layout mismatch.
The Bold base glyph's x origin is `78.159996` (`0x429c51eb`) versus
`78.16` (`0x429c51ec`), a one-ULP difference of `2^-17` px from separately
accumulating float advances versus converting an integer font-unit pen once.
The stacked mark's y also differs by one ULP (`2^-18` px). Diagnostic runs
matching only reference x accumulation eliminate the pixel difference;
matching only y arithmetic does not. Thus near-equal CPU coordinates cannot
justify a small RGBA tolerance: a discrete GPU coverage decision can amplify
one ULP into a 27-level channel difference. The dyadic fixture removes this
input ambiguity while preserving the independent oracle and real rendering.
