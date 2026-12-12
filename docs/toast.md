# Shared Toast lifecycle (#597)

[PR #720](https://github.com/mikbry/ui/pull/720) moved the shipped WGPU
`ToastStack` into `mikui_core::headless::toast` for
[#597](https://github.com/mikbry/ui/issues/597). The WGPU stack and theme paths
re-export the same types. The follow-up DOM announcement adapter described below
uses that lifecycle directly, without conversion or a second state machine.

## Shipped coverage audit

| Surface | Before this slice | After this slice |
| --- | --- | --- |
| Core | No Toast component or headless lifecycle | Shared `ToastStack`, `ToastId`, `ToastTarget`, `Toast`, and `ToastVariant` |
| WGPU | Immediate `toast_stack` and `toast_history`, severity theme tokens, hit targets | Same renderer and public paths, consuming core state |
| DOM | No Toast projection or binding | Explicit accessible announcement adapter; interactive rows remain follow-up work |
| Console | No Toast projection or input adapter | Remains follow-up work |

The shipped lifecycle has dismiss, mark-read, minimise/restore, derived unread
count, history visibility, and a 50-entry history cap. Active storage is oldest
first; WGPU draws newest first and drops older rows from the rendered view when
the region fills. History is ordered by dismissal, most recent first. Dismissal
marks a row read and clears its minimised state. A captured action addresses a
stable ID, never a row index. Clearing history does not recycle IDs.

There is no built-in expiry clock or scheduler. The host-embed WGPU example
owns its periodic toast creation timer; that cadence and its tests are unchanged.
Hosts can also retain an ID for their own expiry timer and dispatch `Dismiss`.
Repeated/late dismissal is harmless. No timer ownership moves into a renderer.
`ToastTarget` describes the existing row controls; a user-defined action button
and its callback are not part of the shipped API.

The WGPU renderer has no Toast live-announcement adapter. Console Toast
announcements remain follow-up work. Neither the core lifecycle nor the DOM
announcement adapter adds motion or changes timing based on reduced motion.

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

## Remaining projection gap

The next interactive projection slice needs a shared custom-node schema, DOM
and terminal rows, and backend input adapters consuming this lifecycle. It should retain
stable row identity across older/newer insertion and removal, route each control
to its own ID, and define accessible announcements separately from history
display so read/minimise/repaint does not repeat notifications. DOM timer/listener
teardown and stale-row callbacks need actual browser tests when that adapter is
introduced. Any decorative motion must respect reduced motion without changing
host expiry deadlines. No shared App routing or walker changes are needed for
the lifecycle extraction itself. This slice does not close #597's 3/3 goal.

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
