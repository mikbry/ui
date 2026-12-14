# Retained Console Checkbox state (#296)

This continues [#296](https://github.com/mikbry/ui/issues/296) from the ordinary
keyed insertion work in [#822](https://github.com/mikbry/ui/pull/822). Toggle
and simple TextField input already participate in the flat retained layout
cache. Checkbox previously made that entire scope use fresh layout. Its
indeterminate flag, independent checked value, disabled state and directional
callbacks add a useful state family beyond the existing Toggle path.

The production change admits childless `checkbox` custom nodes and remaps
their cached `Line::Checkbox` selectable indices during assembly. Projection
still uses the shared walker and output still uses the shared styled-frame
presenter. There is no second Checkbox implementation, tree owner, mutation
API or event loop. Applications use `Mikui::from_core(core)?.run_retained()`.

Cache keys remain generational NodeIds plus complete node equality, including
props, callback registrations, classes and visibility. Changes project one
leaf and reuse unaffected siblings, independently of dirty flags. Reordering
only reassembles surviving leaves. Removed slots cannot lend old state to a
new generation. Root style and viewport changes invalidate every leaf.

Eligibility remains all-or-nothing for a Root with childless Text, Button,
TextField, Toggle, Checkbox, Select, RadioGroup and SegmentedSelect children.
Containers, scroll areas, unknown custom types and nested children, including
hidden children, clear the cache and use the established fresh layout path.
Fresh `run()`, DOM, other live recipes and worker delivery remain independent.

Space drives the existing headless Checkbox activation: flip `checked`, clear
`indeterminate`, and dispatch the callback for the resulting value. Enter is
inert. Disabled Space is inert as well. A props update can change mixed state,
disabled styling or a callback without replacing the Checkbox identity.
Surviving selected identities and active TextField value/caret/anchor and
runtime focus survive unrelated Checkbox updates and keyed moves. Resize
keeps the existing exit-editing contract.

Four regressions in `high_level/retained_tests/checkbox.rs` check:

- Mixed-to-checked-to-unchecked activation, directional and replaced
  callbacks, disabled no-op and activation without a callback. Only one
  physical Checkbox row changes, with fewer bytes than the initial frame.
- All eight checked/mixed/disabled combinations while a field holds a
  backward Unicode selection, keyed moves across selectable positions,
  selection replacement with `λ`, and removal with arena generation reuse.
- Visibility and style changes, hidden unsupported shapes, nested Checkbox
  children, and cold cache recovery after fallback.
- Partial-write and flush failure, identical or acknowledged-frame retry,
  two visible viewport sizes and zero dimensions. Recovery paints in full;
  successful unchanged frames write and flush nothing.

The tests reuse the existing uncached layout and ANSI comparison helpers.
They compare complete layout/selectable projections, styled frames and two
independent ANSI histories against fresh layout. Work counters assert the
number of projected and reused leaves.

## Actual PTY acceptance

The `retained-checkbox` example uses the ordinary Console loop and public
AppTree property setters through a normal button action hook. It has a mixed
Checkbox with callbacks, a separate checked Checkbox without callbacks, a
Unicode TextField and stationary Text siblings. Build and drive it with:

```sh
export CARGO_TARGET_DIR=target/issue-296-checkbox-validation/cargo
export CARGO_BUILD_JOBS=2 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_INCREMENTAL=0
cargo build --locked -p mikui-console --example retained-checkbox
python3 crates/console/tests/retained_checkbox_pty.py \
  "$CARGO_TARGET_DIR/debug/examples/retained-checkbox" \
  target/issue-296-checkbox-validation/pty-host
```

The Python fixture reuses Console's existing `carousel_pty.Session` process,
screen and capture helper. Keys pass through a real PTY and Crossterm. It
requires exact row 6 patches for the first Checkbox and row 7 for its sibling,
zero unchanged bytes, disabled and Enter no-ops, callbacks, Unicode edit
replacement and resize recovery. A separate `--fresh` process must produce
the same state transitions and callbacks while failing the retained-damage
predicate and emitting more bytes for each Checkbox change. Full-clear,
wrong-row and wrong-mark controls must fail. Both runs must restore the exact
original termios and cursor, leaving focus reporting untouched. Reports include
raw ANSI, per-step byte counts and the SHA-256 of the actual executable.

Active editing during external props updates and generation reuse are Rust
regressions; the PTY fixture changes props through a button between field
edits. It adds no asynchronous mutation route while Console waits for input.

## Local validation

Locked validation used two Cargo jobs and a dedicated target directory.
The completed workspace tests, build and strict Clippy results were reused;
all 237 Console unit tests passed, including the four Checkbox regressions.
The missing package-aware gates then passed:

- Separate Console, Web and Native showcase tests, builds and strict Clippy,
  including the Native bitmap configuration.
- Compatible all-feature suites, WGPU default and bitmap suites, C backends,
  and each bridge backend independently, with tests, builds and strict Clippy.
- Python extension build/Clippy and embedded binding tests/build/Clippy.
  Embedded validation used an installed Python with accessible libraries.
- Workspace doctests, warnings-denied Rustdoc, formatting, whitespace and both
  Python fixture syntax checks. WGPU all-feature tests compiled without running
  the Vulkan-specific GPU acceptance suite, and its all-target build passed.

The additional WGPU all-feature strict Clippy gate remains failing in unchanged
GPU code: unused pipeline helpers and `chunks_exact_to_as_chunks` lints. The
same failures are recorded in the existing
[WGPU Clippy report](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/sheet-276/wgpu-all-features-clippy.log).
No lint suppression or GPU source changes were added for this Console patch.

Two macOS arm64 host PTY runs passed against the final frozen executable and
identical Python fixtures. Retained Checkbox changes emitted 36–43 bytes per
row compared with 1,273–1,279 bytes for the same changes in the fresh control.
Idle and unchanged retained input emitted zero bytes. Both modes restored
the original termios and cursor, leaving focus reporting untouched. Trusted
PTY input exercised the callbacks, disabled no-ops, Unicode replacement and
resize recovery. The executable SHA-256 in both reports is
`0709ec246bbcf01c726425f872d04e5227d5c56a00e9494e2ac7174094a79f7e`.
The coding sandbox denied PTY allocation, so both passing runs used the host
directly. Reports and raw ANSI stay in the local validation directory.
