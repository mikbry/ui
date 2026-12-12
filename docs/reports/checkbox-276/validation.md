# Local validation — Checkbox parity

The original implementation checks below passed on macOS with rustc/cargo 1.100.1, Node 22.14.0 and Chromium Headless Shell 159.0.8154.59. Fresh P2 follow-up results are recorded at the end of this file.

| Check | Final result |
|---|---|
| Workspace tests, backend showcases excluded | 3,277 passed; 10 existing ignored |
| Workspace release build, backend showcases excluded | Passed |
| Workspace strict Clippy, all targets, `-D warnings` | Passed |
| Workspace rustdoc, `RUSTDOCFLAGS=-D warnings` | Passed |
| Separate showcase and package-aware feature matrix below | All 34 commands passed |
| Optional gamepad and Bevy feature checks below | All 5 commands passed |
| Wasm DOM browser suites in their configured Chrome runtime | 142 passed; 2 doc examples ignored |
| Wasm WebGPU-feature library tests in their configured Node runtime | 147 passed |
| `compare-lib.test.mjs` | Passed |
| `capture.mjs`, 24 light/dark × desktop/narrow × focus combinations | All 24 screenshot/self-checks passed via CDP |
| `compare-computed-styles.mjs` | Zero mismatches; no allowlist additions |
| Complete `webgpu-smoke.mjs` | All 44 PASS checks; final success footer |
| Production Checkbox gate | All 18 DOM visual comparisons and all 6 pane/theme input conditions passed |
| `cargo fmt --all -- --check`, `git diff --check`, JS/shell/workflow syntax | Passed |

## Workspace commands

```sh
cargo test --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --locked
cargo build --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --release --locked
cargo clippy --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --locked --no-deps
```

## Isolated showcases and feature configurations

```sh
cargo test -p console-showcase --locked
cargo build -p console-showcase --locked
cargo clippy -p console-showcase --locked --all-targets -- -D warnings
cargo test -p web-showcase --locked
cargo build -p web-showcase --locked
cargo clippy -p web-showcase --locked --all-targets -- -D warnings
cargo test -p native-showcase --locked
cargo build -p native-showcase --locked
cargo clippy -p native-showcase --locked --all-targets -- -D warnings
cargo build -p native-showcase --no-default-features --features wgpu --locked
cargo test -p native-showcase --no-default-features --features wgpu --locked
cargo test -p mikui-core --all-features --locked
cargo test -p mikui-runtime --all-features --locked
cargo test -p mikui-text --all-features --locked
cargo test -p mikui-web --all-features --locked
cargo test -p mikui-console --all-features --locked
cargo test -p mikui-vector2d --all-features --locked
cargo test -p mikui-vector2d-wgpu --all-features --locked
cargo test -p mikui-wgpu --all-features --no-run --locked
cargo test -p mikui-wgpu --no-default-features --locked
cargo clippy -p mikui-wgpu --no-default-features --all-targets --locked -- -D warnings
cargo test -p mikui-c --no-default-features --features console --locked
cargo test -p mikui-c --no-default-features --features web --locked
cargo test -p mikui --no-default-features --features web --locked
cargo test -p mikui --no-default-features --features console --locked
cargo test -p mikui --no-default-features --features wgpu --locked
cargo test -p mikui --no-default-features --features wgpu,slug --locked
cargo test -p mikui --no-default-features --locked
cargo test -p mikui-py --no-default-features --features parity-test,console --locked
cargo clippy -p mikui-wgpu --target wasm32-unknown-unknown --no-default-features --lib --locked -- -D warnings
cargo clippy -p mikui-web --target wasm32-unknown-unknown --features webgpu --lib --locked -- -D warnings
cargo build -p web-showcase --target wasm32-unknown-unknown --locked
cargo test -p mikui-web --target wasm32-unknown-unknown --features webgpu --no-run --locked
cargo fmt --all -- --check
cargo clippy -p gamepad-scroll --features game --all-targets --locked -- -D warnings
cargo test -p gamepad-scroll --features game --locked
cargo clippy -p host-embed-bevy --features bevy --all-targets --locked -- -D warnings
cargo build -p host-embed-bevy --features bevy --locked
cargo test -p host-embed-bevy --features bevy --locked
```

The GPU integration feature suite is test-compiled with all features, matching the package-aware CI matrix. It is not claimed as a native hardware GPU test run. WebGPU rendering and input were actually exercised in Chromium through SwiftShader.

## Browser gate

```sh
node --test examples/shadcn-parity/compare-lib.test.mjs
PARITY_CAPTURE_CDP=1 PARITY_CAPTURE_OUT=target/checkbox-parity-work/capture node examples/shadcn-parity/capture.mjs
node examples/shadcn-parity/compare-computed-styles.mjs
node examples/shadcn-parity/webgpu-smoke.mjs
CHECKBOX_GATE=1 node examples/shadcn-parity/measure-checkbox.mjs
```

The local Wasm runner used:

