# Owned AppKit input integration validation (#676, after #755)

The [isolated example and main-thread test](../../../crates/wgpu/examples/appkit_input_probe/README.md)
connect the existing owned window probe's snapshot decoder to the existing
host `InputRouter`. Three hidden windows exercise primary pointer position,
button/capture, physical key down/repeat/up, Shift/Command snapshots, Tab and
Escape ownership, synthetic focus loss and disposal. Pointer/focus outcomes
match normal host `WindowEvent` routing; keyboard outcomes match the existing
typed physical-key adapter and neutral router methods. Explicit assertions
also require each verdict, click, arm, hover and traversal target.

Focus loss preserves the router's existing key ownership and text-focus
semantics while cancelling pointer arming/capture. Disposal cancels and drops
the entire router with pointer/key state held, rejects queued snapshots and
is idempotent. Snapshots contain owned Rust values, and no native event is
posted or dispatched. Native windows are closed/released after router disposal.
The fixture does not install callbacks, replace content views/delegates/menus,
activate windows, drive other applications or alter display state.

No production adapter, renderer, dependency, feature or lockfile change is
included. The WGPU-crate host proof uses its existing dependencies, including
its current winit/WGPU paths. The shared native window/input implementation
continues to use only the standard library and handwritten typed FFI.

## Native and architecture results

Recorded 2026-12-12 from base `e303ace954e69d2cc73d4730fddea4f8bb6cb244`,
on Apple M4 Max, arm64 macOS 15.7.3 (24G419), Command Line
Tools SDK 26.2 / Apple Clang 17.0.0, rustup stable Rust 1.100.1.

| Check | arm64 | x86_64 under Rosetta |
| --- | --- | --- |
| Input example: three complete owned window/router lifetimes | Passed, actual scale 1 | Passed, actual scale 1 |
| Process-main-thread input integration test | Passed, including workspace and bitmap feature legs | Passed targeted translated execution |
| Input example/test strict Clippy | Passed in workspace all-target Clippy | Passed targeted Clippy |
| Native all-target build/strict Clippy | Passed | Passed |
| Handwritten std-only FFI and generated audit metadata compilation | Passed | Passed |
| Owned surface smoke attempt | Blocked before first drawable: `Occluded` | Blocked before first drawable: `Occluded` |

Input transcripts: [arm64](arm64-input.txt) and [Rosetta](rosetta-input.txt).
The explicit Rosetta check returned `sysctl.proc_translated = 1`. All input
assertions and all three lifetimes ran on both architectures; no Intel ABI
path was skipped. This is translated execution, not physical Intel acceptance.

The [arm64](arm64-surface-blocked.txt) and
[Rosetta](rosetta-surface-blocked.txt) surface retries both selected the real
Apple M4 Max Metal adapter. At the initial acquisition, logical and backing
bounds were 513 × 317, measured scale was 1, configured/layer drawable extent
was 513 × 317, layer contents scale was 1 and `inLiveResize` was false.
`Occluded` prevented acquiring any texture. No completed frame, resize
presentation, visibility or physical-input acceptance is counted as passing.
The owned windows closed/released during failure teardown.

Both available screens reported scale 1 with 1920 × 1055 visible frames.
The [Retina-required run](retina-unavailable.txt) failed explicitly with
`Retina backing required`. No display state or synthetic scale was used.
Retina input-coordinate accuracy, cross-display changes and visual resize
acceptance remain blocked by the available session/hardware. Physical
keyboard/mouse and actual focus delivery were not attempted. The native-object
and explicitly synthetic transitions above remain valid integration evidence
without being promoted to those physical checks.

## ABI audit

The new selectors were checked against the installed public `NSView.h`:

| Selector | Handwritten ABI on arm64 | Handwritten ABI on x86_64 |
| --- | --- | --- |
| `convertPoint:fromView:` | `Point(Id, Sel, Point, Id)` via ordinary `objc_msgSend` | Same; 16-byte point uses ordinary return |
| `isFlipped` | `bool(Id, Sel)` | `i8(Id, Sel)` |
| Existing `bounds`, `contentLayoutRect`, `convertRectToBacking:` | 32-byte rectangle via ordinary return | Explicit result pointer through `objc_msgSend_stret` |

