# Lato test-font provenance

- Family: Lato
- Styles: Regular, Bold (#434 added Bold for font-weight rendering support)
- PostScript names: Lato-Regular, Lato-Bold
- Upstream: https://github.com/google/fonts
- Upstream revision: `b992d238136f804eb32e21b78d1c737c560223b3`
- Font source: https://raw.githubusercontent.com/google/fonts/b992d238136f804eb32e21b78d1c737c560223b3/ofl/lato/Lato-Regular.ttf
  and .../ofl/lato/Lato-Bold.ttf
- License source: https://raw.githubusercontent.com/google/fonts/b992d238136f804eb32e21b78d1c737c560223b3/ofl/lato/OFL.txt
- Retrieved: 2026-12-04 (Regular), 2026-12-07 (Bold)
- License: SIL Open Font License 1.1 (see `OFL.txt`), covers both styles

## Integrity

```text
d636e4683231f931eda222d588e944d082bfd3bdba02f928bee461c0f185b251  Lato-Regular.ttf
8a0aace75d33794eece4b28187bfc1df0bbd2888b5d8a56e01788c8d65d16be1  Lato-Bold.ttf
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
`glyf` glyphs (a dotless base + a shared dot component) — rejected with
`SfntError::CompositeGlyph`, the decoder's typed "not supported" error
([`crate::sfnt::SfntError`]), not a parse failure of the file as a whole.

Lato's static `Lato-Regular.ttf` is a `glyf`-only, non-CFF TrueType build
with a Windows-BMP `cmap` format-4 subtable, and every glyph the canvas-pane
fixture (`examples/shadcn-parity`) actually renders — `A`-`Z`, `a`-`z`,
`0`-`9`, space, `.`, `@`, `-`, `·` — decodes as a **simple** (non-composite)
outline, verified against the decoder in `sfnt_lato.rs`. It is also a
non-condensed, broadly neutral sans-serif, unlike the display-style Abel
face — a closer match to shadcn/ui's reference typeface shape per #381's
scope, with no decoder changes needed.

`Lato-Bold.ttf` (#434) is the same static-instance, `glyf`-only build as
`Lato-Regular.ttf`, one weight over in the same upstream family — the same
showcase-set glyphs decode as simple outlines through the identical
decoder, verified by the same `sfnt_lato.rs` test extended to cover it.

The font is committed only as a deterministic parser/rendering fixture.
It is not the production-default mikui font.
