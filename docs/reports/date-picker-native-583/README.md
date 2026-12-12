# Native Date Picker follow-up to #799

This standalone native WGPU slice advances #583. `date-picker-native` owns two
bounded Date Pickers and a following host button. It composes the existing
headless DatePicker/Gregorian Calendar, InputRouter/OverlayStack and WGPU
Calendar presentation. Shared Dropdown, headless policy and renderer source
are unchanged. Console remains deferred; #583 is not complete.

The only native fixture change exposes actual content resizing/measurement in
its existing owned-window probe. The probe's own original sizing assertions
also exercise that seam. It adds no production window API or alternate input
decoder. The recipe uses explicit visibility lifecycle calls and a retained
identity arena; it installs no global callbacks or listeners.

## Behavioral and painting evidence

The 13 recipe regressions cover selection (including same-date dismissal), clear,
reopen, day/month crossings, range clamps and disabled structural repair;
keyboard/pointer focus, one roving day in Tab order, disabled control skipping,
Tab boundaries, topmost outside/Escape dismissal, covered and foreign owners;
held physical key identities, missing releases after blur, invalid logical
activation, drag/cursor cancellation, resize, undersize, remount and teardown.
Covered structural updates preserve the top owner's press. Returned change data
lets hosts invoke callbacks after mutable borrows end.

The acceptance executable requires a real adapter and asserts Metal on macOS.
Both lanes paint/read back the same projection: default Slug uses a registered
bundled Lato SFNT face; the opt-out uses bitmap text and triangulated chrome.
Text layout checks assert the actual lane. Pixel assertions cover popup
appearance/removal, old/new focused days, trigger halo outside its label,
unchanged disabled-day pixels, opaque output and opaque coverage of host content.

Each lane creates three owned AppKit windows. In each, it sets and measures
800 × 620, 920 × 700 and 760 × 560 content bounds, checks key/pointer decoding
at those actual sizes and captures at measured backing dimensions. A day press
spans a further actual +20 × +20 resize and readback, with the stale release
rejected. Actual 700 × 500 content suspends the owner and paints without stale
hits. Foreign-window events are rejected before routing; window destruction is
repeated. The normal winit/WGPU surface smoke paints an open Calendar for three
redraws in each lane, deliberately staging the open picker before each probe
draw so a startup focus-loss event cannot remove the test content.

The native inputs are constructed, window-scoped NSEvent objects decoded through
the established fixture. Focus loss uses an explicit lifecycle call. These
checks establish no physical keyboard/pointer, native AT/accessibility, IME or
text-entry acceptance.

## Reproduction

Run from the repository root with the installed stable Rust toolchain selected:

```sh
python3 docs/reports/date-picker-native-583/validate.py
```

The runner records every command, exit code and duration in
`target/date-picker-native/validation/results.json`, with per-leg logs and
Metal PNG/JSON evidence alongside. It runs Cargo invocations sequentially with
`--locked`, two build jobs, two test threads, no incremental compilation and no
dev/test/release debug symbols. Native and WASM target directories are scoped
separately. Set `CARGO_TARGET_DIR` and `DATE_PICKER_WASM_TARGET_DIR` to compatible
scoped caches to reuse artifacts. Cache locations are local environment state.

Showcase backends run in separate invocations to preserve the bridge's
one-backend feature invariant. The matrix includes workspace all-target tests,
build, strict Clippy, doctests and strict rustdoc; showcase and feature suites;
linked Python parity, gamepad and Bevy; both text lanes of the native examples;
WASM WGPU/WebGPU/DOM DatePicker and optional text shaping; and both DatePicker
Metal acceptance and surface smokes. Vulkan/Lavapipe GPU tests are compiled via
WGPU all-features and are not represented as executed Metal tests.

Strict Clippy retains `-D warnings`. The runner's private generated Clippy
configuration sets `msrv = "1.87"`, matching the workspace's declared minimum
and avoiding Rust 1.100 suggestions for APIs beyond that minimum. No source
lint suppression is added.

## Results — 2026-12-13

Environment: macOS on Apple M4 Max, installed stable Rust 1.100.1, actual Metal
adapters. The owned AppKit windows reported backing scale 1.0; no Retina or
physical-input acceptance is inferred.

The broad matrix completed **118 legs: 115 passed, three failed**. Workspace
checks, separately built showcases, all supported feature suites, strict
rustdoc, WASM checks and both Metal acceptance runs passed. Two initial surface
smokes failed because startup blur had closed their test popup. The smoke probe
now stages an open picker before each surface draw.

The final **15-leg source-verification phase passed in full**:

- Workspace all-target tests: **3,433 passed, zero failed, five ignored**.
  The separately passing workspace doctests reported 11 passed, eight ignored.
- Workspace all-target build and strict Clippy passed.
- Both recipe lanes passed all 13 regressions, all-target build and strict
  Clippy, real Metal/AppKit acceptance and three normal surface redraws
  (MSAA sample count 4).
- Formatting and whitespace checks passed.

The final phase repeated workspace `test`, `build` and `clippy` with the same
showcase exclusions and `--all-targets`; each lane repeated those commands with
`-p date-picker-native --features acceptance` (plus `--no-default-features` for
bitmap), followed by its acceptance executable and `--window-smoke` command.
Final commands, exit codes and durations are retained in
`target/date-picker-native/validation/final.json`; final logs and complete
`final-metal-{slug,bitmap}` evidence sit alongside. Earlier failed attempts are
retained locally. The checked-in runner reproduces all final-source legs.

Review added a failing range-focus regression before the repair: narrowing a
range while Previous had focus could dismiss the router entry while leaving
the headless picker open. Range and month-control changes now move focus to
the live day when a navigation control becomes disabled, then synchronize the
router. The final regression passes in both lanes. The paint probe also uses
actual visual trigger bounds for its halo assertion, separately from the shared
button recipe's larger interactive hit bounds.

The **sole unresolved check** is the additional command:

```sh
cargo clippy --locked -p mikui-wgpu --all-features --all-targets -- -D warnings
```

It reproduces three existing `dead_code` errors in unchanged renderer source:
`build_ui_pipeline`, `build_image_pipeline` and `build_shadow_pipeline`.
Enabling `gpu-tests` removes those helpers' existing allowances from the normal
library build. All-feature test compilation and build passed. This is the same
limitation recorded by the preceding Dropdown/DatePicker slices; no renderer
changes or lint suppression were added. Diagnostics are retained in
`target/date-picker-native/validation/wgpu-all-features-clippy.log`.

No commit, push or GitHub mutation was performed.
