# Bounded AppKit text-session proof (#676)

Local implementation against `a391275526d870b25987c242bf17c94fba0471fd`,
2026-12-13 (Europe/Paris). This advances the prototype gates in
[ADR 0017](../../architecture/0017-macos-native-windowing-and-input.md),
without a production backend switch or public issue update. No AGENTS.md
was present in the worktree or its ancestor directories. The existing CI
package exclusions and separated backend feature conventions were followed.

The [standalone probe](../../../examples/appkit-surface-probe/README.md)
adds `--text-smoke`. Its default `surface` feature preserves the WGPU
fixture; `--no-default-features` builds the text-only executable with no
normal/build dependencies. The handwritten input proof does not depend on
`objc2`, winit, accessibility projection #605, or the shared renderer. The
default surface feature retains its existing WGPU Metal dependency graph.
No shared input/accessibility implementation or lockfile is changed.

## Ownership and provenance

One non-Send/non-Sync lease owns a +1 NSView, a +1 NSTextInputContext and a
stable boxed Rust receiver. It borrows the host/main-thread capability.
The registered NSView subclass implements all eleven required
NSTextInputClient methods, plus six responder/view methods. The context's
client is non-retained according to the installed SDK; the lease releases
the context while the client and Rust state still exist.

Each native receiver has an immutable `(attachment, generation, owner)`.
Attachment identities come from a checked monotonic process counter and
are never reused after editor destruction. A regression test deliberately
reuses the owner and focus generation in a fresh editor and rejects the
retired editor's queued token.
Focus transfer allocates another receiver/context rather than changing the
old receiver's identity. Both native mutation callbacks and queued host
snapshot updates reject revoked sessions; host updates additionally reject
old revisions. The model emits owned snapshots stamped with the originating
session/revision. Updating content/selection or geometry within a session
does not rotate ownership. Native selectors execute synchronously on the
main thread and use the current snapshot at ingress: AppKit provides no
originating document revision for arbitrary delayed native replacement
ranges. General asynchronous same-session edit reconciliation remains open.

Blur/resign, explicit finish-cancel and disposal cancel provisional text.
Revocation precedes native discard/deactivation, including reentrant
callbacks. Finish-commit applies once to the old owner before transfer.
Explicit cancelOperation ends the fixture session; accepting more input
requires a fresh receiver. Full edit/navigation command semantics and
automatic window-deactivation notifications are outside this fixture.

Teardown cancels/revokes, discards/deactivates and releases the context,
clears the view's borrowed Rust ivar, then removes/releases the view before
freeing Rust state. A retained retired native view returns safe defaults
after its lease is gone. Weak-reference and receiver-drop checks establish
Rust state release, rather than assuming native object retain counts imply
deallocation. Post-detach event turns cannot access a live Rust receiver.
The fixture checks the original content, child list, delegates, menu and
activation policy after each complete lifetime. The host closes last.

Every installed callback has a Rust panic boundary and a checked failure
flag. No model borrow spans native messaging or an application callback.
The private queues are bounded to 256 owned records each, with a 64 KiB
UTF-8 document limit. This is diagnostic code, not a production queue policy.

## Text and geometry coverage

The portable tests round-trip every valid scalar-boundary substring in a
fixture containing CJK, a surrogate-pair emoji, a combining accent and ZWJ
emoji. Overflow, out-of-bounds, split-surrogate and invalid UTF-8 byte ranges
fail without mutation. NSNotFound is Foundation's NSIntegerMax. Native
NSString copying preserves embedded NUL, rejects isolated UTF-16 surrogates,
and accepts NSString/NSAttributedString without borrowing their storage.

Three native lifetimes each create five session receivers. They exercise:

- Marked ranges and selection relative to inserted preedit, with CJK/emoji.
- Attributed substring/actual-range queries, including null output pointers
  and rejected invalid ranges; unsupported character attributes return an
  empty native array.
- Plain/attributed commits, fresh commit-only input, explicit document
  replacement, repeated preedit, empty preedit and idempotent unmark.
- Cancellation restoring the precomposition document/selection, direct
  B → A transfer and A → none → B → A, finish-commit exactly once, stale
  receiver callbacks, stale host session/revision updates, and detach while
  provisional text exists.
- A synthetic Command keyDown that cannot insert its character string.
  Other keyDown events use interpretKeyEvents without a parallel raw-text
  insertion path; actual keyboard interpretation is not counted as tested.
