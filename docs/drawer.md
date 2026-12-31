# Drawer policy under #583

This slice after #817 adds `mikui_core::headless::Drawer`,
`HeadlessDrawer` in the core prelude. It composes #816's `Dialog` lifecycle with `Sheet` edge geometry.
Dialog is the sole source of open state, overlay ownership, dismissal and focus
restoration. The contained Sheet is used only for geometry; its separate
boolean state and callback API are not exposed by Drawer.

```rust
use mikui_core::prelude::{HeadlessDrawer, Side};
use mikui_runtime::NodeId;

let drawer = HeadlessDrawer::new(NodeId::from_raw(1, 0))
    .side(Side::Bottom)
    .extent(320.0);
```

The default is Bottom, with a fixed 320-unit extent. All four physical edges
delegate to `Sheet::panel_rect`, including offset viewports, oversize clamping
and invalid-bound rejection. Invalid extent requests retain the existing
extent. `Sheet::panel_side` exposes the configured physical axis for release
policy. Configure before opening, or refresh after reconfiguration before
accepting input. This geometry is not shadcn's content-height or responsive CSS.

## Shared lifecycle and normalized keyboard requests

`open`, `refresh` and `close` use the existing `DialogOpenReason`,
`DialogOpened`, `DialogCloseRequest` and `DialogClosed` types. The viewport
supplied to open/refresh is converted to the bounded panel rect; all other
lifecycle behavior delegates to Dialog:

- An eligible actual trigger may open only from the current top ownership
  scope. Programmatic opening supports disabled/absent triggers and an optional
  captured return identity. Repeated open/close requests do not emit transitions.
- Initial focus is the first eligible owned control, or the panel when empty.
  Refresh deduplicates and filters ownership without reopening, reordering or
  moving focus. Invalid viewports retain the prior entry; unmount explicitly.
- Close/Cancel/Confirm require an explicitly designated, live owned control.
  Only the top overlay accepts user dismissal. Escape and fresh primary outside
  press use `OverlayStack` predicates and `DismissOn::modal()`. Interior chrome,
  owned hits and window blur do not dismiss. Escape/backdrop never imply a
  Cancel or Confirm application action.
- Programmatic close and Unmount may remove a covered entry without stealing
  focus. Close commits before returning. Restoration comes from the removed
  entry's actual anchor, checked for current eligibility and surviving top
  ownership. Removal or shrinking parent ownership invalidates child anchors;
  refresh cannot revive them. No fallback destination is invented.

The eligibility predicate is the same read-only host query as Dialog: exact
generational identity, mounted, visible, enabled, focusable and not inert.
Disabled state is live, not a second cached Drawer flag. Disabling an opener
does not disable Escape, explicit host close or the rest of an open Drawer;
restoration rejects the disabled opener.

Keyboard support at this boundary means normalized lifecycle requests: native
button Enter/Space activation on an actual trigger submits `Trigger(id)`;
activation on a designated Close control submits `CloseControl(id)`; Escape
submits `Escape`. Enter/Space in ordinary content has no default close or
confirmation meaning. The projection preserves native button timing, fresh
press/repeat/release ownership, modifiers, editing and IME behavior. It traps
Tab/Shift+Tab among the current eligible owned controls with panel fallback,
repairs vanished focus, and consumes the entire dismissal gesture so newly
exposed controls cannot receive its release. This API is not a raw key router.

