# Lato test-font provenance

- Family: Lato
- Styles: Regular, Bold, Medium, Italic
- PostScript names: Lato-Regular, Lato-Bold, Lato-Medium, Lato-Italic
- Upstream: https://github.com/google/fonts
- Upstream revision: `b992d238136f804eb32e21b78d1c737c560223b3`
- Font source: https://raw.githubusercontent.com/google/fonts/b992d238136f804eb32e21b78d1c737c560223b3/ofl/lato/Lato-Regular.ttf,
  .../ofl/lato/Lato-Bold.ttf, .../ofl/lato/Lato-Medium.ttf, and
  .../ofl/lato/Lato-Italic.ttf
- License source: https://raw.githubusercontent.com/google/fonts/b992d238136f804eb32e21b78d1c737c560223b3/ofl/lato/OFL.txt
- Retrieved: 2026-12-04 (Regular), 2026-12-07 (Bold, Medium), 2026-12-12 (Italic)
- License: SIL Open Font License 1.1 (see `OFL.txt`), covers all four styles

## Integrity

```text
d636e4683231f931eda222d588e944d082bfd3bdba02f928bee461c0f185b251  Lato-Regular.ttf
8a0aace75d33794eece4b28187bfc1df0bbd2888b5d8a56e01788c8d65d16be1  Lato-Bold.ttf
d3ac182a6833e005745dd75679fbad081c0b12535df4e93ad8ed57817a31a338  Lato-Medium.ttf
e399c44efe1387100531d26c7e4800c5d12251b890d6654a3098c7c679cb1786  Lato-Italic.ttf
74ba064d03f1f1c4a952da936c3eb71866c34404916734de3cae73b34357e59e  OFL.txt
```

## Why Lato, not Inter/Geist

#381 named Inter/Geist as example closer-matching sans-serif faces. Both are
checked into `google/fonts` only as variable fonts
(`Inter[opsz,wght].ttf`, `Geist[wght].ttf`). `mikui-text`'s narrow,
from-scratch SFNT decoder ([`crate::sfnt`], ADR 0002's "own the stack")
never reads `fvar`/`gvar` at all — it decodes whatever `glyf`/`loca` holds,
which per the OpenType spec is the font's default-instance outlines, so it
parses a variable font's default (Regular) instance without complaint. The
actual blocker, confirmed by decoding each font's real default instance
with this exact decoder: Inter's and Geist's `i`, `j`, and `·` (U+00B7,
used in this fixture's "3 members · 2 pending invites") are **composite**
`glyf` glyphs (a dotless base + a shared dot component) — at the time,
rejected with `SfntError::CompositeGlyph`, the decoder's typed "not
supported" error ([`crate::sfnt::SfntError`]), not a parse failure of the
file as a whole. #660 added composite-glyph decoding for the common
explicit-offset component shape (not yet point-matching placement), which
may or may not be the shape Inter's/Geist's own dotted-letter components
use — neither font was re-decoded to check. Inter/Geist weren't swapped
back in regardless, since Lato's shape match and the other rationale
below still stand on their own.

Lato's static `Lato-Regular.ttf` is a `glyf`-only, non-CFF TrueType build
with a Windows-BMP `cmap` format-4 subtable, and every glyph the canvas-pane
fixture (`examples/shadcn-parity`) actually renders — `A`-`Z`, `a`-`z`,
`0`-`9`, space, `.`, `@`, `-`, `·` — decodes as a **simple** (non-composite)
outline, verified against the decoder in `sfnt_lato.rs`. It is also a
non-condensed, broadly neutral sans-serif, unlike the display-style Abel
face — a closer match to shadcn/ui's reference typeface shape per #381's
scope, with no decoder changes needed.

`Lato-Bold.ttf` and `Lato-Medium.ttf` (#434) are the same static-instance,
`glyf`-only build as `Lato-Regular.ttf`, two more weights in the same
upstream family — the same showcase-set glyphs decode as simple outlines
through the identical decoder, verified by the same `sfnt_lato.rs` test
extended to cover both. `Lato-Medium.ttf` exists because shadcn/ui renders
Button labels at `font-weight: 500` unconditionally (`examples/
shadcn-parity/mikui.css`'s `.btn.parity-btn`), not at `font-semibold`/700
— #434's own scope note calls out "medium for buttons" as part of the
minimum fix, distinct from the Card title's `font-semibold`/Bold.

The font is committed only as a deterministic parser/rendering fixture.
It is not the production-default mikui font.
