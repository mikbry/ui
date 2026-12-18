# AppKit surface attachment and resize probe (#676)

The fixture uses [`mikui_native::appkit::AppKitWindow`](../../crates/native/src/macos/window.rs)
for its window lifetime, content metrics and coalesced redraw notifications.
The probe drives application launch and event dispatch, attaches its own
rendering child, and drops the WGPU surface before the child and window.

## Owned-window input

```sh
cargo run --locked -p appkit-surface-probe --no-default-features -- --input-interactive
```

Move the pointer, click, scroll, or press keys and modifiers in the window
to see the owned snapshots. The host captures each event in its AppKit pump
and dispatches the original through `NSApplication`.

Create an attachment with `AppKitWindow::input_session()`. Offer the live
`NSEvent` to `snapshot` on the main thread, before dispatch or queueing, and
use `accepts` when delivering a queued snapshot. Notify the attachment when
the host's input target loses or gains focus. On focus loss or attachment
replacement, queued snapshots from the previous session become stale.

WGPU hosts can use `mikui_graphics::input_router::appkit::AppKitInputRouter`
to check the session and route into the existing pointer/key handling in
one call. Pass the current hit entries and the host UI scale used for their
layout (1.0 at default zoom). The router combines it with the backing scale
captured by AppKit. Scroll snapshots carry both axes and distinguish line
units from logical points. Apply the host's scroll policy using the captured
top-left position and original AppKit scroll signs.

For each accepted snapshot, synchronize all overlay bindings and claim any
typed Dialog dismissal before handling the routing verdict or delivering
another snapshot. An ignored Tab can close a popover and still fall through
to host handling. Apply the same dismissal synchronization after focus loss.
In a synchronous pump, this delivery runs before native dispatch.

```rust,ignore
if let Some(snapshot) = unsafe { bridge.session().snapshot(event) } {
    if let Some(outcome) = bridge.route(&snapshot, host.hit_entries(), host.ui_scale()) {
        let dialog_dismissal = bridge.router_mut().take_dialog_dismissed();
        // Call each OverlayBinding::sync_after_route and claim unbound
        // dismissals, then apply their closes and focus destinations.
        host.sync_overlay_dismissals(bridge.router_mut());
        if let Some((node, closed)) = dialog_dismissal {
            host.apply_dialog_dismissal(node, closed);
        }
        host.handle_routed_input(&snapshot, outcome);
    }
}
// The pump sends the original non-null event through NSApplication once,
// regardless of snapshot acceptance or routing verdict.
```

Keep the hit entries current as the host applies dismissals. The
[WGPU input probe](../../crates/graphics/examples/appkit_input_probe/README.md)
exercises this delivery order with native Tab and Escape snapshots.

## Host-owned view attachment proof

```sh
cargo run --locked -p appkit-surface-probe --no-default-features -- --host-smoke
cargo run --locked -p appkit-surface-probe -- --host-surface
python3 examples/appkit-surface-probe/tools/validate_attachment.py
python3 examples/appkit-surface-probe/tools/validate_attachment.py --mode matrix
```

The standalone fixture owns one NSWindow and two pre-existing, layer-backed
child NSViews with native host controls. The attachment borrows a typed target
lease and inserts only its own NSTextInputClient rendering receiver beneath
those controls. It never replaces a host content view, target layer, sibling,
delegate or menu, and never changes borrowed window chrome or launch policy.
Only the existing standalone helper owns application launch and window teardown.
No external application or production renderer is involved.

Three host-view lifetimes each replace A → B → A. Each replacement ends the
old GPU lease and text context before removing its receiver, then starts a
fresh immutable session generation. Old queued frame/focus requests and native
commits to retained retired receivers cannot reach the new attachment. Native
composition cancellation, explicit focus restoration, host focus handoff,
ordered sibling preservation, actual child resize, native control/receiver/
outside hit tests and repeated detach run against real AppKit objects. A
nonattached target is rejected before creating a session. A second fixture-owned
window, created after presentation attempts, verifies wrong-window rejection
without repeating application launch setup. The host retains
its targets after detach and destroys them only after all attachments end.

