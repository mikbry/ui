# Amiri mixed-direction CPU fixtures

Unmodified static `Amiri-Regular.ttf` from Google Fonts, revision
`97b86ff6f36da243cc5de16185f9e82eebec2970`:

- [Font](https://raw.githubusercontent.com/google/fonts/97b86ff6f36da243cc5de16185f9e82eebec2970/ofl/amiri/Amiri-Regular.ttf)
- [License](https://raw.githubusercontent.com/google/fonts/97b86ff6f36da243cc5de16185f9e82eebec2970/ofl/amiri/OFL.txt), retained verbatim as `OFL.txt`.
- Copyright 2010–2022 The Amiri Project Authors; SIL OFL 1.1.
- Font SHA-256: `ab391c4147d054c48976e98322ad0eefe1427aa0e0502a12a4c75d80a70cfcd7`.
- License SHA-256: `72de68e5954f4fdd24702292ef5a32f003ca960ec9330dc86e5eefb5dffb9b22`.

`generate_oracles.py` pins C++ HarfBuzz **11.2.1** and ICU **76.1** (Unicode
16). It needs their native libraries/tools only for regeneration. Tests read
the retained text files and need neither tool at runtime. No mikui, HarfRust
or unicode-bidi code generates the expectations.

`mixed.shaping.txt` pins every glyph, original UTF-8 cluster start, advance
and offset for `éffi (سَلَام) 12 z`. Literal script/direction spans are
hand-itemized; the Arabic span shapes with `Arab`, RTL, default features,
`und`, monotone graphemes and beginning/end flags. Seen changes from its
cmap glyph 67 to contextual glyph 1919. Fatha retains zero advance and real
attachment offsets; lam/alef emit contextual glyphs 3075/3080. This face
does not collapse that lam/alef into a single glyph. Latin `ffi` is one
glyph with original bytes `2..5`.

`mirrored.shaping.txt` pins `س(ب) 12 z`, including RTL bracket mirroring and
the visual position of the level-2 number/Latin spans. Expectations are in
physical left-to-right paint order, with logical original byte offsets.

`bidi.txt` independently pins resolved scalar levels and visual scalar indices
for 11 sources under auto/LTR/RTL base directions: real mixed text, nested
isolates, nested embeddings, overrides, first-strong isolate, brackets,
neutrals, trailing spaces, numbers, directional marks and unmatched controls.
All scalars are in the BMP; ICU UTF-16 indices therefore equal scalar indices.
Tests project these indices onto whole shaped clusters and compare visible
ordering. X9 formatting controls may have arbitrary resolved levels; they
retain source slots but emit no glyphs. Their placement is not a caret claim.

These are CPU shaping, outline-availability and ordering fixtures. No GPU,
pixel rendering, visual-language review or general Arabic coverage is proved.

```sh
python3 crates/text/tests/fixtures/amiri/generate_oracles.py
cargo test -p mikui-text --features opentype-shaping --test bidi_shaping --locked
```
