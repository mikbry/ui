# AppKit resize/reconfiguration validation (#676, after #747)

The [existing isolated surface probe](../../../examples/appkit-surface-probe/README.md)
now retains one Metal surface/device/queue per attachment across native
small/large content resizes, twelve rapid alternating changes, 25 coalesced
requests and restoration. AppKit autoresizes the rendering child. Only
main-thread observed view/backing metrics configure WGPU; requested sizes
never enter the GPU adapter. The scripted acceptance target is 17 completed
frames/configurations per attachment, repeated three times.

Ownership assertions cover original host content/delegate/menu/policy
identities, exact child order, stable child parent/window/layer identities,
child-frame/host-bounds equality, detach and another native event turn.
Frame-local drawables end before reconfiguration. The scoped surface borrow
keeps the child and host alive; GPU resources end before child removal,
and the owned host window closes/releases last. These checks are present
in the fixture; a blocked initial acquire does not establish that the full
resize/teardown sequence passed.

## Native execution status

Recorded 2026-12-12 from base `860c5001`, Apple M4 Max, arm64 macOS 15.7.3
(24G419), Command Line Tools SDK 26.2, rustup stable Rust 1.100.1, locked
WGPU 30.0.1.

**Native resize/presentation acceptance is blocked.** Both arm64 and
x86_64 under Rosetta select the real Apple M4 Max `Metal` adapter, but
initial drawable acquisition returns `Occluded`. No completed frame or
small/large/rapid resize presentation is counted as passing. A GUI-capable
arm64 retry has the same result. An unchanged copy of #747's first-frame
source also returns `Occluded` at its first acquisition in this session;
its earlier successful captures remain historical evidence only.

| Pre-acquire observation | arm64 | x86_64 under Rosetta |
| --- | --- | --- |
| Adapter/backend | Apple M4 Max / Metal | Apple M4 Max / Metal |
| Actual logical bounds | 513 × 317 | 513 × 317 |
| Actual backing bounds / scale | 513 × 317 / 1 | 513 × 317 / 1 |
| Configured / observed layer drawable | 513 × 317 / 513 × 317 | 513 × 317 / 513 × 317 |
| Acquired texture extent | Unavailable (`Occluded`) | Unavailable (`Occluded`) |
| `inLiveResize` | false | false |

Runtime transcripts: [arm64](arm64-blocked.txt),
[Rosetta](intel-rosetta-blocked.txt),
[unchanged first-frame baseline](first-frame-baseline-blocked.txt), and
[explicit Retina requirement failure](retina-unavailable.txt).

Both available screens report scale 1. `--require-retina` fails explicitly
with `Retina backing required`; no synthetic scale is used. Physical Intel
hardware and older macOS were unavailable. Rosetta identifies itself with
`sysctl.proc_translated = 1`, which is translated architecture execution on
Apple Silicon and does not establish Intel GPU or physical Intel behavior.

The remaining operator step is to unlock the macOS session and keep the
probe window visible, then run:

```sh
cargo run --locked -p appkit-surface-probe -- --smoke
cargo run --locked -p appkit-surface-probe -- --interactive
cargo run --locked -p appkit-surface-probe -- --smoke --require-retina
cargo build --locked -p appkit-surface-probe --target x86_64-apple-darwin
arch -x86_64 target/x86_64-apple-darwin/debug/appkit-surface-probe --smoke
```

Require three rounds with 17 scripted completed frames/configurations each,
matching observed backing/layer/texture extents, followed by ordered GPU
release, child detach and host preservation. Inspect the visible small,
large and restored frames; completion logs alone do not prove visibility or
absence of flicker/stretching. The Retina command needs a real Retina
screen; scale-1 failure is an explicit limitation, not acceptance.

Scripted native `setContentSize:` calls do not prove mouse-driven
live-resize lifecycle callbacks, event-tracking modes, all edges/corners,
zero-size restoration, surface-loss recovery, minimize/restore, fullscreen,
display/backing transitions, external host loops or idle scheduling.
Actual `inLiveResize` is logged without fabricating lifecycle events.

## Dependency and ABI boundary

The FFI module compiles independently with only the standard library on
arm64 and x86_64. The new selector signatures were checked against the
installed public AppKit SDK: `setContentSize:`/`setContentMinSize:` take
NSSize, `setAutoresizingMask:` takes NSUInteger, `frame` returns NSRect,
`superview` returns an object and `inLiveResize` returns BOOL. Intel keeps
`objc_msgSend_stret` for NSRect returns; NSSize arguments use ordinary
dispatch. No callbacks are added.

Both macOS normal/build dependency trees for `mikui-native` contain only
that crate, without `objc2`. The complete surface probe retains WGPU's
renderer-side Metal binding path (`wgpu-hal`, `raw-window-metal`, `objc2`
0.6.4). Native window/input dependencies, production routing and shared
renderer code are unchanged. No general host-resolution or material work
is included.

## Local regression checks

The [phase record](validation.txt) records commands and outcomes. Native
presentation blockers are separate from regression checks. Tests use an
isolated worktree-local build target, one Cargo job, disabled incremental
compilation and dev/test debug output, the installed rustup toolchain and
Command Line Tools linker/SDK. No shared caches were removed and no global configuration was changed.


Passed checks:

- Locked offline workspace all-target tests/build, doctests, strict
  all-target Clippy (`-D warnings`) and strict no-dependency rustdoc.
- Console, web and native showcases separately: all-target tests/builds/
  strict Clippy. Python separately: default all-target tests/build/strict
  Clippy and interpreter-linked `parity-test,console` tests.
- Per-package all-features tests for core, runtime, text, web, console,
  vector2d and vector2d-wgpu. WGPU bitmap tests/strict Clippy and
  all-features test compilation (`--no-run`). Bridge web/console/WGPU,
  WGPU+Slug and no-backend tests; C web/console tests; bitmap/Slug example
  tests and the separate native showcase bitmap test.
- Final probe all-target builds and strict Clippy on arm64 and x86_64,
  including the final pre-acquire diagnostic log. Independent std-only FFI
  metadata compilation on both macOS architectures. Unsupported-platform
  entry points cross-checked on Linux and Wasm; these are compile checks,
  without native or browser runtime acceptance.
- Formatting and diff whitespace checks. Existing manifest unused-dependency
  warnings were retained. Existing ignored tests remained ignored; the
  all-features WGPU leg compiled GPU tests without executing them.

Workspace regression execution was arm64. Intel evidence is limited to the
listed cross-build/Clippy/std-only ABI compilation and the blocked probe
attempt under Rosetta. These checks do not replace the visible native
resize/presentation acceptance still required above. No production routing,
shared renderer or dependency/lockfile change is included.
