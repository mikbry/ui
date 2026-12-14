# Checkbox retained-source reconciliation for #776

Job **150818208739** did not test the PR head directly. Its checkout log
identifies synthetic merge `4d262f654b79de431db069e1b7677b83403fbd07`,
merging head `1819a6a974952138ca2aeb705196620904ac100c` into
`fe979a14d19db418cda4053effdc87ae8ee21f46` (landed #777).
The GitHub API's manifest at that exact merge still records capture base
`ff86594170d487c2819acaf0a3983fdf8555eeea`, walker SHA-256
`6fcef5f4c90967a9cb7c76315e12f99798f9853c13d8bb543d3d46c803c3845b`.
The actual checked-out walker has SHA-256
`afa1338374195e3e73abdbb9af3ac424d298c54d9342a5f14d3695dd126e1885`.
Its Git blob is `5fea03474b2a0bc7c8ae4ca32067c7511f20901d`, matching
both GitHub's exact merge file and the reconciled local file. The job's
live browser checks passed before the retained source assertion failed.

## Measured tree and required Git merge

The new candidate reconciles fixed main
**`71fdcd6790b67483c8e598a4f5930f9f77c2bfe1`**, including #777–#780,
with the requested head. A three-way file merge against common ancestor
`286e316aeb4782ccb08a29d9bd6fef37c7b48903` was conflict-free.
The measured reconstruction was later recorded as a merge commit with the
same two parents. The manifest distinguishes the 157 upstream file changes
from the follow-up fixture and capture evidence.

During validation, origin/main advanced to
`3d950ea0a467499f84b28b7d9e8dbd2faf44e10d` through #781, #783, #769 and
#782. In particular #769 changes the launcher and CI. This round stays
frozen at the explicit `71fdcd67` snapshot to keep that launcher separate;
it does not claim to validate the newer tip. Updating the measured PR-head
source to a newer main requires a new source reconciliation, build and
capture rather than relabeling these measurements.

[source-reconciliation.json](source-reconciliation.json) records the
parents, method, and all 157 reconciled file hashes. Each fresh capture's
`revision` honestly remains the local Git HEAD; its source maps, rather
than that revision alone, identify the measured tree. No historical capture
has been relabeled or had its source hashes rewritten.

The old walker differs only in `cfg(test)` cache-copy probes from #775 and
the Badge paint-order assertion from #777. The verifier pins both audited
whole-file hashes and requires the measured current walker to equal the
landed version. Historical equality remains mandatory for Checkbox paint,
bridge, theme and DOM CSS. The real pre-edit capture must still match the
new same-bundle 18px replay's Checkbox paint probes and visual errors.

The [main-71fd summary](main-71fd/summary.json) describes the four capture
directories used by the retained CI verifier. The verifier also reads
`before-slug/measurements.json` for the pre-edit baseline. The report
links to the other historical captures and their source maps.

The local current-bundle verifier checks measured source bytes, the complete
Rust build source inventory, generated reference assets and release Wasm.
Both modes verify recorded source digests, matching A/B sources and bundles,
screenshot hashes, independently decoded geometry and **128** wrong-size,
blank and displaced negative controls. Historical DOM metrics must meet the
same ≤0.2 mean RGB error and zero pixels above tolerance.

CI runs two required checks against different evidence. The live browser
step tests the current dev build and its strict DOM pixels and trusted
input. The retained step verifies the recorded release captures. Its source
maps identify the measured build, so changes to the current renderer do not
invalidate historical screenshots. The retained verifier passed with only
the stored reports and its decoder modules present, and rejected a corrupted
recorded walker digest. Re-running current-bundle verification requires the
measured producer sources and build artifacts.

## Validation and scope

See [merge-validation.json](merge-validation.json) for the fresh locked
matrix, browser runs, exact source maps and log hashes. Cargo reuses the
dedicated worktree target, two jobs, no incremental compilation and no
dev/test/release debug information. Backend showcases and feature suites
run separately. Optional native GPU integrations are compiled, not claimed
as hardware rendering evidence.

The 44-command matrix passed. The workspace Cargo harness reports 3,360
passed and 13 ignored; no ignore was added by this follow-up. Wasm's
Node-configured WebGPU library passed 148 tests. Actual Chrome passed 171
browser tests, with one additional compiled doc example and two ignored
doc examples. All four strict 18/16px captures passed; both offline modes
executed 128 screenshot negative controls. Five additional deliberate
source/DOM/input/screenshot corruptions were rejected, restored, and
followed by successful current-bundle and retained verification.
The broader fixture produced 24 screenshots, computed styles had no
mismatches, and the complete WebGPU smoke passed. The reference asset build
reproduced the captured JS/CSS bytes.

The #769 launcher (`measure-input-text.mjs`), browser startup implementation,
all existing live CI gates, trusted-input assertions, DOM thresholds and
visual allowlists are unchanged. The retained check remains required.
Public manifests contain repository-relative
paths; local tool and output paths stay in ignored validation scripts/logs.
Canvas visual parity and Linux compositor geometry remain unestablished.
