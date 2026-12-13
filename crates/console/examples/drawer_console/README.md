# Bounded Console Drawer

`drawer_console` is an isolated keyboard projection of the #825 shared
`headless::Drawer` lifecycle, with Console Sheet's terminal-cell geometry,
grapheme clipping and cursor conventions. Import the adapter explicitly:

```rust
use mikui_console::drawer_console::ConsoleDrawer;
use mikui_core::overlay::Side;
use mikui_runtime::NodeId;

let drawer = ConsoleDrawer::new(NodeId::from_raw(100, 0))
    .side(Side::Bottom)
    .extent(8.0);
```

Run the standalone example:

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target/drawer-console/native"
cargo run --locked -p mikui-console --example drawer_console
# Optional physical edge: -- --left, -- --right, or -- --top
```

The recipe requires at least 64 columns and 12 rows so every enabled control
can paint. Its fixed extent is eight rows at Top/Bottom or 34 columns at
Left/Right. Default is Bottom. The public adapter accepts other positive cell
dimensions and extents; its host must supply only visible enabled controls.

## Keyboard transitions

The initial cursor is on Open 1. Host Tab/Shift+Tab visits Before, Open 1,
Open 2 and After, skipping disabled Open 1. Enter/Space on an enabled opener
submits its actual identity to the shared lifecycle. Opening focuses Close;
panel Tab/Shift+Tab wraps through Close, Save, Confirm and Cancel. Save counts
an ordinary action and keeps the panel open. Close/Cancel/Confirm explicitly
request their named shared transitions; Confirm increments its action count
only after a committed close. Escape dismisses without a content action.

While closed, D toggles Open 1's disabled state, E toggles empty content,
R toggles synchronous Confirm reentry, O opens programmatically without an
anchor, P opens programmatically with current focus as its anchor, and Q
exits. Background shortcuts stay panel-owned while open. Empty content uses
the panel cursor; Enter/Space do nothing and Escape still works.

An accepted close commits stack removal and validates the real return target
before the host applies focus and runs application code. Reentry starts a fresh
life with one overlay entry and initial cursor. Duplicate open is inert;
`refresh` updates the current life and repairs vanished/disabled cursor ownership.
It does not replace the opener or reorder a covered entry. Covered panels
do not traverse, activate, dismiss or paint; only previously owned key tails
can be drained. The host routes the current top owner first.
Explicit Unmount also works while covered without stealing focus.

Live eligibility uses exact generational identity and the shared Dialog
contract: mounted, visible, enabled, focusable and not inert. Refresh the owned
list on structural changes. Disabling/removing an opener prevents restoration
to it; removing/reallocating a control never authorizes its stale ID. The host
must make an empty panel programmatically focusable.

Resize preserves the cursor while the recipe fits. Below its minimum it
explicitly unmounts and clears focus; recovery stays closed until a new open
request. Adapter zero/invalid geometry has the shared atomic rejection
semantics: it retains prior geometry, so a host that loses its surface must
Unmount and withhold stale painting/input. Terminal blur suspends actual cursor
and keyboard actions without dismissing. Regaining focus restores an open
panel's logical cursor; closed background focus remains absent until traversal.

Only fresh unmodified crossterm Press events activate. Tab additionally accepts
Shift. Explicit Repeat/Release and modified activation are consumed by the open
panel without action. Route adapter keys before background controls even when
closed: a fixed three-key tail set consumes Escape/Enter/Space repeat/release
after dismissal or synchronous reentry, until release or a new fresh press.
If the owner itself is dropped, the host must drain the dismissal gesture.
Classic terminal protocols report independent Press
events and lack reliable physical key-up, so physical held-key suppression
across close/reopen is outside this projection's guarantee. Hosts with richer
keyboard protocols must route ownership for the entire dismissal gesture.
Host editing/IME must be implemented by the host; there is no text editor here.

## Capability boundary and parallel work

There is no conventional direct Drawer pointer route in the existing Console
Sheet path. This projection does not enable terminal mouse capture or interpret
mouse events, outside clicks, swipes or drags. It never synthesizes
`DrawerDrag`: terminal cells are not logical pixels and no cell-to-pixel/time
conversion is claimed. Pointer capture, gesture arbitration/cancellation,
drag-settle thresholds, snap points, motion, fades and full Vaul parity remain
outside this keyboard projection. No native OS accessibility or spoken terminal
accessibility evidence is claimed.

The host owns labels, actions, background redraw, terminal modes and actual
cursor placement. Dispatch activation results synchronously in the current
life before mutating the tree/stack; never queue them across resize, coverage,
unmount or close/reopen. Painting clips sanitized graphemes to panel cells and pads
every panel row; closing requires the host to redraw the exposed background.
Painting is observational and reports write failures. The recipe blocks on
input with no idle tick, timer, worker or delayed activation. It explicitly
unmounts on normal/error teardown; its terminal guard restores raw mode,
cursor, focus reporting and alternate screen even after fallible I/O.

To coexist with parallel #597 Console generic Dialog and #296 retained Checkbox,
all implementation, recipe, tests and docs use the unique `drawer_console`
name. Shared-file edits are only `pub mod drawer_console` and the example's
`test = true` registration. Generic Console focus helpers, retained layout,
retained Checkbox and the generic Dialog projection are untouched. A mixed
shared Dialog/Drawer regression verifies topmost gates and anchor invalidation.
The adapter is an explicit host integration; it adds no automatic retained-tree
Drawer dispatch or showcase route.

## Verification

```sh
cargo test --locked -p mikui-console --test drawer_console --example drawer_console
cargo build --locked -p mikui-console --example drawer_console
cargo clippy --locked -p mikui-console --all-targets -- -D warnings
python3 crates/console/tests/drawer_console_pty.py \
  "$CARGO_TARGET_DIR/debug/examples/drawer_console" target/drawer-console/pty-host
```

The standard-library harness launches the compiled executable in real PTYs,
sends terminal key sequences through crossterm, decodes actual cell output and
checks cursor coordinates. Scenarios cover all four edges, both actual openers,
Tab wrapping, explicit Close/Cancel/Confirm versus ordinary Save, disabled and
absent triggers, empty fallback, reentry, resize suspension/recovery, blur,
idle silence, fresh owners on reused terminals, normal exit and a deliberate
I/O error while mounted (`--fail-after-open`). It compares exact original
termios and checks cursor/focus-reporting/alternate-screen restoration. It
records executable/harness hashes and raw transcripts; inability to allocate
a PTY is a failure, never a skip or successful trusted-input claim.

See [VALIDATION.md](VALIDATION.md) for observed results and limits.
