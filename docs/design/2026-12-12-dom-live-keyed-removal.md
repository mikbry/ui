# Mounted DOM keyed removal (#296)

This advances [#296](https://github.com/mikbry/ui/issues/296) after sibling
reorder (#770) and plain Text class updates (#784). It keeps the existing
ordinary `Mikui::mount()` owner and explicit update model. It does not close
#296 or change Console, WebGPU, worker delivery/wake (#272), or showcases.

## Boundary and rejection

`DomMount::remove_child(parent, child) -> Result<(), DomUpdateError>` removes
one direct child subtree. `DomKeyedChildren::remove(&key)` resolves the
creation-time application key to that same full generational NodeId. Keys
cannot be rebound: a removed known key returns `MissingNode` on subsequent
removal or reorder; an unknown key returns `InvalidKeys`. The association
continues to reorder or remove its surviving children. Dropping it leaves
those children mounted.

Removal uses reorder's existing scope preflight: root or ordinary View,
ordinary Root/View ancestry without component-owned contexts, and a complete
list of subtrees made of ordinary Views, plain leaf Text, leaf Button and
leaf TextField. Rich Text, ratio frames, custom components, tables,
scroll/windowed collections and other structural kinds reject. Unsupported
siblings outside the selected View can remain mounted.

Parent and child IDs must exist and name a direct parent/child relationship.
Preflight validates connected creation-time elements, recorded parent
relationships and complete container childNodes order throughout the selected
scope. Removed Text/Button payloads must still be plain renderer text, and
removed native inputs must have no children. Injected leaf markup or externally
changed text payloads reject too. Stale generations, foreign children, clones, reparenting, external
container reorder, injected container nodes, detached wrappers, unsupported
scope and busy tree borrows reject before DOM, tree, registry or listener
writes. Restore the original bindings or release the read guard to retry.
A removed Button sharing an ActionId with a surviving Button returns the
explicit `SharedAction` error: runtime removal unregisters each removed
Button's action, which would otherwise disable that survivor.

## Mutation and lifetime

A single native `removeChild` detaches the selected original subtree, before
committing `AppTree::remove_node`. A native exception returns `Dom` without
runtime or listener changes. This is not a transaction against arbitrary host
scripts which themselves mutate DOM before throwing. Removal requires no
`moveBefore` capability, and never moves, replaces, refocuses or rebuilds a
surviving element. Document selection involving removed content follows the
browser's normal removal behavior; selections wholly in surviving text and
native input selections remain intact.

Runtime removal recursively frees generational node slots, unregisters
removed Button actions, clears a removed field's runtime focus and touches
parent/ancestor revisions. Unaffected child revisions, pending dirty state
and processing epoch retain their existing contract. Both target maps forget
all removed descendant bindings.

Ordinary Button and TextField listeners use the renderer's existing attached
listener owner, also used by other controls. It now releases attached
listeners under a removed subtree within an ordinary render scope. Native
`removeEventListener` runs before dropping each closure, so saved removed
controls are inert. Remaining scopes/listeners survive; whole-mount and
virtual-row disposal retain their existing ownership. Resources are taken
out of the scope store before being dropped to allow destructor reentrancy.

Removed actions are held temporarily until tree and target borrows have been
released and listeners disposed. Application payload destructors can then
read or update the committed tree, remove another sibling, or create/dispose
another mount. Active dispatch already owns an action clone: a Button can
remove itself, patch/reorder survivors and create another owner before its
callback returns. Its RuntimeCtx signals still propagate to its owning tree.
Native removal may synchronously blur a departing input, so internal field
handlers queue focus, blur and value/selection events for that owner while
the retained operation holds its mutable tree borrow. After removal commits,
events for surviving generations replay in order; departing events are inert.
The guard stays held across native removal. Failed removal discards the queue,
and nested independent mounts keep separate queues that end with each operation.
No runtime or worker API changes are needed.

## Real browser controls

`crates/web/tests/live_keyed_removal.rs` uses the ordinary public mount and
live update APIs. It checks:

- Root removal after reorder, nested descendant/action cleanup, immediate weak
  payload expiry, stale descendants and known removed keys, continued reorder
  and plain Text content/class updates, and eventual owner disposal.
- Unaffected Element/Text identity and child revisions, focused input value,
  backward Unicode selection, zero blur, live surviving handlers, directional
  document selection, independent equal-ID owners and an unsupported sibling
  outside the selected View. Repeated removal can empty the list.
- Write-free typed rejection for unknown keys, missing generations,
  non-children/root, borrow conflicts, unsupported shapes/component context,
  clone replacement, reparenting, external order, injected container text and
  detached owners. Original listeners/registrations survive rejection and
  valid requests recover.
- A callback removing its own subtree (including a second saved click while
  still dispatching), then patching/reordering survivors and creating/discarding
  another mount. A payload destructor independently reenters the live APIs.
- Removal of the focused field, immediate runtime-focus clearing and saved
  detached input/blur events that cannot disturb the surviving focused field.
- Native blur handlers focusing and editing surviving inputs, including Unicode
  selection, nested independent removal with equal IDs, continued same-owner
  rejection during native removal, and field-event cleanup after an exception.
- A throwing `removeChild` control followed by recovery; a raw DOM-only removal
  negative control which demonstrably leaves its registration, payload and
  saved callback alive. The lifetime checks therefore distinguish cleanup from
  merely detaching an element.

Validation uses locked workspace tests/build/strict all-target Clippy,
separated backend showcases and Python, affected native feature lanes, Wasm
DOM/WebGPU compile and Clippy lanes, the complete default DOM Chrome suite
and the separate windowless Node library suite. Exact command ledgers and logs
are private local artifacts. All checks use at most two build jobs, disabled
incremental compilation and zero profile debug information. No public state
or Git history is written by this work.
