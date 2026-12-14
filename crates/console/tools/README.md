# Console Unicode data

Console uses default extended grapheme boundaries from [UAX #29 revision 47](https://www.unicode.org/reports/tr29/tr29-47.html)
and Unicode 17.0 [East Asian Width](https://www.unicode.org/reports/tr11/tr11-44.html).
The generated tables coalesce adjacent ranges and classify precomposed Hangul
syllables arithmetically. Tests run every case in the original Unicode
`GraphemeBreakTest.txt` fixture and verify UTF-8 byte offsets.

The renderer assigns two columns to Wide and Fullwidth characters and one
to Ambiguous characters. It accounts for zero-width marks, Hangul jamo,
standardized emoji presentation, and emoji joins. Table and sidebar layout
retain their existing presentation-selector and joiner rules. Each caller
still applies its own control handling before painting.

To regenerate, unpack the [Unicode 17.0 UCD archive](https://www.unicode.org/Public/17.0.0/ucd/UCD.zip)
and run this command from the workspace root.

```sh
python3 crates/console/tools/generate_terminal_text.py /path/to/ucd
```

The script verifies the input checksums, writes `src/terminal_text/tables.rs`,
and copies the official fixture into `tests/data` with trailing whitespace
trimmed. The [Unicode data license](../tests/data/UNICODE-LICENSE.txt)
covers both artifacts. Cargo uses the checked-in files directly.
