# Bounded Console Carousel (#583)

The dedicated `crates/console/src/carousel.rs` adapter uses the existing
headless Carousel from #735/#749. Crate-root/prelude exports and the ordinary
Console renderer example are covered through public integration tests. Only
the selected item's visible rows/actions are projected. Navigation focus,
Previous/Next and stable item action identities have separate input routes.
Selection, clamp/wrap, disabled guards and change notifications remain in the
headless model. Item replacement/removal/clipping recovers navigation focus;
hidden or small terminals clear local focus and require explicit reentry.

The [recipe instructions](../../../crates/console/examples/carousel.md) describe
the API, ownership and shortcuts. No retained layout, high-level Console loop,
Sheet, DOM, WGPU, dependencies or lockfile were changed. This is a bounded
adapter/recipe, without a new shared Carousel node schema.

## Real terminal acceptance

The standard-library Python harness allocates a real controlling PTY, launches
the normal compiled example, sends terminal bytes through crossterm and checks
the resulting terminal screen. It covers horizontal clamp, vertical wrap,
Home/End, both Tab directions, stable unavailable controls, non-action keys,
selected item actions, descendant isolation, disabled navigation, empty/restore,
host selection, hide/show, terminal focus loss/gain, small-terminal resize and
recovery. It compares all termios attributes and checks cursor/focus-reporting
restoration after exit.

The `--fail-after-input` negative control must exit unsuccessfully with the
deliberate error and restore the terminal. The harness then starts the normal
example again on **the same PTY**, and independently checks its cleanup. A
separate fresh session also passes. Allocation failures fail acceptance.

Actual PTY acceptance passed in the `mikui-local-preflight:integration-browser`
Linux arm64 container with networking disabled, Rust 1.99.0 and Python
3.11.2. Image ID:
`sha256:5913dbf8d0d54041437dbf3387d69383fc29f4cc6380f0b3c3f75a31b01edb11`.
The host macOS arm64 run also passed all four scenarios. Darwin keeps the
PTY outside the child’s controlling session so the harness can inspect
termios and reopen the same slave after child exit. The harness changes the
real PTY dimensions and sends SIGWINCH to the child on Darwin. The evidence
covers terminal I/O and mode restoration. Screen-reader acceptance remains
open.

Exact container build and acceptance commands (run from this checkout):

```sh
carousel_root=$(pwd -P)
mkdir -p target/validation-583/linux
docker run --rm --network none --cpus=2 \
  --mount "type=bind,src=$carousel_root,dst=/workspace,readonly" \
  --mount "type=bind,src=$carousel_root/target/validation-583/linux,dst=/target" \
  --mount type=volume,source=mikui-local-preflight-registry,dst=/usr/local/cargo/registry \
  --mount type=volume,source=mikui-local-preflight-cargo-git,dst=/usr/local/cargo/git \
  --workdir /workspace \
  -e CARGO_TARGET_DIR=/target -e CARGO_BUILD_JOBS=2 -e CARGO_INCREMENTAL=0 \
  -e CARGO_PROFILE_DEV_DEBUG=0 -e CARGO_PROFILE_TEST_DEBUG=0 \
  mikui-local-preflight:integration-browser bash -c 'set -euo pipefail
cargo build --offline --locked -p mikui-console --example carousel
python3 crates/console/tests/carousel_pty.py /target/debug/examples/carousel /target/pty'

# Final acceptance after strengthening the per-process cleanup assertions:
docker run --rm --network none --cpus=2 \
  --mount "type=bind,src=$carousel_root,dst=/workspace,readonly" \
  --mount "type=bind,src=$carousel_root/target/validation-583/linux,dst=/target" \
  --workdir /workspace mikui-local-preflight:integration-browser \
  python3 crates/console/tests/carousel_pty.py /target/debug/examples/carousel /target/pty
```

Final acceptance output and raw terminal transcripts are local ignored artifacts
under `target/validation-583/linux-pty-final.log` and
`target/validation-583/linux/pty/`. Docker's existing inaccessible home-config
warning did not prevent the offline build or terminal tests.

## Local workspace validation

