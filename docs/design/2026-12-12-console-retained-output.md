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

## Explicit integration dependency

The next narrow patch is to project the existing `Mikui::render` match arms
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

Dirty-driven layout rebuilding, incremental layout caches, worker ingress,
idle wake and DOM reconciliation remain follow-ups. A sink flush does not
acknowledge tree processing or prove a worker wake. Runtime/backend ingress
is the separate #272 contract from the merged audit. Web render/canvas and
WGPU app/walker are outside this patch.

## Validation

`cargo test --locked -p mikui-console --test retained_output` passes nine
tests covering row reuse, real tree reorder and stable selection, style-only
selection changes, shortening/removal, grapheme/control clipping, viewport
limits, resize, sink isolation, external writes, zero dimensions, and
partial-write/flush retry. Existing source construction of the unit renderer
is covered as an API compatibility regression.

Passed on Apple Silicon macOS with the stable toolchain, three build jobs,
Command Line Tools, and a writable temporary directory:

- `cargo fmt --all -- --check` and `git diff --check`.
- Aggregate `cargo clippy --locked --workspace --all-targets -- -D warnings`,
  `cargo test --locked --workspace` (including doctests), and
  `cargo build --locked --workspace`, each excluding `console-showcase`,
  `web-showcase`, `native-showcase`, and `mikui-py`.
- Each of those four excluded packages independently passed strict
  all-target Clippy, tests, and build. The showcase split avoids mutually
  exclusive primary backend features being unified; the Python split follows
  the audit's macOS preflight.
- WGPU's separate `--no-default-features --all-targets` strict Clippy leg.
- Aggregate rustdoc with `--no-deps` and `RUSTDOCFLAGS="-D warnings"`, using
  the same exclusions.
- After the final ANSI sink encoding and test refinements, the entire console
  package passed strict all-target Clippy, tests (213 including integration
  tests and the executable presenter doctest), build and strict rustdoc again.
- `PYO3_PYTHON="$(command -v python3)" cargo test --locked -p mikui-py
  --no-default-features --features parity-test,console`: 27 enabled tests
  passed (21 parity, two console dispatch, four interpreter smoke).

This console-only patch does not add or claim browser,
physical GPU, or real idle-loop worker-wake acceptance.
