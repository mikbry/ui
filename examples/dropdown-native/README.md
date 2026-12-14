# Native Dropdown recipe (#597)

This recipe projects the shared `mikui_core::headless::Dropdown` through
native WGPU with one submenu depth. Two independent mounts share an
`InputRouter`. Each panel holds up to four rows, and a following host button
makes focus traversal and dismissal observable. The minimum viewport is
560 × 260 logical pixels. Smaller viewports close the menu and clear its hits.

Open the nested fixture from the grouped native showcase. Use the same
selector in the bitmap lane with `--no-default-features --features wgpu`.

```sh
cargo run --locked -p native-showcase -- --component=dropdown
cargo run --locked -p native-showcase --no-default-features --features wgpu -- --component=dropdown
```

The existing flat recipe remains available.

```sh
cargo run --locked -p dropdown-native
cargo test --locked -p dropdown-native
cargo run --locked -p dropdown-native -- --window-smoke
```

Tab focuses a trigger. Enter, Space, or Down opens it. Up and Down
navigate the active list, skip disabled rows, and wrap. Enter, Space, Right,
or a branch click opens its submenu. Left or Escape closes the child and
returns focus to its branch. Selecting a leaf closes both panels, returns
focus to the trigger, and reports the owning list and its local row index.
Tab and Shift+Tab traverse enabled rows in panel order, with child rows
immediately after the owning branch. At the menu boundary Tab proceeds to
the adjacent host control.

Hover highlights enabled rows in the active panel. Each pointer action
requires a complete press and release on the same row. The open branch
can be clicked again while preserving the child's selection. A press
outside both panels dismisses the menu and is consumed. Opening the other
mount then requires a fresh click. Window focus loss dismisses both panels.
The host prints each returned action and displays its label.

`src/projection.rs` contains the projection. Placement uses `popover_rect`
(the shared `place_anchored` implementation), and painting uses `menu_rows`
and the normal theme. Overlay-owned row IDs include disabled silhouettes;
the router excludes them from activation and keyboard traversal. The child anchors to its branch and flips to the left when the right side
lacks room. Both panels paint after host content and refresh placement and
hits on resize. The router owns both panels in one overlay scope.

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
loss is an explicit lifecycle call. The window smoke requires three presented
frames through the normal winit/WGPU surface and returns an error if the loop
exits before reaching that count or the ten-second deadline expires.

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

The output contains PNGs and `evidence.json`. Pixel assertions verify root
and child panel appearance and removal, highlight movement, disabled rows,
child label rendering, opaque output, and flipped root placement. The
default feature renders Lato labels and chrome through Slug. The opt-out
renders bitmap text and triangulated chrome.

Console submenus, Menubar, and cross-backend Toast checks remain tracked
in #597.
