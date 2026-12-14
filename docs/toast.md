# Shared Toast lifecycle (#597)

[PR #720](https://github.com/mikbry/ui/pull/720) moved the shipped WGPU
`ToastStack` into `mikui_core::headless::toast` for
[#597](https://github.com/mikbry/ui/issues/597). The WGPU stack and theme paths
re-export the same types. The follow-up DOM announcement adapter described below
uses that lifecycle directly, without conversion or a second state machine.

## Coverage audit (2026-12-14)

| Surface | Before this slice | After this slice |
| --- | --- | --- |
| Core | Shared lifecycle from #720 | Same `ToastStack`, `ToastId`, `ToastTarget`, `Toast`, and `ToastVariant`; no new schema |
| WGPU | Immediate `toast_stack` and `toast_history`, severity theme tokens, hit targets | Retained Custom viewport in `WgpuApp`, using the same renderer and core state |
| DOM | Accessible announcement adapter from #733 | Owned interactive `WebToastStack`, composing the same announcer |
| Console | No Toast projection or input adapter | Bounded caller-owned [Console recipe](../crates/console/examples/toast/README.md), using the same lifecycle |

For #597's public three-backend bar, DOM is the default web implementation
([ADR 0013](architecture/0013-mkui-goal-and-three-backend-bar.md)). The current
source is ahead of the tracker's original coverage snapshot:

| Control family | Current shared/backend contract | Remaining gap |
| --- | --- | --- |
| Tooltip | Shared controlled `"tooltip"` custom node and headless `TooltipState`; WGPU atom, DOM projection/binding, console description rows | Integrated host input ownership still varies by backend; see [Tooltip contract](tooltip.md) |
| Menu | Shared headless menu/overlay primitives, flat `MenuList`, limited `ContextMenu` and bounded DOM/WGPU/Console Dropdown recipes | Menubar, nested menus and integrated shared-tree projection |
| Toast | Shared core lifecycle, WGPU stack/history, DOM announcement/interactive mount and bounded Console recipe | Shared-tree DOM and Console projections and cross-backend checks |

The shared overlay dependency [#271](https://github.com/mikbry/ui/issues/271)
is closed. This in-flow Toast list has no anchored placement or modal dismissal
scope; Tooltip and positioned Menu integration keep using the shared overlay
primitives.

The DOM mount and isolated Console recipe leave parity fixtures, Console
retained-layout paths, WGPU MenuList, shared WGPU walkers and App routing unchanged.

The shipped lifecycle has dismiss, mark-read, minimise/restore, derived unread
count, history visibility, and a 50-entry history cap. Active storage is oldest
first; WGPU draws newest first and drops older rows from the rendered view when
the region fills. History is ordered by dismissal, most recent first. Dismissal
marks a row read and clears its minimised state. A captured action addresses a
stable ID, never a row index. Clearing history does not recycle IDs.

The core stack has no built-in expiry clock or scheduler. The host-embed WGPU example
owns its periodic toast creation timer; that cadence and its tests are unchanged.
Hosts can also retain an ID for their own expiry timer and dispatch `Dismiss`.
Repeated/late dismissal is harmless. No timer ownership moves into a renderer.
`ToastTarget` describes the existing row controls; a user-defined action button
and its callback are not part of the shipped API.

The WGPU renderer has no Toast live-announcement adapter. The Console recipe
exposes visible announcement/expiry status without moving unrelated host focus;
spoken terminal accessibility remains unverified. Neither the core lifecycle
nor the projections change timing based on reduced motion.

## Native retained viewport

Lower `ToastViewport` into the app tree and retain the returned `NodeId`.
Call `WgpuApp::push_toast` on the owner thread once the tree borrow has ended.
The first push binds a `WgpuToastStack` to that tree and node generation.
An invalid mount returns `None`. Read the projection with `toast_stack(mount)`.
Before queuing a host action, call `stack.action(target)` on that owner.
Pass the returned `WgpuToastAction` to `app.apply_toast(action)` when the
queue drains. Removal or tree replacement invalidates the action even if
the replacement has the same mount and row IDs.

```rust,ignore
let mount = ToastViewport::new(ToastPlacement::BottomRight)
    .lower_to_tree(core.tree_mut(), parent, &registry)?;
let mut app = mikui_wgpu::Mikui::from_core(core)?.into_app();
let deadline = Instant::now() + Duration::from_secs(4);
let id = app.push_toast(mount, ToastVariant::Success, "Changes saved", Some(deadline)).unwrap();
let action = app.toast_stack(mount).unwrap().action(ToastTarget::Dismiss(id));
// Later, on the owner thread
app.apply_toast(action);
```

Rows float above the page outside scroll clips. The newest of up to eight
active rows sits at the configured top-right or bottom-right edge. At most
three rows paint. Overlapping mounts paint in first-use order. A primary
click marks a row read, minimises or restores it, or dismisses it without
moving keyboard or text focus. The press and release must match the owner,
target, placement and bounds. Active drags keep their capture. A presented
row covers the pointer targets of a page Menubar popup without moving its
keyboard focus. Escape cancels a held Toast gesture before it can dismiss
the popup. Release Escape before pressing it again to dismiss the popup.

An open retained AlertDialog or modal Sidebar drawer suppresses Toast paint
and hits, even if it opens during a Toast press. Deadlines still run, and
only surviving rows return when the modal closes. Inside the drawer, Escape
closes an open Menubar popup first. Holding Escape leaves the drawer open.
Release and press it again to close the drawer and refocus the Sidebar toggle.

The native window routes pointer input against the last successfully
presented frame. Rebuilding the scene, skipping a frame or reconfiguring
the surface leaves this coverage in place. A row that expired, moved or
unmounted still blocks clicks through its old pixels until the next
presentation. Only a hit that also matches the current layout can activate.
A cancelled gesture consumes its release even after a replacement frame.

The winit loop wakes at the earliest Toast, caret or HoverCard deadline.
Embedded hosts drive expiry with `update_frame()`. Hidden viewports keep their
deadlines. Removing a viewport drops its state and timers on the next update.
The standalone owner and `InputRouter::route_with_toast` remain available
to hosts that manage their own window.

Run `cargo run --locked -p components -- toast` to try the preview. It includes
a persistent row, a four-second notification, a text field and a button to
repeat the notification. Run the window smoke on an unlocked desktop with
the window in the foreground in both text configurations.

```sh
cargo run --locked -p components -- --window-smoke toast
cargo run --locked -p components --no-default-features -- --window-smoke toast
```

The smoke verifies the app's scheduled wake and reports three distinct
`WgpuApp::presented_frame_count()` values. The first frame paints both rows.
After expiry the persistent row remains and the timed row moves to history.
The smoke then switches to Button inside the event loop and waits for a new
presentation with the Toast viewport unmounted. Skipped redraws cannot
advance these checks. The smoke fails if the rows never appear before
expiry or if the remaining presentations stall.

The separate offscreen GPU readback checks pixels without presenting a window.

```sh
cargo test --locked -p mikui-wgpu --features offscreen --lib retained_toast_real_adapter_readback -- --ignored --nocapture
cargo test --locked -p mikui-wgpu --no-default-features --features offscreen --lib retained_toast_real_adapter_readback -- --ignored --nocapture
```

## DOM announcement lifecycle

`mikui_web::toast::ToastAnnouncer` consumes the same caller-owned
`Rc<RefCell<ToastStack>>`. Mount it into a connected parent before pushing
notifications; retain it for that mount and call `sync()` after host transitions.
The constructor appends an empty live region; a subsequent sync adds messages.
Hosts should give assistive technology time to observe the empty region before
the first sync. This adapter does not schedule that sync or any expiry.

```rust,ignore
let stack = Rc::new(RefCell::new(ToastStack::new()));
let mut announcer = ToastAnnouncer::new(&parent, stack.clone())?;
// After mounting, in a later host update:
let id = stack.borrow_mut().push(ToastVariant::Success, "Saved");
announcer.sync()?;
// The host's own expiry callback still addresses the core ID:
stack.borrow_mut().apply(ToastTarget::Dismiss(id));
announcer.sync()?;
```

The separate, visually hidden `role=log` has a notification label, polite
priority for every severity, `aria-relevant=additions`, and `aria-atomic=false`.
New unread active IDs append plain text in push order with a severity label.
Equal messages with different IDs remain distinct notifications. Read entries
present at first sync are remembered silently. Read/minimise/repaint never
rewrite announced DOM, and history visibility never replays dismissed messages.
Dismissal removes the corresponding log entry silently; retained entries are
bounded by the active stack. No history archive is copied into the log.

Disconnected syncs defer observation until connected. Entries dismissed before
the first connected sync are not announced. Drop removes only this adapter's
log; it installs no listeners, callbacks, timers, focus changes, or animation.
The host stack and timers survive drop. A new mount starts a new announcement
lifetime and can announce currently unread active entries again. Use one
announcer per stack/mount and do not replace its stack with an older snapshot.

## Interactive DOM mount

`mikui_web::toast::WebToastStack` is a contained projection of the core stack,
following `WebCarousel`'s explicit mount ownership. It appends a named ordered
list and its own `ToastAnnouncer`. Retain the owner while mounted and call
`sync()` after host transitions. Mount before pushing, and sync in a later
host update to allow observation of the empty live region. Do not mount a
second announcer for the same stack. The host still owns expiry and deadlines.

```rust,ignore
let stack = Rc::new(RefCell::new(ToastStack::new()));
let rows = WebToastStack::new(&parent, stack.clone(), host_button)?;
// In a later host update:
let id = stack.borrow_mut().push(ToastVariant::Success, "Saved");
rows.sync()?;
// In the host's expiry callback:
stack.borrow_mut().apply(ToastTarget::Dismiss(id));
rows.sync()?;
// Before removing this mount:
drop(rows);
```

Rows display newest first and retain their DOM identity across insertions and
removals. Read, minimise/restore, and dismiss dispatch `ToastTarget` with a
stable ID. Minimise displays a single-line message with overflow clipped;
restore shows the full message. Both retain the full accessible name.
Read disables only that row's Mark read control.
`set_disabled(true)` disables every control and blocks synthetic input too;
host transitions remain available. No user-defined action callback is added.

New rows never move focus. Native buttons own Tab, Enter, and Space. An
unmodified, unhandled Escape dismisses only a row containing focus and consumes
that event; there is no document-level Escape handler or focus trap. A focused
row's removal moves focus to the nearest surviving Dismiss button by distance
in the original DOM order. Equal distances prefer the following (older) row.
If no original row survives, focus returns to the supplied connected, focusable
host control. Disabling the mount returns focus
to that host control; marking the focused row read moves focus to its Dismiss
button. Hosts must supply a focusable return control outside the Toast region.
Unfocused expiry never moves focus. Rows and announcements update before focus
is applied. Synchronous host `focus`/`focusin` handlers may call `sync()` or
`set_disabled()`. Further recovery waits until the current focus dispatch
finishes, then rechecks surviving IDs, disabled state, and connectivity. New
rows do not replace expired recovery targets, and explicit host focus redirects
are preserved. This in-flow list does not add an
`OverlayStack` entry or compete for outside presses.

Two delegated listeners capture weak projection references. Drop removes both
listeners, returns focus if necessary, and removes only the owned list and log.
Reattaching saved DOM cannot reactivate it, even after a replacement mount.
Detached mounts ignore input. No action registry, AppTree, timer, or per-row
callback is retained. Host stack and expiry survive teardown. Visible rows are
not live regions; read, minimise, history visibility and repaint do not replay
announcements. Text is inserted literally and the projection adds no motion.

## Remaining projection gap

The native app consumes the shared `ToastViewport` Custom node. The isolated Console
recipe now supplies terminal rows and keyboard browsing through the same core
lifecycle, with host-owned expiry and bounded stacking; it does not lower
through the shared tree.
The explicit DOM seam above does not lower through `NodeKind::Custom`, so it
does not complete #597's three-backend contract. Future integration should keep
stable row IDs and separate announcements from history display. Decorative
motion must respect reduced motion without changing host expiry deadlines.

## Verification

The original nine lifecycle tests now run in core. Added cases pin late host
expiry after history clearing and dismissal order/restoration of minimised rows.
The WGPU renderer tests retain overflow/newest-first, compact message text,
per-row hit targets, and history projection checks. A new integration case feeds
the core stack directly into WGPU, expires the older row between frames, and
applies a previously captured newer-row action before rendering again.

`crates/web/tests/toast_dom.rs` exercises the announcement adapter in real DOM
Chromium, including mutation observation for silent updates, safe text insertion,
host expiry, stable action targets, surviving entry identity, disconnected sync,
history suppression, drop isolation, and reduced motion. This verifies DOM and
ARIA behavior; actual spoken output and announcement timing still require manual
assistive-technology testing. It does not certify interactive Toast rows or
close #597's three-backend goal.

The #720 validation used the macOS host preflight: stable Rust, Command Line Tools SDK,
writable temporary storage, a local Git excludes override, bounded build jobs,
and debug/incremental output disabled. The workspace test/build/strict
all-target Clippy commands exclude the mutually exclusive `console-showcase`,
`web-showcase`, and `native-showcase` packages, plus `mikui-py` as in the macOS
CI aggregate. Each excluded package is tested, built, and checked with strict
all-target Clippy separately. Python's default test configuration does not enable
the interpreter smoke/parity suites.

For #720, all of those commands passed, along with formatting, diff
whitespace checks, WGPU strict all-target Clippy with no default features, and
core/WGPU documentation generation. No dependency or lockfile changed.

For the DOM announcement follow-up, the equipped shared-host preflight passed
the full aggregate tests, build, strict all-target Clippy, strict documentation,
and WGPU Clippy without default features. The three showcases passed tests and
build separately; each also passed strict all-target Clippy separately. Python
passed its separate default tests, build, and strict all-target Clippy (the
interpreter smoke/parity features were not enabled). Checks used the shared
host gate and a three-job build limit. SDK cache permission and debug-stripping
tool warnings were non-fatal. Strict all-target Clippy also passed for
`mikui-web --target wasm32-unknown-unknown`, covering the browser-only tests.
Formatting and diff whitespace checks passed.

All five `toast_dom` tests passed under headless Chrome with the Wasm test
runner. They cover announcement order, stable IDs and actions, disconnected
mounts, row removal, host-owned expiry, and reduced motion.
Actual spoken output also remains a manual AT check.

`crates/web/tests/toast_rows_dom.rs` includes twelve actual-DOM regressions: safe text
and stable surviving rows; read/minimise/dismiss without replay; local Escape
and disabled input; teardown/remount and mount isolation; disconnected input
with host expiry after drop; and nearest-survivor focus after batched expiry.
Additional cases cover original distances on both sides and the tie-breaker;
synchronous host sync and disable/re-enable from both focus event types;
re-entrant expiry and additions; recursive delegated input and explicit host
focus redirects; and disconnected recovery targets without later focus replay.
The documented API example also compiles as a Rust doctest. The focused browser
command is `wasm-pack test --headless --chrome crates/web --test toast_rows_dom`.
These tests dispatch DOM events and inspect real browser focus and state;
Tab/Enter/Space remain unconsumed, with native trusted-key activation and spoken
assistive-technology output outside this suite's evidence.

For this interactive DOM slice, the full locked macOS workspace tests, build,
strict all-target Clippy and strict documentation passed with the showcase and
Python exclusions above. All four excluded packages independently passed tests,
build and strict all-target Clippy. The package-aware feature matrix passed:
compatible core/runtime/text/web/console/vector crates with all features, WGPU
all-feature test compilation, WGPU bitmap tests and strict Clippy, C web/console,
and the bridge's separate backend/Slug/no-backend combinations. Strict Wasm
Clippy passed for DOM including browser tests, WebGPU, and bitmap WGPU. Python
used its default configuration, not its interpreter-linked feature suites.
Formatting and diff whitespace checks passed; no dependency or lockfile changed.

All twelve interactive tests and the five existing announcer tests passed in
actual Chrome headless shell 159.0.8154.59 with reduced motion requested. The
macOS host blocked ordinary multiprocess bootstrap, including the escalated
retry; successful runs used single-process mode and a fresh browser session
per suite. This is DOM/focus/lifecycle evidence, with the input and AT limits
described above. It does not certify multiprocess browser startup or complete
#597's three-backend goal.
