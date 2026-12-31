# Generic Dialog lifecycle and backend projections under #597

#816 added `mikui_core::headless::Dialog`, exported from the core
prelude as `HeadlessDialog`.
It supplies retained modal lifecycle and focus policy using the #271
`OverlayStack`, `OverlayEntry`, identity ownership and `DismissOn::modal()`.
The bounded DOM, Console and native WGPU projections below follow that policy.

The inspected existing contracts remain separate:

| Existing API | Responsibility |
| --- | --- |
| Core `components::AlertDialog` | Destructive prompt with fixed Cancel/Action buttons and its existing backend close rules. |
| Core headless `Sheet` and its bindings | Edge geometry and retained modal behavior with boolean change notifications. |
| WGPU `dialog` / `titled_dialog` | Scene chrome painted with host-supplied geometry and state. |
| WGPU `ConfirmDialogController` | One-shot native confirmation controller with its own router and result. |

The bounded default-DOM projection after #816 is `mikui_web::dialog::WebDialog`,
with the standalone `examples/dialog-dom` host.

## Transitions and application ownership

Construct one `HeadlessDialog::new(panel_id)` per unique mounted panel. Supply the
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

The original headless evidence above is separate from the backend fixtures
and their validation below.

Validation commands use `--locked`, `CARGO_BUILD_JOBS=2`, `CARGO_INCREMENTAL=0`
and `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0`,
`CARGO_PROFILE_RELEASE_DEBUG=0`, with a scoped `CARGO_TARGET_DIR`. Strict Clippy
uses `--all-targets -- -D warnings` with the declared MSRV 1.87 configured.
Aggregate workspace commands exclude the three backend-pinned showcases;
each showcase runs separately to avoid conflicting bridge features. On macOS,
the aggregate also follows CI's `mikui-py` exclusion; Python parity runs in its
own interpreter-linked feature suite. Compatible feature suites run per package,
and WGPU all-features tests compile without claiming GPU execution.

The #816 headless validation passed 38 locked checks with Rust/Clippy 1.100.1, plus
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

## Bounded owned DOM projection

`mikui_web::dialog::{WebDialogLayer, WebDialog, WebDialogCloseRequest}` mounts a
native `<dialog>` using `showModal()`. The browser supplies top-layer modality
and inert background; the layer retains a local Tab/Shift+Tab cycle over live
light-DOM stops. The panel is the focus fallback when no control is eligible.
Sheet's existing focus queries moved unchanged into a private shared helper;
Dialog also uses its closed-details query for live eligibility. Date Picker's
shared-stack, weak-owner and event-start top snapshot conventions are reused.
AlertDialog keeps its existing destructive-confirmation behavior.

Create one layer per document, passing the host's `Rc<RefCell<OverlayStack>>`
and an identity callback `FnMut(&HtmlElement) -> NodeId`. Return an existing
host identity for registered controls, or allocate a fresh generational ID for
a new DOM element, disjoint from all other stack IDs. The layer caches exact
DOM object identities while referenced; replacing an element with the same HTML
`id` cannot inherit its identity. Foreign overlays share this same stack and
own their native mounting/focus behavior. A foreign top entry suspends Dialog
routing and focus repair; its removal cannot expose Dialog to the same event.

`WebDialog::new` takes plain-text heading, optional description, transferred host
content and optional host trigger. It mounts in `document.body`, creates distinct
heading/description associations and a named native Close button, and restores
trigger ARIA attributes on Drop. The 512px default surface clamps to viewport
margins and scrolls overflowing content. CSS applies only to `.mikui-dialog`.
No canvas, tree walker, portal framework, SSR/hydration, animation or form-submit
integration is included. Focus queries are for light DOM; cross-document content
and Shadow DOM traversal require host handling. This does not claim screen-reader
interoperability or a general accessibility audit.

`open_from` records the actual eligible opener. `open` captures currently focused
eligible DOM content, without relying on the default trigger. Repeated open is a
no-op. Native focus recovery is validated against the shared model's result;
removed, disabled, hidden, inert and replaced openers cannot regain focus. Covered
removal preserves actual surviving-overlay focus. Live content changes refresh
ownership and repair focus only for the current topmost Dialog, using a document
observer and explicit `refresh` for changes outside observable DOM mutations.

