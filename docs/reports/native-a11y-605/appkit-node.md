# Owned AppKit accessibility node proof (#605)

2026-12-12, based on `c0ae9648` (merged #774), after #741's native
projection and #763's platform/dependency review. This advances #605 with an
isolated executable attachment slice. It does not promote a production
adapter or close the hardware assistive-technology gate.

## Implemented boundary

[`macos_appkit_node`](../../../crates/a11y/tests/macos_appkit_node.rs) is a
custom-harness integration test so construction, callbacks and destruction
run on the process main thread. Its private
[`proof.rs`](../../../crates/a11y/tests/appkit_node/proof.rs) and
[`ffi.rs`](../../../crates/a11y/tests/appkit_node/ffi.rs) use only existing
`mikui-a11y`, runtime and layout types and audited handwritten FFI. No
dependency or lockfile change, `objc2`, generated Cargo input, new library
API, renderer change, GPUI or Zed integration is introduced. The library's
`forbid(unsafe_code)` remains in force. #676 window/input/run-loop probes and
their APIs are unchanged.

The owned fixture constructs a real runtime button with a registered local
action, computes its fixture layout and `AccessTree`, and updates the existing
`NativeProjection`. Only zero or one Button leaf is supported. It attaches a
private `NSAccessibilityElement` subclass as the accessibility child of a real
owned `NSView`, installed as a hidden owned window's content view. The
projection's synthetic window root supplies the host label; the view is an
AXGroup, avoiding another AXWindow. This fixture layout is not a replacement
for the production walker's post-scroll snapshot.

Actual Objective-C messages verify reciprocal parent/child attachment,
AXButton role, label, enabled state, explicit current focus and screen frame.
Focus comes from the host's projected current node, never traversal order.
Label/focus updates retain both native ID and object pointer. Disabled or
missing focus falls back to the projection root and clears the element's
focused state. Focus setters are not advertised as an executable route.
The fixed unflipped content view converts top-left fixture bounds through
`NSWindow.convertRectToScreen:`; this is not evidence for arbitrary transforms,
clipping, scrolling, display changes or application scale handling.

## Lifecycle and request checks

The host retains its attached element for the entire live interval, as
required by the local `NSAccessibilityElement.h` ownership contract. Each
native handle owns a single +1 and borrows a main-thread token that is neither
Send nor Sync. Public `NSAutoreleasePool` messages delimit each session. The
registered Objective-C class lives for the process; it owns no host or node.

There is one weak registry entry and at most one queued Press. The native
callback checks the main thread, pointer, session, epoch, current membership,
advertised action, fresh owned semantics and host route before accepting it.
It captures no runtime tree and performs no action. Busy/reentrant borrows,
duplicate pending requests and missing/expired entries return false. The
owner drains the queue, recomputes its current fixture semantics, resolves
again through `NativeProjection::resolve_request`, releases borrows and fires
the real registered runtime action. The successful callback return means
accepted queue delivery; the counter proves execution only after draining.

Each of three sessions exercises:

- One executable Press, with duplicate backpressure and an exact action count.
- Updated label and current focus on the same object; enabled/disabled/focus
  queries and action-selector eligibility through actual AppKit.
- Lost host routes and disabled live semantics before publication, including
  requests accepted before those changes and rejected at drain time.
- Busy callback rejection; host-driven deactivation fences the queue and signals, clears
  native focus, and reactivation republishes without replacing a surviving node.
- Source removal before drain/publication, empty native children after
  publication, and rejection of stale notifications before and after detachment.
- Reused runtime arena index with a new generation and new native ID/object.
- Closed-host pending requests/signals and retained native callbacks after
  all Rust host state and the view/window are destroyed.
- A new live attachment whose native IDs restart at 1 but whose session differs;
  old signals, old retained elements and unknown targets still fail.

Removal fences first, removes the weak registry entry, empties view children,
clears native parent/name/help/frame/focus, disables the retired element and
marks it as a non-element, then releases the host's +1. Retained native tombstones remain safe
to query and cannot route Press. Notification tokens hold no native pointer;
only current session/epoch/membership can resolve them. Valid calls to
`NSAccessibilityPostNotification` occur after publication with all Rust
borrows released. Exactly two notification API calls per session are
observed by the fixture; delivery to another process is not asserted.

A narrow `dealloc` override counts final native element destruction, then
calls the real superclass via `objc_msgSendSuper`. After explicit retains,
host objects and autoreleased child arrays are released, exactly **nine**
elements have deallocated per run (three per session), with no remaining
registry entry or upgraded Rust host weak reference.

## Exact local SDK ABI audit

[`audit.py`](../../../crates/a11y/tests/appkit_node/audit.py) reuses the
existing #556 libclang reader. Its only additional declaration scope is the
explicit `NSAccessibility` and `NSObject` protocols; it does not guess inherited
signatures or change the generator. It verifies **39 exact method signatures**
against independent expected types on both SDK targets. It fails on missing,
duplicate, unsupported or mismatched declarations. SDK-only generated aliases
are checked with warning-denied Rust metadata compilation on both targets and
never used as runtime bindings. Repeated generation is byte-identical.

[`runtime_audit.m`](../../../crates/a11y/tests/appkit_node/runtime_audit.m)
independently compiles C type/layout assertions against public SDK headers for
runtime class registration, selector lookup, notification entry points,
main-thread detection, message-send declarations, `IMP` representation,
`objc_super` size/alignment/offsets and AX constants. The Python output records
SDK version, Clang version, selected header SHA-256 values, per-method sizes,
alignments, geometry offsets, encodings and send entry points.

| ABI detail | arm64 | x86_64 |
| --- | --- | --- |
| Objective-C BOOL, including `class_addMethod` | Rust `bool`, 1 byte | Rust `i8`, 1 byte |
| Press callback encoding | `B16@0:8` | `c16@0:8` |
| Selector-allowed callback encoding | `B24@0:8:16` | `c24@0:8:16` |
| Dealloc callback encoding | `v16@0:8` | same |
| AX frame / screen-rectangle result | `objc_msgSend`, 32-byte Rect | `objc_msgSend_stret`, explicit result pointer |
| `objc_super` | 16 bytes, align 8, fields at 0/8 | same |

Actual local SDK: **26.2**, Apple Clang **17.0.0 (clang-1700.6.3.2)**;
host: **macOS 15.7.3 (24G419), arm64**. Native runtime acceptance uses Rust
**1.100.1** on arm64 and an x86_64 binary under **Rosetta**, in debug and
release. This is execution of both ABI paths on one Apple Silicon machine,
not execution on physical Intel hardware.

## Reproduction and validation

From the checkout root, with the local CommandLineTools SDK and the already
installed stable, Rust 1.87.0 and both Darwin Rust targets:

```sh
python3 docs/reports/native-a11y-605/appkit-node-validate.py
python3 docs/reports/native-a11y-605/validate.py \
  --out target/605-appkit-node/workspace-validation \
  --target-dir target/605-appkit-node/workspace
```

The first command audits the SDK twice, runs the existing seven FFI fixture
tests and prior 16-method SDK audit, type-checks aliases, executes the new
AppKit proof in both profiles/architectures, runs strict all-target Clippy
for both targets, tests `mikui-a11y` on Rust 1.87.0, checks its Wasm library,
and checks formatting/whitespace. An explicitly requested `--arm64-only` run
omits Intel/Rosetta; the default requires them and does not silently skip.
No command installs tools or changes accessibility permissions.

The second command runs the full package-aware local workspace matrix with
two jobs, locked/offline resolution, all-target tests/debug build/strict
Clippy, doctests, release build and warning-denied rustdoc. It separates the
three showcases and Python, runs their tests/builds/release builds/Clippy,
then the existing separate feature suites and interpreter-linked Python
tests. The optional WGPU GPU suite is compiled, not executed: its Vulkan CPU
adapter requirements are separate from this macOS AppKit proof. Local
commands/results/logs stay under `target/605-appkit-node/`; no live shared
gate or Cargo lock file is removed or edited. See
[the recorded results](appkit-node-validation.txt) for exact executed commands
and [machine-readable evidence](appkit-node-evidence.json) for SDK/header/source
digests and per-architecture runtime output.

Final results: workspace all-target tests **3,338 passed, zero failed, five
existing ignored**; doctests **11 passed, zero failed, eight existing ignored**.
Debug/release builds, workspace strict all-target Clippy and warning-denied
rustdoc pass. All separated showcase/Python and bitmap/Slug/primary-backend
feature checks pass. All **23 focused proof/SDK/MSRV/Wasm checks pass**.

The additional `mikui-wgpu --all-features --all-targets` strict Clippy check
fails in unchanged optional GPU code: three existing unused plain pipeline
builders, plus `clippy::chunks_exact_to_as_chunks` suggestions in GPU tests
and capture code. The WGPU tree, root manifest and lockfile are byte-identical
to the base revision; the new a11y test is outside that selected graph.
This failure is recorded, with no warning suppression or renderer edits.
Optional GPU-suite compilation succeeds (with the existing dead-code warnings);
execution still requires its separate Vulkan/Lavapipe environment. This is
not a fully green optional-GPU strict lint matrix.

## Remaining acceptance

These are real in-process AppKit objects, public accessibility property
queries, Press callbacks and notification calls in a hidden owned test
window. No global AX/TCC permission change, AX client process, screen reader
session, VoiceOver announcement, hardware AT acceptance, real keyboard/IME
focus transition or production WGPU attachment is claimed. Lifecycle changes
are explicit fixture calls; no OS adapter activation event is asserted. Text editing,
overlays, collections, multi-node traversal, hit testing, screen-reader focus
setters, production snapshot/route ownership and other platforms remain open.
Production promotion still needs the actual coherent walker snapshot and
input-owner handoff, platform integration review and recorded physical AT
testing described in [the design](../../design/native-accessibility-605.md).
