# Console Date Picker (#583)

An isolated, application-owned Console projection of the public headless
`DatePicker` and `Calendar` policies from #799, following the native recipe in
#808. This advances #583; remaining recipe/backend work stays open. It adds no
builtin, tree schema, retained renderer path or new platform abstraction.

The example follows the existing Console Calendar's Monday-first six-row ASCII
presentation and real-cursor day focus, and the Console Dropdown example's
host focus/overlay/event-loop structure. Terminal setup/restoration uses the
public `ConsoleRenderer`, with an explicit alternate screen owned by this
example. Placement and dismissal use public `place_anchored`,
`DatePicker::entry` and `OverlayStack`. Existing Calendar, Dropdown, retained
Console and Toast sources are unchanged.

From the repository root:

```sh
export CARGO_TARGET_DIR="$PWD/target/date-picker-console/native"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
cargo run --locked -p mikui-console --example date_picker
```

Tab reaches the trigger between the host's Before and After controls.
Enter, Space or Down opens it and focuses the active day. O explicitly opens
from any host focus, including no focus. Every opener obeys the same disabled
and viewport guards. O while open refreshes the same overlay, preserving the
active date, local focus and original return destination.

Arrows, Home/End and PageUp/PageDown use Calendar directly. Dates are bounded
inclusively to 2024-01-15 through 2024-03-03, initially active at January 31
with an empty value. Navigation crosses months, clamps at the date bounds,
and never selects. Month controls stop at the bound months. Disabled days
use `(dd)` and the selected value uses `[dd]`; blank cells are inert.

Enter/Space selects and dismisses through DatePicker. Selecting the current
value still dismisses without another change callback. Clear removes the
value and dismisses, including when already empty. Opening resets the day to
the selected value, or preserves the last active date for an empty value.
Tab/BackTab traverse enabled Previous, one roving day, enabled Next and Clear;
crossing an edge dismisses and continues from the saved prior host focus.
Shift+Tab follows the same backward path. Escape restores the actual prior
host focus, including its absence. Covered owners cannot navigate, activate,
paint their day cursor or steal focus on removal.

D is a host structural disabled toggle: disabling while open dismisses;
re-enabling stays closed. R, while closed, toggles the demonstration callback
that reopens after a value change. Callbacks enqueue data only. The owner
drains that data after selection, overlay cleanup and focus return, so one
Escape closes a reentered popup and unchanged values cannot reenter.
Q exits while closed. Host R/Q shortcuts are withheld while the popup owns
input. Releases, explicit repeats and modified editing keys do not activate
or navigate. Classic terminal protocols report repeated bytes as separate
presses without physical release identity; this example makes no physical
held-key suppression claim.

Terminal focus loss is the outside route in this keyboard-only Console slice:
it dismisses via the shared stack policy and clears host focus. Focus gain
does not reopen or select; reentry needs a fresh opener/Tab. Terminal mouse
capture, pointer date picking, nested popups, AT, IME, text/date parsing,
locale and a clock are outside this bounded recipe.

At least 43 columns by 16 rows are required. The popup flips above a
bottom/right trigger and clamps within the usable viewport. All text is
ASCII and clipped; the final terminal column is reserved to prevent wrapping.
Below the minimum, including zero/one-cell sizes, the popup closes, loses its
day cursor and becomes unavailable. Growing again preserves the value but
requires explicit reopening. There is no timer, polling, worker or idle paint.

## Verification

```sh
cargo test --locked -p mikui-console --example date_picker
cargo build --locked -p mikui-console --example date_picker
cargo clippy --locked -p mikui-console --example date_picker -- -D warnings
python3 crates/console/tests/date_picker_pty.py \
  "$CARGO_TARGET_DIR/debug/examples/date_picker" target/date-picker-console/pty
```

The stdlib PTY fixture writes actual key sequences to the master, launches the
final executable and uses the existing Console screen/process helper. It checks
day cursor coordinates, all opener keys, disabled rejection, leap/month/date
bounds, enabled Tab stops, Clear, same-value dismissal, callback reentry,
already-open refresh, outside focus loss/gain, minimum/narrow resize, silence
with no input, fresh state on PTY reuse, normal exit and deliberate I/O error.
It compares termios and requires cursor, focus-reporting and alternate-screen
restoration. Idle silence measures output and unchanged state, not scheduler
wake counts. Repeat/release/covered-owner and zero-size cases additionally
have Rust regressions. PTY allocation failures fail the fixture.

See [validation](VALIDATION.md) for the actual results and host acceptance gap.
