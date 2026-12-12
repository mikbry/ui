# Shared Toast lifecycle (#597)

This slice of [#597](https://github.com/mikbry/ui/issues/597) moves the shipped
WGPU `ToastStack` into `mikui_core::headless::toast`. The WGPU stack and theme
paths re-export the same types, so existing hosts and the immediate renderer
use the shared lifecycle without conversion or a second state machine.

## Shipped coverage audit

| Surface | Before this slice | After this slice |
| --- | --- | --- |
| Core | No Toast component or headless lifecycle | Shared `ToastStack`, `ToastId`, `ToastTarget`, `Toast`, and `ToastVariant` |
| WGPU | Immediate `toast_stack` and `toast_history`, severity theme tokens, hit targets | Same renderer and public paths, consuming core state |
| DOM | No Toast projection or binding | Remains follow-up work |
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

The WGPU renderer has no Toast live-announcement adapter. DOM/console Toast
announcements therefore cannot be claimed as existing coverage. This extraction
adds no motion and changes no timing based on reduced motion.

## Remaining projection gap

The next projection slice needs a shared custom-node schema, DOM and terminal
rows, and backend input adapters consuming this lifecycle. It should retain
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

No DOM code, schema, binding, or browser test is affected by this extraction.
Native tests do not establish browser acceptance for a future Toast projection.

Validation uses the macOS host preflight: stable Rust, Command Line Tools SDK,
writable temporary storage, a local Git excludes override, bounded build jobs,
and debug/incremental output disabled. The workspace test/build/strict
all-target Clippy commands exclude the mutually exclusive `console-showcase`,
`web-showcase`, and `native-showcase` packages, plus `mikui-py` as in the macOS
CI aggregate. Each excluded package is tested, built, and checked with strict
all-target Clippy separately. Python's default test configuration does not enable
the interpreter smoke/parity suites.

All of those commands passed for this slice, along with formatting, diff
whitespace checks, WGPU strict all-target Clippy with no default features, and
core/WGPU documentation generation. No dependency or lockfile changed.