Apply transition/focus results immediately and once, before application
callbacks or reentry. Call Unmount before dropping an open owner: Drop cannot
borrow the host's shared stack. Do not remove its entry independently.
See [Dialog's full lifecycle contract](dialog.md) and
[Sheet's existing projections](sheet.md).

## Bounded default drag settle

The reference is the existing
[shadcn pin's Drawer wrapper](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/drawer.tsx).
It passes Root props to Vaul; the same revision's
[package manifest](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/package.json)
pins Vaul 1.1.2. Vaul defaults to a modal, dismissible Bottom drawer with no
snap points. This slice follows only its
[no-snap release branch](https://github.com/emilkowalski/vaul/blob/v1.1.2/src/index.tsx)
and [default thresholds](https://github.com/emilkowalski/vaul/blob/v1.1.2/src/constants.ts).
Optional snap point selection is a separate policy, not necessary for that
default, and is deferred.

Vaul also defaults `autoFocus` to false and prevents automatic content focus
in that mode. This headless API retains Dialog's initial-focus result. DOM
projection work must decide and verify that focus behavior alongside native
trapping and restoration; full Vaul focus parity is not claimed here.

`settle_drag(stack, source, DrawerDrag, eligible)` accepts one host-approved
release for the current gesture and open life. `source` must be the current
panel or a currently owned eligible identity. The panel must be programmatically
focusable. Closed/covered owners, foreign/stale/disabled sources, nonfinite
samples and nonpositive durations reject with `None`, without mutation.

`DrawerDrag.outward_distance` is signed distance along the physical edge axis:
positive means down for Bottom, right for Right, up for Top and left for Left.
Both panel geometry and distance must use logical pixels, with duration in
milliseconds. Hosts using terminal cells or other units must convert geometry
and samples together before using the velocity threshold; converting distance
alone would corrupt the extent comparison. Keyboard-only cell projections can
use the lifecycle without calling `settle_drag`. The host refreshes the current
visible panel geometry before accepting input.

| Approved release | Result |
| --- | --- |
| Inward or zero distance | `DrawerDragSettled::Open`; no lifecycle/focus change |
| Outward distance at least 25% of current visible panel extent | Close |
| Outward speed strictly greater than 0.4 logical pixels/ms | Close |
| Remaining outward releases | `Open`; return presentation to the open position |

The extent is the clamped panel width/height along its physical edge axis,
including after resize. At exactly 25% distance the Drawer closes; at exactly
0.4 speed, distance decides. The host supplies finite samples and a positive
duration rather than relying on division by zero behavior.

A drag close uses the same Dialog atomic removal and restoration path after
the user gates pass. It returns `DrawerDragSettled::Closed { refocus }`, which
identifies drag dismissal without emitting a programmatic notification or a
content action. There are no internal callbacks, timers, stored drag position
or deferred results. The host applies restoration before its close callback.

This is release policy, not a gesture recognizer: the host must approve the
source/gesture, arbitrate scrolling, selection, editing and no-drag targets,
lock the physical axis, own pointer capture, and discard cancelled or obsolete
releases after coverage, resize, unmount or close/reopen. The model cannot infer
gesture age from a release sample. It does not paint intermediate transforms,
damping, overlay fades, background scaling or settle motion. No snap points,
handle cycling, nondismissible/nonmodal mode or nested scaling are claimed.

## DOM projection

Mount a normal DOM Drawer with `mikui_web::drawer::WebDrawer` and share the
document's `mikui_web::dialog::WebDialogLayer` with other Drawers and Dialogs.

```rust,ignore
let drawer = WebDrawer::new(
    &layer,
    "Edit profile",
    Some("Update the profile details."),
    content,
    Some(trigger),
    Side::Right,
    320.0,
)?;
```

Construction mounts the panel in the layer's document and transfers the content.
The trigger is optional. Its native click opens the panel with that button as
the return target. Call `open_from` to supply another actual opener, or `open`
to capture current focus. The browser's modal top layer supplies background
inertness. The shared layer owns Tab traversal, Escape and backdrop dismissal.
The built-in Close button and `close` provide explicit dismissal. Drop
unmounts the panel and releases its listeners and trigger attributes.

The panel follows its selected physical edge and clamps to the current viewport.
Only the dedicated grip starts a pointer drag, leaving content available for
editing, selection, and scrolling. A primary pointer is captured on the grip
and locks to the panel axis before movement is projected. On release the
headless policy determines whether the Drawer closes or returns to its open
position. Capture loss, resize, coverage, and a close or unmount invalidate the
gesture. `on_close` reports a modal close or drag dismissal after focus is
restored.

The [DOM browser fixture](../examples/dialog-dom/README.md) includes the Drawer
and Dialog in a shared layer and exercises trusted keyboard and pointer input
in Chrome.

## Native WGPU projection

Configure the physical edge and logical-pixel extent with
`mikui_graphics::drawer::WgpuDrawer`. Use `panel_rect` and `body_rect` to lay
out the panel and build the current control hits. Open through
`InputRouter::open_drawer` with a unique panel identity, the actual opener,
and the ordered owned controls. Use the same router for Dialogs, Sheets and
popovers in the window. Apply the returned initial focus, including the panel
fallback when the Drawer has no eligible controls.

Route native window events through `InputRouter::route` with the current
hits and DPI × UI scale. Tab and Shift+Tab traverse the Drawer controls.
`take_drawer_dismissed` reports Escape, backdrop and grip dismissals after
the router has removed the Drawer. Apply the returned focus destination before
callbacks or further input. For an explicit Close button or host unmount,
capture `dialog_generation` and call `close_dialog`. A modal close uses the
same typed reasons as Dialog.

Paint the Drawer in stack order with `mikui_graphics::drawer::paint_drawer`. Clip
descendant paint to the returned body bounds intersected with the viewport.
Keep the hit regions at rest while the primary pointer owns the grip. Outward
motion follows the physical edge and is bounded by the visible extent. The
shared Drawer policy decides the release. A cross-axis start stays rejected
for that gesture. Resize, cursor exit, focus loss and overlay coverage cancel
the drag. Refresh the viewport and live controls with `refresh_drawer`,
including when the Drawer is covered.

The existing native overlay example groups all four edges in a selectable
preview. Use Tab to move between controls and Enter or Space to activate them.
Inside a Drawer, drag the grip outward, press Escape, click the backdrop, or
activate Close.

```sh
cargo run --locked -p mikui-graphics --example generic_dialog -- --drawer
cargo run --locked -p mikui-graphics --example generic_dialog -- --drawer --window-smoke
cargo run --locked -p mikui-graphics --features offscreen --example generic_dialog -- --drawer --offscreen-smoke
```

Pass `--no-default-features --features winit` before the argument separator
for the bitmap lane. Keep `--features offscreen` for the offscreen smoke.
The smoke modes use scripted winit events. The window mode checks
redraws and focus restoration across all four edges. The offscreen mode adds
scrim readback. The normal preview accepts input from the native window.

## Evidence and remaining projections

`crates/core/tests/drawer_lifecycle.rs` exercises the public API against the real
shared stack. It covers offset/clamped geometry on every edge, normalized
Enter/Space button requests, Escape/Close/outside dismissal, duplicate requests
and reentry, live disabled controls, actual AppTree removal/reallocation,
invalid samples/bounds, distance/speed boundaries, inward/zero release,
refresh-driven extent/ownership changes, panel fallback, covered owners,
mixed Dialog/Sheet/Drawer stacks and anchor invalidation/restoration.
The unchanged Dialog and Sheet suites remain the modal-policy regression oracle.
These are headless tests, not trusted keyboard/pointer, GPU or terminal evidence.

| Projection | Remaining work |
| --- | --- |
| Native WGPU | Router lifecycle, scene chrome, grip drag and grouped native preview are implemented. |
| Console | Shipped in #870 with real PTY coverage. |

Sidebar, Resizable and Navigation Menu remain part of #583.

## Validation

All Cargo checks use `--locked`, `CARGO_BUILD_JOBS=2`, `CARGO_INCREMENTAL=0`,
`CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0` and
`CARGO_PROFILE_RELEASE_DEBUG=0`, with a scoped `CARGO_TARGET_DIR`. Heavy checks
run sequentially. Strict Clippy uses `--all-targets -- -D warnings` with the
workspace's declared Rust 1.87 MSRV configured.

Aggregate workspace tests/build/Clippy exclude console-showcase, web-showcase
and native-showcase to respect the bridge's one-backend invariant. Each showcase
runs separately. The macOS aggregate follows CI's mikui-py exclusion; Python
parity uses its separate interpreter-linked feature suite. Compatible feature
suites run per package; WGPU all-feature GPU tests are compiled, not executed.
Command records and results are kept in `target/drawer-validation/` and Cargo
artifacts in `target/drawer-lifecycle/`.

Local verification passed the 38-check locked matrix with Rust/Clippy 1.100.1:
workspace tests/release build/strict Clippy; each showcase's separate
tests/build/strict Clippy; compatible core/runtime/text/web/console/vector
feature suites; WGPU default and bitmap tests, bitmap strict Clippy and
all-feature test compilation; C and bridge backend variants; Python parity;
strict core rustdoc; Rust 1.87.0 all-feature/all-target core compile; and core
WASM build/test compilation. All 12 Drawer tests passed under default and all
core features. Formatting and diff checks also passed.

MSRV and WASM checks explicitly selected matching rustup `RUSTC`/`RUSTDOC`
binaries after a PATH-selected Homebrew compiler lacked the WASM standard
library. WASM tests were compiled, not executed. This validation adds no new
browser, GPU, native OS input or PTY acceptance claim for Drawer.