`CGFloat` is `f64`; point/size are 16 bytes, rectangle is 32 bytes, all with
alignment 8. `NSInteger`/`NSUInteger` are signed/unsigned native 64-bit words.
Existing event constructors retain `u16` key code, `f32` mouse pressure,
`f64` timestamp and architecture-specific `BOOL` repeat state. Only fixed C
function signatures are called; no variadic messages or new callbacks exist.
Physical key constants 0/13/48/53 and Shift code 56 were checked against the
SDK's public HIToolbox `Events.h`. Modifier masks follow `NSEvent.h`.

The existing opt-in header audit tool independently extracts
[22 selected SDK methods](ffi-methods.json) for both architectures: its original 16 plus view point conversion,
view flipping and event modifier/repeat/type/window getters. Generated aliases
are audit artifacts only; the runtime never imports generated bindings.
The [phase record](validation.txt) records fixture/SDK tests, repeated generation,
metadata compilation and architecture builds. Native normal/build dependency
trees on both macOS targets contain only `mikui-native`, with no `objc2`.
The [additional-signature audit](abi-audit.txt) checks all six additional
method signatures against the handwritten types, including point layout and
both `BOOL` spellings. Repeated generation, including the checked-in selection,
produced identical bytes. Generated aliases and the full handwritten native
window module separately compiled with warnings denied on both macOS targets.
Unsupported example entry points also compiled independently for Linux and
Wasm; these are compile checks, not native or browser execution.

```sh
python3 crates/native/tools/ffi/generate.py \
  --allowlist docs/reports/appkit-input-676/ffi-methods.json --out target/input-abi
```

## Scope and remaining acceptance

This advances a bounded input part of #676 without completing G2–G5 or
changing a backend. It establishes native-object decoding and synthetic host
routing, not physical OS input, first-responder delivery, actual focus-loss
notifications, attached host loops, general queued-event generation fencing,
text sessions or IME. It does not expand the text-input implementation.
Snapshots stay with their fixture attachment and are not retargeted to a
replacement router.

Physical Intel hardware, older macOS, Retina/cross-display input and physical
keyboard/mouse/focus acceptance remain pending. Rosetta execution is translated
architecture evidence on Apple Silicon. The existing surface probe is retried
only against its own window, and its presentation result is recorded separately;
a drawable failure cannot invalidate or promote the synthetic routing result.

## Reproduction and regression scope

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
cargo test --locked -p mikui-wgpu --test macos_appkit_input_probe
cargo run --locked -p mikui-wgpu --example appkit_input_probe
cargo build --locked -p mikui-wgpu --example appkit_input_probe --target x86_64-apple-darwin
arch -x86_64 target/x86_64-apple-darwin/debug/examples/appkit_input_probe
```

The full [phase record](validation.txt) lists the locked offline commands.
All regression phases passed: workspace all-target tests/build/strict Clippy,
doctests and strict no-dependency rustdoc; all three separated showcases and
Python default tests/build/strict Clippy; Python interpreter-linked parity;
the recorded per-package all-features and compatible backend/bitmap/Slug
feature tests; WGPU bitmap strict Clippy; both-architecture native checks;
FFI fixture/SDK tests, metadata generation/compilation; formatting and diff
whitespace checks. Existing ignored tests/doctests retain their annotations.

The workspace aggregate excludes `console-showcase`, `web-showcase`,
`native-showcase` and `mikui-py`; each showcase and Python are checked separately
to preserve backend and Python linkage constraints. Compatible feature legs
run separately rather than unifying incompatible primary backends. WGPU's
Vulkan GPU-test feature is compiled without execution; these checks do not
claim GPU-test or browser runtime acceptance.

Validation uses an isolated worktree target, two Cargo jobs, disabled debug
output/incremental compilation, installed SDK/linker selection and a process-local
Git ignore override. No shared caches or global configuration are changed.
Existing manifest unused-dependency warnings remain visible. No commits or
remote mutations are made.
