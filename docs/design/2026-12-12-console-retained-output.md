# Console retained output slice for #296

Based on merged main `641a6107` and the [#703 state-contract
audit](2026-12-12-application-state-contract-audit.md), this slice addresses
terminal output reuse independently of the overlapping backend integration.
It does not close [#296](https://github.com/mikbry/ui/issues/296).

`mikui_console::renderer::RetainedPresenter<W: Write>` owns one output sink
and a snapshot of the last successfully flushed viewport. Hosts can use it
today with complete rows of `crossterm::style::StyledContent<String>`:

```rust
use crossterm::style::Stylize;
use mikui_console::renderer::RetainedPresenter;

let mut presenter = RetainedPresenter::new(Vec::<u8>::new());
let mut rows = vec!["pending".to_owned().white(), "sibling".to_owned().white()];
assert_eq!(presenter.present((80, 24), &rows)?, 2);
rows[0] = "ready".to_owned().white();
assert_eq!(presenter.present((80, 24), &rows)?, 1);
assert_eq!(presenter.present((80, 24), &rows)?, 0);
# Ok::<(), std::io::Error>(())
```

The host can instead pass an exclusively owned stdout lock or another
ANSI-capable writer. Construction performs no I/O. There is no global cache,
stdout redirection, or shared retention between sinks. This is an ANSI
terminal presenter, not a plain-text transcript writer. `ConsoleRenderer`
remains a public unit struct with its existing constructors and methods;
the existing high-level output behavior is preserved.

Rows compare by visible text and style at their physical viewport position.
An edited row or a selection style change clears and rewrites that row;
unchanged sibling rows emit no bytes. Removed rows are cleared, and styling
is reset before erasing and after printing. First paint, resize, explicit
invalidation, and mutable sink access force a full clear. Retention commits
only after a successful flush. Any output error forces a full repaint on
retry, including when the caller retries the old acknowledged frame. An
unchanged frame neither writes nor flushes. A zero-sized viewport does no
I/O and invalidates retention until dimensions become usable again.

Input is one style per row, clipped by grapheme display width to the first
`columns - 1` cells to avoid wrapping and bottom-row scrolling. Control
characters become spaces; callers pass styling through `StyledContent`
rather than embedding escape sequences. Rows below the viewport are ignored.
The presenter owns the full screen; callers must invalidate after external
terminal output, screen switches, or suspend/resume. This is row retention,
not cell diffing, incremental layout, or an allocation-free frame guarantee.

Selection remains owned by the app. A host must restore the selected
`Selectable::id()` after projection, then derive each row's style from that
identity. The independent public-API reorder test uses actual lowered
buttons and the console walker: selected identity moves with its button,
only the two moved rows are rewritten, and a stationary sibling emits no
output. Another test moves selection without changing text and verifies
both the old and new selected rows repaint. These exercise presenter/host
composition, not a new high-level selection implementation. The existing
high-level identity, scroll-area fallback, and index-clamp behavior remains
the contract identified in #703.

## Opt-in Console entry point after #709

Console callers can now choose `Mikui::run_retained()` on either
`mikui-console` or the `mikui` bridge with its `console` feature. For example:

```rust,no_run
use mikui_console::prelude::*;

Mikui::new()?
    .child(Toggle::new().label("Enabled"))
    .child(TextField::new("Edit me"))
    .child(Text::new("Unchanged sibling"))
    .run_retained()?;
# Ok::<(), std::io::Error>(())
```

`cargo run --locked -p mikui-console --example retained` runs a small
interactive fixture. The opt-in entry point uses the existing key handlers,
tree mutation and identity-preserving `build_layout` route. One presenter
owns stdout for the interactive session. Full repaint `run()`, the public
unit `ConsoleRenderer`, its repaint methods, and one-shot output for trees
without controls or scrolling remain available. Callbacks that print to
stdout must use full repaint mode; the retained session cannot detect
external writes. Input/output errors still trigger terminal cleanup before
the original error is returned.

Both output modes use the same style projection, including margins, blank
rows, footer, selected controls, command/menu highlight, scroll focus and
editing. Internal multi-style rows preserve text-field selection spans;
the existing public one-style-per-row `RetainedPresenter::present` API
remains source compatible. Clipping segments complete row text into
graphemes even when a style boundary falls inside a grapheme. Each span
resets attributes before applying its style. Unchanged output writes and
flushes nothing; a failed write or flush leaves history invalid for a full
retry. Resize uses one sampled size for both layout and retained output,
ends editing, and forces a full repaint, including after zero dimensions.
History is discarded when the session ends and recreated on entry.

That entry-point slice advances the Console output portion of #296. The
flat layout follow-up below adds limited sibling projection reuse. Worker
ingress, wake handling, and Web reconciliation remain separate work.

## Flat retained layout after #726

The later [keyed picker slice](2026-12-12-console-keyed-pickers.md) extends
this same opt-in flat path to leaf Select, RadioGroup and SegmentedSelect.

After [#709](https://github.com/mikbry/ui/pull/709) and
[#726](https://github.com/mikbry/ui/pull/726), `run_retained()` now retains
leaf projections for trees containing only root-level `Text`, `Button`,
`Toggle`, and `TextField` nodes without children. Full `run()` keeps its
existing layout route. The session-local cache compares complete runtime
nodes by `NodeId`, including props, actions, classes, resolved style and
transforms. Root style/visibility and terminal dimensions invalidate every
entry; root child order does not. Removed entries are discarded, and arena
generation changes cannot reuse an old projection.

Changed leaves use the existing console walker. Unchanged leaves reuse
their projected lines/selectables; assembly rebases selectable indices to
the new root order. The existing identity restoration and live style
projection still own selection, focus and editing. Every unsupported tree,
including hidden containers, scroll areas, lazy collections and overlays,
clears the cache and takes the established probe/materialization/layout
route. Returning to an eligible tree starts fresh. No component projection,
terminal lifecycle or presenter failure handling is changed.

The structural repro in `high_level/retained_tests/layout.rs` uses the real
action/edit/rebuild/render methods, with test-only projection/reuse/fallback
counters. In a 130-leaf tree, one toggle action projects **1** leaf and
reuses **129**; the unchanged rebuild projects **0** and reuses **130**.
The old route projects all 130 leaves twice. A four-leaf reorder projects
**0** and reuses **4** while preserving selected identity. Keyed move,
insert, removal and prop/action updates compare against the uncached
two-pass layout, every selectable field and the final styled frame. Other
checks cover Unicode selection replacement, hidden/responsive classes,
root colors/opacity, resize through zero dimensions, and modal fallback.
The retained-output retry, resize, scroll-focus and editing regressions now
also enable the layout cache.

This measures avoided projection work, not elapsed-time or allocation
improvement: each rebuild still checks every leaf and assembles/clones the
flat output vectors. It is not a general subtree cache and does not close
[#296](https://github.com/mikbry/ui/issues/296).

Layout follow-up validation passed the full local workspace tests/build and
strict all-target Clippy with the same four aggregate exclusions listed
below; those four packages passed tests/build/strict Clippy separately.
The console bridge feature passed tests/build/strict Clippy, Python's
embedded `parity-test,console` leg passed its tests, and WGPU's no-default
feature tests/build/strict Clippy passed. Strict aggregate rustdoc, formatting,
whitespace checks and the public retained example build also passed.
The console unit suite now has 217 tests, including five new structural
layout regressions. The public retained example ran in an 80-by-24 host PTY.
The initial frame wrote 687 bytes and a Toggle update wrote 51 bytes. The
unchanged sibling text was omitted from the update, and the example exited
with status zero.


## Original integration dependency (resolved by this slice)

The planned narrow patch was to project the existing `Mikui::render` match arms
into complete styled rows, keep one presenter for the interactive session,
and remove the unconditional `paint_blank` from that opt-in path. It must
include margins, footer, empty rows, editing state, highlighted command/menu
items, scroll focus and terminal lifecycle invalidation. Retain the current
one-shot/noninteractive output behavior and use a separate retention history
for each sink. Preserve selection by runtime identity before calculating
styles; never infer selection from a cached physical row number.

That integration has an explicit source conflict dependency on
[#690](https://github.com/mikbry/ui/pull/690), which changes console
`components.rs` and `high_level.rs`. Coordinate/land it after #690's paging
and windowed-row behavior settles. [#704](https://github.com/mikbry/ui/pull/704)
also changes console component projections for Tooltip; use those final
projections before extracting the row formatter. Neither PR currently
changes `renderer.rs` or this new presenter module/test, so this slice can
be reviewed independently. No private branch refs were read or fetched.

General subtree layout retention, worker ingress, idle wake and DOM
reconciliation remain follow-ups. A sink flush does not
acknowledge tree processing or prove a worker wake. Runtime/backend ingress
is the separate #272 contract from the merged audit. Web render/canvas and
WGPU app/walker are outside this patch.

## Entry-point validation

The final local workspace tests (including doctests), build, and strict
all-target Clippy passed with `--locked`, excluding `console-showcase`,
`web-showcase`, `native-showcase`, and `mikui-py` from the aggregate commands.
Each excluded package separately passed tests, build and strict all-target
Clippy. The console bridge feature passed tests and strict all-target
Clippy with `--no-default-features --features console`. Python's embedded
`--no-default-features --features parity-test,console` leg passed all 27
enabled tests. WGPU's no-default-feature strict all-target Clippy leg,
strict aggregate rustdoc, formatting, whitespace checks, and the retained
example build passed too. An initial strict Clippy failure for a redundant
test vector was fixed before rerunning the full aggregate gate successfully.

Nine new regressions cover the actual high-level action/rebuild/output
route, zero-byte and zero-flush unchanged frames, reordered selection
identity, stationary sibling reuse, partial-write/flush retry (including
retrying the last acknowledged frame), resize/page-budget changes, edit
exit, margins and blank rows, footer and multi-style selection, live scroll
focus, same-area selection fallback, menu/command highlight changes, and
cross-span grapheme clipping/style resets. The nine public presenter
integration tests from #709 also continue to pass.

On 2026-12-12 a real PTY ran the public example in an 80-by-24 terminal.
The initial render emitted 687 bytes and showed the sibling text. Pressing
Enter on the Toggle emitted 51 bytes and skipped the unchanged sibling.
Pressing q exited successfully. Resize and retry remain covered by
in-memory sink tests.

The [live ordinary-row removal follow-up](2026-12-12-console-keyed-pickers.md#live-ordinary-row-removal-after-805)
uses that same flat cache and ordinary tree removal. It adds retained edit
cleanup when the selected generational identity disappears, with specific
row-damage, focus/Unicode selection, stale-generation and output-retry tests.
Its `retained-rows` example and host PTY commands are documented there.
