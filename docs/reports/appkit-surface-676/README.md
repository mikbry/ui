# AppKit first-frame evidence (#676)

Recorded 2026-12-12 from base `26614e61`, after #710/#718/#730, on Apple
Silicon (Apple M4 Max), macOS 15.7.3 (24G419), Command Line Tools SDK 26.2,
rustup stable Rust 1.100.1, locked WGPU 30.0.1. The
[standalone probe](../../../examples/appkit-surface-probe/README.md) creates
a thin-FFI-owned native host window, attaches a child surface, presents one
frame per attachment and repeats three times.

| Check | Observed result |
| --- | --- |
| Native arm64 interactive execution | Three first frames submitted, presented and GPU-complete; three surface releases, child detaches and host-state preservation assertions passed |
| Live dimensions | Logical 513 × 317, measured backing 513 × 317, scale 1; layer drawable size and acquired texture extent both 513 × 317 |
| Visual presentation | Window-only captures inspected for all three colors below; native titlebar and content visible |
| Retina requirement | Failed explicitly: both available screens reported scale 1. No live Retina or cross-display scale-transition claim |
| Intel architecture | Final x86_64 executable built and passed strict all-target Clippy; all three first-frame/teardown cycles passed under Rosetta |
| Rosetta identification | `arch -x86_64 /usr/sbin/sysctl -in sysctl.proc_translated` returned `1` on this arm64 host |
| Physical Intel / older macOS | Unavailable; neither was tested |
| Native FFI isolation | `src/appkit.rs` compiled as a standard-library-only module with `rustc --emit=metadata -D warnings` on both macOS architectures |
| Dependency boundary | Both normal/build trees for `mikui-native` contain only that crate. The probe's binding paths are WGPU/Metal-side (`wgpu-hal`, `raw-window-metal`, platform framework bindings, `objc2` 0.6.4); no windowing binding path was added |

Commands for the live results:

```sh
cargo run --locked -p appkit-surface-probe -- --interactive
cargo run --locked -p appkit-surface-probe -- --interactive --require-retina
cargo build --locked -p appkit-surface-probe --target x86_64-apple-darwin
cargo clippy --locked -p appkit-surface-probe --target x86_64-apple-darwin --all-targets -- -D warnings
arch -x86_64 target/x86_64-apple-darwin/debug/appkit-surface-probe --smoke
```

The second command is the intentional failed Retina requirement, preserved
in [its transcript](retina-unavailable.txt). The successful
[arm64 transcript](arm64-live.txt) and [Rosetta transcript](intel-rosetta.txt)
record the actual metrics and each teardown cycle. The capture tool was
invoked with only the probe's native window number; these images contain
the probe window, without the desktop or other applications.

| Attachment 0 | Attachment 1 | Attachment 2 |
| --- | --- | --- |
| ![Teal first frame](arm64-teal.png) | ![Blue first frame](arm64-blue.png) | ![Rose first frame](arm64-rose.png) |

This verifies a fixed-size first frame in this standalone host. It does not
verify arbitrary external host-loop coexistence, live resize/redraw,
minimize/restore, display transitions, native input/text or production
migration. Production routing and shared renderer code were not changed.

## Local regression validation

Locked offline checks passed with two Cargo jobs, incremental compilation
disabled and dev/test debug output disabled. The workspace aggregate used
`--workspace --exclude console-showcase --exclude web-showcase --exclude
native-showcase --exclude mikui-py`; those four packages were then checked
separately. Full phase results are in [validation.txt](validation.txt).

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
