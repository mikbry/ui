# Proposed opt-in AppKit accessibility owner protocol (#605)

## Owned-window integration

`mikui_graphics::app::AppKitAccessibility` implements the bounded protocol for an
owned AppKit window. The host enables the Cargo feature `appkit-accessibility`
and explicitly acquires the standard content view's child lease. WGPU derives
the snapshot from its final frame walk. The native layer reuses the window
owner's thin AppKit FFI and checks the attachment, geometry and generation
before installing children and notifying. The host reports that it submitted
and called present for that frame. Screen-compositor timing is a separate
physical check.

`update` fences queued actions before host mutations. A `redraw` turn can take
one native action, revalidate the tree incarnation, revision, semantics and
executable route, and apply it before drawing. The window owner invalidates the
lease on native movement, resize, backing or occlusion notifications and clears
it on native close. Focus uses WGPU's focus state. Press runs a registered
local button handler outside app, tree and attachment borrows. Notifications are
posted outside those borrows and reviewed after each native call.

The runtime carries the displayed value in `AccessRole::Checkbox(AccessChecked)`.
The accessibility tree and native projection copy that role unchanged. Existing
roles keep their string encoding and the three public structs keep their
original fields. A mixed checkbox serializes its role as `{"checkbox":"mixed"}`.

The built-in retained Checkbox publishes an `AXCheckBox` with its visible
layout frame and the name from matching `Label::for_id` and `Checkbox::id`
tokens. While the Sidebar owns the modal, projection and action revalidation
start at its panel. A background label cannot name a drawer checkbox, and
restoring the background allocates fresh IDs for its retired controls.
`AccessibilityAttachment::publish_with_checkboxes` accepts checkbox values
keyed by button ID, preserving exhaustive matches on `AccessibilityRole`
and the original `publish` entry point.

The numeric AX value is 0 for unchecked, 1 for checked and 2 for
mixed. The shared activation helper flips the stored boolean and clears
indeterminate state. AX Press invokes that helper even when no change
handler is installed. Disabled checkboxes retain their name and value
without offering Focus or Press. A changed value on a surviving checkbox
posts a value notification after layout and before focus. Each value post
advances its own baseline. If an observer interrupts the batch, the next
frame compares against the last value posted for each surviving ID.
Only a completed publication establishes new IDs or retires omitted ones.

The built-in Progress leaf publishes a named, read-only `AXProgressIndicator`.
The WGPU host reads live props through `mikui_core::headless::ProgressState`
once per leaf during native projection. The same state supplies the rounded
description and the exact numbers. `AccessTree::range` and `NativeSnapshot::range`
carry only generic read-only range data. Determinate indicators expose
numeric value, zero minimum and maximum. Indeterminate indicators expose
“In progress” as help and clear all three numeric attributes. Neither form
offers Focus or Press. A surviving indicator uses the same notification
ordering and retry rules as a checkbox, comparing the exact range or a
transition to or from indeterminate.

The owner publishes Menubar roles, checkboxes, text fields and progress
indicators together with `AccessibilityAttachment::publish_with_values_and_menus`.
Value notifications follow tree order across all three control kinds. If a
TextField observer interrupts delivery, the retry posts the remaining Checkbox
and Progress changes before focus. Tab skips progress indicators, including
those between an editor and a menu.
The bar exposes its visible triggers as `AXMenuBarItem` children. The open
`AXMenu` sits at the view root so its commands can extend beyond a drawer.
Moving focus to a checkbox or text field closes the popup and retires its
command IDs. Moving to a menu ends the active editing session.
The checkbox keeps its ID and receives the same value notifications as
when no menu is present.

The built-in single-line TextField publishes an `AXTextField`. Matching
`Label::for_id` tokens supply its name in document order, with the placeholder
as fallback. Its string value is the committed plain text, including an empty
string. The retained model has no secure field mode. Marked previews and
custom editors are excluded from value readback. A changed value follows the
same notification order as Checkbox. The attachment's additive
`publish_with_values` accepts typed values by ID. A text value specializes
a non-pressable `StaticText` node, keeping its name separate from the
committed string. The original role enum and all prior entry points remain
available. A control-kind change establishes a fresh value baseline.

The field offers Focus only when enabled, visible and in the current keyboard
order. The owner applies the same focus transition as Tab, including the
retained editing target and caret. When a host focuses or blurs a built-in
TextField through AppTree, the owner reconciles keyboard focus before layout.
Windowed layout can then retire the focused row. The walker excludes the
retired ID from both paint and the snapshot. The app clears the dead keyboard
and input targets before presentation. A clipped row that remains mounted
keeps its editing session. The host manages its native input session from the
editing target. AX Focus restores a missing editing target even when keyboard
focus already matches. Repeated Focus preserves composition. AX cannot press the
field, replace text, set its value or change the selection.

