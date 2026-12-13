# Bounded WGPU native host ingress (#605 after #782)

This step connects one owned AppKit button to the real WGPU render walk and
host input owner. It adds no production adapter, external package, objc2
binding, feature, AX permission change or public state write. #605 and physical
assistive-technology acceptance remain open. The only lockfile change records
the existing `mikui-a11y` package as a **dev dependency** of `mikui-wgpu`.

## Same-layout source

[`walk_app_tree_with_snapshot`](../../../crates/wgpu/src/walker.rs) is an
opt-in sibling of the existing eager walk. It moves the already computed
`LayoutResult` out **after** `apply_scroll_offsets` and successful painting,
paired with the `WalkOptions::focused_node` used by that scene. No clone,
second layout, accessibility dependency or automatic per-frame snapshot is
added to existing callers. The cached/windowed entry points and cache probes
retain their signatures and behavior.

The snapshot must be consumed against that same root before owner mutations.
It is not a tree/window identity authority: the host owns that envelope.
Its rectangles precede render transforms and clipping, and do not establish
native screen coordinates, scale or arbitrary transformed hit geometry.

[`walker_snapshot`](../../../crates/wgpu/tests/walker_snapshot.rs) uses a real
runtime scroll area, buttons, built-in WGPU registry and bitmap text system.
It checks a 48-point post-scroll displacement, equality with the complete
ordinary walk output, matching painted hit rectangles, owned retention and
explicit focus on the **second** button despite the first button's earlier
focus order. The existing `compute_accessibility_tree` and `NativeProjection`
produce the `NativeSnapshot`; there is no parallel semantics tree.

## Owner-thread request and acknowledgement