```sh
CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=/path/to/wasm-bindgen-test-runner WASM_BINDGEN_TEST_ONLY_WEB=1 CHROMEDRIVER_REMOTE=http://127.0.0.1:9527 WASM_BINDGEN_TEST_WEBDRIVER_JSON=/path/to/webdriver-attach.json cargo test -p mikui-web --target wasm32-unknown-unknown --locked
CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=/path/to/wasm-bindgen-test-runner cargo test -p mikui-web --target wasm32-unknown-unknown --features webgpu --lib --locked
```

`webdriver-attach.json` supplies the supported `goog:chromeOptions.debuggerAddress` for the workspace-local test browser. See the report for the exact Chromium flags and local environment constraints. Tests ran in their declared runtime; Node-only tests were not forced into Chrome.

The initial candidate tripped the existing transparent-outline test. That was corrected and the complete workspace tests, strict Clippy and release build rerun successfully. Initial desktop/CLI/driver-launch attempts failed due local permissions; the final standard test-runner and CDP routes above passed without suppressing tests. Cargo also emitted existing manifest and xcrun cache messages, with no warning-suppression flags added.

Detailed local logs and the 24 screenshot capture manifest are retained under the ignored `target/checkbox-parity-work/` directory. The reviewable baseline, candidate and production Checkbox screenshots and measurements live next to this file.

The sandbox also prevented signalling two diagnostic Chromium processes from failed CLI attempts. Their verified local cleanup details are in `target/checkbox-parity-work/cleanup-note.txt`; the local driver and attached test browser were closed through their supported protocols.

Workflow syntax also passed `actionlint -shellcheck='' .github/workflows/ci.yml`. Full actionlint additionally reports five existing ShellCheck findings in unchanged workflow scripts; none are in the added steps.

## PR #756 P2 follow-up

Fresh validation on 2026-12-12 used the final uncommitted source on expected
head `9ed2ec948eb392e4eb87f0e34d4efff14fad16fe`, in this same worktree.
Only this worktree's existing ignored tools and Cargo targets were reused.
Tool versions and SwiftShader arguments are unchanged from the original
run. Public PR comments, reviews, and exact-head check output contained no
available Miky report. No existing test was removed, skipped, filtered out
of its declared runtime, or given a weaker threshold.

| Fresh check | Result |
|---|---|
| Locked workspace tests, backend showcases excluded | 3,277 passed; 10 existing ignored |
| Locked workspace release build | Passed |
| Locked workspace strict Clippy, all targets, `-D warnings` | Passed |
| Locked workspace rustdoc with `RUSTDOCFLAGS=-D warnings` | Passed |
| All 34 separate showcase / package-aware commands listed above | Passed |
| All 5 optional gamepad / Bevy commands listed above | Passed |
| Additional strict Wasm Clippy for mikui-web, all targets | Passed |
| All browser-configured DOM Wasm suites in Chrome | 143 passed; 2 existing doc examples ignored |
| Complete reduced_motion browser suite with system reduction forced | 8 passed |
| WebGPU-feature library tests in their configured Node runtime | 147 passed |
| Reference readiness in actual Chrome | Late mount succeeds; missing module, throwing module, absent commit, and blank mount all fail the pane as expected |
| compare-lib unit tests | Passed |
| All 24 capture screenshot / page self-check combinations | Passed |
| Computed-style gate | Zero unallowed mismatches; allowlist unchanged |
| Complete WebGPU smoke | 44 PASS checks and success footer |
| Fresh production Checkbox gate | 18 DOM visual comparisons and all 6 pane/theme trusted input conditions passed |
| Source / Wasm / bundle / filmstrip hashes | Verified against the final production manifest |
| Formatting, diff whitespace, JS / shell / workflow syntax | Passed |

The new focus regression runs under both verified system media values
(`false` and `true` for `prefers-reduced-motion: reduce`). With the shared
preference off, it requires the real focus transition to be running; with
it on, it requires zero animations and the exact settled focus shadow.
It also verifies that shared preference changes leave the system media
value and an unmanaged host Checkbox unchanged. System reduction used
Chrome's `--force-prefers-reduced-motion`; the explicit runtime preference
was toggled through `set_reduced_motion` inside the Wasm test.

An exploratory iframe variant of the new regression encountered the
existing Checkbox renderer's realm-bound input conversion. The final new
regression exercises the supported main-document mount. All pre-existing
iframe and other motion tests still run unchanged. An initial local run
also selected Homebrew Cargo without the Wasm target; subsequent runs used
the existing rustup toolchain and matching worktree-local wasm-bindgen
tools. No dependency or lockfile change was required.

Additional commands:

```sh
cargo clippy -p mikui-web --target wasm32-unknown-unknown --all-targets --locked -- -D warnings
node examples/shadcn-parity/verify-checkbox-readiness.mjs
```

Fresh logs, command results, browser launcher settings, and the 24-shot
capture manifest are retained under `target/checkbox-parity-work/p2-*`.
The source and screenshot hashes in `production/measurements.json` identify
the final measured uncommitted source; historical baseline, candidate and
pre-review production records are retained separately. No commit, push,
issue, public comment, or publication was performed.
