# Console Dropdown recipe under #597

Run the isolated, one-level action menu:

```sh
cargo run --locked -p mikui-console --example dropdown
```

Tab/Shift+Tab cycle the host's before, trigger and after stops. Enter/Space
on the enabled trigger opens the menu. Up/Down wrap and skip the disabled
Delete action; Enter/Space confirms the highlighted action. Duplicate closes
and records one action. Reopen records one action and asks the host to open a
fresh menu after the previous overlay's cleanup. Escape closes without an
action. Tab/Shift+Tab dismiss and continue host traversal from the restored
prior host focus. D toggles the trigger's disabled state. O explicitly opens
from the current host stop, including when the trigger is disabled. Q exits
from the host; while the menu is open, it owns these background shortcuts.

The recipe projects `mikui_core::headless::Dropdown`, without changing the
existing MenuList projection. It uses `OverlayStack`, `OverlayBinding`,
`DismissOn::popover`, `place_anchored`, Console's `to_core_key`, crossterm's
blocking event reader and `ConsoleRenderer`'s terminal entry/restoration.
Only fresh, unmodified presses act; Shift+Tab is the traversal exception.
Key repeats and releases do not activate. Ordinary legacy terminals may
report autorepeat as fresh presses; this recipe does not claim physical
key identity or duplicate suppression where the terminal supplies none.

The example owns one fixed model and its overlay stack on the event-loop
thread. Its callback queues an index; host actions run only after the shared
binding removes the old entry and returns focus, with no queue/model borrow
held. Opening an already-open menu refreshes its bounds without duplicating
an entry or replacing its prior return identity. Only the top owner handles
keys; cleanup removes this menu by identity. The `OverlayEntry::trigger`
stores the actual prior host focus, including no focus for an explicit host
open after terminal blur. Terminal focus loss dismisses and clears the local
cursor; focus gain never opens the menu or steals focus. The example's host
stops are fixed identities and remain mounted for its entire life.

The three ASCII rows occupy 24 cells. Shared placement flips/clamps against
the current viewport near its bottom/right corner. Painting clips host text
and leaves the final terminal column unused to avoid wrapping. Below 28x9,
the menu closes and restores host focus; valid resize does not reopen it.
Valid resizes preserve highlight and return identity. Every handled event
redraws the background so dismissed or relocated rows cannot remain visible.
With no input or resize/focus event, the reader blocks and emits no output.

A guard is installed before terminal entry. Normal exit, event/read/write
errors and Rust unwinding attempt focus-reporting disable and renderer
cleanup; the renderer attempts raw-mode restoration even if output fails.
`--fail-after-input` deliberately returns an I/O error for the cleanup test.

## Verification

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
cargo test --locked -p mikui-console --example dropdown
cargo build --locked -p mikui-console --example dropdown --target-dir target/dropdown-console/native
python3 crates/console/tests/dropdown_pty.py target/dropdown-console/native/debug/examples/dropdown target/dropdown-console/pty
```

The Python standard-library test allocates real PTYs, launches the actual
binary and sends terminal bytes. It checks screen state and action counts,
disabled trigger/rows, keyboard selection, prior host focus, Escape,
forward/backward Tab, terminal focus loss, reentrant reopening, bounds and
resize recovery, fresh state on the same PTY, and termios/cursor/focus-reporting
restoration after both normal and deliberate error exits. Its idle/no-input
negative waits with the menu both closed and open, requiring a live process,
no emitted bytes, and unchanged screen/action state. No worker-wake behavior
is claimed for an example without workers.

The real macOS PTY passed all four scenarios, including idle silence and
terminal restoration on normal and error exits. See
[VALIDATION.md](VALIDATION.md) for the matrix and terminal results.

## Remaining scope

This advances existing [#597](https://github.com/mikbry/ui/issues/597) after
the DOM and native WGPU recipes; it does not close the issue. This bounded
keyboard/cursor example adds no terminal mouse capture or outside-pointer
dismissal, nested menu/Menubar, dynamic rows, typeahead, general modal
composition, Custom-node walker/bridge integration, or terminal accessibility
acceptance. Other overlay owners are responsible for routing their own keys,
painting and lifecycle. Dialog and Toast's remaining backend work stays on
the existing issue. No public tracker changes are part of this work.
