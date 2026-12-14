# Local validation

Final fixture: Rust/Clippy 1.100.1, Node 22.14.0, Python 3.14 and Chrome
headless shell 159.0.8154.59 on macOS/Apple Silicon. Cargo used `--locked`
throughout, an isolated `target/cargo`, two jobs, no incremental compilation
and no dev/test/release debug information. That target occupies about 4.8 GiB.
No shared build target or parity fixture was mutated.

[validation.json](validation.json) records every final Cargo command and exit
status: 78 passed; one additional all-feature GPU Clippy command failed on
unchanged source, detailed below. Formatting and `git diff --check` passed.

## Passing validation

- Workspace tests, build and strict all-target Clippy, excluding the three
  backend-pinned showcases to avoid backend feature unification. Python was
  included with `PYO3_PYTHON` pointing to the installed Python 3.14 interpreter.
  Workspace tests passed 3,355 tests with 5 ignored; separate doctests passed
  11 with 8 ignored.
- Separate tests/build/strict all-target Clippy for console-showcase,
  web-showcase and native-showcase. Native showcase's bitmap configuration
  (`--no-default-features --features wgpu`) passed those checks separately.
- Compatible all-feature tests and strict all-target Clippy for mikui-core,
  mikui-runtime, mikui-text, mikui-web, mikui-console, mikui-vector2d and
  mikui-vector2d-wgpu.
- WGPU all-feature test compilation (`--no-run`); bitmap WGPU tests, build
  and strict all-target Clippy. The Vulkan/Lavapipe-specific `gpu-tests` were
  compiled, not executed on this Metal host.
- C tests with console/web backends separately; bridge tests with no defaults,
  console, web, wgpu and wgpu+slug separately.
- Interpreter-linked Python parity/binding tests, build and strict all-target
  Clippy with `--no-default-features --features parity-test,console`.
- gamepad-scroll's opt-in game tests/build/strict all-target Clippy; atoms,
  text and vector-showcase slug and bitmap tests/build/strict all-target
  Clippy; host-embed-wgpu bitmap tests/build/strict all-target Clippy.
- WASM scene build/strict library Clippy without default features; mikui-web
  with WebGPU, sheet-dom and web-showcase WASM build/strict library Clippy.
  Strict workspace rustdoc (`RUSTDOCFLAGS='-D warnings'`) passed.
- Locked reference `npm ci`, hash-verifying reference build and JavaScript
  syntax checks. Rebuilt reference/WASM artifact hashes match the captured
  measurement manifest.
- Original Sheet semantic browser smoke and eight paired visual/interaction
  cases. Browser input was trusted CDP input and screenshots came from the
  actual compositor. All 16 pane runs passed, including modal AX and focus
  restoration, with no browser exception/error logs.

The system Homebrew Rust installation lacks the WASM target. Its initial
WASM attempt failed before compilation; selecting the installed rustup stable
1.100.1 toolchain with the WASM target resolved that environment issue. Native
checks used the system 1.100.1 toolchain; final WASM checks used rustup stable.

The system npm CLI path was unreadable even after an elevated retry. The
passing install used a workspace-local copy of the already cached public npm
10.9.2 distribution. Dependencies were installed from this fixture's own lock;
no shared example/node_modules directory was changed.

Normal Chrome process startup was denied by macOS, including an elevated
retry. Passing browser runs used the existing cached public headless shell
with `--no-sandbox --single-process --in-process-gpu`. This is real Chrome DOM
and compositor evidence in single-process mode.

## Additional all-feature WGPU Clippy failure

```sh
cargo clippy --locked -p mikui-wgpu --all-features --all-targets -- -D warnings
```

This expanded check fails on existing `dead_code` warnings for
`build_ui_pipeline`, `build_image_pipeline` and `build_shadow_pipeline`, and
`clippy::chunks_exact_to_as_chunks` suggestions in GPU capture/test code.
The [complete diagnostic log](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/wgpu-all-features-clippy.log) retains the errors;
only the local workspace path was replaced with `<workspace>`.

`git diff --exit-code HEAD -- crates Cargo.toml Cargo.lock .github examples/shadcn-parity`
passed, confirming those files remain identical to base `62fcf642`. The
workspace strict Clippy and no-default WGPU strict Clippy passed without lint
suppression. GPU all-feature test binaries compiled successfully. The extra
GPU-feature lint failure is recorded rather than fixed in unrelated files or
hidden by weakening `-D warnings`.
