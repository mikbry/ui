# Console generic Dialog

```sh
cargo run --locked -p mikui-console --example generic_dialog
```

This separate keyboard/cursor fixture projects the shared headless Dialog and
OverlayStack. It preserves the existing Sheet, alert and confirm adapters.
It adds no retained-control registration or general Console focus changes.

Tab/Shift+Tab traverse the host before/trigger/after stops. Enter/Space on the
enabled trigger opens the named settings panel. O opens programmatically from
the actual current host focus. Tab/Shift+Tab wrap inside the topmost panel.
Enter/Space on Edit increments an edit counter and keeps the Dialog open.
Cancel, Confirm and Close are explicit controls with different typed reasons;
only Confirm increments the action counter. Escape never confirms. Confirm and
reopen commits close, restores host focus, notifies once and opens a fresh life.
The saved old generation is then rejected, with a visible stale counter.

Nested Dialog opens from an owned parent control and restores that exact
control. Foreign overlay demonstrates a separately owned entry sharing the
stack: Enter acts only there, Escape uncovers the parent without dismissing it,
and U unmounts the covered parent without stealing foreign focus. The exposed
parent receives only the next input event. Q is an explicit process shutdown
shortcut, including while a modal is open.

Fixture controls D and V toggle the original trigger's live disabled/mounted
eligibility, including while open. E switches to empty content, whose panel
identity becomes the programmatic cursor fallback and never an activation.
X makes the example editor consume the next Escape. P requests programmatic
close. Modified Escape stays owned without dismissing. Terminal blur keeps
the Dialog open; focus reporting does not synthesize application actions.

## Host contract

Use `mikui_console::generic_dialog::ConsoleDialogLayer` on the event-loop thread.
Mount unique panel identities, disjoint from controls and other overlays. Call
`open` with the shared `DialogOpenReason`, viewport cells, ordered controls and
an exact-generational live eligibility query. Repeated open is a no-op. Refresh
owned controls/eligibility after content changes, including while covered.
The owner repairs its local cursor only when topmost. Keep the actual host
cursor synchronized with `focus()` and apply `DialogClosed::refocus` immediately.
An absent/disabled/removed/replaced or newly covered opener is not restored.

Route each crossterm KeyEvent once through `key`, before background dispatch.
Pass `handled = true` when a descendant editor consumed it. Its `target` is
the original top identity; foreign owners route their own input and never
redispatch a dismissal event to an exposed Dialog. All keys stay modal-owned,
including unhandled editing keys. Repeat/release events never activate or
dismiss; known key tails remain consumed after close/reentry. Ordinary legacy
terminals can report physical autorepeat as fresh Press events: physical key
identity cannot be guaranteed without repeat/release metadata.

`key` returns ordinary content activation with a `DialogGeneration`. After
application validation, request explicit CloseControl/Cancel/Confirm using that
token and a live owned control. Tokens belong to this owner and successful
opening life. Rejected, duplicate, stale and covered user requests do nothing.
Programmatic close/unmount can remove a covered owner by identity. Returned
typed reasons are notifications, not application actions. There are no stored
callbacks or pending domain actions; apply state/focus results, release the
owner borrow, then invoke application code so synchronous reentry is safe.

`unmount` reports Unmount once for an open life. `shutdown` removes all owned
panels, leaving foreign stack entries alone, and validates focus destinations
against the final surviving stack. Consume all shutdown focus results before
callbacks. The fixture separately cleans up its own foreign entry. Its guard
is installed before terminal entry and cleans up active Dialogs, focus reporting,
cursor and raw mode on normal exit, I/O errors and Rust unwinding. Deliberate
`--fail-after-input` and `--panic-after-input` controls test active-life cleanup.

Painting is bounded to a centered 52x8-cell maximum, clipped by grapheme display
width with control characters filtered. The final terminal column remains unused
to avoid wrapping. Invalid dimensions suppress painting while retaining modality
until explicitly closed. The fixture requires 64x12, explicitly closes with
Programmatic below that size and does not reopen on resize recovery. Every
event redraws the background to erase stale rows. With no input, the reader
blocks; there are no timers, workers or idle output.

This is a bounded host-owned projection, without tree-walker/bridge integration,
terminal mouse capture or OutsidePress input, arbitrary layout, scrolling,
portal/animation/form integration, or terminal accessibility acceptance.

## Verification

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR=target/generic-dialog-console/native
cargo test --locked -p mikui-console --test generic_dialog
cargo test --locked -p mikui-console --example generic_dialog
cargo build --locked -p mikui-console --example generic_dialog
python3 crates/console/tests/generic_dialog_pty.py \
  "$CARGO_TARGET_DIR/debug/examples/generic_dialog" target/generic-dialog-console/pty
```

The PTY test uses real terminal bytes and the actual compiled binary, including
CSI-u repeat/release decoding through crossterm. It checks all distinct reasons,
ordinary content activation, actual opener restoration and invalidation, empty
content, nested and foreign topmost routing, covered unmount, reentry/stale
completions, editor-consumed/modified Escape, terminal blur, resize/recovery,
idle silence, same-PTY restart, active nested shutdown, and termios/cursor/focus
reporting restoration after normal, deliberate I/O-error and panic exits.
Allocation failures fail the test and cannot count as terminal acceptance.
See [VALIDATION.md](VALIDATION.md) for observed results.
