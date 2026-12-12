# Controller navigation scope (#203)

Audit base: `ad94f9b1`. This is a bounded implementation toward the existing
[public #203](https://github.com/mikbry/ui/issues/203), which remains open.
Its December 10 architecture comments require host-owned hardware input and a
consumed/ignored delegate contract shared with keyboard and automation.

## Existing contracts

- `mikui-core::headless::MenuList` owns initial enabled selection, sequential
  ordering, wrapping, disabled-item skipping and confirm callbacks. Shared
  `Key::is_activation` recognizes Enter and Space. The host menu paints its
  existing selected-row highlight and the Quit focus tooltip.
- `mikui-wgpu::WgpuApp` already has document-order `focus_order`,
  `apply_tab_press`, focus-driven scroll reveal, editable focus synchronization,
  modal restrictions and keyboard activation press/release cancellation. Its
  walker paints the focus ring. These are private app internals, not a public
  controller dispatch API. `InputRouter` separately handles overlay trapping
  and event ownership; translating a controller into arbitrary key events would
  bypass parts of that contract.
- The embedded example owns its scene and input, with no `WgpuApp` or AppTree.
  Its original `game` feature mapped only Start and D-pad Up/Down; Enter-only
  activation was in a separate keyboard handler. Settings were demonstration
  geometry (M toggles mute; volume and quality are static). The composed
  Dropdown/Select/Combobox fixture requires C and Tab.

## Selected implementation

Core now supplies `NavigationIntent::{Next, Previous, Activate, Back}` and
`NavigationDelegate::navigate`, returning the existing `Routed` consumption
verdict. `MenuList` implements the delegate through its existing logical-key
handler; Back is ignored for its enclosing host to handle, and an empty or
all-disabled list has no actionable target. This is a discrete host intent
vocabulary, with a vertical-menu logical-key adapter;
it does not impose spatial navigation, device polling or text editing. A future
general app adapter must reuse the existing focus order and activation rules,
not make a second focus graph.

The host routes controller and keyboard menu actions through one handler.
Start/East use the existing Escape/menu-back behavior, South confirms, and
D-pad Up/Down or left-stick Y step through the active menu. Selection wraps
through the existing `MenuList`. The quit dialog starts on Cancel, supports
Cancel/Quit selection and back, and restores the underlying Quit selection.
Only the active pause/dialog menu paints its selected-row highlight. Confirming
Quit requests exit from the host event loop. The composed overlay takes input
priority when open. Navigation intents while the window is unfocused are ignored.

The host-only stick adapter uses a 0.6 activation threshold and 0.3 neutral
threshold, one step per tilt or reversal, without hold repeat. State is separate
per device and cleared on disconnect/window blur. Only `ButtonPressed` drives
button intents; gilrs repeat/release events do not confirm again. Hardware
discovery and bindings remain in the example's opt-in `game` feature. No new
dependencies, gilrs or objc2 declarations were added to library crates. No WGPU
app changes were made, leaving the IME #693 and windowed collection #690 work
outside this patch.

## Reproduce verification

```sh
cargo test -p host-embed-wgpu --features game --locked
cargo test -p host-embed-wgpu controller_intent_tour_at_handheld_size -- --nocapture
MIKUI_HUD_PROFILE_HANDHELD=1 WGPU_BACKEND=metal \
  cargo test -p host-embed-wgpu profile_embedded_hud_geometry \
  -- --ignored --nocapture --test-threads=1
```

The deterministic tour builds 13 scenes at 1280×800 logical pixels (1×), checks
wrapping, Resume, dialog cancel/back/confirm and focus-loss suppression. Every
open pause/dialog state must paint exactly one selected-row highlight, 36 px
high, wholly within the viewport. All emitted text rectangles must fit the
viewport. Its printed CPU interval includes test assertions and scene building;
it is not a GPU, frame latency or readability measurement. The ignored GPU
profile optionally selects a 1280×800 target with the environment variable
above; its default 1920×1080 behavior is unchanged. See `PROFILING.md` for the
sample definitions and limitations.

## Local measurements

2026-12-12, Apple M4 Max, macOS 15.7.3 arm64, Rust 1.100.1, locked dependencies.
Metal offscreen target and logical scene both 1280×800 at 1×,
`Bgra8UnormSrgb`, timestamp period 1 ns. Default Slug/Lato text. One process,
one cold frame plus 60 warm frames per case. This was the **debug** test profile
with debug information and incremental compilation disabled for disk economy;
do not compare its CPU timings to release budgets. These are single-run smoke
measurements, without isolation from other host activity.

| Scene | Cold UI CPU ms | Warm UI CPU median / p95 ms | Cold HUD GPU ms | Warm HUD GPU median / p95 ms | Peak accounted UI bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Pause + Quit tooltip | 6.461 | 2.1355 / 2.294 | 0.115 | 0.074 / 0.085 | 570,928 |
| Quit dialog (Cancel selected) | 4.800 | 2.223 / 2.372 | 0.117 | 0.102 / 0.115 | 572,576 |

All 122 timestamp pairs advanced; warm GPU maxima were 0.123 / 0.122 ms.
Warm scene-build medians were 0.0095 / 0.010 ms. The host texture adds
4,096,000 bytes outside the UI accounting. The 13-scene CPU navigation tour
passed in 223 µs including its assertions; this single sample is a smoke
measurement, not an input latency benchmark. No presentation or physical
controller latency was measured.

## Code validation

All commands used `--locked` on the native arm64 target. `cargo fmt --all
--check` and `git diff --check` passed. The compatible workspace aggregate
passed tests (3,142 passed, zero failed, one ignored profiling test), build,
doctests and `clippy --all-targets -- -D warnings`. The ignored profile was run
separately as measured above.

Following the repository's backend-unification and macOS Python constraints,
the aggregate excludes `console-showcase`, `web-showcase`, `native-showcase`
and `mikui-py`. Each showcase separately passed native tests, build and strict
Clippy. Python separately passed tests/build/strict Clippy with
`--no-default-features --features parity-test,console`, using Python 3.14.3.
This does not validate the extension-module packaging or a browser/wasm run.
The host separately passed tests/build/strict Clippy both with `--features
game` (55 tests passed, one ignored profile) and `--no-default-features`
(52 tests passed).

Disk settings were `CARGO_INCREMENTAL=0`, `CARGO_PROFILE_DEV_DEBUG=0`,
`CARGO_PROFILE_TEST_DEBUG=0`, `CARGO_BUILD_JOBS=2`; local target artifacts used
about 2.4 GiB. No release rebuild was needed. This environment required the
installed command-line developer toolchain (`DEVELOPER_DIR`, `SDKROOT` and
the Cargo target linker pointing into `/Library/Developer/CommandLineTools`)
and checkout-local config/temp paths because home Git-ignore access and the
selected Xcode toolchain were restricted. Existing Cargo unused-dependency
manifest warnings remain; strict Rust/Clippy diagnostics passed.

## Acceptance still pending

- Physical controller testing: no controller-only hardware session has been
  performed. Check actual bindings, stick orientation/drift, held buttons,
  reconnect, multiple devices, focus loss and resume on representative handheld
  hardware, plus Windows/Linux platform backends.
- Human visual/readability and presentation testing at 1280×800, including
  display scaling, contrast, tooltip occlusion and legible controller prompts.
  CPU geometry checks and offscreen rendering do not establish this.
- Controller access to settings, collections, all P0 application screens and
  entry/cycling of the composed-menu fixture. This patch covers the host's
  pause and quit menus; it does not make the entire example controller-only.
  Directional/spatial movement and general `WgpuApp` delegate integration are
  deferred; Next/Previous currently express sequential menu navigation only.
- Host platform/on-screen keyboard integration. No keyboard service exists in
  this example. Activating an editable control must request a host keyboard,
  retain the target identity across asynchronous completion, commit only to a
  still-live enabled target, handle cancellation/focus loss, and restore visible
  focus. Use the existing text/IME contract; do not turn Activate into inserted
  Enter text. Platform keyboard behavior and actual text entry remain untested.

These gaps keep #203's all-screen, always-visible-focus and text-entry acceptance
criteria pending. The intent type is an extension seam, not a claim that those
criteria are complete.
