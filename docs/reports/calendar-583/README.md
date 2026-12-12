# Calendar under #583 — local implementation and evidence

The shared headless `Calendar` is a bounded one-month, optional single-selection
model. `CalendarDate` validates proleptic Gregorian years 1..=9999 and provides
checked day/month arithmetic. `CalendarRange` rejects reversed bounds and is a
nonempty inclusive selectable interval. Outside dates are disabled. The model
has no clock, time zone, parsing, locale, arbitrary disabled-date predicate,
multiple/range selection, popup or Date Picker policy.

Focus and selection are independent. Construction clamps initial focus and
leaves selection empty. Arrows move ±1/±7 days, Home/End mean Monday/Sunday,
and PageUp/PageDown use bounded month navigation. Crossings preserve the active
day where possible, clamp in shorter months or at range ends, and keep the
active date in the displayed month. Navigation never selects. Enter/Space or
explicit select chooses an allowed date. Disabled state blocks user mutations.
Structural range updates still work while disabled: focus clamps and a newly
invalid selection clears, notifying exactly once. Duplicate selections do not
notify. Tab and modified keys belong to hosts/projections.

The API is confined to new modules and exports. The owned DOM projection has
stable buttons and explicit teardown; WGPU uses normal scene recipes and the
renderer registry; Console uses the existing terminal dependency. No new
third-party dependency was resolved (the lockfile adds only two local example
packages). Dropdown (#597), DOM live updates (#296), shared walkers, common
node schemas and Date Picker are untouched. This advances
[#583](https://github.com/mikbry/ui/issues/583), without publishing state there.

Reproduction instructions:

- [Owned DOM / Chrome fixture](../../../examples/calendar-dom/README.md)
- [Native registry recipe / Metal readback](../../../examples/calendar-native/README.md)
- [Console recipe / PTY fixture](../../../crates/console/examples/calendar.md)

## Observed backend evidence

- Full desktop Chrome **158.0.8127.108** passed an ordinary multiprocess
  session with trusted CDP pointer and keyboard events. Chrome headless
  shell **159.0.8154.59** also passed. The fixture checks day, week and
  month crossings, clamping, Enter/Space, disabled and range invariants,
  retained focus, Tab/Shift+Tab, numeric AX names and teardown.
  Local report and screenshot: `target/calendar-dom-browser/`.
- Actual **Apple M4 Max / Metal** readback passed for both default Slug chrome
  and no-default-feature triangulated chrome. The acceptance binary paints the
  registered Calendar through the existing renderer and saves actual PNGs.
  Keyboard/pointer input uses the recipe's host methods, without OS input
  injection. It checks changing month pixels, focus, selection, leap day,
  week/month movement, range ends, disabled hits and range repair. Local
  evidence: `target/calendar-native-acceptance/{slug,triangles}/`.
- The ordinary native window smoke passed three redraws through `WgpuApp`'s
  renderer (`MSAA sample_count=4`), separately from offscreen acceptance.
- A real macOS PTY passed using the built Console example and crossterm.
  The eleven checks cover day/week/month navigation, Enter selection, range
  clamping, small and restored viewport sizes, focus recovery, and raw mode,
  cursor and alternate-screen restoration. Local evidence:
  `target/calendar-console-acceptance/report.json`.

DOM table/button attributes and an AX name check are structural evidence only.
Native AX nodes, screen-reader use, browser WebGPU interaction and three-backend
accessibility parity remain unverified and outside this bounded implementation.

## Local validation

The validation matrix uses `--locked`, a scoped `target/calendar-583` directory,
two jobs, `CARGO_INCREMENTAL=0`, and debug information disabled for dev/test
(and release where applicable). SDK/linker paths are explicit for macOS host
builds. Aggregate commands exclude the three mutually exclusive backend
showcases and Python, which are checked separately. No push, commit, public
state write or private ref is used.

The generated command/result manifest and full logs are under
`target/calendar-583/validation/`. The scoped runner is
`target/calendar-583/validate.py`; it records exact commands, exit codes and
elapsed times. Runtime logs are beside that directory. The default locked
workspace test run passed **3,372 tests with 13 ignored**, including doctests;
its build and strict all-target Clippy passed. The three showcase and default
Python packages each independently passed tests, build and strict all-target
Clippy. The headless tests include a complete 400-year Gregorian cycle and
representable date edges. Backend tests cover projection guards and host input.

The feature matrix follows CI's separate per-crate/all-feature and per-backend
legs; WGPU all-features is compile-only because its Vulkan GPU-test harness
requires a provisioned CPU Vulkan adapter. Real local GPU proof is the explicit
Metal acceptance above. An extra all-features strict Clippy attempt on Rust
1.100.1 found existing unused pipeline functions and `chunks_exact` lints in
untouched WGPU internals. Those are not silently suppressed or fixed as part of
Calendar. The acceptance-feature strict Clippy leg uses installed Rust 1.97.1
to avoid that newer existing renderer lint. The supported matrix finished with **83 passing legs** (tests, builds and
strict all-target Clippy where applicable):

- All features separately for core, runtime, text, web, console, vector2d and
  vector2d-wgpu; WGPU all-feature test compilation.
- WGPU default and no-default configurations; native Calendar no-default;
  C console/web and all five bridge backend/no-default combinations; native
  showcase's no-default WGPU configuration.
- Opt-in gamepad and Bevy test/build/strict Clippy suites.
- Native Calendar acceptance-feature strict Clippy on Rust 1.97.1; the rest of
  this matrix uses Rust 1.100.1.
- Actual WASM build/strict library Clippy for WGPU without defaults, web with
  WebGPU enabled, and the standalone Calendar DOM recipe.

The extra failing all-feature WGPU Clippy log is retained separately at
`target/calendar-583/validation/wgpu-all-clippy.log`. No lint allowance was
added. Strict rustdoc for the four touched libraries and two new packages,
formatting, whitespace, and core's Rust 1.87 MSRV check also passed. Console's
new terminal example builds using only its existing dependencies. The final
workspace/Console rerun after the last Console paint adjustment is recorded in
`validation/final-results.json`.
