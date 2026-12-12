# Native Dropdown recipe (#597)

An isolated, one-level WGPU projection of the existing
`mikui_core::headless::Dropdown`. Two independent mounts share one
`InputRouter`; a following host button makes dismissal and focus traversal
observable. Each mount accepts at most four rows. The minimum viewport is
560 × 260 logical pixels; smaller viewports close the overlays and clear hits.

```sh
cargo run --locked -p dropdown-native
cargo test --locked -p dropdown-native
cargo run --locked -p dropdown-native -- --window-smoke
```

Tab focuses a trigger. Enter, Space, or Down opens it. Up/Down navigate the
shared headless model, skip disabled rows, and wrap. Enter/Space runs the
highlighted action and returns focus to the trigger. Tab/Shift+Tab use the
router's enabled-row traversal and continue to the adjacent host control at
the boundary. Escape, an outside press, and window focus loss dismiss through
`OverlayBinding` and the normal router contract. A press outside an open
panel is consumed, so opening the other mount requires a fresh click.
Pointer actions require a complete press/release gesture on the same row.
The host prints each returned action and displays its label in the window.

`src/projection.rs` contains the projection. Placement uses `popover_rect`
(the shared `place_anchored` implementation), and painting uses `menu_rows`
and the normal theme. Overlay-owned row IDs include disabled silhouettes;
the router excludes them from activation and keyboard traversal. Floating
panels paint after host content. Their placement and hit geometry refresh
on resize, including the shared flip/clamp behavior.

The host calls `scene` after input and viewport changes, and `set_visible`
when attaching or detaching a mount. IDs are allocated in one retained arena.
Removing a mount removes its overlay by identity and disarms a gesture aimed
at its controls. Cursor departure/resize disarms pointer activation; the
router retains ownership until the physical release, then clears it. Blur
uses the router's focus-loss path. Held-key identities suppress repeat
activation across dismissal and remount until release. Blur resets those
identities because releases may arrive in another application; a fresh
non-repeat press can activate again, while repeats cannot reopen or confirm.
Opening and arrow navigation synchronize the selected row with router focus,
so Tab continues from the currently highlighted row.

Actions are returned as data only after the headless state and router have
closed. The caller releases its mutable borrow before invoking callbacks.
The regression test invokes a callback that borrows the recipe again and
removes both mounts. Other tests cover independent/covered mounts, empty and
all-disabled lists, stale cursor/key releases, drag cancellation, focus
restoration, and Tab traversal.

## Native acceptance

The explicit acceptance binary requires an actual adapter and fails if it
cannot obtain one. On macOS it asserts Metal, reads back real pixels, and
reuses the established owned-AppKit-window/NSEvent decoder fixture unchanged.
It checks keyboard/pointer behavior across three windows, rejects foreign
window events, and captures the resulting projection. Events are constructed
AppKit objects; they are not hardware input or globally posted events. Focus
loss is an explicit lifecycle call. The interactive smoke separately exercises
three redraws through the normal winit/WGPU surface.

This recipe has no editable text or composition target. Physical input and
IME composition are not established by this recipe or its acceptance proof.
The host leaves IME events on the existing WGPU event path; a physical key
without logical menu content does not activate or confirm an action. These
checks do not demonstrate preedit, commit, or candidate-window behavior.

```sh
cargo run --locked -p dropdown-native --features acceptance \
  --bin dropdown-native-acceptance -- /path/to/evidence/slug
cargo run --locked -p dropdown-native --no-default-features --features acceptance \
  --bin dropdown-native-acceptance -- /path/to/evidence/bitmap
```

The output contains PNGs and `evidence.json`. Pixel assertions verify panel
appearance/removal, changes in both the previous and current highlighted
rows, stable disabled-row pixels, opaque output, and flipped placement.
The default feature enables Slug chrome; labels use the normal bitmap text
system in this small recipe. The opt-out exercises triangulated chrome.

This advances the native Dropdown slice of #597. Submenus, Menubar, other
backends, and the remaining Dialog/Toast/Tooltip work stay with their existing
issues. The DOM projection and CI launcher in #769 have no source changes
here. Workspace registration and its lockfile entry are the only shared-file
edits, and add no registry dependency versions.
