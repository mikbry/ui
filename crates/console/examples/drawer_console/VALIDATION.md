# Local validation

The Cargo matrix finished with **132 of 133 checks passing**: 111 initial
native checks, 12 final/native acceptance checks and ten separate WASM checks.
The only failure is the existing WGPU all-feature Clippy error described below.
The final workspace and all-feature Console tests/build/strict Clippy reruns
all pass, as does the workspace release build. Commands/results are recorded
in `results.json`, `results-final.json` and `results-wasm.json` under the scoped
artifact directory.

Validation uses macOS/Apple Silicon, Rust/Clippy 1.100.1 and Python 3.14.3.
Cargo commands are locked, serialized, limited to two build jobs, with
incremental compilation and dev/test/release debug symbols disabled. Artifacts,
per-command logs and machine-readable command/results are scoped to the ignored
`target/drawer-console/` directory. No dependency or lockfile changes are needed.

Strict Clippy retains `-D warnings`. Local ignored configuration sets
`msrv = "1.87"`, matching the workspace manifest; no source lint allowance or
shared renderer fix is part of this change. The three backend-pinned showcases
run separately because the bridge permits one primary backend per invocation.
The macOS workspace aggregate excludes `mikui-py`; Python default and linked
parity/Console suites run separately with Python 3.14.

The aggregate invocation shape is:

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target/drawer-console/native"
mkdir -p target/drawer-console/config
printf 'msrv = "1.87"\n' > target/drawer-console/config/clippy.toml
export CLIPPY_CONF_DIR="$PWD/target/drawer-console/config"
aggregate=(--workspace --exclude console-showcase --exclude web-showcase \
  --exclude native-showcase --exclude mikui-py)
cargo test --locked "${aggregate[@]}" --all-targets
cargo build --locked "${aggregate[@]}" --all-targets
cargo clippy --locked "${aggregate[@]}" --all-targets -- -D warnings
cargo test --locked "${aggregate[@]}" --doc
RUSTDOCFLAGS="-D warnings" cargo doc --locked "${aggregate[@]}" --no-deps
```

Package/feature rows use tests, build and strict Clippy with `--all-targets`
and `--locked` in separate invocations:

| Suite | Configuration |
| --- | --- |
| Showcases | Console, web, native; native bitmap separately |
| Shared/backend crates | Core, runtime, text, web, Console, vector, vector-WGPU; each `--all-features` |
| WGPU | Default and bitmap; all-feature tests compiled with `--no-run` |
| C | Console and web backends separately, without defaults |
| Bridge | No defaults; separately Console, web, WGPU, WGPU+Slug |
| Python | Default extension; separate linked `parity-test,console` without defaults |
| Host integrations | Gamepad `game`; Bevy `bevy` |
| Host examples | Atoms, text, vector showcase, WGPU embedding and native Dropdown; Slug and bitmap separately |
| Date Picker native | Separate Slug/bitmap acceptance-feature tests/build/strict Clippy |

All ten Drawer Rust regressions pass (seven adapter and three example tests).
They cover actual openers, disabled/stale generational controls, explicit versus
ordinary activation, empty fallback, cursor repair, modifier/repeat/release
handling and dismissal tails across close/reopen, shared Dialog coverage and
parent anchor invalidation, resize/unmount/recovery, blur, action reentry,
four-edge geometry, Unicode/control sanitization, tiny/fractional/maximum
cell bounds, pure paint and write failure propagation. Workspace formatting,
Python syntax, tracked/new-file whitespace and private-path checks also pass.

WASM build and strict Clippy pass separately for WGPU bitmap, web WebGPU,
text shaping, web showcase and DOM Sheet. Library configurations use `--lib`;
the two examples build their binaries. All use `wasm32-unknown-unknown`, a
separate scoped target directory and consistently selected rustup stable
1.100.1 compiler/rustdoc/Clippy binaries. This is compilation evidence; no
browser runtime or GPU-feature execution is inferred.

The additional WGPU all-feature strict Clippy check reproduces three existing
`dead_code` errors: `build_ui_pipeline` (`render/mod.rs:3458`),
`build_image_pipeline` (`render/image.rs:211`) and `build_shadow_pipeline`
(`render/shadow.rs:286`). These unchanged renderer helpers and the failure
were already recorded by the prior Console Toast/Date Picker validations.
Default/workspace and bitmap strict Clippy pass. GPU-feature execution is not
claimed by all-feature compilation.

## Trusted terminal status

Two macOS arm64 host runs passed all seven scenarios using the final
frozen binary. The harness exercised trusted keyboard input on all four
drawer edges, disabled and empty panels, programmatic focus, nested and
reentered lifetimes, resize, blur and forced-error cleanup. Both runs
verified original termios, cursor, focus reporting and alternate-screen
restoration. The same terminal was reused after cleanup to detect leaked
state.

The exact executable SHA-256 was
`d2fa49320ead49b21e98f4e30a4b184b482d40934f0323393125f70591854a7e`.
The coding sandbox denied PTY allocation, so both accepted runs used the
host directly. The [README's PTY command](README.md#verification) recreates
the local transcripts and checksums.

The work is isolated from parallel generic Dialog and retained Checkbox work:
their modules, tests, shared focus helpers and retained layout are unchanged.
Only the additive module and example registrations touch existing shared files.
