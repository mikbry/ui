# Wayland text-input-v3 session probe (#676)

This Linux-only diagnostic uses an XDG toplevel, two Mikui
`TextEditState` fields and a scripted input-method-v2 client on a second
connection. Both clients talk to the compositor. Independent roundtrips
let the input method finish while the UI still has unread events. A separate
UI queue also allows retirement between receiving `Done` and applying edits.

The package is outside the default workspace members. It adds one locked
Linux dependency, `wayland-protocols-misc` 0.3.12 (MIT), for the input-method-v2
bindings. The other dependencies were already in the lockfile. Production
winit routing, X11, Windows and AppKit are unchanged.

## Reproduce

On Linux, build at the workspace root. The live test needs Sway, swaymsg,
a headless wlroots backend with Pixman, and GNU timeout. Run the script as
an unprivileged user. It starts a private compositor, adds a second seat,
runs the probe and stops that compositor. Pass the binary path as its first
argument when using a custom Cargo target directory.

```sh
cargo build --locked -p wayland-ime-probe
cargo test --locked --all-targets -p wayland-ime-probe
cargo clippy --locked --all-targets -p wayland-ime-probe -- -D warnings
examples/wayland-ime-probe/headless.sh >probe.log 2>wire.log
```

Check for `Wayland IME probe passed on 2 seat(s)` in `probe.log`.
`wire.log` contains the Wayland client trace from both connections. The
binary's `--headless` flag opts into registering an input method on every
advertised seat. Use it only with an isolated compositor.

## Ownership and recovery

- Each text-input object counts actual commits with wrapping `u32` addition.
  The last 64 serials map to an enabled session or a disable tombstone.
  Equality handles wrap through zero. A batch that first arrives after
  eviction is unknown and gets discarded. A previously resolved batch keeps
  its token even after eviction. The wire cannot distinguish two identical
  serials a full counter cycle apart.
- Every enable allocates a fresh session identity, including a return to the
  same field. The UI thread owns both the token and the model. A committed
  disable separates owners. Leave immediately retires the token and cancels
  preedit. If the object was enabled, the next enter commits the pending
  disable because the compositor ignores requests between leave and enter.
- At `Done`, the adapter takes the double-buffered edits and resolves the
  serial before queuing. A mismatch in the active session immediately holds
  outgoing updates, including cursor moves before UI delivery. The UI applies
  batches in order and rechecks ownership. A matching `Done` that drains
  the session's queue releases the hold even if its edit fails. The update
  carries the last valid surrounding text and the latest cursor rectangle.
  A focus reset discards the hold and the next enable sends a fresh snapshot.
- Delivery stages the
  [protocol sequence](https://wayland.app/protocols/text-input-unstable-v3#zwp_text_input_v3:event:done)
  on a copy. The field keeps its full text. Before inserting preedit, the
  adapter prepares up to 4,000 UTF-8 bytes around the complete selection and
  rebases the cursor and anchor. Invalid ranges, a selection over 4,000 bytes
  or a NUL in the wire text reject the transaction. Focus changes validate
  the target snapshot before sending either disable or enable.
- The fixture uses single-line text, scripted geometry and a static seat
  list. It does not render a caret or candidate popup. The proof covers
  compositor-generated serials. An input
  method submitting stale text *after* the compositor has attributed it to
  the new session cannot be distinguished by text-input-v3 alone.

## Observed trace

On 2026-12-14, Debian 12 arm64 in Docker, Sway 1.7-6 with wlroots 0.15.1-6,
headless Pixman and Rust 1.100.1 passed three debug and three release runs.
Each run exercised both seats sequentially (globals 36 and 39). The table
summarizes the same text-input-v3 counters on each independent object.
Input-method-v2 counts its own done events separately.

| Scenario | Client requests and compositor events | Observed model and input method |
| --- | --- | --- |
| A → B, unread events | Enable A 1, disable 2, enable B 3, then Done 1 with preedit `旧`, commit `old` and delete 1 byte | Retired. Replaying without the token changed a copy of B to `old旧`. Done 3 committed `新` once. Update 4. |
| A → none → B, queued on UI | Disable 5, enable A 6, queue Done 6, disable 7, enable B 8 | Done 6 and 8 both carried only `新`. Only 8 applied. Update 9. |
| Delayed same-session edit | Done 9 inserted `+`. Updates 10 and 11 preceded Done 9 carrying `!`. The cursor moved from x=24 to 36 before delivery. Two Done 11 batches carried `?` and `.`. | The model contained `B新新+!` while the method still saw `B新新+`. No request sent x=36. Update 12 sent `B新新+!?.` and x=48 after both batches. |
| Leave and reenter | Queued Done 12, switched to another toplevel, disabled at 13, returned and enabled B at 14 | Retired `late` despite the same field name. Done 14 inserted `🙂`. Update 15. |
| Atomic edit | Done 15 deleted four bytes, committed `中` and marked `文` | Model ended in `中文`. Update 16 excluded the preedit. Disable 17 removed only the marked text. |
| Rejected delete after a delayed edit | Enable A 18, update 19, then Done 18 appended `🙂` and Done 19 requested a one-byte deletion | The deletion would split the emoji. Update 20 sent `A🙂` at x=72 with both offsets at byte 5. Update 21 moved to x=84. A four-byte deletion restored `A` at 22. |
| Rejected delete after a matching edit | Two Done 22 batches carried the same emoji and one-byte deletion | Update 23 sent `A🙂` at x=72 after rejection. Update 24 moved to x=84. A four-byte deletion restored `A` at 25. |
| Long field | Two commits of 500 emoji each. Disable 28, re-enable 29, disable 30. | A retained 4,001 bytes. Update 27 and enable 29 each delivered 1,000 emoji (4,000 bytes) with cursor and anchor at byte 4,000. |

Running the delayed edit and long field against the fence from `d9e9c845`
reproduced the extra x=36 request and the length assertion on the second
emoji commit. Against `e3dd85d5`, both rejected-delete scenarios preserved
`A🙂` in the field but left the input method at `A` without the x=72 update.

The deterministic Linux tests additionally exercise counter wrap, eviction,
unknown and disabled serials, crossed seat tokens, malformed ranges and
partial batches. Physical keyboard/IME input, other compositors, simultaneous
seat interaction and production backend migration remain unverified.