`--host-smoke` needs no GPU. With surface disabled its normal/build dependency
tree contains this package and the dependency-free `mikui-native` crate. `--host-surface` uses the same scoped surface
adapter as the owned probe, targeting the attachment's nested rendering view.
Its borrow prevents detach while a surface exists; current observed native
bounds/backing metrics configure Metal. Real zero-size bounds skip GPU work;
revoking an existing surface session rejects another frame before acquisition.
Successful acquisition must be followed
by submission, presentation and GPU completion before resize/detach. An
unavailable drawable is logged with native window occlusion; cleanup and the
remaining native lifetimes continue, and exit 2 reports incomplete presentation.
There is no retry or successful-present substitution for an occluded result.

The host supplies a main-thread lifetime lease and coordinates target geometry
and destruction. The bounded existing event pump is a diagnostic host driver,
not an arbitrary external loop integration or scheduler. Native selector/hit
checks do not establish physical input, IME delivery, Retina transitions or
visual composition. See the [attachment record](../../docs/reports/appkit-attachment-676/README.md)
for SDK/architecture evidence, validation and remaining acceptance work.

## Controlled chrome and materials proof

The intermittent activation-policy mismatch recorded after #811 has a separate
[native diagnosis and session qualification](../../docs/reports/appkit-policy-676/README.md).
Use the serial baseline comparison below on an unlocked desktop:

```sh
python3 examples/appkit-surface-probe/tools/validate_activation_policy.py
```

It compiles the unchanged public #802 control and current native-only source
for arm64 and x86_64, then runs fresh processes in alternating order. A native
driver checks actual foreground ownership, restores the prior foreground app
when it still owns the handoff, and records the child's original exit status.
Exit 3 means foreground qualification was unavailable; it is not acceptance.
`--observe-unavailable-session --trace` additionally records unqualified chrome
runs and native idle/windowless controls, with a separate diagnostic observer.
The observer forwards original results, including failures; it is never linked
into the probe. No policy repair or material-sequence change is made.

```sh
cargo run --locked -p appkit-surface-probe --no-default-features -- --chrome-smoke
cargo run --locked -p appkit-surface-probe --no-default-features -- --chrome-interactive
python3 examples/appkit-surface-probe/tools/validate_chrome.py
python3 examples/appkit-surface-probe/tools/validate_chrome.py --mode matrix
```

