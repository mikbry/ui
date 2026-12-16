# Pinned Unicode 16.0.0 inputs

Fetched unmodified from `https://www.unicode.org/Public/16.0.0/ucd/` (the two
`Derived*` files from its `extracted/` directory). `SHA256SUMS` records the
digests; the `pinned_inputs_match_checksum_manifest` test verifies the four
files in this directory, and
they were re-downloaded independently from the same URLs and found identical
when the manifest was written. Unicode publishes no checksums of its own, so
the manifest pins what was reviewed; changing a file requires changing it.

| File | Source path |
| --- | --- |
| DerivedBidiClass.txt | extracted/DerivedBidiClass.txt |
| DerivedBinaryProperties.txt | extracted/DerivedBinaryProperties.txt |
| BidiBrackets.txt | BidiBrackets.txt |
| BidiMirroring.txt | BidiMirroring.txt |
| BidiTest.txt (fetched, not checked in) | BidiTest.txt |
| BidiCharacterTest.txt (fetched, not checked in) | BidiCharacterTest.txt |

`BidiTest.txt` and `BidiCharacterTest.txt` (about 594,000 lines together) are
fetched, not checked in. Their digests stay in `SHA256SUMS`;
`crates/text/tools/fetch_unicode_test_data.sh` downloads them into
`$MIKUI_UNICODE_DATA_DIR`, else `$XDG_CACHE_HOME/mikui/unicode-16.0.0`, else
`$HOME/.cache/mikui/unicode-16.0.0`, verifying the digest, and the full
conformance tests in `tests/bidi_conformance.rs` check it again before running
(a mismatch fails; absent files print a skip line). What is checked in instead:
`tests/fixtures/bidi_test_sample.txt` and `bidi_character_test_sample.txt`,
unmodified lines of the official files chosen to cover every bidi class
present in each file, explicit embeddings/overrides/isolates, brackets, both
paragraph directions and levels, plus evenly spaced lines; they always run.

Licence: Unicode License v3 (see each file's header).
