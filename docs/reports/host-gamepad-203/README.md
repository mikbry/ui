# Host gilrs event dispatch coverage (#203)

This follow-up covers the production boundary between `Gilrs::next_event`
and the existing shared navigation intents in `examples/host-embed-wgpu`.
The host event loop now calls `handle_gamepad_event`; tests send synthetic
gilrs `EventType` values through that same method. Library crates,
dependencies, lockfile, component catalogue, accessibility and native
windowing are unchanged. This advances the existing
[public #203](https://github.com/mikbry/ui/issues/203), which remains open.

The earlier [#760](https://github.com/mikbry/ui/pull/760) Field Guide route
coverage and [#779](https://github.com/mikbry/ui/pull/779) keyboard-request
coverage begin downstream of this event match. The new tests cover pressed
buttons versus repeat/release/value events, unbound buttons and axes,
LeftStickY orientation and hysteresis, per-device isolation, disconnect/
reconnect and blur cleanup. IDs use gilrs' public numeric conversion; native
codes come from `Button::to_nec` and are opaque to the logical bindings.
No device, unsafe constructor or serialization feature is needed.

The representative journey uses the existing Field Guide at 1280×800.
Start/D-pad/South enter it; neutral/down stick events reveal row 14 beyond
one page; South opens detail; East and focused South restore the selected
row and scroll. Existing scene assertions check focus, labels, clipping and
viewport bounds. The journey also checks composed-overlay ownership,
blur/refocus, stick re-arm and quit cancel/confirm. It does not add screens,
reimplement the broad intent tour or integrate an OS keyboard.

## Offscreen execution

Executed on 2026-12-13 with Rust 1.100.1, macOS 15.7.3 arm64, Apple M4 Max,
Metal, locked dependencies and an RGBA8 sRGB offscreen target at 1280×800.
Both Slug and bitmap paths passed the same gilrs-event journey through the
real `EmbeddedRenderer`. The optional tests were explicitly executed using
`--ignored`, not merely compiled.

| Checkpoint | Focus pixels differing from the focus-removed scene, each text path |
| --- | ---: |
| Initial list | 18,392 |
| Scrolled list | 18,392 |
| Detail Back | 18,968 |
| East/cancel restored list | 18,392 |
| Confirmed Back restored list | 18,392 |
| Refocused list | 18,392 |

All focus differences stayed inside the selected control. The three
restored list frames matched the scrolled frame byte for byte in each text
path. These are offscreen pixels from synthetic gilrs events, not physical
controller or window-presentation evidence. No readability, latency or
performance claim is made.

## Hardware acceptance is blocked

The explicitly executed gilrs inventory reported **zero connected
controllers** in both runs, with `physical_input_exercised=false`.
**Physical controller testing is blocked.** Synthetic reconnect/multi-device
events verify host state policy only. Actual bindings, drift, held buttons,
physical reconnect, device coexistence, focus/resume and handheld operation
still need a controller session. OS/platform keyboard acceptance and all-P0
screen acceptance also remain open under #203.

## Locked validation

All 102 commands in the [historical run](../measurement-history.md) returned exit status zero.
Formatting and diff whitespace checks passed.

Workspace all-target tests passed: 3,437 passed, zero failed, five ignored.
Separate workspace doctests passed: eleven passed, zero failed, eight ignored.
The macOS aggregate excludes the three mutually exclusive backend showcases
and `mikui-py`; each has separate coverage below. Workspace all-target build
and strict Clippy (`-- -D warnings`) also passed.

| Separate configuration | Executed result |
| --- | --- |
| Host game + both probe features, default Slug | Main binary: 70 passed, six ignored; input-coordinate helper: one passed; all-target build/strict Clippy passed |
| Host game + both probe features, bitmap | Main binary: 69 passed, five ignored; input-coordinate helper: one passed; all-target build/strict Clippy passed |
| Host `gilrs_ -- --ignored`, each text path | Two passed each: inventory and actual offscreen event journey |
| Console, web, native showcases separately; native bitmap separately | Tests/build/strict all-target Clippy passed |
| Python 3.14, `--no-default-features --features parity-test,console` | Interpreter-linked tests/build/strict all-target Clippy passed |
| Core, runtime, text, web, console, vector2d, vector2d-wgpu, compatible all-features per package | Tests/build/strict all-target Clippy passed |
| C web/console separately; bridge no backend/web/console/WGPU/WGPU+Slug separately | Tests/build/strict all-target Clippy passed |
| WGPU bitmap; web `webgpu` | Tests/build/strict all-target Clippy passed |
| WGPU all-features | All-target test compilation passed with `--no-run`; Vulkan-specific GPU acceptance was not executed on Metal |
| Atoms, text, vector examples, Slug and bitmap separately | Tests/build/strict all-target Clippy passed |
| `gamepad-scroll --features game` | Tests/build/strict all-target Clippy passed |
| `host-embed-bevy --features bevy` | 49 tests passed; all-target build/strict Clippy passed |

Web package tests here use the native arm64 target; this is not browser/WASM
runtime acceptance. Existing Cargo unused-dependency manifest warnings remain;
strict Rust/Clippy diagnostics passed. The previously ignored collection,
keyboard and timing-profile GPU tests were not re-executed for this change;
the new event-boundary GPU journey was executed in both text paths.

## Reproduction

The focused commands and build settings are in
[NAVIGATION.md](../../../examples/host-embed-wgpu/NAVIGATION.md#gilrs-event-boundary-follow-up-203).
The existing optional `game` and `resolution-probe` features supply all
required dependencies. All builds use one checkout-local target, two jobs,
zero dev/test/release debug information and disabled incremental compilation.
Builds run sequentially; no other checkout's artifacts are removed.
