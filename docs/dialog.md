# Generic Dialog lifecycle under #597

This slice after #809 adds `mikui_core::headless::Dialog`, also exported from
the core prelude. It supplies retained modal lifecycle and focus policy using
the #271 `OverlayStack`, `OverlayEntry`, identity ownership and
`DismissOn::modal()`. It does not complete Dialog's three backend projections.

The inspected existing contracts remain separate:

| Existing API | Responsibility |
| --- | --- |
| Core `components::AlertDialog` | Destructive prompt with fixed Cancel/Action buttons and its existing backend close rules. |
| Core headless `Sheet` and its bindings | Edge geometry and retained modal behavior with boolean change notifications. |
| WGPU `dialog` / `titled_dialog` | Scene chrome painted with host-supplied geometry and state. |
| WGPU `ConfirmDialogController` | One-shot native confirmation controller with its own router and result. |

A projection is deferred deliberately: connecting this lifecycle to the existing
native router requires a precise dismissal-reason handoff; a DOM binding also
needs owned mounting, accessible naming and native focus handling. Those are
separate reviewable slices. No shared panel painter, Console selection path,
event router, backend, shared-tree schema or dependency changes are included.

## Transitions and application ownership

Construct one `Dialog::new(panel_id)` per unique mounted panel. Supply the
host's shared stack, a finite positive panel rectangle, ordered control IDs and
an eligibility predicate to `open`. The predicate checks exact generational
identity, mounting, visibility, disabled state, focusability and inertness.
It must be a read-only query; it must not dispatch actions or mutate the stack.

`DialogOpenReason::Trigger(id)` names the actual opener. A disabled, absent,
stale or covered trigger cannot open. `Programmatic { return_focus }` supports
host opening with optional previously captured focus, including a dialog with
no trigger. An already-open dialog returns `None`, retaining its opener, stack
position and focus. `refresh` updates geometry and eligible ownership in place,
deduplicating controls and retaining stack position. Invalid bounds reject the
operation without changing state; the host can explicitly unmount instead.

`DialogCloseRequest` distinguishes CloseControl, Cancel, Confirm, Escape,
OutsidePress, Programmatic and Unmount. Control requests require an explicitly
designated, currently owned, eligible control. Merely activating an arbitrary
content button or pressing Enter has no close/confirm meaning in the model.
The host owns validation and asynchronous work: leave the dialog open until
the application accepts a confirmation, then submit an explicit Confirm request.
Discard pending completions if their initiating dialog life has since closed or
reopened; this model does not track application task identity.
Escape/backdrop close reasons imply neither Cancel nor Confirm application work.

For user requests, only the topmost dialog can close. Escape and fresh primary
outside presses use the shared stack predicates; a press on interior chrome or
an owned identity does not dismiss. Window blur never dismisses this modal.
Programmatic close/unmount can remove a covered dialog by identity; surviving
overlays remain active and their vanished return identities are invalidated by
the shared stack. Call Unmount before dropping an open owner: Drop cannot borrow
the host's shared stack.

Successful open/close operations return `DialogOpened` / `DialogClosed` with a
reason. No callbacks or domain actions run inside the lifecycle. A successful
close removes the entry and commits closed state before returning. The host
applies focus, then handles the reason and invokes any corresponding application
callback. Rejected/duplicate requests return `None` and must not run an action.
A callback can reopen after that commit; no delayed old callback or pending
result is stored in the model. Results must be consumed immediately and once,
before reentry or other tree/stack mutation, never queued for a later frame.

## Focus and input contract

On opening, `DialogOpened.focus` is the first eligible owned control, falling
back to the panel identity for empty content. The host mounts the panel with an
accessible name, makes that fallback programmatically focusable, and moves actual
focus. Native/DOM/cursor focus and accessibility output are not provided here.
Use the existing host focus traversal and modal overlay policy: Tab/Shift+Tab
stay among current eligible owned controls; empty content retains panel focus.
Refresh ownership after content/disabled changes, and repair focus if its current
target disappears. Refresh itself does not move focus or emit another open.

On topmost close, `DialogClosed.refocus` comes from the removed stack entry,
never a cached default opener. The target must still pass live host eligibility,
be distinct from the removed panel and its declared owned controls, and belong
to the surviving top overlay if one exists. Hosts exclude any other disappearing
content in their eligibility check. Covered removal never steals focus. Absent,
removed, disabled, hidden, inert or invalidated return targets produce `None`,
with no invented fallback.
The host applies a valid result before callbacks and discards results after any
new lifecycle/tree/stack change. Shared stack invalidation prevents a refresh
from resurrecting a parent control removed while a child dialog stays open.

This API accepts lifecycle requests, not raw events. Hosts keep the existing
fresh press/repeat/release policy, swallow the whole dismissal gesture, and
prevent input falling through to newly exposed content. They also retain
editor/IME behavior. There is no global Enter-to-confirm rule.

## Evidence and remaining work

`crates/core/tests/dialog_lifecycle.rs` exercises the public API against the real
shared stack: distinct opener identities, idempotent open/close and reentry,
disabled/absent controls, explicit action ownership, covered controls and removal,
topmost Escape/outside dismissal, shrinking ownership, stale-parent refresh,
empty focus, invalid geometry and live restoration checks. An actual `AppTree`
fixture removes/reallocates named buttons and rejects old generational IDs.
These are headless contract tests; they are not browser, GPU or terminal input
evidence. Existing AlertDialog/Sheet suites provide regression coverage for their
unchanged contracts.

Remaining #597 Dialog work includes DOM/native/Console projections, accessible
name/description/close controls, real input/focus/reentry/teardown proof per
projection, and any shared-tree `NodeKind::Custom` schema needed for ordinary
component construction. Nested menus and Menubar remain separate tracker work.
No new real backend proof is claimed for this headless-only slice.

Validation commands use `--locked`, `CARGO_BUILD_JOBS=2`, `CARGO_INCREMENTAL=0`
and `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0`,
`CARGO_PROFILE_RELEASE_DEBUG=0`, with a scoped `CARGO_TARGET_DIR`. Strict Clippy
uses `--all-targets -- -D warnings` with the declared MSRV 1.87 configured.
Aggregate workspace commands exclude the three backend-pinned showcases;
each showcase runs separately to avoid conflicting bridge features. On macOS,
the aggregate also follows CI's `mikui-py` exclusion; Python parity runs in its
own interpreter-linked feature suite. Compatible feature suites run per package,
and WGPU all-features tests compile without claiming GPU execution.

Local verification passed 38 locked checks with Rust/Clippy 1.100.1, plus
formatting and diff checks. The 11 Dialog tests passed under both default and
all core features. A separate Rust 1.87.0 all-target core compile also passed.
The checks covered workspace tests/build/strict Clippy, each showcase's separate
tests/build/strict Clippy, core/runtime/text/web/console/vector2d/vector2d-wgpu
all-feature suites, WGPU default/no-default tests and no-default strict Clippy,
WGPU all-feature test compilation, C web/console suites, each bridge backend
separately (including WGPU with/without Slug and no backend), Python parity,
core all-feature strict Clippy, workspace doctests and strict core rustdoc.
Core WASM build and test compilation passed using the installed rustup stable
target after the active Homebrew toolchain reported a missing WASM standard
library. WASM tests were compiled, not executed. Scoped command records/logs
are in `target/dialog-validation/`; Cargo artifacts are in
`target/dialog-lifecycle/`.
