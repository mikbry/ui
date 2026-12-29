# Ordered SFNT fallback (#273)

`CompositeTextSystem::set_fallback_chain(primary, &[secondary, ...])` opts a
registered SFNT primary into an ordered list of registered SFNT secondaries.
Register the faces first, configure the chain, then share the system with
`TextEngine`/the renderer. An empty list restores the default. Bitmap remains
the implicit last tier; it cannot be placed in the middle of a chain.

The primary's cmap wins. Otherwise the first secondary with a nonzero glyph
mapping wins. Otherwise the existing bitmap normalization selects its glyph
(including the visible placeholder for unsupported characters). Registration
alone does not opt a face in. Lists use explicit `FontId`s, not family names;
style/weight resolution is still separate. Duplicate IDs and the primary ID
are ignored. Unknown or non-SFNT IDs reject the entire update without changing
the previous policy. Chains are flat: a secondary's own policy is not followed.

## Audit and layout contract

At `36590bb4`, SFNT already split missing characters into validated bitmap
fallback runs. It did not silently drop them. The router already derived each
run's public identity, render class, and generation from the registry; raster
and outline dispatch used the owning face. This change retains that contract
and adds secondary selection before bitmap normalization.

Adjacent glyphs split into runs whenever their selected **face** changes,
including Slug-to-Slug transitions. Glyph IDs stay local to the selected face;
they are never interpreted against the primary. Advances, ascent, descent,
units-per-em scaling and kerning come from the selected face. Pair kerning
(including CFF/GPOS) only applies within the same face and never crosses a
bitmap, face, or hard-newline boundary. A mapped space with an empty outline is
a successful selection and keeps its advance.

The primary still defines the line baseline and line-height schedule. All
faces share that baseline, while bitmap keeps its existing top-origin offset.
Fallback does not expand authored line height. Large secondary metrics may
therefore overflow a tight line box. Wrapping, alignment, truncation and the
existing treatment of whitespace remain in the current layout implementation.
Kerning still precedes wrapping, including the existing possibility of a pair
adjustment at a subsequent soft wrap. Synthesized ellipsis/dot glyphs also use
the ordered policy, retain their literal `fallback_char`, and keep the
out-of-source sentinel cluster.

## Cache and registration changes

The resolver caches primary hits, secondary hits and terminal bitmap choices.
Selection precedes font-local glyph IDs, so its key combines the **source
scalar** with an unresolved `GlyphCacheKey` (`glyph_id = 0`). This prevents all
primary misses, or equal glyph IDs in different faces, from aliasing. The key
uses the registry's existing primary `font_generation`, Q26.6 size, canonical
variations, synthesis, hinting and the current layout's Alpha/subpixel-zero/
identity-transform state. Width, alignment, line height and source position do
not affect selection. Size-dependent advances are recomputed from the selected
face; they are not stored at a quantized size.

The value is the selected public `FontId` and its own glyph ID. Published runs
are stamped with the target's current registry generation and class, and
`LayoutRun::cache_key` / the Slug bridge then use that resolved identity. A
bitmap decision stores the normalized bitmap glyph ID, not an SFNT `.notdef`.
No renderer-side fallback chain walk is added.

Successful new registration, successful reload and an effective policy change
clear the resolver cache, including negative decisions. Failed registration,
failed policy validation and repeated effective policy leave it warm. Reload
reuses the existing checked per-face generation; there is no new epoch counter.
The existing internal reload hook bumps identity metadata; it is not a new
public byte-replacement API. Selection storage is owned by one composite,
protected by a mutex, and bounded to 4096 entries; reaching the bound clears
decisions and permits a later walk. There is no unregister path at this base.

## Fonts of the system

A character that no font of the application has is drawn with a font of the
operating system, when a provider is attached to the text system
(`TextSystem::attach_system_fonts`). A `CompositeTextSystem` keeps the first
provider. The trait, `SystemFonts`, hands over shaped glyphs, outlines and
pictures, never font files. A bare `CompositeTextSystem::new()` has none, so
its output is the same on every machine.

Text whose characters the application's fonts have is laid out as described
above, with no call to the provider and no question to the resolver beyond
those that layout asks. `shape` returns the runs and the characters no font has;
`warm` lets a provider get ready off the main thread. Otherwise:

