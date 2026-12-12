# Canvas Checkbox validation

The subsequent main reconciliation and complete rerun are recorded in
[merge-validation.json](merge-validation.json); see
[merge provenance](merge-provenance.md) for the exact checkout diagnosis.

The fresh exact-#776 fix round reruns the locked 44-command matrix through
the existing shared gate. Its source hashes, log hashes and browser
results are recorded separately in [midline-validation.json](midline-validation.json).
See [the Linux diagnosis](linux-midline.md) for the required live DOM/input
check and independent retained screenshot geometry check. The table below
records the original fixture candidate validation, before that follow-up.

All Cargo commands use `--locked`, one worktree-local `target` directory,
`CARGO_BUILD_JOBS=2`, `CARGO_INCREMENTAL=0`, and debug information disabled
for dev/test/release profiles. Compilation, tests and Clippy use `--release`.
Only installed tool binaries are reused; no other worktree's build target
is used. Backend showcases are separated to respect the bridge's exclusive
backend features. No test threshold, allowlist, ignored status or runtime
configuration was weakened.

| Check | Result |
|---|---|
| Final locked workspace tests, three backend showcases excluded | 3,335 passed; 11 existing ignored |
| Final locked workspace release build | Passed |
| Final workspace strict Clippy, all targets, `-D warnings` | Passed |
| Workspace rustdoc, `RUSTDOCFLAGS=-D warnings` | Passed |
| Separate showcases, package features and optional gamepad/Bevy matrix | All 44 matrix commands passed |
| Additional fixture Wasm strict Clippy, canvas feature, all targets | Passed |
| WebGPU-feature library tests in their configured Node runtime | 148 passed |
| Browser-configured DOM Wasm suites in Chrome | 160 passed; one doc example compiled; two existing doc examples ignored |
| Actual Chrome Checkbox Slug/bitmap × light/dark × legacy/candidate | All captures complete; DOM gate and trusted input pass |
| Offline canvas geometry, source/bundle/hash and false-parity guards | Passed |
| Complete existing WebGPU smoke | 44 PASS checks and success footer |
| Reference readiness in Chrome | All five expected success/failure conditions pass |
| Broader fixture screenshots and page self-checks | 24 passed via CDP |
| Computed-style gate | Zero unallowed mismatches; allowlist unchanged |
| compare-lib unit tests, formatting, JS syntax and diff whitespace | Passed |

The final workspace test/build/Clippy commands were repeated after the last
Rust documentation edits. The final Checkbox captures were rebuilt and
recaptured after those edits too; the offline gate checks their sources,
both Wasm bundles, and retained filmstrip hashes against current files.
The true pre-edit Slug baseline is preserved separately.

The [command manifest](validation.json) records the exact package-aware matrix, exit codes,
durations and log hashes. Detailed local logs and the broader screenshot
manifest are retained in the ignored `target/checkbox-canvas-work/` directory.
WGPU all-feature GPU integrations are test-compiled, not claimed as native
hardware GPU test runs. Actual WebGPU rendering/input uses Chrome's
SwiftShader software adapter.

The installed npm CLI could not be read even after the required escalated
retry. A worktree-local npm 10.9.2 installation successfully installed the
existing lockfiles. The existing Chrome binary launched successfully.
No dependency manifests, lockfiles, browser launchers or CI workflows were
changed. Cargo emitted existing manifest and macOS xcrun cache messages;
strict Clippy passed without warning-suppression flags.

The Chrome DOM suites use fresh per-suite ChromeDriver debugger-address
attach sessions with the standard Wasm runner. Reusing an attached session
timed out when opening the second suite; a temporary runner also initially
needed an absolute path because Cargo starts tests in the package directory.
The final complete run passed without test-case filters. The Node-configured
library ran separately in Node; it was not forced into Chrome. All temporary
runner setup lives in the ignored validation directory, with no repository
browser-launch changes.

An initial bitmap probe incorrectly expected zero Slug buffer bytes;
vector component chrome also uses those buffers. The final probe explicitly
uses `BitmapTextSystem` with no Slug font IDs and preserves the byte count.
The initial fixed inset-color equality check also detected marker-edge
antialiasing at different box sizes. The final gate retains those samples,
requires unchanged center probes in all states and unchanged unfilled
interiors, and checks unchanged shared style hashes. Neither discovery
was turned into a visual parity claim.

No commit, push, issue, public comment or publication was performed.
