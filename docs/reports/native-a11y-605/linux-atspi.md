# Linux AT-SPI attachment for #605

The [retained example](../../../crates/wgpu/examples/linux_atspi.rs) presents
a WGPU surface on a winit window. Enable `mikui-wgpu/linux-accessibility`
explicitly. It enables the winit shell even with `--no-default-features`
for bitmap rendering. On Linux this uses the existing workspace `mikui-a11y` projection
and a [private C bridge](../../../crates/wgpu/src/app/linux_accessibility/bridge.c)
to system GIO. Building the feature needs a C compiler, archiver, pkg-config,
GIO development files and AT-SPI constants from the system headers. On Debian
install `build-essential pkg-config libglib2.0-dev libatspi2.0-dev`.
Only GIO and its GLib dependencies are linked by the bridge. The default
build needs none of these additional tools or headers. There is no new
Cargo package, AccessKit Unix adapter, policy exception or shared ABI change.

## Host contract

Use [LinuxAccessibility](../../../crates/wgpu/src/app/linux_accessibility.rs)
on the winit thread. Attach one retained app per window before rendering,
create the renderer on `owner.window()`, and forward window events. Use
`redraw` for every presentation and return true only for the frame actually
presented. Call `change` for host edits or `invalidate` before editing the
core through another reference. In `about_to_wait`, call `poll` to service the
private GLib context. Each poll runs up to 32 nonblocking
[iterations](https://docs.gtk.org/glib/method.MainContext.iteration.html)
and admits at most one Focus or Press. An iteration can dispatch all ready
sources at the highest ready priority. Callback count and elapsed time have
no fixed bound. The host schedules the next poll within 16 ms unless it
already polls or wakes sooner. Drop the attachment on close or destruction
before releasing the window.

GIO discovers the accessibility bus via `org.a11y.Bus.GetAddress` on the
session bus or uses an explicit `AT_SPI_BUS_ADDRESS`. The bridge opens a
private connection per attachment. It exports the application root, the
[accessible subtree](https://gnome.pages.gitlab.gnome.org/at-spi2-core/devel-docs/doc-org.a11y.atspi.Accessible.html)
and the [bulk cache](https://gnome.pages.gitlab.gnome.org/at-spi2-core/devel-docs/doc-org.a11y.atspi.Cache.html)
before calling `org.a11y.atspi.Socket.Embed`. Attachment fails if registration
fails. Only the current unique owner of `org.a11y.atspi.Registry` may set
the application root's signed 32-bit `Application.Id`. A GIO proxy tracks
ownership changes on the private context. Other clients can still read
the ID, navigate the tree and invoke supported actions.

Closing fences actions and writes, unregisters the objects, calls `Unembed`
and closes the connection. GIO posts the
[`closed` signal](https://docs.gtk.org/gio/signal.DBusConnection.closed.html)
to the construction context, even for synchronous close. The owner keeps
the desktop, frame and registrations' backing data alive while dispatching
that signal and deferred work. Only teardown may wait for the signal.
The same iteration cap prevents a repeating source from keeping the drain
running indefinitely. A new attachment has a different bus identity.

The [shared owner](../../../crates/wgpu/src/app/retained_accessibility.rs)
uses the same walk and presentation gate as UI Automation. A presented
window maps to a frame, groups to panels, text to labels, headings to headings
with their level, images to images and buttons to push buttons. The elements of
an open overlay have their own roles, states, relations and events (#1339),
listed in the
[overlay report](../overlay-accessibility-1339/README.md#after-the-sixth-product-step). Progress maps to a non-actionable progress bar with Core's status
text as its description. The bridge does not export the AT-SPI Value interface.
A failed presentation withdraws the frame and preserves the last
successful ID allocation for retries. Successful omission, a replaced
tree or a changed action binding retires the old paths. The bridge copies
data synchronously and resolves queries against the current frame. No Rust
pointer or handler crosses into a GIO worker.

Only elements with a route accept `Component.GrabFocus` or `Action.DoAction(0)`,
and `Selection.SelectChild` uses the same press route, as do
`Selection.DeselectChild` and `Selection.DeselectSelectedChild` on a list that
holds several choices.
Success means the request was accepted into the single pending slot.
The owner checks the publication generation, geometry, tree identity,
revision and live route before executing it. Focus state also requires
window keyboard focus. A compositor may decline to activate a window.
A retained status label selected with `with_live_region` emits an announcement
when its name changes. Editing, custom actions and scrolling are outside
this initial interface.

Bounds use the clipped and transformed walk, scaled to physical client
pixels including UI zoom. Window and parent coordinates are supported.
This host has no reliable global origin on Wayland. Screen requests on
this adapter return `INT32_MIN` for both position coordinates and preserve
the measured size.

## Reproduce the checks

Run the following from the repository root on Linux.

`dbus-daemon` supplies an isolated bus for the displayless C regressions.
They check connection finalization and descriptor counts across 20 closes
after warmup, dispatch limits, and ownership transfer between two live peers.

```sh
cc -std=c11 -Wall -Wextra -Werror -Wno-unused-parameter \
  crates/wgpu/src/app/linux_accessibility/bridge_tests.c \
  $(pkg-config --cflags gio-2.0 atspi-2) $(pkg-config --libs gio-2.0) \
  -o /tmp/bridge-tests
timeout 30 dbus-run-session -- /tmp/bridge-tests
cargo test --locked -p mikui-wgpu --features linux-accessibility --lib accessibility
cargo clippy --locked -p mikui-wgpu --features linux-accessibility --all-targets -- -D warnings
cargo build --locked -p mikui-wgpu --features linux-accessibility --example linux_atspi
```

The [independent libatspi client](linux-atspi.py) requires `python3-gi`,
`gir1.2-atspi-2.0`, `at-spi2-core`, `dbus-daemon`, Sway, wtype and a Vulkan
driver such as Mesa Lavapipe. Run as an unprivileged user in a disposable
Linux environment. The virtual keyboard gives headless Sway a keyboard
seat. The client closes only the two processes it started.

```sh
(
export XDG_RUNTIME_DIR="$(mktemp -d)"
export HOME="$XDG_RUNTIME_DIR"
export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1
export WGPU_BACKEND=vulkan
unset AT_SPI_BUS_ADDRESS DISPLAY WAYLAND_DISPLAY SWAYSOCK
dbus-run-session -- bash -eu <<'SH'
echo "xwayland disable" > "$HOME/config"
sway -c "$HOME/config" >"$HOME/sway.log" 2>&1 &
compositor=$!
trap 'kill "$compositor"' EXIT
for i in {1..50}; do
    for socket in "$HOME"/wayland-*; do
        if [ -S "$socket" ]; then export WAYLAND_DISPLAY="${socket##*/}"; break 2; fi
    done
    sleep .1
done
export SWAYSOCK="$HOME/sway-ipc.$UID.$compositor.sock"
wtype -s 60000 -k Shift_L &
keyboard=$!
trap 'kill "$keyboard" "$compositor"' EXIT
sleep .2
python3 docs/reports/native-a11y-605/linux-atspi.py "${CARGO_TARGET_DIR:-target}/debug/examples/linux_atspi"
SH
)
```

The client discovers the process through the desktop and walks its children.
It checks roles, names, bounds, disabled state and focus, exercises Press and
receives the announcement. It verifies distinct IDs for two live applications
and checks that a separate peer can read each ID but cannot change it.
It holds references across rebinding, removal,
reinsertion and shutdown.

## Orca window activation

The frame exports the `active` state with the window's keyboard focus,
independent of focus on a button inside it. A change emits
`StateChanged("active")` first, so libatspi's cached state is current, then
`window:activate` or `window:deactivate`. A commit announces the tree, then
activation, then which control gained focus (`/atspi/activation-before-focus`).
Close tries to deliver the deactivation before the transport shuts down.
Teardown makes no synchronous GIO call: each one creates a fresh main context
(an eventfd or pipe) and GLib aborts if that allocation fails, which is exactly
when descriptors are scarce. Delivery, `Unembed` and the connection close are
asynchronous operations on the bridge's private context; their callbacks only
decrement a pending count.

Everything close needs is acquired before the attachment is exposed, while
resources exist: a duplicate of the socket descriptor and one parked teardown
thread. If either cannot be acquired, attaching fails cleanly: the transport is
cut, the connection is closed and drained locally, and `connect` returns no
bridge. Close itself therefore never has to create a descriptor or a thread. It
arms the thread, which shuts the socket down through its own descriptor 500 ms
later (so GIO closing its descriptor cannot race it, and pending operations
complete with an error). If completions are still outstanding at a 3 s hard
deadline, the owner returns and the same thread takes the whole bridge over,
drives the private context until every completion and the `closed` signal have
arrived, and releases it, so nothing is freed under a late callback and no
queued task, context or descriptor is stranded. The budget bounds transport
waiting, not local teardown, so tests assert a margin (under 1.5 s). Test seams
and observations are per bridge and compiled only into the test translation
unit.

Regressions: `/atspi/stalled-close`, `/atspi/stalled-registered-close`,
`/atspi/unembed-unanswered`, `/atspi/acquire-dup-fails` and
`/atspi/acquire-thread-fails` (a stalled peer, acquisition injected to fail),
`/atspi/attach-dup-fails` and `/atspi/attach-thread-fails` (the real attach
returns no bridge and leaves the descriptor count at baseline),
`/atspi/late-close-callback` (the owner gives up at 100 ms, the callback lands at
400 ms; the connection is finalized and descriptors return to baseline), and
`/atspi/full-table-close` and `/atspi/full-table-late-close`, which run in their
own process with their own descriptor limit, fill the table after attachment,
and then close a registered bridge (the second with a late callback); any
synchronous call, or an attempt to create a descriptor or thread, would abort or
hang them. Blur republishes the
tree and libatspi disposes the old accessible, so the client takes a fresh
frame reference before the gain check. Withdrawing the tree for a resize or
a failed presentation changes nothing, so a window that keeps focus is not
re-activated. Closing an active window deactivates it before teardown, using the retained
frame path even if the tree was withdrawn and not yet republished
(`bridge_tests.c`, `/atspi/close-after-withdrawal`).
[linux-atspi-activation.py](linux-atspi-activation.py) checks gain and loss
on one held frame, the resize case, close and reopen, using the same Sway
recipe as above.

Without activation Orca 43.1 never sets its focus locus, so it stays
silent for every control. With it, Orca logs the frame and
each focused push button; a disabled button refuses focus. This
was measured with Orca 43.1 on Debian 12, headless Sway and Xwayland
(Orca aborts without `DISPLAY`), driving focus and Press through the
independent client. Orca's own speech log is the evidence. Audible
synthesis, physical key navigation (Tab, Shift+Tab, Return) and Orca
reading `Announcement` events were not exercised.

Live-region path, traced from source. The example's `with_live_region` label
becomes a `live` node; when its name changes the commit emits
`PropertyChange(accessible-name)` and then `Announcement` (detail1 = polite,
payload = the new name) from the label's path. Orca 43.1 as packaged on Debian
12 cannot speak that: its `liveRegionManager.handleEvent` is reached only from
the web script's live-region branch, which needs `container-live` attributes
that the bridge does not (and, for a native label, should not) invent. The
default script has no `object:announcement` handler, and its name-change path
speaks only for the focused object. Measured on Orca 43.1 with the production example: an independent libatspi
listener received `object:announcement` for "Count 0" to "Count 1", Orca's debug
log never mentions it, and Orca submitted nothing for "Count 1". This is a
runtime gap for Orca 43, not an acceptance result. Every other path in the
packaged default script that could present the change needs a cause the label
cannot honestly have: `onNameChanged` and `isPresentableTextChangedEventForLocusOfFocus`
require the object (or its parent) to be the locus of focus, and text-changed
events from a `label` role are ignored outright; `onShowingChanged` speaks only
`notification` roles, which would change the control's role and duplicate the
`Announcement` in a newer Orca. Moving focus to the label would steal it. In the packaged Orca 43.1 default script no route
was found that avoids both a role or focus change and duplicate speech in a newer
Orca; this is a reading of that one script, not a claim about every possible
projection. The bridge keeps emitting the single `Announcement` after the name
change. `linux-atspi-live.py` records three observations separately (system
AT-SPI event, Orca's debug log, Orca's `SPEECH OUTPUT:` lines). Use
`--expect silence` to document the Orca 43 gap and `--expect speech` as the
acceptance check on an Orca that handles `Announcement`. Audible output stays
unexamined. The Debian 12 / Orca 43.1 result above is the measured one. A replay on
Debian 13 with Orca 48.1, whose default script registers `object:announcement`
in upstream source, is prospective and has not been run. Live-region speech
remains open until `--expect speech` passes on an allocated exact head with
such an Orca.

Screen coordinates stay `INT32_MIN`. Wayland offers a client no global
origin, and moving the window in Sway changed the compositor's rectangle
without changing any value the client can read. Sway IPC is not a supported
source for an adapter, so global coordinates remain an open #605 blocker.
