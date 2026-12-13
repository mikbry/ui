# Native Date Picker (#583)

Standalone, bounded WGPU owner of the shared headless `DatePicker` and Gregorian
`Calendar` shipped in #799. Two independent mounts share the existing
`InputRouter` and its `OverlayStack`. The existing WGPU `calendar` presentation
paints the month; normal button/label recipes paint the trigger and Clear.

```sh
cargo run --locked -p date-picker-native
cargo test --locked -p date-picker-native
cargo run --locked -p date-picker-native -- --window-smoke
```

Tab reaches a trigger. Enter, Space or Down opens and focuses the active day.
Arrows, Home/End and PageUp/PageDown use Calendar's navigation. Enter/Space or
a complete pointer press/release selects and closes; Clear removes the value.
Selecting the same date still closes without reporting another value change.
Opening returns to the selected date, or the last active date for an empty value.

Tab/Shift+Tab traverse enabled Previous, one roving day, Next and Clear. Crossing
the boundary dismisses the nonmodal popup and continues to an adjacent host
control. Escape and outside presses dismiss only the top owner. An outside
press is consumed; a second fresh press can activate the next control. Covered
owners cannot receive input, paint focus or steal focus on removal. When a top
popup closes over a surviving picker, focus returns to that picker's live day.

Every event is routed once. Physical key identities suppress duplicate/repeated
activation across close and remount until release. OS blur clears held identities
because releases may arrive elsewhere; repeats still cannot reopen. Modified
logical navigation is withheld by the host; physical Escape/Tab keep the
router's normal ownership. Selection changes return as data after mutable
borrows end. The caller can then invoke callbacks or remove mounts.

The host calls `scene` after input and structural updates. Placement reuses
shared anchored flip/clamp logic; geometry and overlay ownership refresh with
paint. Minimum content size is 760 × 560 logical pixels; smaller content closes
this owner's popups and removes hits. Resize, cursor departure and structural
changes disarm affected presses while preserving router capture until release.
An update to a covered owner leaves the top owner's press intact. Blur clears
capture. `set_visible` handles detach/remount; dropping the recipe drops its
retained identity arena and router. There are no global listeners or callbacks.

Default features register the bundled Lato SFNT face for real Slug text and
chrome. `--no-default-features` uses bitmap text and triangulated chrome.

```sh
cargo run --locked -p date-picker-native --features acceptance \
  --bin date-picker-native-acceptance -- target/date-picker-native/metal-slug
cargo run --locked -p date-picker-native --no-default-features --features acceptance \
  --bin date-picker-native-acceptance -- target/date-picker-native/metal-bitmap
```

Acceptance requires a real adapter and asserts Metal on macOS. It saves PNGs
and a JSON report, checks actual painted state changes, and verifies the text
layout lane. The existing owned-AppKit-window/NSEvent fixture supplies native
input decoding and repeated teardown. Its small sizing seam sets and measures
actual content bounds: 800 × 620, 920 × 700 and 760 × 560 in each of three
windows, with another actual resize during a press. Readback dimensions follow
measured size and backing scale. Foreign-window events are rejected.

These are constructed, window-scoped NSEvent objects, not physical keyboard or
pointer input. Focus loss is an explicit lifecycle call. This recipe establishes
no native accessibility/AT, IME or text-entry acceptance. Console remains
explicitly deferred. No shared Dropdown, Calendar policy, tree schema or
renderer behavior changes are part of this slice.

See the [validation report](../../docs/reports/date-picker-native-583/README.md)
and its reproducible locked matrix.
