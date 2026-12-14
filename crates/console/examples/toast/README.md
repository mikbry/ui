# Console Toast recipe under #597

Run the isolated, caller-owned projection after #800:

```sh
cargo run --locked -p mikui-console --example toast
```

N pushes a persistent Info notification; T pushes a Warning that expires after
two seconds. V pushes nine numbered notifications to demonstrate bounded
overflow. Arrivals never enter browse mode or change the surrounding host
stop. Tab/Shift+Tab cycle three fixed host stops. B explicitly browses visible
rows, newest first; Up/Down move the local cursor without wrapping. R marks
the selected row read, M toggles its compact form, X dismisses it, and
Enter/Space asks the host to dismiss it and create a persistent replacement.
Escape leaves browse mode without dismissing anything. Tab/Shift+Tab leave
and continue traversal from the saved host stop. While browsing, background
N/T/V/H/C/Q shortcuts are inactive. H toggles history in spare terminal rows;
C clears history; Q quits from the host.

The recipe consumes `mikui_core::headless::toast::ToastStack` from #720.
Dismiss/read/minimise and history use the existing lifecycle and stable
`ToastId`/`ToastTarget` values. Active storage remains oldest first; this host
caps it at eight by dismissing the oldest on overflow. Core history retains
its 50-entry cap and dismissal order. Projection geometry, notification
observation and deadlines each retain at most eight active IDs. Clearing
history never recycles IDs. The core model, DOM and WGPU behavior are unchanged.

The event-loop owner keeps one absolute `Instant` per timed entry. It polls
only until the nearest deadline, expires due IDs before routing new input,
and removes dead deadlines during lifecycle cleanup. Without deadlines it
uses blocking `read()`, with no idle tick, redraw or worker. Read, compact,
browse, terminal blur and narrow sizes never pause, restart or otherwise
alter deadlines. Each expiry dispatches the same core dismissal as X, marks
the row read and restores its full history form. There is no motion or
reduced-motion timing fork. A stale dismissal cannot address a replacement.

The local Replace demonstration finishes dismissal, timer cleanup and cursor
recovery before running host code that pushes the replacement. No queue/model
borrow, row index or post-action cleanup crosses into that new lifetime.
A duplicate saved dispatch for the old ID is a no-op. This is a fixed host
action, not a new shared Toast action-button or callback API.

The host retains its actual prior stop, including absence after terminal
focus loss. Expiry outside browse mode never changes it. If the browsed row
leaves, the cursor moves only to an original visible survivor, by distance
in the old order, preferring the following older row on a tie. With no such
survivor, browsing ends at the saved host stop; a replacement never inherits
the old cursor. Terminal blur clears both local and host cursors, without
dismissing notifications. Focus gain never restores or activates them.
Only fresh, unmodified presses act, with Shift+Tab allowed for traversal.
Reported repeats/releases and modified actions are ignored. Legacy terminal
autorepeat can arrive as indistinguishable fresh presses; physical key
identity and duplicate suppression are outside this recipe.

The view shows at most three newest cards, two lines each; compact cards
hide their control-hint line. Hidden counts make viewport overflow explicit.
Below 28x9 cards are suspended; no model entry or deadline is lost. A resize
that hides the cursor leaves browse mode, and widening does not reenter it.
Painting sanitizes terminal controls, clips whole grapheme clusters by cell
width, and reserves the final column/row against wrap and scroll. Every event
or expiry clears the prior frame before repainting, so moved/dismissed rows
leave no stale cells. There is no periodic countdown repaint.

The separate `Announcements` counter and `Latest` severity/message status
observe new unread active IDs in push order, including equal messages with
different IDs. Read arrivals are remembered silently. Read, compact, expiry,
history, resize and repaint do not advance or replay that observation. The
latest status persists after dismissal; it is not an active notification or
history archive. This is visible terminal status, without terminal bells,
focus changes, an OS accessibility bridge or claims about spoken output.

Terminal entry and restoration reuse `ConsoleRenderer`, with #800's guard
installed before the first fallible operation. Normal exit, I/O errors and
Rust unwinding attempt focus-reporting disable and cursor/raw-mode cleanup.
Renderer cleanup attempts raw-mode restoration even if output fails.
`--fail-after-input` deliberately returns an I/O error for the PTY negative.

## Verification

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
cargo test --locked -p mikui-console --example toast
cargo build --locked -p mikui-console --example toast --target-dir target/toast-console/native
python3 crates/console/tests/toast_pty.py target/toast-console/native/debug/examples/toast target/toast-console/pty
```

The ten regression tests cover lifecycle/timer invariants, batched expiry,
bounded history and overflow, stable stale actions, reentrant replacement,
original-survivor cursor recovery, input guards, blur/resize, independent
owners, silent observation and Unicode/control-safe emitted cell bounds,
including zero/tiny/maximum sizes and output errors.

The Python standard-library harness reuses Console Carousel's real PTY session
and screen decoder and Dropdown's idle-silence check. It launches the actual
binary and sends bytes; no model calls simulate expiry. Scenarios check read,
compact and dismissal, real deadline wake without input, cancelled-deadline
silence, host focus, reentrant replacement, deterministic stacking, narrow
resize with expiry still running, fresh state on a reused PTY, and termios,
cursor and focus-reporting restoration after normal and deliberate error exits.
PTY allocation errors fail the run. See [VALIDATION.md](VALIDATION.md) for
the observed results and environment limits.

## Remaining scope

This advances existing [#597](https://github.com/mikbry/ui/issues/597) without
closing it. The bounded recipe does not add `NodeKind::Custom` lowering,
bridge/walker integration, scrolling older active rows, arbitrary action
callbacks, mouse capture, general overlay composition, an OS accessibility
adapter or terminal screen-reader acceptance. It is an in-flow list, so it
does not create an `OverlayStack` entry or compete for modal dismissal.
For normal retained tree integration and the shared deadline owner, see the
[Console viewport](../../../../docs/toast.md#retained-console-viewport).
