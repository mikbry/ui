# Local validation — Checkbox parity

All final required checks passed on macOS with rustc/cargo 1.100.1, Node 22.14.0 and Chromium Headless Shell 159.0.8154.59.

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