- The unit is the grapheme cluster. If one character of a cluster is missing,
  the system draws the whole cluster. U+FE0F on a symbol or digit asks for the
  emoji form. With the bitmap face as primary, what it draws counts as
  covered.
- A cluster with a character that no font has, a mark too, is one box. A
  cluster without a glyph of its own, none of whose characters is listed,
  belongs to the cluster before it.
- Neighboring system clusters of one direction are shaped together. Each line
  is put in visual order by the owned bidi rules, with the direction of the
  first strong character.
- Lines break at spaces, around ideographs, kana and hangul (not before
  closing punctuation or small kana, nor after opening punctuation), where the
  provider says for scripts without spaces, and between clusters in a word
  wider than the box. Wrapping and the ellipsis never cut a cluster, and
  glyphs are not shaped again.
- Line height and baseline are those of the primary face.
- `layout_with_clusters` returns the clusters. `LayoutGlyph::cluster` is the
  scalar index of the first character of the cluster.
- The language is the one the text's characters name (kana, hangul, bopomofo),
  else the application's (`set_language`), else the system's.
- A cluster that no font has is one box. A development build names the
  character once per process (once per script in the browser), with or without
  a provider; `set_missing_glyph_hook` replaces the message.

A face of the system gets a `FontId` when first seen, in the `Slug` class,
without changing the registry revision. `glyph_outline` and `system_picture`
serve it. Shaped spans (1024 entries and 256 KiB of text), line breaks (the
same) and pictures (8 MiB) are stored, the oldest out first.

The opt-in bidi labels, when they take a text, come before all of this.

### Drawing and hosts

With the `slug` feature on macOS, Windows and Linux, `WgpuApp`, `Mikui` and the
AppKit hosts attach the system's fonts to whatever text system they hold. A host that embeds the
renderer with its own text system calls
`mikui_graphics::attach_system_fonts`. Offscreen capture attaches nothing
itself, but uses what the text system given to it has: with that of a
`WgpuApp`, such characters are drawn with the fonts of the machine.

A face of the system has one stored outline for all sizes, without hinting. A
glyph that cannot be drawn is one box for its cluster. Pictures are drawn as
images, made at the first of a few sizes (24 to 1024 pixels per em) that is not
smaller than the text, and take only the alpha of the text color. Up to 16 MiB
of them stay on the GPU; those of the current frame are never thrown out.

On macOS they are asked through Core Text, on Windows through DirectWrite (and
Uniscribe for the line breaks of Thai, Lao and Khmer). On Windows:

- a flag is two letters, since its fonts have no pictures of flags;
- an emoji sequence (a flag, a keycap, a skin tone, what U+200D joins) is set in
  one font;
- which scripts show depends on the fonts installed. A server installation may
  have none for Japanese, Chinese, Korean or others, which then draw as boxes.

On Linux, fontconfig chooses the fonts, HarfBuzz shapes and FreeType reads
them. The libraries are loaded at run time, so nothing is linked and an
application starts without them. It needs, with their Debian and Ubuntu names:

| What | Package |
| --- | --- |
| Choosing fonts, 2.13 or later | `libfontconfig1` |
| Outlines and pictures, 2.11 or later | `libfreetype6` |
| Shaping, 2.7 or later | `libharfbuzz0b` |
| Line breaks of Thai, optional | `libthai0` |
| Fonts | `fonts-noto-core`, `fonts-noto-cjk`, `fonts-noto-color-emoji` |

- Without one of the first three libraries, or without a font for a character,
  it is drawn as the box of the bitmap face. No message is written for a
  missing library.
- Without libthai, lines of Thai break between clusters.
- Emoji fonts of COLR version 1 need HarfBuzz 7.0 or later; with an older one,
  another emoji font is used if there is one.
- The system's language is that of `LC_ALL`, `LC_CTYPE` or `LANG`; `C` and
  `POSIX` name none.

Other systems, such as FreeBSD, draw such characters as the box of the bitmap
face.

Without the `slug` feature no host attaches them, and such characters are drawn
as the box of the bitmap face, as before.

### Editing

In a text field, a textarea and a Combobox the caret stands between grapheme
clusters, and divides a ligature evenly among the clusters it stands for. A
selection that mixes directions can show in several places. Copying gives the
source text. Text being composed by an input method is laid out like any other,
so its line height and baseline do not change. In rich text a cluster whose
style changes inside it takes the first style.
A style changes neither direction nor language: direction comes from the
paragraph, language from the whole text.
Letters that join, as in Arabic, do not join across a change of style.