[`macos_a11y_host`](../../../crates/wgpu/tests/macos_a11y_host.rs) is a custom
main-thread test, with a private
[host fixture](../../../crates/wgpu/tests/a11y_host/proof.rs). It directly reuses
[#782's handwritten FFI](../../../crates/a11y/tests/appkit_node/ffi.rs), owned
main-thread token, autorelease pool and hidden window/view. The native object
has the same audited Press/selector signatures plus a void Focus setter and
current-focus getter. The reproduction checks their exact encodings against
the local SDK for both Darwin ABIs, including Intel BOOL and structure returns.

A single `InputRouter` owns the fixture's one-button modal focus scope.
Focus requests call its existing `notify_focus_moved` route; the next walk
uses its actual `trapped_focus_node`. Press resolves the current captured
hit entry's action ID against the live Button and existing local runtime
action registry, clones its `LocalAction`, drops the owner borrow, then calls
the handler with `RuntimeCtx`, following the registry's local dispatch
contract. No pointer gesture is fabricated. Remote actions/text/overlays and
multi-control platform navigation are outside this fixture.

The mailbox holds only owned snapshot/request/acknowledgement data. No
`AppTree`, router, native pointer or handler crosses into a worker thread.
Each request carries session, publication generation, sequence, complete
native target ID and action. One pending request and one acknowledgement
bound storage; duplicates and requests during execution fail immediately.
AppKit callbacks hold a weak mailbox registry entry and use nonblocking
`try_lock`/`try_borrow`, with no native message or user callback under either.
The Focus setter returns void; selector eligibility and the acknowledgement,
not its return value, describe acceptance/execution. A successful native
Press return means **queued**, never completed.

Only the main-thread owner drains. It first binds the supplied mailbox to the
owner by `Arc` identity and the published walk to the current local tree
allocation by retained `Weak` identity. Session numbers, full node/action IDs
and subtree revisions can all coincide across independent owners/trees; none
of those values establishes ownership. The local `Rc<RefCell<AppTree>>` never
crosses into the mailbox or worker threads. Tree replacement uses a new local
allocation. Drain also rejects a direct handle swap that bypasses replacement.
It then checks the session/generation, unchanged same-root revision,
fresh live semantics using the retained geometry, current
visibility, complete node generation, host route availability and captured
hit/action consistency. It rejects missing/disabled/stale nodes or removed
runtime action slots. The handler executes after releasing all mailbox locks
and owner/tree borrows. Reentrant submissions/drains are rejected, while
native queries and owner mutation/publication remain possible. A reentrant
publication fences the prior generation: the handler runs exactly once and
its acknowledgement is `Superseded`, rather than falsely reporting current
frame success. `Applied` and `Rejected` acknowledge the other outcomes.
No callback waits for an owner acknowledgement; there is no synchronous
cross-thread round trip or lock-order cycle.

Publication invalidates pending work with a rejection acknowledgement.
Tree replacement fences before swapping, clears the retained walk/output and
revision, resets router focus/modal scope, and retires the projection's old
IDs through an empty update without resetting its monotonic allocator. The
replacement is published before accepting new work. Replacing with the same
tree handle/source is a no-op that preserves queued work and generation;
closed owners cannot be revived, and repeated close is also a no-op.
Removal retires the native identity; arena-slot reuse has a different runtime
generation, native ID and object. The owner reinstalls the replacement's
router scope. Close fences before detachment and registry removal, clears
native parent/metadata/geometry/enabled state, and drops the host's +1.
Retained old native objects cannot route into a later session, even when its
native IDs restart. #782 remains the separate measured deallocation proof.

Each of three sessions checks native Focus and Press, exact action counts,
worker-produced request/owner acknowledgement, duplicate backpressure,
contended locks, busy owner borrows, stale publication, lost Focus/Press
routes, live disabled state before publication, disabled focus fallback,
removed action slots, callback reentrancy, removed/reused nodes, unknown/root
targets, pending close, retained callbacks after owner destruction and replay
of earlier-session envelopes into the new owner.

The owner/tree regressions were first run against exact PR head
`32225958a223029813245dd669ca45d222db51e7`. Both a foreign owner (with equal
or different session numbers) and a replacement tree returned `Applied` and
ran an unrelated handler once. The replacement trees are independently
constructed with equal complete root/button/action IDs and subtree revision.
The fixed proof requires rejection with zero unrelated calls and an empty
second drain. Additional native checks cover replacement publication,
retained old callbacks, new native IDs, fresh Focus/Press, idempotent
replacement, replacement during handler reentry (`Superseded`) and teardown.

## Real WGPU pixels and native bounds

The focused reproduction requires the existing `offscreen` feature and sets
`MIKUI_A11Y_HOST_CAPTURE_DIR`. It selects Metal explicitly, renders the exact
retained walk's `output.scene` with the same bitmap text system, reads 400×240
RGBA pixels, verifies an opaque button fill at the captured bounds against
the background, and verifies a changed image after router focus. It writes
initial/focused PNGs and SHA-256 evidence under `target/605-host/` only.
This opt-in environment variable preserves the existing contract that merely
enabling `offscreen` does not run hardware GPU tests in ordinary suites.
Adapter unavailability in the requested capture is a failure, never a skip.

Actual AppKit queries check AXButton role, parent attachment,
current focus and frame. The fixture's fixed unflipped content view maps the
same top-left WGPU rectangle through `NSWindow.convertRectToScreen:`. This
proves only the one untransformed, unclipped button in that hidden view.
The separate scroll test proves consumption of the walk's adjusted bounds;
it does not prove a clipped/scrolled native element or arbitrary DPI handling.
The bitmap fixture loads no app font and changes none of #204's policy.

## Reproduction and validation

From the repository root:

```sh
python3 docs/reports/native-a11y-605/host-validate.py \
  --out target/605-host/fix-round/focused --target-dir target
python3 docs/reports/native-a11y-605/validate.py \
  --out target/605-host/fix-round/workspace --target-dir target
```

Both recipes use locked/offline Cargo resolution, two jobs, no debug info or
incremental compilation, and reuse one Cargo output directory. Neither
cleans unrelated build output or modifies live shared gates. The focused
recipe executes arm64 and Rosetta x86_64 in debug/release, checks both targets
with strict all-target Clippy, and separately exercises bitmap-only builds.
The existing workspace recipe separates showcases/Python and feature suites,
including tests, builds, release builds, strict Clippy and warning-denied docs.
The Vulkan/Lavapipe GPU test suite is compiled, not executed on this Metal host.

The final 76-check workspace run passed **75 checks**. Workspace all-target
logs report **3,356 passed, zero failed, five existing ignored**; doctests
report **11 passed, zero failed, eight existing ignored**. Debug/release
builds, default/workspace strict all-target Clippy, warning-denied rustdoc,
separated showcases/Python, interpreter-linked Python tests and all separate
bitmap/Slug/backend feature suites pass. Existing allocation-free frame and
cache probes pass without changing their source.

The extra `mikui-wgpu --all-features --all-targets` strict Clippy check retains
#782's pre-existing failure: three unused plain pipeline builders and
`clippy::chunks_exact_to_as_chunks` diagnostics in optional GPU render/test
code. The entire `crates/wgpu/src/render` tree is byte-identical to base
`3d950ea0a467499f84b28b7d9e8dbd2faf44e10d` (`git diff --exit-code HEAD --
crates/wgpu/src/render` passes). No lint suppression or unrelated renderer
fix is included. Optional GPU-suite compilation passes; its Vulkan/Lavapipe
execution remains a separate environment gate. This is not a fully green
optional-GPU lint matrix.

All **16 focused checks pass** on macOS **15.7.3 (24G419)**, SDK **26.2**,
Apple **M4 Max** Metal. Both arm64 and Rosetta x86_64 execute debug/release
Focus/Press and same-scene pixel checks; strict all-target Clippy passes on
both. The bitmap-only capture/lint checks pass separately. **Thirty** PNGs
(initial/focused × three sessions × five runs) have recorded SHA-256 digests.

The [command/results record](host-ingress-validation.txt) and
[compact machine-readable evidence](host-ingress-evidence.json) record the
focused results, toolchains, exact callback encodings, SDK/header/source
digests and pixel hashes. Full logs and PNGs for this fix round remain under `target/605-host/fix-round/`.
The focused recipe uses Homebrew Rust 1.100.1 for native builds and the
already-installed rustup stable 1.100.1 toolchain with Intel stdlib for
x86_64. It installs nothing. Rosetta executes the Intel binary on the same
Apple Silicon host; this is not physical Intel hardware acceptance.

## Remaining acceptance

No VoiceOver/AX client process, announcement, physical AT navigation,
OS keyboard/IME focus, hit testing, visible production WGPU surface attachment,
platform activation event, text editing, collections or non-macOS accessibility
support is claimed. Calls to native notification APIs are not evidence of
cross-process delivery. Neither global AX/TCC permissions nor user settings
are touched. A production adapter still needs attachment/scale/transform/
clipping ownership, broader controls and a recorded physical AT session
before #605 can close. #676 window probe, #597 Dropdown and #204 owned app
font policy are unchanged.
