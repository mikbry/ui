# Geist font-file provenance (shadcn-parity reference pane, opt-in)

- Upstream: <https://github.com/vercel/geist-font>, release `v1.10.0`,
  asset `geist-font-v1.10.0.zip` (sha256
  `d1d0044f445342e257e83689207d38c0ebb027906b37f353d31ffb773af13232`).
- Files copied verbatim from `geist-font/Geist/webfonts/` (static 400, 500, 600,
  700 WOFF2) plus the release's `OFL.txt`. License: SIL Open Font License 1.1.
- Why: the shadcn pin `0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4`
  (`apps/v4/lib/fonts.ts`) names Geist for Latin sans and headings, and
  `globals.css` switches only actual Arabic **language** (`lang`) to Noto Sans
  Arabic. Direction (`dir`) and language are distinct; this mode is Latin only:
  its font list leaves out the Noto Sans Arabic of [the viewer](../arabic/PROVENANCE.md).
- Used only by `shadcn.html?refFont=geist` (CLI `--reference-font geist`). The
  product DOM (`mikui.html`) is unchanged and keeps Lato, so a typography
  mismatch is reported, not normalized away. The default Lato pane stays the
  labelled same-font normalization diagnostic.
- Integrity (sha256, enforced by `REFERENCE_FONTS` in `provenance.mjs`):
  Regular `67134cb0365180315035d6495c16472aba5131a1199d45f3a269145212bf046e`,
  Medium `da21ed62b9e20289afbd1431aed040f7235a77bb06e1b17a52664dc696280439`,
  SemiBold `8f6d7e7ed5edd4ef2d58ca0cfa78f028da3a1ae2f401e5a6654bcb5cd3e50adb`,
  Bold `057975b0aee7fd4a336bd7369d628d4a01d09fb2fc29e6c272f3fa06734229b6`.
