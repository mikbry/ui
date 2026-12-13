# Controlled native notification reentry after #810

This advances [#605](https://github.com/mikbry/ui/issues/605) from the test owner
introduced by [#810](https://github.com/mikbry/ui/pull/810). Production dispatch
remains disabled. The semantic/native projection IDs, owner mailbox, generation
checks, same-layout frames and actual AppKit host are reused. No dependency,
feature, manifest, lockfile, renderer or production windowing change is included.

## Invocation boundary

[`owner_notifications.rs`](../../../crates/wgpu/tests/a11y_host/owner_notifications.rs)
extracts take/review/post from the pilot. A batch is consumed once before native
entry and binds its weak mailbox allocation as well as its generation. Another
owner with identical session/generation numbers cannot post it. Recursive
posting leaves a newer pending batch untouched. Each call
reviews tree identity/revision, mailbox attachment generation and the actual
host geometry stamp. Only that call's native target is retained. The target is
released outside all adapter/owner/tree/registry borrows and mailbox locks.

Layout and focus bookkeeping advance separately immediately before their own
native invocation. An observer that republishes during layout therefore sees
the invoked layout prefix and the still-unposted focus state. After every call,
review rejects stale generations, geometry changes, disable or close. No stale
focus target is prepared in advance; no outer bookkeeping overwrites a newer
publication. Invocation counts do not measure AX delivery.

Action dispatch uses the existing live route validation, then clears the native
publication **before** changing focus or invoking a handler. Only this deliberate
dispatch fence is accepted as the completion generation. A handler's later
publication remains `Superseded`, and the acknowledgement retains the original
request identity. The running flag continues to reject recursive drains.

## Exact controlled observer seam

[`owner_observer.rs`](../../../crates/wgpu/tests/a11y_host/owner_observer.rs)
calls actual `NSAccessibilityPostNotification`, then mirrors that invocation
synchronously through a private, process-local `NSNotificationCenter`. Its native
Objective-C selector calls the test observer while the posting operation is
still on the stack, at the same borrow-free boundary. The center is isolated
from AppKit's own notification center. There is no AXObserver registration,
cross-process AX delivery, physical AT, or claim that AX notifications are
NSNotificationCenter notifications. An observer reentering inside the AX call
has the same Rust ownership and generation boundary; actual AX scheduling and
delivery are not established by this seam.

The scoped registration borrows a stack callback, removes its registry entry
before native unregister/release, and never gives native code an owner/tree
pointer. Registry access ends before callback execution. Callback panics are
caught before returning across Objective-C and resumed on the Rust side; the
posting guard also resets during unwinding. Retained observer selectors after
unregister cannot find the retired Rust context. The new selector encoding and
the exact Foundation selectors are audited against the local SDK for both
Darwin ABIs, alongside the existing AppKit and Intel rectangle-return audit.

The proof uses a standard owned NSView and the existing pilot element class.
It does not cover arbitrary subclass reentry from setters, geometry getters or
retain/release while staging or clearing the native graph. It covers synchronous
observers at the notification boundary, not asynchronous callback scheduling.

## Checks and mutation ordering

[`owner_reentry_cases.rs`](../../../crates/wgpu/tests/a11y_host/owner_reentry_cases.rs)
adds 14 bounded cases: consistent read-only traversal across layout/focus;
native Press and Focus with owner dispatch; a handler that republishes;
callback failure/unwinding; identical reentrant publication; label mutation;
window movement; missed-invalidation negative control; source removal; tree
replacement; disable; and close during either layout or focus.

Callbacks acquire mutable adapter/owner/tree/registry access and the mailbox
lock independently, then query actual native frames, labels, focus and reciprocal
children. Native actions use the existing selectors and router. Handler queries
assert cleared native values before semantic mutation. The controlled owner
event helper invalidates before invoking the mutation closure; queries inside
that closure, both before and after the tree/native mutation, are inert, and
queued requests are already rejected. Replacement retires shared projection IDs.
Retained elements remain query-safe after removal, disable and close; native
pilot-element allocation/deallocation totals are checked after autorelease pool
drain; these counters do not count every AppKit/Foundation allocation.
The read case also rejects a foreign batch at an identical session/generation
without consuming the receiving owner's pending publication.

The missed-invalidation case deliberately moves the native window outside the
helper: a cached native frame remains stale before defensive review. Review
cancels the remaining notification and clears the graph, but cannot repair that
earlier query. This is evidence for the production gate, not a substitute for
pre-mutation event coverage. Existing display/host stamp checks and #791/#801/
#810 frame, clipping, focus and teardown cases continue to run. No physical
display-scale transition or visible presentation ordering is claimed.

## Reproduction and validation

Run sequentially from the repository root, including on an unrestricted macOS
host if AppKit is unavailable in a sandbox:

```sh
python3 docs/reports/native-a11y-605/host-validate.py \
  --out target/605-reentry/focused-final --target-dir target/605-reentry-cargo
python3 docs/reports/native-a11y-605/validate.py \
  --out target/605-reentry/workspace --target-dir target/605-reentry-cargo
```

Both recipes use locked/offline Cargo, a scoped output directory, two jobs,
no debug information and no incremental compilation. Focused steps include
actual AppKit and Metal readbacks on native arm64 and Rosetta in debug/release,
bitmap coverage, the SDK audit and strict all-target Clippy. The workspace
recipe separates showcases, Python and feature suites; optional Vulkan tests
compile but need a Vulkan host for execution. Commands and full logs stay in
ignored local output. `host-validate.py --only NAME` selects a focused row.

Final results and normalized source/log/pixel hashes are recorded in
[`notification-reentry-evidence.json`](notification-reentry-evidence.json).
Validation on **2026-12-13** used macOS **15.7.3 (24G419)**, SDK **26.2**,
Apple **M4 Max** Metal and Rust **1.100.1**, with the existing Intel toolchain
under Rosetta. No dependencies, tools, stdlibs or system permissions were added.

| Check | Result |
| --- | --- |
| Final focused recipe | **16/16 pass** |
| Controlled native observer cases | **14 pass** in each arm64/Rosetta debug/release and bitmap run; **16 created, 16 deallocated** pilot elements per process |
| SDK audit | **63 exact SDK methods per ABI**, plus the custom observer callback signature/encoding; existing Intel struct-return checks pass |
| Metal readback | **95 PNGs** with digests, including unchanged #791/#801/#810 geometry captures |
| Workspace initial and final all-target tests | Each **3,462 passed, zero failed, five existing ignored**, plus successful main-thread native harnesses |
| Workspace doctests | **11 passed, zero failed, eight existing ignored** |
| Workspace debug/release builds, warning-denied rustdoc and final strict all-target Clippy | Pass |
| Separate console/web/native showcases, Python and feature suites | Tests, builds and strict Clippy pass |
| Optional Vulkan GPU suite | Compiles; not executed on this Metal host |
| Optional GPU strict all-feature Clippy | **29 existing diagnostics**, independently reproduced from exact #810 with identical primary locations and affected source bytes |
| Formatting, whitespace and protected production scope | Pass |

The effective package-aware workspace matrix passes **75/76** checks. The first
aggregate Clippy pass found two observer-only helpers unused in the older
standalone fixture; moving them into the observer module repaired this without
lint allowances. The recorded final aggregate Clippy recheck passes. An earlier
focused Clippy pass also identified an unnecessary unwrap, repaired before the
final focused run. Exploratory logs remain in ignored local output.

The remaining optional GPU failure comprises three unused pipeline-builder
diagnostics and 26 `chunks_exact_to_as_chunks` diagnostics in unchanged source.
The comparison ran this exact command in the working tree and a source archive
of public #810 (`5e9d7961`), using the same scoped cache and Cargo settings:

```sh
cargo clippy --offline --locked -p mikui-wgpu --all-features \
  --all-targets --message-format json -- -D warnings
```

The evidence records both diagnostic sets and affected-file hashes. No renderer
fix or lint suppression is included. Intel's existing stripping-tool warning
remains; the resulting Intel executables pass under Rosetta.

Regenerate after validation with:

```sh
python3 docs/reports/native-a11y-605/owner-evidence.py --base HEAD \
  --focused target/605-reentry/focused-final \
  --workspace target/605-reentry/workspace \
  --review target/605-reentry/review \
  --comparison target/605-reentry/baseline/comparison.json \
  --out docs/reports/native-a11y-605/notification-reentry-evidence.json
```

Promotion still requires a real owner lease and complete pre-mutation event
coverage/wake/redraw wiring, fallible native attachment and exhaustion handling,
general native query reentry, ordering against actual visible presentation,
cross-process traversal, keyboard/IME coordination and physical AT acceptance.
#605 remains open; #676, DOM, Windows and Linux remain outside this change.
