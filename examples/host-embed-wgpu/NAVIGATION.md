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
- `mikui-graphics::WgpuApp` already has document-order `focus_order`,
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

## Host settings follow-up after #705

Follow-up base: `d26b539f`, after merged
[public #705](https://github.com/mikbry/ui/pull/705).

The host pause menu now orders Resume, Settings, Quit. Activating Settings
enters the existing settings column with Audio selected. Its retained
`MenuList` uses the same typed `NavigationIntent` delegate as the pause and
quit menus: Up/Down, D-pad Up/Down and left-stick Y step between Audio,
Volume, Quality and Back, wrapping and skipping disabled controls. Enter,
Space or South toggles audio or cycles the selected value. Volume advances
by ten percentage points, clamps at 100%, then wraps to 0%; Quality cycles
Low, Medium and High. These are retained host demonstration values, with no
audio engine or render-quality side effects.

Muting audio disables Volume, labels it as muted and dims its slider.
Activating a disabled selection is ignored even if a caller selects it
explicitly. The existing M shortcut rebuilds availability and repairs focus
to Audio when it disables the focused Volume control. Back, Escape,
Start or East returns to the pause menu with Settings selected. Re-entering
starts on Audio and preserves the values.

Only the active scope paints its focus highlight. The composed-menu fixture
keeps priority over settings, pause and quit, including confirmation/back;
its dismissal restores the underlying highlight without activating a control
below it. Quit confirmation blocks the M shortcut. Window blur blocks both
keyboard and controller actions; focus and values survive refocusing. The
winit event handler calls the tested host key adapter, and the opt-in gilrs
button/stick paths call the same typed-intent handler. Neither path introduces
a shared focus graph or hardware dependency in library crates.

This follow-up changes only this host example and its navigation notes.
Shared parity, `WgpuApp`, input contracts and the #250 backdrop renderer are
outside its scope. The existing solid glass fallback remains in use.

Focused regressions:

```sh
cargo test -p host-embed-wgpu --features game --locked settings_
cargo test -p host-embed-wgpu --no-default-features --locked
```

The settings tours drive the actual winit logical/physical-key adapter and
host gilrs button mapping, plus a stick tilt through the intent handler.
They cover initial focus, wrapping, disabled skipping and activation,
mute-driven focus repair, value cycling/endpoints, Back restoration,
overlay priority and blur suppression. At 1280×800 they check that exactly
one host highlight surrounds the selected settings control and that its
bounds and all text rectangles fit the viewport. The Slug text regression
also includes the Settings scene. The opt-in offscreen GPU profile includes
Settings with Quality selected. None of these checks establishes human
readability, physical controller exercise or presentation latency.

Local hardware availability (2026-12-12): discovery through the host's gilrs
backend reported **zero connected controllers**. No physical input was
exercised, so controller bindings, drift, reconnect and hardware acceptance
remain unverified. Synthetic button/axis tests are software evidence only.

### Follow-up validation (2026-12-12)

Stable Rust 1.100.1, macOS 15.7.3 arm64, locked dependencies. The private
local preflight passed formatting, full compatible workspace tests/doctests,
build, strict Clippy (`--all-targets -- -D warnings`), bitmap-renderer Clippy
and documentation with warnings denied. Tests/doctests including the separate
showcase runs totaled **3,255 passed, zero failed, nine ignored**.

The aggregate excludes the three mutually exclusive primary-backend
showcases and `mikui-py`. Console, web and native showcases each passed
individual tests, build and strict Clippy. Python separately passed embedded
tests, build and strict Clippy with Python 3.14 and
`--no-default-features --features parity-test,console`; this does not validate
extension-module packaging or a browser/wasm target.

The host separately passed tests/build/strict Clippy with `--features game`
(58 passed, one ignored GPU profile) and `--no-default-features` (54 passed).
The three focused `settings_` regressions passed. The ignored Metal
offscreen profile then passed at 1280×800, including 61 Settings frames
with Quality selected, plus pause and quit scenes. This is rendering smoke
evidence, not a performance budget or device acceptance result. Existing
Cargo unused-workspace-dependency manifest warnings remain; Rust/Clippy
diagnostics passed. `git diff --check` passed. No renderer or shared parity
files changed.

## Host collection follow-up after #705 and #736

The pause menu now orders Resume, Settings, Field guide, Quit. Field guide
opens a fixed collection of sixteen sample stones plus a final Back control.
It is a host-owned demonstration data source. South, Enter or Space opens
the selected entry's description and focuses its Back control. East, Start
or Escape returns to the same list row and scroll offset; confirming the
detail Back control does the same. Back from the list returns to pause with
Field guide selected. Reopening retains the list selection and scroll.
Next/Previous wrap through the list and reveal the destination in both
directions. Settings values survive the whole journey.

`FieldGuide` implements the existing `NavigationDelegate` with typed
`NavigationIntent` and `Routed`. Its retained `MenuList` supplies selection,
order, wrapping and activation. The immediate-scene host reuses the shipped
[public #690](https://github.com/mikbry/ui/pull/690) `WindowedRows` range,
extent and overscan geometry, plus WGPU `ScrollState::ensure_visible`,
clipping and scrollbar chrome. It clips the windowed range to the visible
rows. There is no AppTree in this host to reconcile; durable selection
and scroll live in the host, independently of emitted rows. Resize updates
the viewport extent and reveals the selected row.

Only the active collection list or detail control paints the existing focus
highlight. The composed overlay retains input priority and suppresses the
underlying highlight. Dismissing it restores collection focus without
opening an entry or leaving the collection. Window blur blocks keyboard and
controller intents and preserves selection, scroll and settings. The existing
stick thresholds, per-device lifecycle and button event policy remain in use.
The field guide requires no text entry. Gameplay, shared input/focus contracts,
dependencies and the retained-resolution example are unchanged; gilrs remains
an optional example dependency.

The `collection_` regressions drive the typed host handler, actual winit
logical-key adapter and synthetic gilrs button adapter through the same full
journey. They check a unique selected-control highlight, visible selected
labels, clipping and bounded row emission at 1280×800; forward/reverse wrap;
scrolling beyond a full page; detail activation and both Back paths; reentry;
retained settings; composed-overlay priority; blur suppression; and resize.
The Slug text-routing regression includes both the scrolled collection and
detail scenes.

The opt-in `collection_offscreen_focus_and_restore` test uses a real
`EmbeddedRenderer` and GPU readback at 1280×800. It compares each frame to
the same scene with its focus quad removed, requiring visible changed pixels
only inside the selected control. It also compares full list pixels before
and after detail Back, overlay dismissal and blur/refocus. The existing
`resolution-probe` feature supplies optional PNG output; no dependencies were
added. Run both text paths separately:

```sh
export CARGO_TARGET_DIR="$PWD/target" CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
cargo test -p host-embed-wgpu --features game,resolution-probe --locked
cargo test -p host-embed-wgpu --no-default-features \
  --features game,resolution-probe --locked
MIKUI_COLLECTION_CAPTURE_DIR="$CARGO_TARGET_DIR/collection-slug" \
  cargo test -p host-embed-wgpu --features game,resolution-probe --locked \
  collection_offscreen_focus_and_restore -- --ignored --nocapture --test-threads=1
MIKUI_COLLECTION_CAPTURE_DIR="$CARGO_TARGET_DIR/collection-bitmap" \
  cargo test -p host-embed-wgpu --no-default-features \
  --features game,resolution-probe --locked \
  collection_offscreen_focus_and_restore -- --ignored --nocapture --test-threads=1
```

These are software adapter and offscreen rendering checks. Physical controller,
handheld presentation, display scaling and platform keyboard acceptance remain
open in [public #203](https://github.com/mikbry/ui/issues/203).

Validation on 2026-12-12: Rust 1.100.1, macOS arm64, locked dependencies.
The final workspace aggregate passed all-target tests, build, strict Clippy
(`--all-targets -- -D warnings`), doctests and rustdoc with warnings denied.
It included default-mode Python and excluded only the three mutually exclusive
backend showcases. Console, web and native showcases each passed separate
tests/build/strict Clippy; the native bitmap configuration passed too. Python
also passed its separately linked `parity-test,console` tests/build/strict Clippy.

Package-aware all-feature tests passed for core, runtime, text, web, console,
vector2d and vector2d-wgpu. WGPU passed default and bitmap tests, bitmap strict
Clippy and all-feature compilation (the Vulkan-specific GPU suite was not run
on Metal). C and bridge backend splits passed. The gamepad-scroll game feature,
and the atoms, text and vector examples in both Slug and bitmap modes, passed
tests/build/strict Clippy.

Host game + Slug passed 62 tests with two opt-in GPU tests ignored; game + bitmap
passed 61 with one ignored. Both configurations passed build and strict Clippy.
The collection offscreen test was then run explicitly in each configuration and
passed on Apple M4 Max / Metal, producing six 1280×800 captures per text path.
Focus pixels stayed inside the selected control, and restored frames matched
byte for byte. The scrolled Slug/bitmap lists and Slug detail capture were
visually inspected. The unchanged retained-resolution helper passed all sixteen
resize/DPI/UI-scale cases in each text mode. Controller discovery reported zero
connected devices; no physical input was exercised. The existing timing profile
was not used for a performance claim.

All Cargo checks used one worktree-local target, two build jobs, disabled
incremental compilation and zero dev/test/release debug information. Formatting
and diff whitespace checks passed. Existing Cargo unused-dependency manifest
warnings remain; strict Rust/Clippy diagnostics passed. This follow-up adds no
shared library, dependency, lockfile or retained-resolution-helper changes.

## Resize boundary correction for PR #760

The host now requests a 560×420 logical inner-size minimum, enough for the
existing 560×420 pause panel, including the collection viewport and detail
Back control. Window constraints can be ignored by a window manager or an
embedding host. Startup and resize therefore use the actual reported physical
size and DPI. Below the minimum, only the pause overlay is uniformly scaled
into that actual viewport; surface dimensions, the gameplay camera and base
HUD keep their existing coordinates. Layout, scrolling, focus, text and clip
scopes share the same fitted coordinate space. Pointer hover is converted
back into that space. Zero-size minimize reports retain the last valid
geometry, matching the GPU resize path.

This fallback keeps the selected row and detail Back inside smaller render
targets, including 960×160 and 960×200, without relying on the OS honoring the
minimum. Text gets smaller below the supported window minimum; the fallback
is a containment safeguard, not a readability claim at arbitrarily small
sizes. At 1280×800 and other sizes at or above the minimum, no fit transform
is emitted and the original panel geometry is preserved.

`collection_resize_boundaries_preserve_active_list_and_detail_focus` uses
the startup/resize handler's geometry path across nineteen physical-size/DPI
cases and all seventeen list selections. It includes exact/minus-one minimum
boundaries, both reported failures, the old row-rounding and detail-Back
boundaries, 2× DPI, a 1×1 containment case, zero-size reports, forward wrap,
and repeated resizing while detail Back owns focus. It checks unique focus,
selected labels, clipped overscan, restoration and return to gameplay.

The existing opt-in Metal readback test now supports arbitrary target widths
with padded copy rows. In each text mode it captures the original six frames
plus five frames for each of eighteen nontrivial resize/DPI cases: scrolled
list, detail, detail resized back to 1280×800, restored list and the list's
final Back row. Each capture compares real focus pixels against a scene with
the highlight removed and verifies that removing the selected label changes
pixels. Detail confirmation restores byte-identical list pixels after
resizing. The same reproduction commands above run the expanded test.

Validation on 2026-12-12: the expanded test passed on Apple M4 Max / Metal
in game + Slug and game + bitmap modes, producing 96 captures per mode.
Selected-label differences stayed inside the focus control. The six existing
1280×800 captures per mode were byte-identical to their pre-fix captures.
The 960×160 list and 960×200 detail captures were visually inspected in both
modes. Controller inventory reported zero connected devices; physical input
was not exercised.

The fresh locked workspace all-target run passed 3,305 tests (two opt-in GPU
tests ignored), build and strict Clippy. Workspace doctests and rustdoc with
warnings denied passed. The separated showcases, feature matrix, binding
splits, Python default and interpreter-linked paths, gamepad-scroll game
feature, and atoms/text/vector Slug and bitmap tests/build/strict Clippy passed.
Host game + Slug passed 63 tests with two opt-in GPU tests ignored; game +
bitmap passed 62 with one ignored, plus their builds and strict Clippy. The
expanded collection GPU test was run explicitly as described above; the
unchanged retained-resolution helper also passed all sixteen cases per mode.
All checks reused the same worktree-local target with two jobs, no incremental
compilation and zero dev/test/release debug information. Existing Cargo unused
manifest-dependency warnings remain; strict Rust/Clippy diagnostics passed.

## Host keyboard request follow-up

The pause menu now orders Resume, Settings, Field guide, Call sign, Quit.
Call sign opens one host-owned single-line editable control. Enter, Space or
South requests the host demo keyboard through the same `handle_intent` path
as the other controls. It does not dispatch an Enter key to the editor.
Next/Previous keep this panel's single target. Back, Escape, East or Start
cancels a pending request and keeps the field visibly focused; a second Back
returns to pause with Call sign selected. Successful completion also keeps
focus on the field. Reopening retains its value.

`host_keyboard.rs` is an example-local service seam, not a new core API or
platform keyboard implementation. A request carries a monotonically increasing
serial, the host-owned `NodeId` including generation, and an initial
`TextEditState` snapshot. This immediate-scene example has no AppTree; its
optional node identity and enabled flag are the host's liveness authority,
independent of scene primitive indices. There is at most one pending request.
Repeated activation cannot enqueue another or change its target. A replacement
must have a new generation, even when it occupies the same control slot.

The deterministic `DemoKeyboard` replies on later redraw ticks: after 500 ms it
sends preedit, then after a further 500 ms it completes with Rover (or Scout
when Rover was the initial value). It receives the captured request identity
and initial state; a real service must retain that identity on its callbacks.
The host stages a whole-value edit in a separate `TextEditState`, using the
existing `set_composing_with_cursor_range` and `commit_composing` contract.
Only a matching completion copies the draft into the live target. UTF-8 caret
boundaries, selection replacement and single-line CR/LF filtering come from
that shared text state. Cancellation discards the draft and preserves the
original value, caret and selection. The field displays the service's draft
through existing text-field chrome and the normal Slug/bitmap text lane; this
demo does not add direct hardware typing, a caret editor or a platform IME
event adapter.

Every reply must match the pending serial and exact target lifetime while the
window is focused, Call sign is the active scope, the composed overlay is
closed and the node is live and enabled. A stale/duplicate reply cannot finish
or cancel a newer request. Blur immediately invalidates the pending request;
the host tick also checks scope/liveness changes before polling the service.
Disabled or removed targets return focus to the enclosing pause row. Replaced
nodes never receive the old request's text. Composed-overlay input priority
and the existing pause fit transform remain in force.

The `keyboard_` regressions cover the actual winit adapter, typed intents and
synthetic gilrs button/stick adapter; deferred preedit/completion; repeated
activation; Unicode and direct completion without preedit; cancellation and
out-of-order/duplicate replies; blur/refocus; overlay/scope changes; disabled,
removed and same-slot/new-generation targets. At 1280×800 they require exactly
one visible field highlight and contained text rectangles after success and
cancel. The Slug text-routing regression includes Call sign too.

The opt-in `keyboard_offscreen_focus_after_success_and_cancel` test reuses the
existing Metal readback fixture. It checks visible focus pixels only inside
the field, actual rendered value pixels, and byte-identical restoration after
cancel and blur/refocus. Optional PNG captures use the existing
`resolution-probe` feature:

```sh
cargo test -p host-embed-wgpu --features game,resolution-probe --locked keyboard_
cargo test -p host-embed-wgpu --no-default-features \
  --features game,resolution-probe --locked keyboard_
MIKUI_KEYBOARD_CAPTURE_DIR=/path/to/slug-captures \
  cargo test -p host-embed-wgpu --features game,resolution-probe --locked \
  keyboard_offscreen_focus_after_success_and_cancel -- --ignored --nocapture --test-threads=1
MIKUI_KEYBOARD_CAPTURE_DIR=/path/to/bitmap-captures \
  cargo test -p host-embed-wgpu --no-default-features \
  --features game,resolution-probe --locked \
  keyboard_offscreen_focus_after_success_and_cancel -- --ignored --nocapture --test-threads=1
```

These are deterministic host-service and offscreen rendering checks. Physical
keyboard/controller acceptance, OS keyboard display and platform IME behavior,
handheld presentation and human readability remain unverified. Shared core,
`WgpuApp`, dependencies, the lockfile and retained helper examples are unchanged.

Validation on 2026-12-12: stable Rust 1.100.1, macOS arm64, locked dependencies,
under the existing shared preflight gate. Workspace all-target tests passed
**3,328 tests, zero failed, four ignored**; library doctests passed **11 tests,
zero failed, eight ignored**. Workspace all-target build, strict all-target
Clippy (`-D warnings`) and rustdoc with warnings denied passed. The aggregate
included default-mode Python and excluded only the three mutually exclusive
backend showcases; each showcase separately passed tests/build/strict Clippy,
including native bitmap mode.

The package-aware core/runtime/text/web/console/vector suites, WGPU all-feature
test compilation and bitmap tests/build/strict Clippy, C/bridge backend splits,
interpreter-linked Python tests/build/strict Clippy, gamepad-scroll game feature,
and atoms/text/vector Slug and bitmap tests/build/strict Clippy passed. This was
native verification, not browser/wasm or Vulkan GPU execution. The binary-only
host has no library doctests; workspace library doctests ran separately.

Host game + resolution-probe passed tests/build/strict Clippy in Slug
(68 passed, four opt-in GPU tests ignored) and bitmap (67 passed, three ignored)
modes. Both explicit keyboard GPU tests then passed on Apple M4 Max / Metal,
producing five 1280×800 captures per mode. Every frame showed focus and value
pixels; canceled and blur-restored frames matched their prior values/focus byte
for byte. The Slug success and bitmap cancel captures were visually inspected.
This establishes software/rendering evidence only. Formatting and diff checks
passed. Existing Cargo unused-workspace-dependency manifest warnings remain;
strict Rust/Clippy diagnostics passed. All builds used one worktree-local target,
two jobs, disabled incremental compilation and zero dev/test/release debug info.

## Gilrs event boundary follow-up (#203)

After [#760](https://github.com/mikbry/ui/pull/760) and
[#779](https://github.com/mikbry/ui/pull/779), the remaining software gap was
between `Gilrs::next_event` and the already-tested button/intent handlers.
`about_to_wait` now passes each device's numeric ID and actual `EventType` to
`handle_gamepad_event`. That method owns the existing event match: pressed
buttons use the shared navigation intents, LeftStickY uses the existing
per-device hysteresis, and disconnect removes only that device's state.
The numeric key is `usize::from(GamepadId)`, scoped to the one Gilrs context.
Native codes do not define the host's logical bindings. The returned boolean
is an exit request, not the shared delegate's consumed/ignored verdict.

The new `gilrs_` tests construct real gilrs button and axis event variants
and call that production boundary. They do not inject navigation intents or
replace device polling. The public native-code helper supplies an opaque code
without hardware, unsafe code, serialization features or new dependencies.
Tests cover press-only activation; ignored repeat/release/value events,
unbound buttons and unrelated axes; thresholds, hold suppression, neutral
re-arm, reversal and non-finite values; separate device state; disconnect/
reconnect; and blur cleanup, suppression and re-arm.

One bounded journey binds the existing 1280×800 Field Guide scene to that
path: Start opens pause, D-pad selects the guide, South enters, synthetic
LeftStickY events reveal a row beyond a page, South opens details, and East
or focused South restores list focus and scroll. It checks composed-overlay
priority and blur/refocus, then cancels and confirms the existing quit dialog.
The existing collection scene assertions verify unique visible focus and
selected labels. An opt-in offscreen test observes this same event journey,
compares focus pixels against a focus-removed scene, and requires identical
restored list frames. It does not duplicate the broad route or keyboard-service
tours from #760/#779.

Only this gameplay host example and documentation change. No application
library crate gains a raw gamepad API or dependency. The catalogue work in
[#583](https://github.com/mikbry/ui/issues/583), accessibility attachment in
[#605](https://github.com/mikbry/ui/issues/605), and native windowing in
[#676](https://github.com/mikbry/ui/issues/676) remain independent.

Reproduce the new checks in each text mode (run commands sequentially):

```sh
export CARGO_TARGET_DIR="$PWD/target/host-gamepad-203" CARGO_BUILD_JOBS=2
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
export CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
cargo test --locked -p host-embed-wgpu --features game,resolution-probe gilrs_
cargo test --locked -p host-embed-wgpu --no-default-features \
  --features game,resolution-probe gilrs_
WGPU_BACKEND=metal cargo test --locked -p host-embed-wgpu \
  --features game,resolution-probe gilrs_ -- --ignored --nocapture --test-threads=1
WGPU_BACKEND=metal cargo test --locked -p host-embed-wgpu --no-default-features \
  --features game,resolution-probe gilrs_ -- --ignored --nocapture --test-threads=1
```

The ignored filter explicitly runs both discovery and the offscreen journey.
Discovery alone never establishes physical-input acceptance. See the
[validation report](../../docs/reports/host-gamepad-203/README.md) for execution
results and remaining hardware gates.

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

## Local measurements (#705 baseline)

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

## Code validation (#705 baseline)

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
- Controller access to other application collections, remaining P0 screens and
  entry/cycling of the composed-menu fixture. This example covers the host's
  pause, quit, settings, bounded field guide and Call sign demo; it does not make
  the entire example controller-only.
  Directional/spatial movement and general `WgpuApp` delegate integration are
  deferred; Next/Previous currently express sequential menu navigation only.
- Host platform/on-screen keyboard integration. The bounded Call sign demo
  above supplies a request/completion seam and deterministic software service.
  A real host keyboard still needs platform integration and acceptance for
  display/dismissal, composition, cancellation, focus loss and target lifetime.
  No physical keyboard/controller or OS keyboard acceptance is established.

These gaps keep #203's all-screen, always-visible-focus and text-entry acceptance
criteria pending. The intent type is an extension seam, not a claim that those
criteria are complete.

## Embedded AppKit accessibility (#204)

On macOS, enable the example's `appkit-accessibility` feature and select
`MIKUI_APPKIT=1` before launch. The default window still uses winit.
`HEADLESS=1` takes precedence over both. The AppKit path accepts
`MIKUI_HIGH_CONTRAST=1` and `MIKUI_UI_SCALE` (default 1, clamped to 0.5–3).
The overlay still fits below its minimum size.

```bash
MIKUI_APPKIT=1 MIKUI_UI_SCALE=2 MIKUI_HIGH_CONTRAST=1 \
  cargo run --locked -p host-embed-wgpu --features appkit-accessibility
```

Escape opens Pause. Up/Down, Return, Space, M and Escape use the same host
navigation as the winit window. The host owns the Metal surface, the cube
and HUD submission, and the native child lease. Only a presented frame can
publish its active menu. AX focus selects a row and AX press selects and
activates it once. Audio exposes its checked state. Volume and Quality
expose the current value in each button's name because each supports one
cycle action. Muting disables Volume. Only Cancel and Quit are reachable
during confirmation. Blur, resize and leaving a menu retire its targets.

With the optional `game` feature, the AppKit host suspends controller navigation
on key loss or observed occlusion. AppKit delivers a pending `ResignedKey`
before the next callback even if the window has already regained focus. A
controller change to the active menu, focus or setting, or a Quit request,
supersedes a queued AX action on that edge. Releases, repeats, unrelated
controls and background reconciliation leave it queued.

#### Controller input boundary

On macOS, `gilrs-core` 0.6.8 can return `None` on a failed device open or
removal while more samples remain in its private queue. Any number of failures
can precede a buffered press. The default filters in `gilrs` 0.11.2 can also
skip an arbitrary number of dropped samples inside a single poll.

The AppKit host therefore registers one IOHID manager on the main run loop in
common modes. Its callbacks copy individual samples into a host-owned FIFO.
No gilrs poller runs alongside it. The manager is unscheduled and closed
before its callback context is released. The default winit path continues to
use gilrs, including its device-specific mappings.

* On first activation and each return to a visible key window, the host
  records the length of the queued prefix in constant time. Each
  `BeforeWaiting` processes at most 64 entries, including device failures.
  A failure consumes one slot. Only reaching the recorded tail completes
  reconciliation. Another focus transition fences the entire outstanding
  queue. Repeated active callbacks leave the boundary alone.
* The FIFO holds at most 256 entries, four full turns. When full, a callback
  applies exactly one oldest entry to device state without navigating. It
  appends the incoming entry and marks the entire retained queue through
  that entry for reconciliation. Each subsequent overflow moves the boundary
  forward. This deliberately discards navigation from the overloaded burst,
  including any queued confirmation, without discarding releases or device
  changes. No callback drains the queue or touches the HUD or AX.
* Once overflow stops, the owner reaches the last marked entry in at most
  four turns unless another focus change moves the boundary. Samples appended
  after that mark can navigate in order once the owner reaches them. A held
  control still needs a new edge. No second queue or replay is needed.
* All samples update held state in delivery order. The prefix cannot navigate.
  A value delivered later must also have an original `IOHIDValueGetTimeStamp`
  strictly after activation. IOHID supplies OS AbsoluteTime, the same native
  ticks as `mach_absolute_time()`. No wall time, elapsed-time heuristic or
  conversion is involved. Missing, equal and earlier timestamps establish
  state only. The guarantee covers values as timestamped by the HID source.
* Device matching establishes ownership. A duplicate match preserves held
  controls. Removal clears only that device and blocks input until the next
  match. The host tracks at most 256 simultaneous devices. If full, it
  ignores additional matches and their input until a new match arrives with
  space available. A held button needs release, and a held stick or hat
  needs neutral or a reversal. The host signals `wake_for_retry` for a
  nonempty tail even if drawing is skipped. That wake does not itself
  request AX publication.

This example recognizes gilrs's standard macOS native codes for Start, East,
South and vertical D-pad buttons, Generic Desktop D-pad Up/Down, four- and
eight-way hats and absolute Y. The AppKit path does not apply the SDL mapping
database or environment overrides. Controller layouts that need those remaps
may differ. The synthetic tests exercise these bindings and the queue
boundary without asserting physical controller behavior.

Field guide exposes the visible rows as buttons in reading order, followed
by the current entry position or "Back to pause menu" as static text.
AX focus follows the painted selection. Setting focus on an edge row
reveals its neighbor so an AX client can traverse the whole collection.
Press opens the entry's title and description as static text and focuses
"Back to field guide". Pressing that button or using Escape restores the
list selection and scroll. The list's Back button returns to Pause.
Rows that scroll out of view lose their handles. Each detail visit also
gets fresh handles, even when returning to the same entry.

Call sign replaces Pause with a group named for the painted title. The
focused button includes the displayed value, for example "Request demo
keyboard, Scout". Press requests the same demo service as Enter or South.
While waiting, focused static text reports the pending state and the
displayed draft. The host publishes preedit and completion on their own
redraw ticks. It offers no direct editing or repeated request action.

The Esc/East hint exposes a press-only Back button. During a request it
becomes Cancel demo keyboard. Cancel discards the draft and keeps field
focus. Back returns to Pause with Call sign selected. Each request and
return to idle gets fresh handles, so a late Cancel cannot act as Back
or cancel another request. A resize replaces the native handles while
preserving the request. Blur cancels it. The composed menu demo continues
to hide the underlying controls.

The observer checks native queries and actions. VoiceOver speech, physical
IME input and the wider P0 audit remain open.

### Foreground regression

Run from the repository root in an unlocked macOS session with existing
Accessibility permission for the terminal. The test briefly takes focus,
resizes, hides and restores its own window, then exits through Quit. Allow
room for a 1160×900 point window to exercise full 2× before fitting. The
Swift client queries the child process directly, without a test mode in
the host.

```bash
set -e
export CARGO_BUILD_JOBS=2
bin="${CARGO_TARGET_DIR:-target}/debug/host-embed-wgpu"
for lane in slug bitmap; do
  flags=()
  if [ "$lane" = bitmap ]; then flags+=(--no-default-features); fi
  cargo test --locked -p host-embed-wgpu --features appkit-accessibility,game "${flags[@]}"
  cargo build --locked -p host-embed-wgpu --features appkit-accessibility,game "${flags[@]}"
  for scale in 1 2; do
    for contrast in 0 1; do
      swift examples/host-embed-wgpu/tools/hud_observer.swift "$bin" "$scale" "$contrast"
    done
  done
done
```
