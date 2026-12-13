# Host-owned AppKit view attachment proof (#676)

Local follow-up after #802, based on `cdbfcb3a`, 2026-12-13. The existing
[standalone probe](../../../examples/appkit-surface-probe/README.md) adds
`--host-smoke` and `--host-surface`. No AGENTS.md was present in the checkout
or its ancestors. No dependency, lockfile, public library API, production
backend or shared renderer change is included. Accessibility owner/frame
projection #605 and renderer format/backdrop work remain separate.

## Ownership and replacement

The existing owned helper supplies the main-thread capability, autorelease
scopes, standalone application setup, bounded event pump and primary window.
The host fixture inserts two real NSViews, each with a pre-existing native
button and an established host layer. The attachment borrows a typed target
lease, not an unconstrained raw pointer. It owns only a nested text/rendering
receiver, that receiver's input context and its optional Metal layer. The
host still owns the target, sibling controls, window, chrome and menus.

The existing text receiver is reused with an explicit parent parameter;
its default owned-window constructor retains its prior behavior. The owned
surface probe and this attachment share the same scoped raw-handle adapter,
observed backing metrics and GPU frame implementation. No second native
backend or event decoder is introduced. Native-only builds have a standard-
library-only normal/build dependency tree. WGPU retains its existing renderer
bindings; the native attachment adds no binding dependency.

Three host-view lifetimes exercise A → B → A, for nine attachments under one
primary window. Replacement explicitly ends the old surface, context and
receiver before attaching to the next existing target. Every receiver has
its original immutable attachment/owner/session generation. A fresh generation
is used even when returning to the same host view. Queued old focus/frame
tokens are rejected rather than relabelled. Native insertion sent to an
intentionally retained retired receiver returns safely after its Rust ivar
has been tombstoned; it cannot edit the current session.

Targets without a native window are rejected before creating a session. A
separate real window, created only after all presentation attempts, exercises
the non-nil wrong-window rejection. The fixture reparents that target with
no active attachment; the attachment never reparents a host target. Returning
it to its original host and destroying the guard window restores host state.

## Render, input and teardown boundaries

The surface target borrows the attachment and the main-thread capability.
It cannot outlive the rendering receiver, and a live surface borrow prevents
mutable detach. The surface/queue/device end before the receiver's native
context/view; host targets and the window end later. Each attempted frame
checks its original session plus the native parent/window/layer identities
before configuration or acquisition. Revoking a session while its existing
surface lease remains alive rejects another frame with unchanged frame and
configuration counters. Native zero-size bounds skip configure/acquire/present.

Composition checks use real NSTextInputClient selector calls and native focus
operations: marked text, Unicode insertion, cancellation during detach,
restoration of attachment-owned focus and preservation of an intervening host
focus handoff. No native event is posted or injected. Native hit tests reach
the rendering receiver inside its region, preserve the host button's higher
priority and return no hit outside the host target. These are explicit native
selector/hit observations, not physical pointer/key or IME delivery evidence.
The host decides which input to dispatch; no global monitor is installed.

Taking the receiver closes frame/input admission before synchronous native
teardown. The existing receiver cancels composition, discards/deactivates and
releases its context, clears the Rust ivar, removes/releases its owned view,
and frees receiver state. Repeated detach is harmless. The retained old view
is safe after detach, and a weak editor reference expires after the last
lease ends. This establishes Rust state cleanup and explicit native ownership
ordering, not native object deallocation timing.

Throughout attachment and after another native event turn, checks preserve
content/delegate/menu/activation-policy identities, exact host sibling order,
window chrome snapshots, target layer identity, wantsLayer, autoresizing mask,
visibility and native parent/window relationships. Only the inserted receiver
is removed by the attachment. Host geometry changes remain host-owned and
survive detach. The host chooses established layer backing before attachment,
so lazy AppKit ancestor promotion is not misreported as target-layer stability.

## Evidence and limits

See the [validation ledger](validation.json), [SDK audit](sdk-abi.json),
[arm64 native run](arm64-host.txt), [Rosetta native run](rosetta-host.txt),
[arm64 Metal attempt](arm64-surface.txt) and
[Rosetta Metal attempt](rosetta-surface.txt).

The installed SDK audit checks 35 exact shared host/surface signatures on both
architectures, alongside the existing 69 chrome signatures and 43 text signatures
and 17 callback encodings. BOOL is bool on arm64 and signed byte on x86_64;
NSInteger/NSUInteger are native words, CGFloat is f64. The SDK's NSEventMask
is u64 (the existing 64-bit pump uses the same-width unsigned native word).
NSRect returns use objc_msgSend_stret on Intel, while Point/Size returns use
ordinary dispatch. Audit aliases are not runtime inputs. Repeated audit output
is identical and header hashes are recorded.