Ordinary content clicks and Enter do not confirm. The native Close button,
Escape and fresh primary backdrop presses submit distinct shared close reasons.
A backdrop gesture is consumed through pointerup and click, including reentry.
Modified/composing or descendant-consumed Escape stays with the editor; held
Escape and its release cannot close a new life. Native cancel cannot bypass
these checks. Window blur never closes. Queued old native close events cannot
close a reopened native surface.

For controlled work, capture `generation()` before starting validation/async work,
then call `request_close(generation, WebDialogCloseRequest::Confirm(control))` or
`Cancel(control)` only after the application accepts it. The control must still
be live and owned. Tokens are local to that owner and successful opening life.
Stale/duplicate/rejected requests return false without notifications. `on_close`
receives the shared `DialogClosed` reason after state, stack and focus are committed
and all projection borrows are released; a callback may reopen synchronously.
Use a weak owner reference in callbacks to avoid application-created Rc cycles.

Keep the owner alive while mounted. Drop reports Unmount for an open life,
unregisters its listeners, removes only its stack identity and detaches the
transferred subtree. Externally detaching an open panel is also detected as
Unmount. The last layer disconnects its observer, removes document/window
listeners and drops scoped CSS. No forgotten/leaked closures or pending domain
actions are retained. [Fixture and commands](../examples/dialog-dom/README.md).

## Console projection

`mikui_console::generic_dialog::ConsoleDialogLayer` mounts independent generic
Dialog owners with the shared headless lifecycle and OverlayStack. It provides
topmost keyboard routing, bounded terminal-cell paint, live cursor repair,
explicit Cancel/Confirm/CloseControl reasons, per-life completion tokens and
identity-scoped unmount/shutdown. State and focus results are consumed before
application callbacks/reentry. Foreign overlays share the stack and retain
their own input/paint/lifecycle ownership. Existing Sheet/alert paths are
unchanged. The [isolated fixture and PTY test](../crates/console/examples/generic_dialog/README.md)
document host responsibilities and the keyboard-only scope.

## Native WGPU projection

`mikui_graphics::input_router::InputRouter` retains generic Dialogs in its shared
overlay stack. A native scene host paints the scrim and named panel with
`components::titled_dialog`, then supplies live `HitTestEntry`s for its
controls. `open_dialog` takes the actual trigger or programmatic return
target, the painted panel bounds, and the control identities in Tab order.
`dialog_focus` reports the active control or the panel fallback. Use it to
drive the focus indication, and use `notify_focus_moved` when pointer
activation moves focus. Refresh after geometry or eligibility changes,
including on covered panels. Supply exact, live identities and omit hidden
or inert controls from the hit list.

Route each event once, before background input. Escape and primary backdrop
presses close through the shared lifecycle and produce a typed result through
`take_dialog_dismissed`. The current gesture stays consumed across the close.
Tab and Shift+Tab wrap inside the topmost Dialog. A foreign overlay above it
owns dismissal for that event, and window blur leaves the modal open.

Capture `dialog_generation` before validation or deferred work. Pass it to
`close_dialog` with an explicit CloseControl, Cancel, Confirm, Programmatic
or Unmount request. Consume the returned focus destination before invoking
application callbacks. Unmount through this API while removing an open panel.
Ordinary activation is host-owned, as are text editing, accessibility
integration, and declarative tree construction.

Run the retained native scene example:

```sh
cargo run -p mikui-graphics --example generic_dialog --locked
```

Tab to **Open settings** and press Enter or Space. **Preview** updates content
inside the Dialog. **Cancel** or **Save** submits an explicit close request.
Escape and backdrop presses dismiss the panel, and focus returns to the
eligible opener. Append `-- --window-smoke` for the surface redraw smoke,
or run with `--features offscreen -- --offscreen-smoke` for native GPU readback
before, during and after a modal.
