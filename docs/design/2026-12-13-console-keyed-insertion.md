# Retained Console ordinary keyed insertion (#296)

This advances [#296](https://github.com/mikbry/ui/issues/296) after retained
ordinary-row removal (#815), using the structural mutation operations already
available after #805. The existing `Mikui::from_core(core)?.run_retained()`
entry point supports bounded insertion without another renderer or tree owner.
No additional cache algorithm was needed: the existing flat cache projects new
generational NodeIds and reassembles surviving leaves in root child order.

An application can apply `diff_keyed` operations with `AppTree::push_*`,
`remove_node` and a final `reorder_children`. String keys and their NodeIds
remain application-owned. Reorder takes a complete permutation of current
children; its `false` return also covers an already matching order. Insertion
does not recreate surviving nodes or action registrations. This slice adds no
public mutation API or general subtree reconciliation contract.

Eligibility remains all-or-nothing: a Root with childless Text, Button,
TextField, Toggle, Select, RadioGroup or SegmentedSelect children. Containers,
scroll areas, arbitrary custom leaves and nested children, even when hidden,
clear the cache and use fresh layout. Root style and viewport changes still
invalidate every leaf. Fresh `run()`, other Console recipes, worker delivery
and wake/acknowledgement behavior are unchanged.

Surviving controls keep their logical selected generational identity when a
new selectable shifts its index. An actively edited surviving field keeps
its value and Unicode caret/anchor; an existing runtime field focus remains
on that same NodeId. Recycled slots carry new generations and cannot inherit
the removed field's edit session. Resize keeps the established exit-editing
contract. These claims concern Console selection/edit state, not native input
focus.

Output still compares styled rows by physical position. Shifted suffix rows,
normal Text spacer rows and the content-relative footer participate in damage;
unchanged physical rows do not repaint. This is not a terminal insert-line
operation or cell-level diff. An unchanged frame writes and flushes nothing.
Partial-write and flush errors invalidate output history and retry in full,
including after mutations return to the last acknowledged frame. Zero-sized
viewports do no output; restoring a visible viewport repaints in full.

Four regressions in `high_level/retained_tests/insertion.rs` verify:

- Normal Enter/action-hook insertion of Text and Button before the selected
  button: two new projections, four reused leaves, preserved selected action,
  exact physical damage at rows 5, 6, 7, 8, 9, 10 and 13, and quiet rebuilds.
  Later remove/reorder leaves the inserted button at row 7 untouched, dispatches
  its callback, removes its registration, then reinserts with fresh identities.
- Beginning/middle/end Text and TextField insertion during backward Unicode
  selection, followed by removal/reorder and selection replacement with `λ`.
  Cached layouts, complete styled frames, ANSI streams and flush counts match
  independent uncached layout histories. Dirty flags are cleared before reuse.
- Partial-write/flush failure, identical or acknowledged-frame retry, two
  visible viewport sizes and zero dimensions, and quiet successful retries.
- Insertion into an empty flat tree and hidden unsupported shapes, including
  nested children, with fresh cache reconstruction on return to eligibility.

The host witness uses the real Crossterm loop and the normal entry point:

```sh
export CARGO_TARGET_DIR=target/issue-296-validation/cargo
export CARGO_BUILD_JOBS=2 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_INCREMENTAL=0
cargo build --locked -p mikui-console --example retained-insertion
python3 crates/console/tests/retained_insertion_pty.py \
  "$CARGO_TARGET_DIR/debug/examples/retained-insertion" \
  target/issue-296-validation/insertion-pty
```

It drives insertion before the selected action, interleaved remove/reorder,
new and surviving callbacks, removal and reinsertion, Unicode selection
replacement, real terminal resizes, quiet frames and termios/cursor cleanup.
It checks exact row addresses and rejects full-clear and wrong-row controls.
A separate `--fresh` session must deliver the same callbacks while repainting
unchanged frames and failing the retained-damage predicate. Raw ANSI captures
and JSON byte counts are written to the supplied evidence directory.

Active editing *during* insertion and output-error recovery are checked in
the unit regressions. The PTY fixture mutates through button activation and
edits the surviving field between mutations; it does not introduce a worker
ingress or a new way to mutate while the input loop is blocked.

## Local validation

Locked all-target workspace tests, build and strict Clippy passed, excluding
the three backend-pinned showcases and Python from aggregate invocations.
Each showcase passed tests/build/strict Clippy separately. Workspace doctests
and strict rustdoc passed. Console has 233 passing unit tests, including the
four insertion regressions. Formatting, harness syntax and whitespace checks
passed.

Tests/build/strict Clippy also passed for compatible all-features
runtime/core/text/web/Console/vector crates, WGPU without default features,
all five bridge configurations, C web/Console, Python embedded
`parity-test,console`, and native showcase bitmap mode (`--no-default-features
--features wgpu`). Python default build/strict Clippy and all Console examples
passed. Commands used one scoped Cargo target, two jobs, no dev/test debug
information and no incremental compilation; heavy commands ran sequentially.

The final executable and harness passed twice in an unrestricted macOS PTY.
Insertion before the selected row emitted 367 bytes, compared with 2,355
for the fresh control. Insertion, removal and resize retained the selected
identity and surviving Unicode edit state, and both callbacks fired as
expected. Unchanged retained frames emitted zero bytes, including after
removal and resize. Both terminal runs restored termios and the cursor.
The source and executable hashes matched. The ignored validation directory
retains the per-leg logs, command ledger, and raw ANSI and byte counts.