Compiler checks against temporary copies of the actual private types first
compile a valid control, then require E0502 for detach with a live surface
borrow, E0505 for destroying a borrowed host target, and E0277 for moving the
main-thread capability to another thread. The copies omit only the WGPU-driving
run fixture and never alter runtime sources. The native modules also build
and execute directly with the standard library alone.

Arm64 and translated x86_64 run the real native code, with no architecture
skip. Rosetta reports sysctl.proc_translated = 1; this is not physical Intel
acceptance. This host is Apple M4 Max / macOS 15.7.3 (24G419), SDK 26.2 and
Rust 1.100.1. Both screens expose scale 1. No forced Retina scale, display,
accessibility or appearance setting is used.

Both Metal runs create all nine actual surfaces, configure from measured
231 × 251 backing bounds, and observe CAMetalLayer drawable size/contents
scale. All nine initial acquisitions return `Occluded` on each architecture,
with native window occlusion state `0x2000`. Each run reports zero completed
presentations, completes zero-size/revocation/native teardown checks, and
exits 2 for incomplete presentation. A native visible-occlusion bit does not
establish drawable availability. The unchanged #802 surface mode also returns Occluded on both architectures
in the same validation session. Presentation after resize, visible output
and visual composition remain unverified. No retry disguises the failure.

The bounded existing pump demonstrates controlled coexistence with a host
driver. It does not register with an arbitrary external application's loop,
prove tracking modes/idle scheduling, or integrate production routing. Physical
IME/input, Retina/display transitions, oldest-supported macOS, physical Intel
and successful host-surface presentation remain acceptance work. This advances
#676 without completing its design gates or switching a backend.

## Validation record

All 99 locked offline matrix phases ran with two Cargo jobs, disabled debug
information/incremental output, and a compatible scoped clone of an existing
Rust 1.100.1 cache. The shared build gate was acquired before validation; this task ran heavy
commands sequentially. No shared cache or global configuration was changed or
removed. At final cleanup our short-lived acquisition PID marker was absent
and another owner held the gate, so uninterrupted exclusivity cannot be
established; the replacement gate was left untouched. Disk headroom
fell below 40 GiB, so no concurrent heavy build was started.

The matrix has 98 successful phases. Workspace all-target tests/build/strict
Clippy, release build, doctests and strict no-dependency rustdoc passed.
Console/web/native showcases and Python each passed separately, including
release builds. Compatible all-feature, bitmap/Slug and bridge/C-binding
suites passed, along with interpreter-linked Python parity. Optional Vulkan
GPU tests compile but are not executed on this macOS runner. Browser execution
and Python extension packaging are not established by these native checks.

Optional WGPU all-feature strict Clippy reports renderer dead-code and chunk-
iterator lints. The unchanged `cdbfcb3a` comparison uses the same compiler,
flags and scoped target. [baseline-comparison.json](baseline-comparison.json)
records diagnostic/source equality. No renderer fix or lint suppression is
included. Existing Cargo unused-dependency manifest warnings remain visible.
Final aggregate tests/build/strict Clippy and release build passed after
the last private helper change: 3,433 ordinary tests passed, with five existing
profiling tests ignored. Eleven doctests passed; eight existing doctests stayed
ignored. The renderer comparison contains 29 records at 28 unique primary
locations in 11 unchanged files.

The final architecture proof has one additional unresolved regression result:
the existing Rosetta chrome mode twice observed activationPolicy change from
0 to 2 during its material sequence and failed its ownership assertion. An
unchanged #802 control passed; the same final current source then passed with
no intervening source edit. Earlier arm64/Rosetta chrome runs also passed.
See [rosetta-chrome-policy.txt](rosetta-chrome-policy.txt). The cause is not
established; this record does not relabel it as a baseline failure or a clean
regression pass. The fixture never resets policy to conceal the mismatch, and
no policy mutation or chrome change is added to the attachment. Attachment,
text, lifetime, architecture build/strict Clippy and native lifecycle checks
passed. The two host-surface phases retain exit 2 for occlusion.

Rust 1.87.0 compiles the complete native-only source to metadata and builds/
runs its portable tests. This is a minimum-Rust API check, separate from the
current-compiler SDK/runtime evidence. Unsupported Linux/Wasm entry points
compile; they are not native execution evidence. Logs and diagnostic copies
stay ignored under target/. Public records remove checkout/toolchain paths.
No commits, pushes or public issue/PR edits were made.
