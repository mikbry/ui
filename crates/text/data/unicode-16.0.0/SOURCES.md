# Pinned Unicode 16.0.0 inputs

Fetched unmodified from `https://www.unicode.org/Public/16.0.0/ucd/` (the two
`Derived*` files from its `extracted/` directory). `SHA256SUMS` records the
digests; the `pinned_inputs_match_checksum_manifest` test verifies them, and
they were re-downloaded independently from the same URLs and found identical
when the manifest was written. Unicode publishes no checksums of its own, so
the manifest pins what was reviewed; changing a file requires changing it.

| File | Source path |
| --- | --- |
| DerivedBidiClass.txt | extracted/DerivedBidiClass.txt |
| DerivedBinaryProperties.txt | extracted/DerivedBinaryProperties.txt |
| BidiBrackets.txt | BidiBrackets.txt |
| BidiMirroring.txt | BidiMirroring.txt |
| BidiTest.txt | BidiTest.txt |
| BidiCharacterTest.txt | BidiCharacterTest.txt |

Licence: Unicode License v3 (see each file's header).