The shared validation run remained queued, so the checks ran through the
isolated target below with two jobs and disabled incremental compilation and
debug output. Host Rust/Cargo:
1.100.1, aarch64 macOS. Installed Command Line Tools supply the SDK/linker.

```sh
export PATH="$(dirname "$(rustup which --toolchain stable cargo)"):$PATH"
export CARGO_TARGET_DIR="$PWD/target/validation-583/cargo"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
export CARGO_PROFILE_DEV_STRIP=none CARGO_PROFILE_TEST_STRIP=none
mkdir -p "$PWD/target/validation-583/tmp"
export TMPDIR="$PWD/target/validation-583/tmp"
export DEVELOPER_DIR=/Library/Developer/CommandLineTools
export SDKROOT=/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk
export CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER=/Library/Developer/CommandLineTools/usr/bin/clang
export GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=core.excludesFile GIT_CONFIG_VALUE_0=/dev/null
export PYO3_PYTHON="$(command -v python3.14)"

# Each suite runs these exact three commands with its package arguments:
suite() {
  cargo test --locked "$@" --all-targets
  cargo build --locked "$@" --all-targets
  cargo clippy --locked "$@" --all-targets -- -D warnings
}
workspace=(--workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py)
cargo fmt --all -- --check
suite "${workspace[@]}"
cargo test --locked "${workspace[@]}" --doc
RUSTDOCFLAGS='-D warnings' cargo doc --locked "${workspace[@]}" --no-deps
cargo build --locked "${workspace[@]}" --release
for package in console-showcase web-showcase native-showcase mikui-py; do
  suite -p "$package"
done
suite -p native-showcase --no-default-features --features wgpu
for package in mikui-core mikui-runtime mikui-text mikui-web mikui-console mikui-vector2d mikui-vector2d-wgpu; do
  cargo test --locked -p "$package" --all-features
done
cargo test --locked -p mikui-wgpu --all-features --no-run
suite -p mikui-wgpu --no-default-features
for feature in console web; do
  cargo test --locked -p mikui-c --no-default-features --features "$feature"
done
cargo test --locked -p mikui --no-default-features
for feature in console web wgpu wgpu,slug; do
  cargo test --locked -p mikui --no-default-features --features "$feature"
done
suite -p mikui-py --no-default-features --features parity-test,console
suite -p gamepad-scroll --features game
for package in atoms-on-wgpu text vector-showcase host-embed-wgpu; do
  suite -p "$package" --no-default-features
done
suite -p host-embed-bevy --features bevy
cargo build --locked -p mikui-wgpu --target wasm32-unknown-unknown --lib --no-default-features
cargo clippy --locked -p mikui-wgpu --target wasm32-unknown-unknown --lib --no-default-features -- -D warnings
cargo build --locked -p mikui-web --target wasm32-unknown-unknown --lib --features webgpu
cargo clippy --locked -p mikui-web --target wasm32-unknown-unknown --lib --features webgpu -- -D warnings
git diff --check
python3 -m py_compile crates/console/tests/carousel_pty.py
```

The executed argument vectors, environment, per-command status/timing and logs
are preserved in the ignored `target/validation-583/commands.json`,
`results.json`, `independent.log` and individual check logs. All 66 validation
commands passed: workspace all-target tests/build/strict Clippy, doctests,
strict docs, release build, each separated showcase and Python suite, the
compatible feature suites, optional Bevy/gamepad and bitmap configurations,
and Wasm build/strict Clippy. The five public Carousel integration tests pass,
including stable action identity, replacement/removal, disabled navigation
with independent item actions, small terminals and safe host reentry.
Final source verification repeats `cargo test --locked "${workspace[@]}"
--all-targets`, format, diff and Python syntax checks. Exact final arguments
and results are in `target/validation-583/final-results.json`; this also checks
every added file with `git diff --no-index --check /dev/null <file>` (a clean
added-file diff returns 1 with no diagnostic output).
Existing Cargo manifest warnings are distinct from the strict Rust/Clippy
diagnostics. WGPU all-features is compile-only: the separate GPU acceptance
suite is not executed by that command. No public writes, commits, pushes or
private refs were made.