The [foreground example](../../examples/appkit-surface-probe/README.md#owned-wgpu-accessibility)
uses the owned AppKit window and a visible Metal surface. Its optional
external AX client checks TextField focus and observes two checkbox changes.
See the [TextField verification](../reports/native-a11y-605/text-field.md) for
both text paths. Physical VoiceOver
navigation and announcements, broader AX client traversal, platform keyboard
and IME coordination, and Windows and Unix adapter policy remain open under
[#605](https://github.com/mikbry/ui/issues/605). The following proposal is the
historical record of the pilot that preceded this integration.

## Original pilot proposal

Status: **proposed**, with a bounded notification-reentry proof in
[#818](https://github.com/mikbry/ui/pull/818) and an
[explicit WGPU owner update/flush slice](../reports/native-a11y-605/owner-ingress.md).
The native attachment remains a reusable **test pilot**, not a production
adapter. [Evidence and reproduction](../reports/native-a11y-605/owner-adapter.md).
The [notification follow-up](../reports/native-a11y-605/notification-reentry.md)
documents the controlled native observer boundary and current validation.
The semantic tree, native projection and same-layout frames remain authoritative.
The opt-in `WgpuApp::update_owner_frame` API supplies pre-change invalidation
and a capture from its normal final rebuild; native attachment remains a test
pilot. No new dependency, feature, platform dispatch or default accessibility
policy is introduced. #605 remains open.

## Ownership boundary

The future native window/view owner leases its accessibility child list
exclusively to one adapter, on process main. It supplies its existing tree
incarnation, projection, mailbox, input router and actual completed render walk.
The adapter owns only AppKit elements and publication state; it owns neither
application semantics nor executable handlers. It must not replace another
host's existing accessibility children. The pilot creates its own hidden view
and window, so this exclusive lease is established by construction.

`Owner` and `drain` in the existing host fixture retain the mailbox allocation,
tree `Weak` identity, complete runtime/action IDs, revision, owner-thread,
session/generation, fresh semantics and executable-action fences. Native IDs
remain local to their projection. A new window gets a new owner/mailbox and
projection; a replaced tree retires IDs through the existing replacement path.
Session numbers alone never authorize a request. Native callbacks hold only a
weak mailbox and the attached generation, with a main-thread registry lookup.
They cannot access an application tree or invoke user code.

## Required transitions

| State/event | Required operation and resulting state |
| --- | --- |
| Construct | Disabled, empty child lease, no callbacks or publication |
| Explicit enable | Remain empty until a complete current publication succeeds |
| Before any tree/focus/style/scroll/UI-scale/viewport/view/window mutation | Invalidate: increment mailbox generation, reject pending requests, cancel notification tokens, remove callback registrations, clear native children/parents/frames/metadata/enabled state; retain eligible allocations only for identity reconciliation |
| Publish | Use one completed eager render walk, `AccessTree`, `NativeSnapshot` and `WalkSnapshot::frames`; stage all supported nodes, convert through the actual view/window, reconcile objects and all reciprocal child lists, then install callbacks for this generation |
| Focus/Press ingress | Queue one request without waiting; BOOL success means queued, not executed or announced |
| Owner drain | Review attachment generation, geometry, tree/revision and owner; run existing live route validation; invalidate the consumed native publication before focus/handler execution, releasing all owner/tree/mailbox/adapter borrows before a handler |
| Applied request | Schedule redraw, rebuild and publish before notifications; acknowledge the original request against only the deliberate dispatch fence; later reentrant fences still produce Superseded |
| Reentrant publication/close | Preserve `Superseded` acknowledgement; discard the outer stale attachment/result and review the current publication; never recursively drain while `running` |
| Disable | Invalidate and release native elements; enable requires fresh publication |
| Close/drop | Invalidate and release elements while the view lives; close the mailbox permanently; reject retained callbacks and notification tokens |

An invalidation must precede mutation, not wait for `about_to_wait`, repaint,
native action dispatch or a later accessibility query. Native elements cache
query values. A defensive geometry/revision review before drain/notifications
cannot make those earlier cached queries fresh. The pilot demonstrates this
distinction explicitly; out-of-protocol native mutations remain a promotion
blocker. A production owner needs event coverage for movement, resize, backing
scale, view hierarchy/visibility/rotation, UI scale, scrolling, focus, tree
replacement, suspension and teardown. Calls from worker threads exchange only
owned mailbox data and must wake the owner through its established event path.

## Bounded node and geometry policy

The pilot admits built-in Button with semantic Button, Text with StaticText,
View with Generic and Card with Group. Static text uses `AXStaticText` and
`accessibilityValue`; groups use `AXGroup`; buttons use `AXButton`. Names,
descriptions, enabled state, current focus and advertised routes come from the
native projection. Runtime kind is only an additional allowlist, preventing a
custom semantic button hint from impersonating a reviewed renderer. Only the
fixture's existing executable button route advertises Focus/Press.

Unreviewed/custom nodes, text fields, scroll views, images, tables, collections,
overlays and future roles are unsupported. Unsupported parents prune their
descendants; they are never flattened into misleading relationships. Every
included source node either gets an element or a typed unsupported reason:
kind, ancestor, frame error, or interior-NUL string. Nodes already omitted by
the canonical semantic/layout projection remain absent. A supported group
with no included children is valid; the view child list is replaced even when
the result is empty. No text-editing, scrolling or keyboard/IME route is inferred.

Frames come only from the same post-scroll walk. Fully clipped, invisible,
rotated, invalid or unreviewed geometry never falls back to raw layout bounds.
The pilot exercises viewport-clipped groups and a scaled button; #801's
existing scroll, child-view, flip, bounds-origin and scale proofs still run.
The shared geometry stamp reads the actual NSView-to-window-to-screen mapping
and backing scale. AX frames are screen points, not backing pixels. Rectangular
envelopes do not prove rounded masks, occlusion or native hit testing.

## Redraw and notifications

Notification batches bind the exact weak mailbox allocation and publication
generation and are single-use. Equal session/generation numbers in another
owner do not authorize a batch; the weak identity prevents allocation reuse.
Compare layout/metadata/hierarchy and focus against the last **invoked**
state, so an unposted batch superseded by another publication is coalesced
without losing changes. Identical posted state is quiet. Stale tokens,
removed geometry and closed sessions cannot post. Invalidation cancels queued
batches; a subsequent publication recalculates them against posted state.

Post layout on the owned view and focus on the current included element, with
view fallback, only after complete native publication and current owner review,
outside tree borrows and mailbox locks. The pilot invokes actual
`NSAccessibilityPostNotification`; it measures invocation and suppression,
**not** cross-process delivery or announcements. Its redraw flag and Metal
capture prove the owner obligation locally; they do not integrate a visible
production surface or prove presentation/notification ordering at that surface.

The pilot now extracts take/review/post. It consumes a token before native
entry, prevents recursive posting without taking a newer pending batch, retains
only the next call's native target, and releases every adapter/owner/tree/registry
borrow and mailbox lock across the notification call and target release. Each
call records only its own layout or focus state immediately before entry; an
observer's publication compares against that invoked prefix. Review after each
call rejects superseded generations and geometry, so an old batch cannot post
its remaining focus call or overwrite new publication bookkeeping. Close and
disable clear retained elements while the per-call native pin remains valid.

A private synchronous NSNotificationCenter mirrors each actual AX invocation
at this same boundary. Its native selector reenters queries, action dispatch,
publication, host movement, tree replacement, disable and close. This is a
controlled native seam, **not AXObserver delivery**. Callback assertions are
caught before returning across Objective-C and resumed on the Rust side; scoped
registration is removed before unregister/release. Retained selectors after
unregister cannot recover a Rust callback. The owned standard NSView and pilot
elements do not override setters, retain/release or geometry getters; arbitrary
subclass reentry during native graph staging/invalidation is outside this proof.
No production dispatch API is exported. Event ownership and general native
query reentry still need an independently reviewed lifecycle implementation.

## Why the pilot is not promoted

The current `WgpuApp` owns a winit window and many independent rebuild/focus,
scroll, UI-scale and redraw paths. It does not consume this test owner or its
exclusive native child lease, and its automatic rebuild paths do not request the
opt-in same-layout accessibility capture. Explicit host-owned frames can now
invalidate before a change and capture the final normal/cached rebuild through
`update_owner_frame`; aliases and unwrapped events still bypass that contract.
The #676 owned AppKit probe has its own window/input/surface lifecycle.
Installing an adapter in either path now
would require an event/ownership protocol change, not just moving FFI helpers.

This proposal therefore keeps production dispatch off and makes the bounded
lifecycle reusable in test support. Promotion requires a real owner lease,
complete pre-mutation invalidation and wake/redraw wiring, fallible attach and
allocation/ID/generation exhaustion handling, native-query/reentrant-observer
review, notification ordering against actual presentation, cross-process AX
traversal, native keyboard/IME coordination and physical assistive-technology
acceptance. The pilot does not alter #676, #250, DOM accessibility, font policy,
Windows or Linux. Rosetta is Intel-code execution on Apple Silicon only.
