# Local validation

The validation used base `7d6b353f` (native Date Picker, #808) on December 13, 2026.
The recipe, its registration, tests and documentation are scoped to Console.

Validation used macOS/Apple Silicon with Rust 1.100.1 and Python 3.14.3.
Cargo output is scoped to the ignored `target/date-picker-console/`.
All heavy phases run serially, with two build jobs, incremental compilation
disabled and dev/test/release debug symbols disabled. Backend-pinned showcases
and incompatible feature suites use separate invocations. Machine-readable
commands/results and individual logs are retained there.
The serialized native matrix completed 110 checks (109 pass, one existing
WGPU Clippy failure below). All ten separate WASM checks pass. The final
example executable is `target/date-picker-console/native/debug/examples/date_picker`.

Strict Clippy retains `-D warnings`. An ignored local `clippy.toml` sets
`msrv = "1.87"`, matching the workspace manifest; no source lint allowance
was added. The workspace aggregate excludes `console-showcase`,
`web-showcase`, `native-showcase` (the bridge's one-backend invariant) and
`mikui-py` (the established macOS split). Each is checked separately.

The aggregate commands, under the environment in the README, are:

```sh
mkdir -p target/date-picker-console/config
printf 'msrv = "1.87"\n' > target/date-picker-console/config/clippy.toml
export CLIPPY_CONF_DIR="$PWD/target/date-picker-console/config"
aggregate=(--workspace --exclude console-showcase --exclude web-showcase \
  --exclude native-showcase --exclude mikui-py)
cargo test --locked "${aggregate[@]}" --all-targets
cargo build --locked "${aggregate[@]}" --all-targets
cargo clippy --locked "${aggregate[@]}" --all-targets -- -D warnings
cargo test --locked "${aggregate[@]}" --doc
RUSTDOCFLAGS="-D warnings" cargo doc --locked "${aggregate[@]}" --no-deps
```

Native package/feature rows run `cargo test`, `cargo build` and `cargo clippy` with
`--locked --all-targets` independently; Clippy adds `-- -D warnings`.
The interpreter-linked Python row uses `PYO3_PYTHON=python3.14` and
`--no-default-features --features parity-test,console`. GPU-feature tests
are compile-only (`--no-run`); no GPU execution is claimed.

Passing coverage:

| Suite | Separate configuration |
| --- | --- |
| Workspace | All-target tests/build/strict Clippy; doctests; strict rustdoc |
| Showcases | Console, web, native; native bitmap (`--no-default-features --features wgpu`) |
| Shared/backend crates | Core, runtime, text, web, Console, vector, vector-WGPU, each `--all-features` |
| WGPU bitmap | `--no-default-features` |
| C | Console and web, each `--no-default-features --features BACKEND` |
| Bridge | No defaults; separately console, web, wgpu, and wgpu+slug |
| Python | Default extension configuration; separate linked parity/console |
| Prior Date Picker native | Slug and bitmap, each with `--features acceptance` |
| Host integrations | Gamepad `--features game`; Bevy `--features bevy` |
| Host examples | Atoms, text, vector showcase and host-WGPU embedding, Slug and bitmap separately |
| Release | Locked workspace release build with the same four aggregate exclusions |
| WASM | Build/strict Clippy only: WGPU bitmap, web WebGPU, text shaping, web showcase and DOM Date Picker |

WASM uses its own `target/date-picker-console/wasm/` and the installed
`wasm32-unknown-unknown` target. Library rows use `--lib` and respectively
`--no-default-features`, `--features webgpu` and `--features opentype-shaping`.
Both showcase/recipe rows build their default binaries. This is compilation
evidence; browser execution is not claimed for this Console change.

Exact command records are in `results-current.json` and `results-wasm.json`;
The local evidence under `target/date-picker-console/` records source and
binary hashes and preserves the initial sandbox PTY allocation failure.
The later unrestricted terminal runs are recorded below.

All ten Date Picker Rust regressions pass. They cover opener/disabled/viewport
guards, shared leap/month/range navigation, rejected date selection, actual
prior focus including None, already-open refresh, same-value dismissal,
enabled traversal and Clear, deferred callback reentry, outside terminal
focus loss/gain, repeat/release/modifier rejection, covered input/cleanup,
independent owners, disabled structural range repair, resize suspension,
pure painting and cursor/cell bounds through zero, tiny, minimum and maximum
terminal sizes. Python syntax, formatting and whitespace checks pass.

The additional strict WGPU all-feature Clippy check fails on three existing
`dead_code` errors: `build_ui_pipeline` (`render/mod.rs:3458`),
`build_image_pipeline` (`render/image.rs:211`) and `build_shadow_pipeline`
(`render/shadow.rs:286`). The default/workspace and bitmap checks pass.
Those renderer sources are unchanged; no suppression or unrelated fix was
introduced. The all-feature test compilation passes.

## Terminal acceptance status

All four scenarios passed twice in an unrestricted macOS PTY using the
final executable and harness. The runs covered date navigation/selection,
Tab and Clear, focus loss and reentry, resize, idle output, and exact
termios and cursor restoration after both normal and error exits. Source
and binary hashes matched before and after the runs.

Reproduce from the worktree:

```sh
export CARGO_TARGET_DIR="$PWD/target/date-picker-console/native"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
cargo build --locked -p mikui-console --example date_picker
python3 crates/console/tests/date_picker_pty.py \
  "$CARGO_TARGET_DIR/debug/examples/date_picker" target/date-picker-console/pty-host
"$CARGO_TARGET_DIR/debug/examples/date_picker"
```

Run the last command in an interactive terminal for physical-key controls.
Use Tab, Down, Right, PageDown, Enter, Space, Escape and both Tab directions;
resize below 43x16 and back, leave/reenter terminal focus, then exit with Q.
The automated fixture also runs the deliberate error-exit control and reuses
the same PTY after normal/error teardown. It checks actual raw-mode entry,
exact original termios on exit, cursor/focus-reporting/alternate-screen escape
restoration, idle silence and live cursor coordinates.
