# Date Picker under #583 — local implementation and evidence

This work advances the Date Picker portion of the existing public
[#583](https://github.com/mikbry/ui/issues/583) after Calendar shipped in #790.
It is a bounded shared behavior plus an owned DOM projection/example. It does
not complete #583. Native WGPU and Console Date Picker projections remain
explicitly deferred. No public issue/PR edits, commit, push or private refs
were used.

## Shared reusable behavior

`mikui_core::headless::DatePicker` composes with a caller-owned `Calendar`.
Calendar is the sole date, bounds, active-day and selection state. Date Picker
adds deterministic open/close, commit/clear dismissal and disabled policy using
`PopoverState`. Selection/clear callbacks still belong to Calendar, so repeated
values do not notify twice. A valid same-value commit or empty clear still
closes. Dismissal does not change the value. Opening chooses the selected day,
or retains the active day when empty. No clock, parsing, time zone or locale
is consulted. Bounds changes repair focus and invalidated selection through
Calendar, including while disabled. Disabling dismisses; enabling stays closed.

The policy produces the existing nonmodal `OverlayEntry` with identity-based
ownership and `DismissOn::popover()`. Future WGPU/Console owners can reuse that
policy and Calendar without copying Gregorian logic or dismissal decisions.
They still need backend mounting, input, hit/ownership identities and live focus
return. No native/terminal Date Picker runtime evidence is claimed here.

## Owned DOM composition

`WebDatePicker` owns its trigger, named dialog, `WebCalendar` and Clear button.
The Calendar change adds only private composition hooks: model access, focusing
the active day, and an accepted-selection notification after releasing the
projection borrow. Its original standalone behavior and stable 42 buttons are
retained. There is one Calendar model and one date-navigation implementation.

`WebDatePickerLayer` uses a supplied shared stack, weak mount registrations,
owned listeners and a disconnected-on-drop observer. DOM containment maps the
owned trigger/popup subtree to an overlay identity. Escape runs after descendant
handlers. A weak event-keyed capture snapshot prevents newly exposed overlays
from also handling the same dismissal event. Guarded focus return prevents
synchronous focusin from dismissing a lower picker; closing a covered owner
leaves the top owner's focus intact. Monotonic popup paint order also handles
covered removal and reopening independently of DOM order. Outside press and focus
loss keep the destination's focus. Removed/moved/hidden/disabled triggers cannot
open or receive restored focus, including invalidation during a selection click.
Owner disposal never focuses its disappearing trigger. Retained DOM has no
active handlers after disposal, and unrelated stack entries survive teardown.

See the [example contract and build instructions](../../../examples/date-picker-dom/README.md).
Dropdown (#597), shared DOM reconciliation (#296), node schemas, shared walkers,
WGPU and Console source paths remain untouched. Numeric DOM/AX labels are
verified; assistive-technology interoperability remains unclaimed.

## Validation

Exact commands, including environment and unsuccessful launch/package attempts,
are recorded in [commands.txt](commands.txt). Full local logs and machine-readable
exit codes live under `target/date-picker-583/validation/`; the sequential runner
and matrix are `target/date-picker-583/{validate.py,full.json}`. Native and WASM
artifacts use this worktree's scoped cache with the installed stable Rust
1.100.1, two Cargo jobs, two test threads, no incremental compilation and no
dev/test/release debug information. The shared validation gate serializes Cargo
against other repository work. Backend-pinned showcases run separately. Feature
suites run per package/backend, preserving the bridge's one-backend invariant.

The full **84-leg matrix finished with 83 passes and one failure**:

- Workspace locked tests, build and strict all-target Clippy passed. The initial
  workspace test run reported **3,400 passed, 0 failed, 13 ignored**, including
  doctests. Python's default package and the three backend-pinned showcases
  each independently passed tests, build and strict all-target Clippy.
- Per-package all-feature test/build/strict Clippy suites passed for core,
  runtime, text, web, console, vector2d and vector2d-wgpu. WGPU default and
  no-default suites, C console/web, all five bridge configurations, native
  showcase without defaults, opt-in gamepad and opt-in Bevy suites passed.
- WGPU all-features test compilation/build passed. Its GPU-test feature was
  **compile-only** here; no Vulkan/Metal execution or Date Picker GPU coverage
  is inferred. WGPU no-default and web WebGPU-enabled WASM build/strict library
  Clippy passed, as did the Date Picker WASM build/strict library Clippy.
- Strict rustdoc, formatting and whitespace checks passed.

The extra `cargo clippy --locked -p mikui-wgpu --all-features --all-targets --
-D warnings` failed on existing unused `build_ui_pipeline`,
`build_image_pipeline`, `build_shadow_pipeline` functions and Rust 1.100.1's
`chunks_exact_to_as_chunks` lints in unchanged renderer/capture/test code.
This matches the pre-existing limitation documented by
[Calendar's report](../calendar-583/README.md). No renderer changes or lint
allowances were added. Exact diagnostics remain in
`target/date-picker-583/validation/wgpu-all-clippy.log`.

The first wasm-pack packaging attempts could not access its default tool cache;
packaging with the already installed matching wasm-bindgen 0.2.130 succeeded.
The first browser pass used **HeadlessChrome 159.0.8154.59** in single-process
mode after the sandbox blocked ordinary startup. A separate full **Chrome
158.0.8127.108** multiprocess run passed all eight trusted Date Picker groups
and the existing Calendar regression suite with the same WASM bundles and no
extra Chrome flags.

The final **16-leg source-verification pass passed in full**, including another
workspace test/build/strict all-target Clippy run, web all-feature suites,
Date Picker all-target WASM Clippy, strict rustdoc and formatting. The final
workspace test totals were again **3,400 passed, 0 failed, 13 ignored**.
The final matrix was rerun as review added covered-owner focus and paint-order
regressions; the retained logs describe the completed source.

Both actual Chrome miniatures passed. The Date Picker run passed **eight
trusted-input check groups** covering:

- Native Enter/Space/ArrowDown opening; deterministic selection, empty/same-value
  callback idempotence, Clear, bounds, Gregorian month movement and disabled repair.
- Descendant Escape consumption, topmost-only dismissal, covered-owner focus,
  reopening paint order, foreign top entries and same-event foreign removal.
- Outside primary press preserving destination focus and forward/reverse Tab.
- Removed/moved/hidden/aria-disabled triggers, invalidation during the selection
  click, live-trigger recovery and retained-DOM disposal without stale handlers.
- Narrow viewport placement, stable focused Calendar nodes, ISO day AX names
  and a trigger AX name containing the selected value.

The original Calendar miniature also passed after the composition hooks were
added. No browser exceptions or Rust console errors were observed. Final
reports and screenshots are local at `target/date-picker-dom-browser/` and
`target/calendar-dom-browser/`. These are browser/AX checks, not physical input
or screen-reader interoperability evidence.
