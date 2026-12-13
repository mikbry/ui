# Explicit WGPU owner update/flush after #818

This advances public [#605](https://github.com/mikbry/ui/issues/605) from
[#818](https://github.com/mikbry/ui/pull/818) with one opt-in owner boundary.
`WgpuApp::update_owner_frame` invalidates an externally owned native publication
before an owner change, then captures the final normal WGPU rebuild. It installs
no platform event dispatch, native child lease or production adapter. #605 stays
open. No dependency, feature, manifest, lockfile, native library or objc2 owner
code is added. The existing semantic tree remains authoritative.

## Boundary and executable integration

The API takes the existing app's `Rc<RefCell<WgpuApp>>`, an invalidation closure
and a change closure. Its admission check releases the app borrow before either
closure. The invalidator must clear native children, cached query values,
registrations and requests before returning. The change closure can mutate the
same core tree or execute an already validated local handler without an app,
core, tree, registry, adapter borrow or mailbox lock supplied by this API.
Borrow scopes introduced by the caller remain the caller's responsibility.

After the change, the API forces a normal rebuild, even if a public setter
already rebuilt or the tree is clean. It preserves cache revision/epoch rather
than using `mark_dirty` to defeat replay. The existing windowed walker still
owns lazy collection reconciliation, scroll adjustment, preedit and render
capabilities. The opt-in capture sink takes that pass's layout and frame
projection. Every successful hover reconciliation pass replaces both scene and
capture; no separate layout or eager reference walk is substituted. Ordinary
`update_frame` keeps its clean gate and does not request capture.

A successful flush returns an owned `WalkSnapshot`; consume it immediately
against the app's same current core tree, before another mutation. The API does
not itself create an `AccessTree`, projection or native objects. Scene-only mode
and failed walks return no publication; failures leave a dirty tree for retry.
A panicking change runs after invalidation and never reaches flush. Returning a
snapshot does not mean the host has rendered or presented it.

[`owner_frame_cases.rs`](../../../crates/wgpu/tests/a11y_host/owner_frame_cases.rs)
feeds this public boundary's result through the existing `AccessTree`,
`NativeProjection`, bounded `Plan` and AppKit pilot attachment. Its core owns the
single existing tree. Actual native queries cover reciprocal group/text/button
relationships, viewport clipping, label/frame agreement, stable element identity,
removal and inert retained objects. A queued native Press is rejected before the
mutation closure begins, and queries inside that closure stay inert on either
side of mutation. A later Press resolves the current semantic/action/hit route,
clones the local handler, releases borrows, invalidates and runs the handler
through the public owner boundary before republishing. The handler borrows the
same app/core and mailbox; the boundary also checks adapter availability. Native
element creation and deallocation are balanced after pool drain.

This new slice advertises **Press only**. `WgpuApp` has no public admitted native
Focus route, and the fixture does not invent one. #818's existing InputRouter
Focus/Press, generation, replacement and controlled native observer/reentry
proofs continue unchanged. The new native selector-allowed query rejects Focus,
and invoking its setter queues nothing. Native ownership remains on the process
main thread in the existing `Main`/owned-object pilot; the portable owner API
contains no FFI.

Five owner API tests cover ordering/final hover capture, clean flushes and eager
scroll/resize/focus setters, failed walk/retry, panic behavior, and lazy collection
mount/replay/removal. These are native Rust tests, including the bitmap lane;
their internal focus setter test does not admit a platform Focus route.

## Reproduction

Run sequentially from the repository root:

```sh
python3 docs/reports/native-a11y-605/host-validate.py \
  --out target/605-owner-ingress/focused-negative-final \
  --target-dir target/605-owner-ingress-cargo
PYO3_PYTHON="$(command -v python3.14)" \
  python3 docs/reports/native-a11y-605/validate.py \
  --out target/605-owner-ingress/workspace \
  --target-dir target/605-owner-ingress-cargo
```

Both recipes use locked/offline Cargo, two jobs, no debug information or
incremental compilation and scoped output. Showcases, Python and compatible
feature suites remain separate. The focused recipe executes actual AppKit and
Metal on arm64 and Rosetta in debug/release, the bitmap lane and the five new
owner API tests per lane, plus exact SDK auditing and strict Clippy. Rosetta is
Intel-code execution on Apple Silicon, not physical Intel hardware.

Use an installed, linkable Python for `PYO3_PYTHON`. This run used Homebrew
Python 3.14.3 after the default Xcode Python 3.9 library could not be opened;
the initial failure and permission retry remain in local logs.

## Verified result, 2026-12-13

The final focused recipe passed all **21 checks** on macOS 15.7.3, Apple M4 Max
Metal, Rust 1.100.1 and SDK 26.2. All five lanes passed the current native Focus
negative control, same-frame Press publication, four balanced native element
allocations/deallocations, five owner API tests and the existing 14 controlled
observer cases. The 100 captured PNGs and all focused source digests were
verified. The four Slug arm64/Rosetta lanes produced identical capture hashes;
the bitmap lane's public owner-flush image matched them too.

The package-aware workspace ledger now has **76 records**: its first 70
successful records were retained and the six missing checks completed. Both
aggregate test passes report **3,493 passed, zero failed, five ignored**; doctests
report 11 passed and eight ignored. Debug/release builds, separated showcase and
compatible feature suites, and final strict aggregate Clippy passed. Python's
embedded tests/build/strict Clippy passed with the linkable interpreter. The
release Metal host geometry probe also passed.

One optional check remains an **exact inherited baseline failure**:
`cargo clippy --offline --locked -p mikui-wgpu --all-features --all-targets
--message-format json -- -D warnings`. Both this tree and public #818 commit
`cf6a2f6d07d312ee6584d7b25705b6e4be779f45` return 101 with the same 29
diagnostics: 26 `clippy::chunks_exact_to_as_chunks` and three `dead_code`.
Normalized code/message/primary-span tuples and all 11 affected source hashes
match exactly. The baseline archive's 1,765 tracked files were checked against
that commit. The optional all-feature tests compiled; Vulkan execution remains
for a Vulkan host. The ledger preserves this Clippy failure and the original
Python environment failure instead of reporting either as a green command.

Final measurements, compact source/log/pixel digests and the exact baseline
are recorded in [owner-ingress-evidence.json](owner-ingress-evidence.json).
Full commands, logs and PNGs stay in ignored local output.
**Physical acceptance remains open.** No physical AT, AXObserver delivery,
cross-process traversal, visible presentation ordering or display-scale
transition is established by these checks.

## Remaining production admission

All winit events and shared core aliases can still bypass this explicit API.
A host must provide an exclusive native child lease, main-thread admission,
current tree/mailbox/generation and live route checks, complete **pre-mutation**
coverage for tree, focus, scroll, UI/backing scale, viewport, native movement,
view hierarchy/visibility/rotation, suspension and teardown. It also owes
wake/redraw wiring, fallible attachment/exhaustion handling, arbitrary native
query reentry, notification order against visible presentation, cross-process
AX traversal, keyboard/IME coordination and physical assistive-technology
acceptance. The API rejects an already-live WgpuApp window; it is for an external
surface owner, not automatic admission of the winit shell.

The #676 owned AppKit probe, its independent macOS/Windows architecture evidence
and its unresolved presentation/physical-input gates remain independent. No
#676 source, architecture proof, platform dispatch or dependency policy changes.
Windows/Linux/DOM acceptance is not inferred from macOS tests.
