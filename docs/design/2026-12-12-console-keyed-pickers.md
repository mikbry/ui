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
