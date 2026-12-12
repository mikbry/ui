# Mounted DOM keyed insertion (#296)

This advances [#296](https://github.com/mikbry/ui/issues/296) after keyed
removal (#792). It extends the existing ordinary `Mikui::mount()` owner;
Date Picker, Dropdown and worker ingress/wake paths are unchanged.

`DomMount::insert_child(parent, before, component)` inserts a new subtree
before a direct child, or appends when `before` is `None`, returning its full
generational `NodeId`. `DomKeyedChildren::insert(key, before_key, component)`
adds the corresponding application key only after success. Duplicate keys,
including removed keys, reject. An unknown anchor key rejects; a known removed
anchor reports `MissingNode`. Association keys remain local to one handle.
Insertion revalidates complete surviving key coverage under the mutation
guard. A direct unbound insertion requires a new complete association before
further keyed insertion. Surviving keys retain their original identities across
insertion, reorder and removal. Dropping the association does not dispose any child.

The supported insertion set is closed: ordinary View, plain leaf Text
(including Label), leaf Button and leaf TextField, with at most 256 nodes and
32 levels per inserted subtree. Rich Text, ratio frames, Card, custom nodes,
collections, tables and unregistered builders return `UnsupportedInsertion`.
The ordinary default component lowering validates builders before borrowing
the live owner. Unknown application CSS classes keep the normal builder's
permissive behavior. The result is checked in full before live allocation or
DOM construction; no partial supported prefix is inserted.

Insertion reuses reorder/removal's Root/View scope, ancestor-context and
creation-time element index. It additionally checks the original mount
surface/document. Full generational parent and anchor IDs must exist and
name a direct same-parent relationship. Connected clones, external reorder,
reparenting, injected container nodes or changed plain leaf payloads reject.
Ancestor child order is checked too. An unsupported sibling outside the
selected View can stay mounted, including an independently owned nested app.
Holding a `tree()` read guard produces `Busy` rather than releasing the
mutation guard around a native call.

The runtime stages arena, free-list, revisions, dirty/focus and action
allocation state. Existing local actions keep their actual callback objects;
the live owner's remote dispatch hook is retained. Collection state and rich
text outside the supported scope survive staging. This copies the arena, so
this API is for bounded explicit updates rather than a frame reconciliation
loop. It makes no allocation-free or large-list performance claim.

A validated source is copied into staged generational slots and passed through
the ordinary `render_node` DOM builder, target capture and attached-listener
owner. No second wrapper, renderer or document-hook installation is needed.
Detached construction and one native `insertBefore` precede allocation-state
commit. Insertion moves no surviving nodes and needs no `moveBefore` support.
A browser exception releases partially constructed listeners, discards staged
IDs/actions/revisions and leaves the application-key map unchanged. Saved
failed controls are inert even after those allocation slots are reused.
The API does not roll back arbitrary existing DOM changes made by host scripts
which override browser methods.

The live tree stays mutably borrowed through construction and attachment.
The per-owner field-event guard from removal queues synchronous focus, blur,
value and Unicode selection changes. Successful insertion commits the staged
tree before replaying those events, including events for newly allocated
fields. Newer queued field events take precedence over restoring an older
document selection, which could otherwise change Chrome input selection
direction. Failed insertion discards its queue. Nested independent mounts have
separate queues even when IDs coincide. Tree/target borrows are released and
failed listener scopes disposed before retired actions and source payloads
are dropped, permitting payload-destructor reentry. Ordinary dispatch still
clones its action before invoking application code; an inserted callback can
remove itself, insert another control, patch and reorder siblings, and create
or dispose another owner before returning.

Surviving elements and their Text nodes remain the same objects. Native input
focus, value and directional UTF-16 selection stay in place without refocus.
Document selection uses reorder's existing endpoint/direction preservation.
Unchanged child revisions and pending dirtiness survive; insertion does not
acknowledge a processing epoch. Disabled new controls use the ordinary
renderer behavior and install no interactive handlers.

`crates/web/tests/live_keyed_insertion.rs` exercises the public mount API in
real Chrome. Coverage includes Root/View insertion at the beginning, middle,
end and into empty containers; insertion/removal/reorder interaction; nested
listener and payload lifetime; stale IDs, keys and bindings; closed-set and
size/depth rejection; selection and Unicode focus preservation; native
attachment and partial construction failures; failed-ID/action-slot reuse;
field-event rollback and nested owners; and reentrant callbacks/destructors.
Runtime tests verify rollback of allocation and revision state and preservation
of existing local actions, the remote dispatch hook, collections and rich text.

Real Chrome 159 passed all 12 new insertion regressions and the complete
default DOM suite (203 browser tests, zero failures). The separate windowless
Node library suite passed all 7 tests. Locked workspace, separated
showcase/Python, feature and Wasm validation is recorded in the local ledger. Local command
ledgers and logs stay under ignored `target/issue-296-validation/`; no local
machine paths are embedded in this document or its tests.
