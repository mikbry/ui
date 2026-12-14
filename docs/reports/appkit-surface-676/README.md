# AppKit first-frame evidence (#676)

Recorded 2026-12-12 from base `26614e61`, after #710/#718/#730, on Apple
Silicon (Apple M4 Max), macOS 15.7.3 (24G419), Command Line Tools SDK 26.2,
rustup stable Rust 1.100.1, locked WGPU 30.0.1. The
[standalone probe at #747](https://github.com/mikbry/ui/blob/59421ca297bc0cc5a942fdaa1542d48b732b2194/examples/appkit-surface-probe/README.md) creates
a thin-FFI-owned native host window, attaches a child surface, presents one
frame per attachment and repeats three times.

| Check | Observed result |
| --- | --- |
| Native arm64 interactive execution | Three first frames submitted, presented and GPU-complete; three surface releases, child detaches and host-state preservation assertions passed |
| Live dimensions | Logical 513 × 317, measured backing 513 × 317, scale 1; layer drawable size and acquired texture extent both 513 × 317 |
| Visual presentation | Window-only captures inspected for teal, blue and rose; native titlebar and content visible |
| Retina requirement | Failed explicitly: both available screens reported scale 1. No live Retina or cross-display scale-transition claim |
| Intel architecture | Final x86_64 executable built and passed strict all-target Clippy; all three first-frame/teardown cycles passed under Rosetta |
| Rosetta identification | `arch -x86_64 /usr/sbin/sysctl -in sysctl.proc_translated` returned `1` on this arm64 host |
| Physical Intel / older macOS | Unavailable; neither was tested |
| Native FFI isolation | `src/appkit.rs` compiled as a standard-library-only module with `rustc --emit=metadata -D warnings` on both macOS architectures |
| Dependency boundary | Both normal/build trees for `mikui-native` contain only that crate. The probe's binding paths are WGPU/Metal-side (`wgpu-hal`, `raw-window-metal`, platform framework bindings, `objc2` 0.6.4); no windowing binding path was added |

## Reproduce the fixed-size run

The [current probe](../../../examples/appkit-surface-probe/README.md) also
exercises resize. The [original captures and transcripts](https://github.com/mikbry/ui/tree/59421ca297bc0cc5a942fdaa1542d48b732b2194/docs/reports/appkit-surface-676)
belong to the public #747 source and lockfile. Start at the repository root
in a foreground macOS session with Metal, Rosetta and a Rust toolchain
with both Darwin targets.
Keep the same shell for the following commands. Each run gets a fresh
directory under ignored `target/676-surface/`.

```sh
rev=59421ca297bc0cc5a942fdaa1542d48b732b2194
mkdir -p target/676-surface
out=$(mktemp -d "$PWD/target/676-surface/run.XXXXXX")
(
  set -eo pipefail
  git archive "$rev" | tar -x -C "${out:?}"
  cd "$out"
  export CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR="$out/target"
  cargo run --locked -p appkit-surface-probe -- --interactive
  cargo build --locked -p appkit-surface-probe --target x86_64-apple-darwin
  cargo clippy --locked -p appkit-surface-probe --target x86_64-apple-darwin --all-targets -- -D warnings
  arch -x86_64 target/x86_64-apple-darwin/debug/appkit-surface-probe --smoke
  cargo run --locked -p appkit-surface-probe -- --interactive --require-retina
)
```

Expect one `submitted=1 presented=1 GPU-complete` line and one teardown
per round (0, 1, 2). The final command checks the Retina requirement.
It failed on both available 1× displays.

For fresh window-only captures, rerun the pinned interactive binary.
Each color stays visible for five seconds. The loop uses the window
number printed by this invocation. Inspect the resulting PNGs for the
titlebar and solid fill. An unavailable drawable leaves presentation unverified.

```sh
(
  set -eo pipefail
  cd "${out:?run the pinned build first}"
  window=
  target/debug/appkit-surface-probe --interactive | tee arm64-live.log |
  while IFS= read -r line; do
    case "$line" in
      "surface_probe host windowNumber="*) window=${line##*=}; continue ;;
      "surface_probe round 0:"*"GPU-complete") color=teal ;;
      "surface_probe round 1:"*"GPU-complete") color=blue ;;
      "surface_probe round 2:"*"GPU-complete") color=rose ;;
      *) continue ;;
    esac
    sleep 1
    screencapture -x -o -l"${window:?missing probe window number}" "arm64-$color.png"
  done
)
```

This verifies a fixed-size first frame in this standalone host. It does not
verify arbitrary external host-loop coexistence, live resize/redraw,
minimize/restore, display transitions, native input/text or production
migration. Production routing and shared renderer code were not changed.

## Local regression validation

Locked offline checks passed with two Cargo jobs, incremental compilation
disabled and dev/test debug output disabled. The workspace aggregate used
`--workspace --exclude console-showcase --exclude web-showcase --exclude
native-showcase --exclude mikui-py`; those four packages were then checked
separately.

- Workspace `cargo test --all-targets`: 3,262 ordinary tests passed, zero
  failed, one existing profiling test ignored, plus the harness-free native
  executables. No profiling acceptance path was enabled or run.
- Workspace doctests: 10 passed, eight existing ignores. All-target builds,
  strict all-target Clippy (`-D warnings`), strict no-dependency rustdoc and
  formatting passed.
- Console, web and native showcases and Python default mode each passed
  all-target tests/builds/strict Clippy. Python's existing interpreter-linked
  tests also passed with `--no-default-features --features parity-test,console`.
- Core, runtime, text, web, console, vector2d and vector2d-wgpu passed
  per-package all-features tests/builds/strict Clippy. WGPU's bitmap mode
  passed tests/builds/strict Clippy; its all-features test targets compiled
  with `--no-run`. The bridge passed web/console/WGPU/no-backend combinations;
  C passed web/console combinations, each with tests/builds/strict Clippy.
  The host WGPU example also passed its no-default-features combination.
- Intel `mikui-native --all-targets` tests passed under Rosetta, including
  the existing window/input and actual run-loop wake/idle probes. The new
  probe cross-checked on Linux and Wasm; these compile its unsupported-platform
  entry point and do not establish native or browser execution there.
- Both macOS native-module metadata compilations and the new Intel probe's
  final build/strict Clippy passed. Dependency trees were inspected on both
  macOS targets. Diff whitespace checks passed; existing manifest unused
  dependency warnings were retained.

Full workspace execution was arm64. Intel evidence is limited to the
explicitly listed probe/native-crate checks under translation.