### Language

Chinese, Japanese and Korean write many characters with different shapes. The
text's own kana, hangul or bopomofo decide first. Otherwise set the
application's language; without it, the system's is used:

```rust,ignore
Mikui::new()?.language("ja").run()
```

`WgpuApp` and `Application` have the same `language(...)`. The default fonts are
shared by all windows of a process, so with them it is one setting for the
process.

## The browser canvas

The canvas cannot read the system's fonts. An application that draws text there
registers a font for each script it shows, and lists it as a fallback, before
it mounts the canvas:

```rust,ignore
let japanese = text_system.register_sfnt_face(japanese_bytes, 0)?;
text_system.set_fallback_chain(regular, &[japanese])?;
```

A chain belongs to one primary face, so set it for each face the canvas draws
with (regular, bold, medium). Fonts must be ones the reader takes: TrueType or
static OpenType CFF. The canvas does not by default shape scripts that need it,
such as Arabic or Devanagari.

| Text | Register a font with |
| --- | --- |
| Japanese | kana and the Japanese forms of Chinese characters |
| Chinese | Han characters of the region (simplified or traditional) |
| Korean | hangul syllables |
| Greek, Cyrillic, Hebrew, Thai, others | that script |

A development build writes one `console.warn` for each script that has no font,
for example:

```text
mikui: no font for Japanese kana text. The canvas cannot read the system's
fonts: register one with CompositeTextSystem::register_sfnt_face and add it
with set_fallback_chain.
```

Such characters are drawn as a box; nothing fails. The `language(...)` setting
has no effect on the canvas, whose fonts are the ones registered. With
`BitmapTextSystem`, which takes no fonts, no message is written.

## Coverage and shaping handoff

Coverage depends on the configured fonts, not a hardcoded script allowlist.
This issue ships no general script fonts. TrueType currently reads Unicode
cmap format 4 (BMP); supplementary TrueType cmap format 12 remains unsupported.
Static CFF uses its existing format 4/12 mapping and can select supplementary
characters, exercised by the existing licensed CID fixture. The SFNT reader
does not read CFF2, variable font behavior or color/bitmap emoji fonts; fonts
of the system are reached as described above, not through it.

Selection among the application's fonts is scalar selection with pair kerning,
not shaping. It makes no claim to
correct Arabic/Syriac joining, Indic or Southeast Asian reordering, bidi/RTL
ordering, ligatures, combining-mark attachment, variation-selector sequences,
emoji ZWJ sequences or grapheme-atomic fallback. A font mapping an individual
scalar does not prove that it can shape the surrounding cluster.

[#302](https://github.com/mikbry/ui/issues/302) owns positioned shaping runs,
direction and source clusters. In SFNT-primary layout, `LayoutGlyph::cluster`
is the zero-based Unicode **scalar index into the original whole string**.
Secondary SFNT and bitmap fallback runs retain that index. Newlines retain
their source index even though they emit no glyph. Standalone bitmap layout
numbers clusters from zero on each displayed line. SFNT caret consumers
convert through `char_indices` and the existing byte-based edit state.
#182 owns multiline layout, #185 owns caret and selection state, and #302
owns shaped-cluster selection and caret behavior.

For #302, select a face capable of the whole shaping cluster, retain its
original source span through fallback and run segmentation, and key selection
by that cluster plus direction/script/features and font identity. A single
scalar in this resolver is not a future multi-scalar cluster ID. The current
renderer extraction-failure fallback also remains: a cmap hit can still fail
outline extraction and degrade to bitmap while keeping source/synthetic
identity. This issue does not retry the face chain after extraction failure.

## Verification

The resolver unit fixtures are repository-authored triangle SFNTs generated
in memory. CFF, supplementary mappings, empty spaces and GPOS reuse the small
OFL subsets with [provenance and licenses](../crates/text/tests/fixtures/cff/PROVENANCE.md).
The WGPU integration test exercises actual Slug blob reuse and caret/word-hit
UTF-8 byte offsets across primary, CFF secondary and bitmap runs without a GPU.

```sh
cargo test -p mikui-text --locked
cargo test -p mikui-graphics --features slug --test font_fallback --locked
cargo test -p mikui-graphics --features slug --locked slug_text::
cargo test -p mikui-vector --locked sfnt_bridge::
```