This mode uses the existing owned main-thread host with no WGPU setup.
Three attachment lifetimes switch normal/full-size content, resize the real
window, measure content-layout insets and titlebar/traffic-light frames,
and check native hit tests through the frame and material views. A stable
foreground button excludes its rectangle from a measured custom drag strip.
Only the optional 15-second interactive mode can start a drag, using the
[original native mouse-down event](https://developer.apple.com/documentation/appkit/nswindow/performdrag(with:)).
Native titlebar events retain ordinary AppKit dispatch; custom-strip
double-click preferences are not implemented. No synthetic event is injected.

Sidebar/content materials check OS/class/selectors before NSVisualEffectView
creation, keep blend/state separate, and read Reduce Transparency without
changing it. Strict rejection preserves the live backdrop; explicit opaque
fallback is exercised with a fixture-only unavailable capability. Borrowed
attachments reject window chrome, behind-window effects and dragging. The
owned lease restores its window snapshot and rejects commands after disposal;
materials/foreground/container end before the host window. Only this fixture's
window changes, apart from the existing standalone process launch policy.

With surface disabled, the handwritten proof links only the local native crate.
The installed-SDK audit checks both arm64 and Intel rectangle-return ABIs.
The [chrome proof record](../../docs/reports/appkit-chrome-676/README.md)
summarizes the window capture, regression results and host limitations.
Scale-1 geometry, native getters and captures do not establish physical input,
Retina, desktop sampling or visible vibrancy. Accessibility frame projection
#605, rendering #250, production routing and arbitrary host loops stay separate.

## Bounded NSTextInputClient proof

`--text-smoke` exercises the private text client without creating a WGPU
instance, device or surface. It still uses a real AppKit window/application
session. Ordinary Cargo tests run only the portable text model tests.

```sh
cargo run --locked -p appkit-surface-probe --no-default-features -- --text-smoke
cargo run --locked -p appkit-surface-probe --no-default-features --target x86_64-apple-darwin -- --text-smoke
python3 examples/appkit-surface-probe/tools/validate_text_input.py
python3 examples/appkit-surface-probe/tools/validate_text_input.py --mode matrix
```

The default `surface` feature preserves the existing WGPU fixture. Building
with `--no-default-features` gives the text proof only the dependency-free
`mikui-native` crate, with neither winit nor `objc2`. The default
surface feature still uses WGPU's existing Metal dependencies.

The proof uses a registered `NSView<NSTextInputClient>` subclass, with one
immutable receiver and explicitly owned `NSTextInputContext` per focus
session. Each receiver carries its original attachment/owner/generation.
Attachment identities are allocated monotonically and survive editor disposal
without reuse. A destroyed editor's queued token cannot enter a fresh editor.
Old receivers cannot borrow the identity of a newly focused field. Model
updates carry an additional revision and return typed stale-session or
stale-revision errors. A queued native callback targets its original view;
it is never relabelled with current focus. Same-session document/selection
and caret updates preserve session identity. Native selectors are applied
immediately on the main thread; AppKit supplies no document revision in
those selectors. This does not establish provenance for an arbitrary
asynchronously computed replacement range within one session.

Three native lifetimes cover marked/selected ranges, emoji/CJK replacement,
plain and attributed insertion, commit-only insertion, empty preedit,
idempotent unmark, finish-commit, cancellation, A → none → B → A, direct
B → A cancellation, stale callbacks and host snapshot updates, Command
suppression, and teardown during composition. `resignFirstResponder`
cancels/revokes before native discard/deactivation can reenter. Explicit
finish/cancel commands end a session; a host must create another receiver
before accepting more input. No full editing/navigation command set is
implemented. `keyDown:` uses native interpretation, without separately
inserting raw characters; the scripted key check covers Command suppression.

The bounded model stores visible UTF-8 text and a precomposition snapshot
for cancellation. NSRange is checked UTF-16, with `NSNotFound = NSIntegerMax`.
Out-of-bounds, overflowing and split-surrogate ranges are rejected before
mutation. Unicode scalar boundaries, CJK, combining marks, ZWJ emoji,
embedded NUL and malformed NSString UTF-16 are checked. This does not supply
grapheme layout. A 64 KiB document bound and bounded owned event/rejection
queues keep this fixture finite. Events retain their session/revision and
snapshot; no application callback runs while the model is borrowed.

Candidate geometry covers one supplied caret in a flipped view. It converts
view → window → screen **points** using AppKit, then checks the inverse
conversion and point/index query after native move/resize. It never multiplies
screen points by backing scale. Other glyph boxes and general nearest-character
hit testing are unsupported and return an empty rectangle/`NSNotFound`.

The view's private ivar borrows a stable boxed receiver. The lease owns that
box, view and context, borrows the host/main-thread capability, and cannot
cross threads. The SDK states that the context does not retain its client.
Teardown revokes the token, cancels composition, discards/deactivates and
releases the context, clears the ivar, then removes/releases the view before
freeing Rust state. An intentionally retained retired view safely returns
defaults after its lease ends; weak-reference checks verify Rust state release.
All 17 callbacks contain Rust panics and report a failure flag checked by the
fixture. The installed SDK audit verifies 43 exact signatures, all installed
callback encodings, range layout, runtime entry points and the arm64/Intel
BOOL and rectangle-return differences. The validator also compiles/runs the
same handwritten native modules, linking the local `mikui-native` crate.

These are synthetic selector/responder checks against real native objects,
independent of #605 accessibility projection and production winit integration.
Actual physical keyboard/IME input, human candidate appearance, painted
marked-text styling, automatic window-deactivation notifications, Retina,
physical Intel and older macOS remain acceptance work. There is no backend
switch or claim of a complete text editor. See the
[text proof record](../../docs/reports/appkit-text-676/README.md).

## Surface and resize mode

This standalone executable extends #747's real first frame in the same
thin-FFI surface fixture. A native host owns an AppKit window and its
content view. A scoped child is attached without replacing that content
view, either delegate, the application menu or activation policy. Only the
executable's initial launch selects a standalone activation policy. There
is no production backend, routing or shared renderer change.

```sh
cargo run --locked -p appkit-surface-probe -- --smoke
cargo run --locked -p appkit-surface-probe -- --interactive
cargo run --locked -p appkit-surface-probe -- --smoke --require-retina
cargo build --locked -p appkit-surface-probe --target x86_64-apple-darwin
cargo run --locked -p appkit-surface-probe --target x86_64-apple-darwin -- --smoke
```

Both modes create a visible window and require a usable macOS application
session and Metal adapter. The interactive run holds the initial, small and large
sizes for 1.5 seconds and the restored frame for five seconds per cycle;
the smoke run uses 100 ms holds. Clear colors alternate teal, blue and rose.
The optional Retina requirement fails when the measured backing scale is 1.
It enumerates the real screens and places the window on a Retina screen
when one is available; it never substitutes a synthetic backing scale.
Without it, logs report the actual scale and make no Retina claim.
GPU/runtime acceptance is explicitly invoked, outside ordinary workspace
tests. On other platforms the executable reports unsupported operation and
exits unsuccessfully; compilation there is not native runtime evidence.

Each of three attach/detach cycles keeps the **same surface, device and
queue** alive for the entire following sequence:

1. Present the initial 513 × 317 logical frame.
2. Ask the host NSWindow for 161 × 97, then 901 × 557 content sizes.
3. Perform twelve alternating small/large native changes without a timed
   observation pause between frames. Each GPU submission still completes
   within a five-second wait limit before the next change.
4. Apply 25 native changes before the next GPU turn, then configure/present
   once from the latest observed 641 × 389 logical bounds.
5. Restore 513 × 317 and present a final current-size frame.

`setContentSize:` requests are private to the standalone host. AppKit's
width/height autoresizing mask makes the child follow the host content
bounds. The WGPU path receives **no requested dimensions**: before every
acquire it reads actual `NSView::bounds`, `convertRectToBacking:` and the
window's `backingScaleFactor` on the process main thread. It configures
only when the observed backing extent or scale changes, and checks
`CAMetalLayer::drawableSize`, `contentsScale` and the acquired texture extent
against that configuration, both before and after submission/presentation.
The scripted nonzero stages require exactly 17 configurations and 17
completed frames per attachment; failures are explicit, without retries
that could conceal stale sizes or unavailable drawables.

In the final observation period, the probe consumes coalesced window redraw
requests only when AppKit reports the window visible. The first smoke cycle
orders the window out, resizes it while occluded, and checks that presentation
resumes at the latest observed size after the window returns. A drawable
reported as occluded by WGPU skips the observation frame and subsequent
AppKit notifications can schedule another draw. Frames log actual
`NSView::inLiveResize`. Scripted `setContentSize:`
changes do not establish mouse-driven live-resize start/end callbacks or
tracking-mode coverage. A zero backing extent skips configure/acquire/
present; the fixture does not force a zero-sized native window. Surface
loss, minimize/restore, display transitions and zero-size restoration
remain separate acceptance work. Visual inspection is needed to establish
absence of stretched frames/flicker; completion logs alone cannot do so.

The surface borrows the child lease through a private, non-`Send`, non-`Sync`
adapter. No static lifetime is fabricated. A +1 child NSView is inserted
under the host content view and supplies a root CAMetalLayer. The view
retains that layer. Each texture/view ends within its frame call, before
any reconfiguration. Surface, queue and device are released before child
removal/release; the child borrows the host, which borrows the main-thread
capability. The host window is closed/released last. Ownership checks run
before and after frames, throughout the coalesced burst, after GPU teardown,
after detach and after another native event turn. They verify the original
content/delegate/menu/policy identities, exact ordered child pointers, child
parent/window/layer identity, and child-frame/host-bounds equality.

`src/appkit.rs` holds the probe's AppKit fixture and rendering-child lease.
The raw handle adapter and WGPU calls live in `src/main.rs`. The
dependency-free window owner lives in `mikui-native`. The surface build
also includes the Objective-C bindings used by WGPU's Metal implementation.

The selector inventory follows the installed public NSApplication,
NSWindow, NSScreen, NSView, NSDate, NSArray, NSObject, CALayer and CAMetalLayer
SDK headers. Added sends are `setContentSize:`/`setContentMinSize:` (void,
NSSize argument), `setAutoresizingMask:` (void, NSUInteger), `frame`
(NSRect), `superview` (object) and `inLiveResize` (BOOL). Objective-C BOOL is
`bool` on arm64 and `i8` on Intel; NSInteger/NSUInteger are `isize`/`usize`,
CGFloat is `f64`. NSRect returns use `objc_msgSend_stret` on x86_64; NSSize
arguments and the 16-byte CGSize return (`drawableSize`) use ordinary
message dispatch. The window owner observes AppKit notifications for
redraw and close. The separate text mode's callbacks and ABI audit are
described above.

This is bounded standalone resize/reconfiguration evidence, with no
wake/idle scheduler, arbitrary external host-loop, input/text or production
promotion claim. Actual Retina backing, physical Intel hardware and older
macOS require their own runs. Intel-architecture execution under Rosetta
must be reported separately from physical Intel hardware. See the
[resize verification record](../../docs/reports/appkit-resize-676/README.md)
and [design gates](../../docs/design/native-windowing-676.md).

## Owned WGPU accessibility

Run the foreground example from a macOS desktop session with Metal:

```sh
cargo run --locked -p appkit-surface-probe --features accessibility \
  --example accessibility -- --enable
```

The example renders a WGPU view, static text and a counter button. The button's
native AX Focus action sets the WGPU focus and its AX Press action increments
the visible counter. Omitting `--enable` leaves the native child lease off.

Run the same executable with `--smoke` to check in-process AppKit queries and
callbacks on a presented surface. It covers the default-off state, presentation
failure, reciprocal hierarchy, role/name/frame, Focus and Press, duplicate
requests, resize, same-ID tree replacement and reactivation.
Before replacement, it moves AX focus from the counter to a labeled
`AXTextField` and back. The first responder holds a marked composition
while the host repeats Focus and switches from 1× to 2× UI scale with dark
high contrast. The field keeps its identity, doubles in width and reports
only the committed text. The probe checks the Unicode commit after presentation,
disabled and unsupported actions, and teardown on replacement. It also
focuses a windowed row and reduces the row count to zero. The same frame
must retire keyboard focus, the native input session and the AX object.
The probe invokes the responder directly. Physical keyboard, input source
and VoiceOver testing remain separate.

The smoke scrolls the shared Typography preview on the presented surface.
It reads the four AXHeading labels and levels and the remaining AXStaticText
values in order, including row-major table contents and list markers.
The table and list expose their text without native grid or list navigation.
Removing the preview retires its children while the counter stays mounted.

The smoke then opens a Navigation Menu inside a ScrollArea, focuses and
presses the partially visible link, and checks that the removed link no longer accepts Press.
Alongside the menu it mounts two shared checkboxes with associated labels
and a **Recipient** field. Pressing a checkbox takes focus from the editor
and leaves its value unchanged.
It checks native focus, disabled action rejection, mixed → checked → unchecked
values, callback delivery, and stable identity across a switch to 2× UI scale
and dark high contrast. Hiding the row cancels a queued Press and clears the
old checkbox and field values. Showing it again must create new objects.
Before closing, the smoke rechecks foreground state and the replacement
button's identity. After close, the retained button, menu trigger and checkbox
must reject Press, have no parent and report empty frames.

The smoke opens a second foreground window for the narrow Sidebar so each
window closes with its own controls still published. It checks AX Focus
and Press on **Show sidebar**, focus inside the drawer, restoration after
**Close sidebar**, and the identity and teardown of the reopened control.
The drawer and background share a label token. Only **Pinned** may name the
partially clipped drawer checkbox. The fully clipped checkbox is absent,
and the old **Alerts** background object rejects Press even after restoration.
The smoke queries native Menubar roles, labels, focus and expansion on the page
and in the drawer. Returning focus to the **Title** field closes the page
menu and retires its **Undo** command without changing the text.
The same page exposes **Upload** as a read-only progress indicator with
value 1.125 and range 0–7.5. **Sync** reports “In progress” without a
numeric value. Opening the drawer detaches both indicators and clears
their values. Closing it publishes fresh objects.
It also checks a command extending past the panel edge,
disabled controls, missing handlers and retained objects after dismissal.

The default accessibility build verifies Slug buffer use with Lato Regular.
Run both text paths separately on macOS.

```sh
cargo run --locked -p appkit-surface-probe --features accessibility --example accessibility -- --smoke
cargo run --locked -p appkit-surface-probe --no-default-features --features accessibility --example accessibility -- --smoke
```

Use an unlocked desktop and keep the window in front during the smoke. A
direct launch requests regular activation policy when needed. A regular
LaunchServices bundle skips the redundant policy change. The smoke logs
the initial and post-launch policies (regular is 0) and pumps AppKit for
up to five seconds for an active application and a key, visible, unoccluded
window. A timeout reports those states and fails before presentation.
A locked session leaves foreground acceptance outstanding even when the
native lease tests and offscreen Metal readbacks pass.
For a bundled build, capture the child's output and check the final success
message. The launcher's exit status alone cannot confirm presentation or
native actions. This check does not exercise VoiceOver.

```sh
logs=$(mktemp -d)
open -n -W --stdout "$logs/out" --stderr "$logs/err" MyApp.app --args --smoke
cat "$logs/err"
grep -F 'AppKit accessibility smoke passed on a presented Metal surface' "$logs/out"
```

For cross-process delivery, run the Swift observer from a terminal that
already has Accessibility permission. It launches the same regular app
bundle with `--smoke`, reads **Recipient** at 2× UI scale and sets AX focus
on it. It checks that the value is read-only, then performs two AX Press
actions on **Email alerts**. Each `AXValueChanged`
callback must identify that checkbox and report the expected value, first
1 and then 0. The observer also checks the foreground smoke's success line.
Run once with each build of the example in the bundle. The
[TextField verification](../../docs/reports/native-a11y-605/text-field.md)
includes the bundle commands and observed results.

```sh
swift examples/appkit-surface-probe/tools/checkbox_observer.swift /path/to/MyApp.app
```

The native owner test exercises synchronous invalidation after layout and
during a batch of value posts without requiring Accessibility permission.

```sh
cargo test --locked -p mikui-native --test macos_window_owner
```

The reusable API is `mikui_graphics::app::AppKitAccessibility` with the
`appkit-accessibility` feature. Construct it from an owned `AppKitWindow` and
host-rendered `WgpuApp`, then enable it explicitly. Use `update` for host
mutations and `redraw` for redraw requests, including native actions. Return
success from the presentation callback after submitting and presenting that
frame. The adapter then installs the child list and posts AppKit notifications.
Leave the standard content view in place and use the owner boundary for tree,
viewport and UI-scale changes. If a separate alias must change application
state, call `invalidate` first and service the resulting redraw.

See the [owner protocol](../../docs/design/native-a11y-owner-605.md) for the
supported roles and remaining platform acceptance.
