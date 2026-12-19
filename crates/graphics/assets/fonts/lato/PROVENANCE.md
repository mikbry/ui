# Lato default-font provenance

The default text face of `mikui-graphics` (see `src/default_fonts.rs`),
embedded with `include_bytes!` when the `slug` feature is on.

- Family: Lato
- Styles: Regular, Medium, Bold (no Italic)
- PostScript names: Lato-Regular, Lato-Medium, Lato-Bold
- Upstream: https://github.com/google/fonts
- Upstream revision: `b992d238136f804eb32e21b78d1c737c560223b3`
- Font source: https://raw.githubusercontent.com/google/fonts/b992d238136f804eb32e21b78d1c737c560223b3/ofl/lato/Lato-Regular.ttf,
  .../ofl/lato/Lato-Medium.ttf and .../ofl/lato/Lato-Bold.ttf
- License source: https://raw.githubusercontent.com/google/fonts/b992d238136f804eb32e21b78d1c737c560223b3/ofl/lato/OFL.txt
- License: SIL Open Font License 1.1 (see `OFL.txt`), covers all three styles
- Copied byte-for-byte from `crates/text/tests/fixtures/lato/`, which keeps
  its own copy as a parser fixture. The files here are the redistributable
  library asset and ship in the crate package.

## Integrity

```text
d636e4683231f931eda222d588e944d082bfd3bdba02f928bee461c0f185b251  Lato-Regular.ttf
d3ac182a6833e005745dd75679fbad081c0b12535df4e93ad8ed57817a31a338  Lato-Medium.ttf
8a0aace75d33794eece4b28187bfc1df0bbd2888b5d8a56e01788c8d65d16be1  Lato-Bold.ttf
74ba064d03f1f1c4a952da936c3eb71866c34404916734de3cae73b34357e59e  OFL.txt
```

## Why Lato

Static `glyf`-only TrueType builds with a Windows-BMP `cmap` format 4
subtable, decoded by the crate's own SFNT decoder (`mikui-text`), with a
neutral sans-serif shape close to shadcn/ui's reference typeface. See
`crates/text/tests/fixtures/lato/PROVENANCE.md` for the longer rationale
(including why Inter and Geist were not used).
