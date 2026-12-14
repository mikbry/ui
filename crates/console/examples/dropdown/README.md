# Console Dropdown recipe under #597

Run the isolated action menu with its View submenu:

```sh
cargo run --locked -p mikui-console --example dropdown
```

Tab/Shift+Tab cycle the host's before, trigger and after stops. Enter/Space
on the enabled trigger opens the menu. Up/Down wrap and skip the disabled
Delete action. Right, Enter or Space on View opens its submenu and highlights
Details. Up/Down in View wrap and skip the disabled Preview action. Left or
Escape returns to the View row. Escape at the root closes the menu. Enter or
Space activates the highlighted leaf, closes both levels and records its
action. Reopen asks the host to open a fresh menu after cleanup. Tab/Shift+Tab
dismiss both levels and continue host traversal from the restored prior
host focus. D toggles the trigger's disabled state. O explicitly opens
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
thread. Root and View callbacks queue their own action identities. The host
drains the queue after the shared binding removes the entry and returns focus.
Opening an already-open menu refreshes its bounds without duplicating
an entry or replacing its prior return identity. Only the top owner handles
keys; cleanup removes this menu by identity. The `OverlayEntry::trigger`
stores the actual prior host focus, including no focus for an explicit host
open after terminal blur. Terminal focus loss dismisses and clears the local
cursor; focus gain never opens the menu or steals focus. The example's host
stops are fixed identities and remain mounted for its entire life.

Shared placement anchors the root near the bottom/right corner. At 42 columns
or more, the submenu appears beside the View row. In narrower terminals, it
uses the root panel with a View heading. Painting clips host text and leaves
the final terminal column unused to avoid wrapping. Below 28×9, the menu
closes and restores host focus. Valid resizes preserve both highlights and
return identity for an open menu. Every handled event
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
disabled trigger/rows, root and submenu selection, prior host focus, Escape,
forward/backward Tab, terminal focus loss, reentrant reopening, bounds and
resize recovery, fresh state on the same PTY, and termios/cursor/focus-reporting
restoration after both normal and deliberate error exits. Its idle/no-input
negative waits with the menu both closed and open, requiring a live process,
no emitted bytes, and unchanged screen/action state. No worker-wake behavior
is claimed for an example without workers.

The real macOS PTY passed all five scenarios, including nested navigation,
idle silence and terminal restoration on normal and error exits. See
[VALIDATION.md](VALIDATION.md) for the matrix and terminal results.

## Remaining scope

This keyboard-driven recipe covers the Console nested Dropdown slice of
[#597](https://github.com/mikbry/ui/issues/597). The parent issue tracks native
WGPU nesting, Menubar and the cross-backend Toast checks.
