# Mounted DOM keyed reorder slice (#296)

This advances the remaining live DOM work in public
[#296](https://github.com/mikbry/ui/issues/296), after the owned Text mount in
[#753](https://github.com/mikbry/ui/pull/753) and the separate retained Console
layout work in [#746](https://github.com/mikbry/ui/pull/746). It does not close
#296 or change Console rendering.

## Operation levels

| Level | Supported operation | Boundary |
| --- | --- | --- |
| Root | Complete permutation of the ordinary mount wrapper's runtime children | Every moved subtree must be supported. |
| View | Complete permutation of one ordinary View's runtime children, including whole nested View subtrees | Ordinary Root/View ancestry only; no custom trigger siblings or component-owned context. Unrelated output outside this View is untouched. |
| Other structural operations | Rejected | Insert, removal, partial lists, cross-parent moves, arbitrary prop updates, custom projections, ratio frames, rich Text, tables, scroll/windowed collections and other node kinds remain outside this slice. |

Supported subtrees contain ordinary Views, plain leaf Text, leaf Button and
leaf TextField. The explicit `reorder_level` query validates scope and bindings;
it does not claim that a browser supplies the move primitive.

`DomMount::reorder_children(parent, ids)` treats full generational NodeIds as
stable keys. `keyed_children(parent, key_id_pairs)` adds a borrowed association
from application keys to those already mounted children. It validates complete
coverage and uniqueness when binding; its `reorder(keys)` cannot rebind a key
to another node. Keys are local to the association, not global across mounts.
Two independent mounts may have equal keys, NodeIds and ActionIds.

Each creation records its actual DOM element, owner and NodeId through the
existing synchronous capture used by Text updates. Root records the wrapper;
`render_node` records its final result. No positional traversal reconstructs
identity and no attributes expose a cross-mount ID namespace. Positional
childNodes checks only validate those already recorded objects. Nested capture
restores its outer scope. Raw `render_tree` callers retain their existing API.

## Preflight and moves

Before any DOM or runtime write, the operation checks:

- Every parent/child ID exists with its full generation.
- The order is a unique permutation of every current child. Binding rejects
  duplicate application keys too, before calling the runtime diff.
- Parent, ancestry and moved subtrees satisfy the bounded supported shape.
- The wrapper is connected, recorded elements remain under their recorded
  parents, and each container's complete childNodes order agrees with its
  runtime children. Replaced clones, injected text and reparented nodes fail.
- A changed order has a callable native `moveBefore` primitive.

Errors have typed `DomUpdateError` variants, including busy tree borrows.
The existing `set_text -> Result<bool, JsValue>` surface is preserved; its
borrow conflict now returns an error instead of panicking. Callers must still
drop the `tree()` read guard before mutation.

The runtime `diff_keyed` computes its existing LIS-based move set, with unchanged
content. Moves apply right to left before the next final child, leaving the
stable backbone untouched. One final `AppTree::reorder_children` commits the
same order and touches only the parent/ancestors. Children keep their IDs,
subtree revisions, DOM elements, text nodes, native input state and handlers.
Equal order makes no DOM calls and advances no revisions. Neither path clears
pending dirtiness or advances the processing epoch.

Chrome adjusts document text-selection ranges even during a native atomic
move. The implementation therefore snapshots anchor/focus Node objects and
UTF-16 offsets when the selection intersects the reordered scope, restoring
both endpoints and direction only when the browser changed them. A live Range
clone would also be adjusted by the browser. Selection outside the scope is
untouched. Input selection remains native, with no blur/refocus restoration.

The native [Element.moveBefore API](https://developer.mozilla.org/en-US/docs/Web/API/Element/moveBefore)
preserves browser state across an atomic move. This slice deliberately has no
`insertBefore` fallback: retaining an Element object alone does not preserve
focus during remove/reinsert. A browser without the primitive returns
`MoveBeforeUnavailable` for changed order. Ordinary native same-parent moves
cannot fail the DOM hierarchy constraints after preflight. Unexpected host
replacement of browser methods or a native exception is surfaced as `Dom`;
this is not a transaction/rollback guarantee against arbitrary host scripts.

## Dispatch, disposal and recovery

Action dispatch clones its creation-time `LocalAction` before invoking
application code, releasing the tree borrow. A callback can reorder or patch
its own mount or create another ordinary mount. No global current owner is
introduced. Signals still propagate through the same owning tree afterward.
Dropping a mount during dispatch disposes its registered listeners; the active
action clone is released when dispatch returns. Detached saved elements no
longer invoke those listeners. `run()` remains page-lifetime mounting.

This slice removes no keys. Missing keys reject the entire permutation, so
there is no per-key removal cleanup or listener replacement. Dropping the
borrowed key association does not dispose any children. The existing mount
owner disposes its entire wrapper, actions/listeners and subscriptions after
any number of moves. A rejected request leaves runtime and DOM as observed;
restoring externally disturbed DOM bindings allows a subsequent valid reorder.

## Automatic browser regression

`crates/web/tests/live_keyed_reorder.rs` uses ordinary `Mikui::new().child(...)
.mount()` operations, with no alternate renderer or shared showcase fixture.
The existing browser CI job discovers this wasm-bindgen integration test.

Coverage includes two mounts with equal IDs and keys, actual Element/Text
identity, moved input focus and backward Unicode selection, absence of blur,
document text-selection endpoints and direction, input and button handlers
after moves, Text patching after a move, unchanged
child revisions and pending dirtiness, DOM-quiet equal order, and all 24
four-child permutations under a nested View. An unrelated unsupported Card
sibling retains its output identity. Invalid/duplicate/missing/stale/foreign
keys, unsupported scope, borrow conflicts, replaced clones, injected nodes,
external DOM reorder/reparent, detached wrappers and missing native capability
are write-free and recover after correction. Component-owned disclosure Views
reject reorder while their existing trigger still dispatches. A callback
updates, mounts another owner and disposes itself during dispatch, releasing
its payload and leaving saved detached buttons inert.

The explicit negative control moves the same focused input with
`insertBefore`: node identity survives, focus does not. This makes the test
sensitive to an implementation that only retains objects while resetting
browser state. A second negative control confirms that native `moveBefore`
alone collapses document selection in moved text; the library restores it.

## Coordination and verification

Worker ingress, scheduling, wake and dirty acknowledgement (#272) are unchanged.
The opt-in WebGPU canvas focus path is untouched. No phone (#180), Sheet
(#583), showcase, theme or overlay fixture is modified. This is a bounded
explicit UI-thread operation, not a subscription/reconciliation loop or a
claim about terminal output, WebGPU, screen readers or worker delivery.

Completed on macOS with Rust 1.100.1, Python 3.14.3, Chrome for Testing
159.0.8154.59 and matching ChromeDriver. All Cargo commands used `--locked`,
`CARGO_BUILD_JOBS=2`, `CARGO_PROFILE_DEV_DEBUG=0`,
`CARGO_PROFILE_TEST_DEBUG=0` and `CARGO_INCREMENTAL=0`.

```sh
cargo test --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked
cargo build --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked
cargo clippy --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --all-targets --locked -- -D warnings
wasm-pack test --headless --chrome crates/web --locked
```

The macOS aggregate exclusions follow repository policy. Console, web and
native showcases passed tests/build/strict all-target Clippy separately;
Python passed its interpreter-linked `--no-default-features --features
parity-test,console` tests/build/strict Clippy separately.

| Validation | Result |
| --- | --- |
| Native matrix: aggregate workspace, separated showcases/Python, compatible per-crate all-feature tests and strict Clippy, bridge/C backend combinations, WGPU default/bitmap, bitmap examples, game and Bevy feature legs, strict workspace rustdoc | 73 valid command legs passed |
| Final workspace tests/build/strict Clippy; Wasm DOM test compilation/all-target Clippy; Wasm WebGPU test compilation/library Clippy; Wasm DOM/WebGPU/bitmap/bridge/showcase builds; formatting and whitespace | 14 command legs passed |
| Actual Chrome default DOM browser suite | 169 tests passed, including all 9 new regressions; zero failures |
| Windowless Wasm library suite on Node | 7 tests passed |

WGPU all-feature GPU acceptance tests were compiled, not executed. The native
bitmap showcase requires `--no-default-features --features wgpu`: an initial
validation command omitted its backend, then the corrected tests/build/strict
Clippy all passed without source changes.

The final Chrome run used the official wasm-bindgen-test runner 0.2.130 with
its supported `CHROMEDRIVER_REMOTE` mode. This environment restricts the
runner's direct process-kill cleanup; remote mode lets the driver service shut
down normally. All test executables and the driver service exited successfully.
The local headless launcher supplied a dedicated profile, `--single-process`,
`--disable-gpu`, `about:blank` and `MAC_CHROMIUM_TMPDIR`; no environment-specific
flags or test-only behavior enter library code. The Node suite ran separately
from browser-configured executables. The complete default DOM suite was rerun
against the final source.

Local evidence is stored under ignored `target/issue-296-validation/`:
`validation-summary.json` contains the exact successful command ledger and
browser counts; `matrix-results.json` retains original attempts,
`matrix-corrections.json` records the corrected bitmap feature selection,
`final-results.json` records the final checks, and `chrome-*.log`,
`browser-results.json`, `wasm-node-lib.log` and the version logs preserve actual
browser/Node output. No commits, pushes, issue edits or public comments were
performed.
