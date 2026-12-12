# Static CFF test fixtures

These are renamed Adobe font subsets under the SIL Open Font License 1.1.
The accompanying license files preserve Adobe’s copyright and Reserved Font
Name notices. The test fonts are embedded only in tests.

| Fixture | Upstream release and file | License | Retained Unicode characters |
| --- | --- | --- | --- |
| `MikuiSerifFixture-BoldItalic.otf` | [Adobe Source Serif 4.005R, SourceSerif4-BoldIt.otf](https://github.com/adobe-fonts/source-serif/blob/4.005R/OTF/SourceSerif4-BoldIt.otf) | [LICENSE-serif.txt](LICENSE-serif.txt) | Space, A, V, O, Q, g, é |
| `MikuiCIDFixture-Regular.otf` | [Adobe Source Han Sans 2.005R, Japanese SourceHanSans-Regular.otf](https://github.com/adobe-fonts/source-han-sans/blob/2.005R/OTF/Japanese/SourceHanSans-Regular.otf) | [LICENSE-han.txt](LICENSE-han.txt) | Space, O, 日, 本, 字, U+2000B, U+1F10B |

FontTools 4.61.1 subsetted the fonts with the default subset options and
all name IDs retained. The identifying family, unique, full, PostScript,
and CFF names were replaced with the fixture names. The outlines were
retained as static Type 2 charstrings.

The serif fixture exercises name-keyed CFF, subroutines, bold italic
metadata, and GPOS pair kerning. The Japanese fixture exercises CID-keyed
CFF and supplementary-plane character mapping through format 12.