- A supplied single caret in a flipped native view. Candidate rectangles
  convert view → window → screen points, round-trip through the inverse
  conversion and point/index query, and refresh after move/resize. No backing
  scale multiplication is applied to screen points. Other glyph boxes and
  general nearest-character queries explicitly remain unsupported.

No text is painted by this fixture. Unicode scalar conversion is not
grapheme shaping, and the coordinate proof is not human candidate-window
appearance evidence.

## SDK and architecture verification

Host: Apple Silicon arm64, macOS 15.7.3 (24G419), SDK 26.2, Rust 1.100.1.
The proof uses the installed stable rustup toolchain; the workspace matrix
uses the installed Homebrew toolchain of the same version with its scoped,
compatible cache. Both available screens report actual scale 1.

The opt-in [audit](../../../examples/appkit-surface-probe/tools/audit_text_input.py)
uses the existing #556 libclang reader with a local explicit allowlist for
NSRange and pointer arguments. It checks 43 exact SDK method signatures and
all 17 installed callback encodings on arm64 and x86_64. Compile-time public
SDK assertions also check Objective-C runtime entry-point types, NSRange
size/alignment/field offsets, NSNotFound and BOOL. Generated aliases are
audit artifacts and never enter the runtime build. Repeated generation is
byte-identical. The public evidence includes SDK header hashes and method
metadata in [sdk-abi.json](sdk-abi.json).

NSRange is a 16-byte integer aggregate returned normally on both targets.
NSPoint/NSSize contain f64 components; NSRect is 32 bytes. Intel sends of
rectangle-returning methods use objc_msgSend_stret; Rust extern callbacks
returning rectangles use the target C ABI. BOOL is bool on arm64 and i8 on
x86_64. Actual native selector dispatch exercises these differences under
Rosetta, rather than skipping the Intel implementation.

Native transcripts: [arm64](arm64-text.txt), [x86_64 under Rosetta](rosetta-text.txt).
The Rosetta check reports `sysctl.proc_translated = 1`. Each architecture runs
the ordinary standalone executable, the text-only executable, and a direct
standard-library-only compilation of the same native modules. Portable model
tests, strict Clippy and generated-alias compilation also run on both targets.
The existing native lifecycle/run-loop/input tests are included as regression
checks. Unsupported Linux/Wasm entry points compile; this is not runtime
evidence for those platforms.

The five portable model tests also pass with the installed Rust 1.87.0
compiler, and the complete handwritten native modules compile to metadata
with that toolchain. This checks the workspace's minimum Rust API surface;
native runtime/ABI evidence uses the current toolchain on both architectures.

## Regression matrix and remaining acceptance

The [validation ledger](validation.json) records every phase and exit code.
The reproducible matrix covers locked offline workspace all-target tests,
build, release build, strict Clippy, doctests and strict no-dependency rustdoc.
Console/web/native showcases and Python default tests/build/release/Clippy
run separately. Compatible core/runtime/text/web/console/vector feature,
bitmap/Slug, bridge/backend and C-binding suites also run separately; Python
interpreter-linked parity is isolated. Vulkan GPU tests compile without
execution on this macOS host. Optional all-feature WGPU strict Clippy is
reported separately from the required workspace strict Clippy result.

The optional all-feature WGPU strict Clippy command fails on existing
renderer dead-code and chunk-iterator lints. An archived unchanged base
reproduces all 26 diagnostic locations; all affected files are byte-identical
to the base. See [baseline-comparison.json](baseline-comparison.json).
The workspace/default strict Clippy and this proof's default/text-only strict
Clippy checks pass. No renderer lint suppressions or unrelated source changes
are included.

All runs use two Cargo jobs, disabled incremental output/debug information,
the installed SDK/linker, and task-scoped targets. Compatible cache files
were cloned into this task's target; another checkout's cache is never a
build destination. Toolchain-specific targets stay separate. Raw logs remain
under ignored target directories. The checked-in evidence contains no private
checkout paths. No commits, pushes, issue comments or other public changes
were made.

Actual physical keyboard/IME input (including real CJK composition and
Character Viewer), human candidate appearance, painted marked text, automatic
window activation/deactivation handling, Retina/cross-display behavior,
physical Intel hardware, older macOS, arbitrary host loops, winit migration
and Wayland session provenance remain open. Synthetic selector calls and
explicit native responder requests do not establish those acceptance gates.

```sh
python3 examples/appkit-surface-probe/tools/validate_text_input.py
python3 examples/appkit-surface-probe/tools/validate_text_input.py --mode matrix
# Use --arm64-only only when Rosetta is unavailable; that omits Intel evidence.
# Use --host-toolchain only with a compatible, exclusively scoped target dir.
```
