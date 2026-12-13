# Retained Console keyed picker slice (#296)

After [#726](https://github.com/mikbry/ui/pull/726) and
[#746](https://github.com/mikbry/ui/pull/746), the opt-in Console session
already retained flat Text, Button, Toggle and TextField layouts. Root child
permutations already reused those leaves. This follow-up adds the existing
leaf Select, RadioGroup and SegmentedSelect projections to that same path.
It advances [#296](https://github.com/mikbry/ui/issues/296); it does not close
the issue. The mounted DOM work in
[#770](https://github.com/mikbry/ui/pull/770) is unchanged.

## Supported shape and identity

`Mikui::from_core(core)?.run_retained()` and `Mikui::new()?.child(...)
.run_retained()` use the session-local cache. The entire tree must contain
only a Root and childless Text, Button, Toggle, TextField, Select, RadioGroup
or SegmentedSelect children. Full generational NodeIds are the stable keys;
application string-key associations and a new reconciliation API are not
introduced. Hosts can use the existing `AppTree::reorder_children` complete
permutation operation. Invalid, duplicate, missing and stale IDs keep the
runtime operation's existing rejection behavior.

The cache compares complete nodes, including picker props, option actions,
classes and transforms. Changed leaves use the normal walker; matching leaves
reuse their lines and selectables. Assembly rebases all three picker line
variants into the new selectable order. Root order affects assembly, while
root style/visibility and viewport changes invalidate every leaf. Removal
discards the entry, and recycling an arena slot produces a different key.
There is no action registration or deregistration during cache assembly.

The existing high-level rebuild restores selection by `SelectableId` before
styling rows. A move preserves the selected control, its picker value,
TextField editing state and Unicode selection, and registered callbacks.
Console focus here means the logical selected control and the existing
runtime TextField focus; it is not native DOM input focus. The existing
resize contract still exits editing. Scroll areas, containers (even hidden
ones), overlays, lazy collections, Tabs panels and arbitrary custom leaves
clear the cache and use the established full layout route. Adding children
to a picker also takes that fallback.

## Output and baseline

The existing presenter retains styled rows by physical position. Moved or
restyled rows repaint; stationary rows and their cells remain untouched.
An unchanged frame writes and flushes nothing. This adds neither terminal
scroll commands nor cell-level diffing. Partial writes and failed flushes
still invalidate the history, including when retrying the previously
acknowledged order. Resize forces a full repaint, and zero dimensions do no
I/O. The frame formatter and ANSI encoder are unchanged.

Fresh `run()`, the original `retained` example, one-shot output, public
renderer APIs and unrelated backend projections remain unchanged. No Sheet
files or crate module declarations are edited. The session still owns stdout;
callbacks that write there must use the existing full repaint mode.

## Repro and checks

```sh
cargo build --locked -p mikui-console --example retained-keyed
python3 crates/console/tests/retained_keyed_pty.py \
  target/debug/examples/retained-keyed /tmp/retained-keyed-evidence
```

Use the executable under `CARGO_TARGET_DIR` when configured. The new example
hands an ordinary lowered core tree to the normal retained Console entry
point. Enter dispatches the existing remote action hook, which permutes root
children with their stable IDs. Enter again must activate the moved button
and reverse the move. Up/Down navigates, and Right changes each picker through
its original registration. There is no alternate input loop or renderer.

The host PTY script captures raw ANSI bytes, requires exactly the three moved
rows with no stationary sibling or full clear, verifies quiet unchanged
frames, drives all three picker callbacks and two real terminal resizes, and
checks successful exit and cursor restoration. Its output negative controls
reject full-paint bytes and a patch addressing the wrong row. It also runs
the same fixture with `--fresh`, exercising unchanged `run()` behavior:
that mode must repaint the stationary sibling and fail the bounded-patch
predicate, while delivering the same actions.

Unit regressions compare independent cached and uncached output histories
byte for byte, including clipping, controls, Unicode, style resets and flush
counts. All 24 permutations are checked with each picker and a backward
Unicode text selection active. Other checks cover action-only replacement,
disabled/hidden/faded props, root style, invalid orders, removal/recycled keys,
unsupported hidden children, resize through zero, partial writes and flush
failures, and retrying an acknowledged order. Existing modal and scroll
focus/page/fallback regressions remain enabled.

This measures avoided leaf projection and bounded row output, not elapsed
time, allocation improvement, general subtree retention, worker delivery or
wake/dirty acknowledgement (#272).

## Local verification status

The shared preflight gate passed locked workspace tests/build/strict
all-target Clippy and strict rustdoc with its existing four aggregate
exclusions. The three showcases passed tests/build/strict Clippy separately.
Console bridge, WGPU without default features, and Python's embedded
`parity-test,console` configuration passed tests/build/strict Clippy; Python's
default build/strict Clippy and all Console examples also passed. Formatting
and whitespace checks passed. The restored Console unit suite has 222 passing
tests, including the four regressions here.

Three deliberately broken variants were rejected by assertion failures:
omitting RadioGroup index rebasing, accepting stale cached props, and restoring
selection by position. The original source was restored and its full Console
suite passed afterward. The permutation fixture projects zero leaves and
reuses five on each unchanged-node rebuild.

The host PTY run passed with the final source. Retained moves emitted
158 bytes in both directions and unchanged frames emitted zero bytes before
and after resize. The fresh control emitted 2,323 bytes for the same moves
and unchanged frame. Both runs delivered all three picker callbacks and
restored the cursor on exit. The retained run preserved selection and
passed the stationary-row and full-repaint controls.

## Live ordinary-row removal after #805

The next bounded Console slice exercises ordinary row removal through the
existing `AppTree::remove_node` and remote action hook, passed to
`Mikui::from_core(core)?.run_retained()`. It follows default DOM insertion
[#805](https://github.com/mikbry/ui/pull/805); it adds no Console tree owner,
application-key registry, or parallel mutation API. Use the existing full
generational `NodeId` (and, when needed, `diff_keyed` and
`AppTree::reorder_children`) to identify ordinary root children.

The flat cache already discards removed entries and reuses surviving leaves.
The missing part was edit-session cleanup: after removing the selected field,
the positional selection fallback could leave editing enabled on another
field, including one newly occupying the removed field's arena slot. A
successful flat retained layout now ends editing when the selected identity
is absent. Surviving fields keep their value, Unicode caret/anchor and runtime
focus; surviving selected controls keep their logical selection and actions.
Runtime removal still clears focus on the removed field and unregisters its
actions. Stale removal returns `None`, stale setters/focus return `false`, and
recycled slots carry a new generation. Selection uses the existing index clamp
when the exact identity is gone; an empty selectable list keeps index zero.
No runtime focus is assigned to the fallback control, and editing requires a
new Enter. Fresh `run()` and unsupported-tree layout behavior are unchanged.

The supported shape remains the flat leaf set above. Containers, nested
children, scroll areas, overlays and custom unsupported leaves still clear
the cache and use full layout. Paging, scroll focus and terminal scroll
commands are unchanged. Output remains physical-row damage, including normal
Text spacer rows and the content-relative footer. Removing rows may move the
footer; its new row is written and its old row erased. This makes no claim
that shifted suffix rows retain their old physical cells.

Three targeted regressions in `high_level/retained_tests/removal.rs` cover:

- A normal Enter/action-hook removal of Text and Button leaves, zero survivor
  projections, four reused leaves, action retirement, unchanged prefix/button,
  exact ANSI row addresses (6, 7, 9, 10, 13), old-tail erasure and quiet rebuilds.
  Removing that selected button next reuses three leaves, ends at the existing
  field without editing, and damages only rows 5, 6, 7, 9 and 10.
- Neighbor removal around an editing Unicode field, preserved caret/anchor,
  selection and focus, selected-field removal with arena-slot reuse, stale
  targets and the empty-list case. Independent uncached layout and output
  histories check complete styled frames, ANSI bytes and flush counts.
- Removal of an editing field before another surviving field, without
  transferring editing or runtime focus, plus partial-write and flush-failure
  full retries and zero-I/O unchanged frames after successful retry.

The independent host witness uses the normal input loop, rather than a
custom presenter or input adapter:

```sh
export CARGO_TARGET_DIR=target/issue-296-validation/cargo
export CARGO_BUILD_JOBS=2 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_INCREMENTAL=0
cargo build --locked -p mikui-console --example retained-keyed --example retained-rows
python3 crates/console/tests/retained_keyed_pty.py \
  "$CARGO_TARGET_DIR/debug/examples/retained-keyed" \
  target/issue-296-validation/keyed-pty
python3 crates/console/tests/retained_rows_pty.py \
  "$CARGO_TARGET_DIR/debug/examples/retained-rows" \
  target/issue-296-validation/rows-pty
```

The removal witness checks exact damage for neighbor removal and selected
button removal, selection fallback without automatic editing, Unicode
selection replacement, the surviving callback, unchanged frames, two resizes,
termios/cursor cleanup and successful exit. Full-paint and wrong-row controls
must fail its bounded-damage predicate; a separate `--fresh` session must
deliver the same actions while failing that predicate. It stores raw ANSI and
JSON counts under the supplied evidence directory.

Two unrestricted macOS PTY runs passed with the final binary and harness.
Both maintained selection and Unicode editing, dispatched the surviving
callback, handled 32- and 80-column resizes, and restored termios and the
cursor. Neighbor removal emitted 225 bytes and selected-row removal 227
bytes. Unchanged retained frames emitted zero bytes, including after resize.
The fresh control emitted 2,292 and 2,256 bytes for those removals and
repainted unchanged frames. Source and binary hashes matched before and
after both runs.

### Removal validation status

Locked all-target workspace tests, build and strict Clippy passed, including a
final rerun after restoring the negative control. Aggregate commands excluded
only the three backend-pinned showcases and `mikui-py`; each showcase passed
separate tests/build/strict Clippy. Workspace doctests and strict rustdoc also
passed. Console has 229 passing unit tests. Removing only the new edit cleanup
caused both edit-identity regressions to fail at their intended assertions;
restoring it passed all Console targets again.

The feature checks passed tests/build/strict Clippy for compatible all-features
core/runtime/text/web/Console/vector2d/vector2d-wgpu crates, WGPU without default
features, all five bridge configurations (web, Console, bitmap WGPU, Slug WGPU,
no backend), C web/Console, Python embedded `parity-test,console`, and native
showcase bitmap mode. Python default build/strict Clippy passed too. Formatting,
Python harness syntax and whitespace checks passed. Cargo used one scoped
target, two jobs, no dev/test debug information and no incremental compilation;
heavy checks ran sequentially, including below 40 GiB free disk space.

The optional WGPU all-features compile-only test leg passed. Its strict
all-target Clippy leg failed on unused pipeline helpers and
`chunks_exact_to_as_chunks` / `chunks_exact_mut_to_as_chunks` lints in untouched
GPU/offscreen sources. The same failure reproduced from clean committed base
source. This optional baseline is not green, and its GPU tests were compiled,
not executed. No unrelated WGPU changes or lint allowances were added. Local
command ledgers, per-leg logs, clean-base comparison and negative-control
results remain under ignored `target/issue-296-validation/`.
