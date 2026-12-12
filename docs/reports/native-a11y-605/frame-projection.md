# Bounded macOS frame projection after #791

This advances [#605](https://github.com/mikbry/ui/issues/605) from
[#791](https://github.com/mikbry/ui/pull/791)'s same-layout WGPU snapshot and
owned native element proof. It adds a scoped render-space helper and extends
the existing main-thread AppKit fixture. It installs no platform adapter,
adds no dependencies/features, and leaves #676 NSTextInputClient and #250
blur untouched. Physical assistive-technology acceptance remains open.

## Geometry contract

[`WalkSnapshot::frames`](../../../crates/wgpu/src/walker/frames.rs) freezes
geometry from the **same post-scroll layout** and scroll viewport map used
by the completed eager render walk. It does not compute layout again, use
pointer hit rectangles as native geometry, or rewrite `AccessTree` /
`NativeSnapshot`'s original bounds. Ordinary/cached walker callers do not
capture this map or pay its allocation/traversal cost.

The supported set is built-in Root, View, Card, ScrollArea, Button and Text.
A node's border box follows these steps:

1. Consume its already scrolled logical rectangle. Do not subtract scroll
   offsets again.
2. Use the renderer's `ActiveTransform::compose_local` with the node's
   post-scroll box center as pivot; the synthetic root uses viewport center.
   Nested uniform positive/negative scales include their pivot translations.
3. Intersect with inherited scroll viewports, each transformed under the
   ancestor scopes active when its render clip was pushed. A child's own
   scale must not rescale an earlier ancestor clip.
4. Intersect with the scene viewport. Return positive-area geometry only.

Frames are **rectangular envelopes**. Rounded masks, rounded widget corners,
anti-aliasing, shadows, focus-ring outsets, occlusion by later siblings and
pixel-perfect hit silhouettes are outside this contract. The helper uses
continuous logical coordinates and does not apply GPU scissor rounding.
The pixel probe samples away from rounded corners and allows no claim about
corner-only visible regions. All rotations, including quarter turns, return
`UnsupportedRotation`; this bounded axis-aligned step supports zero-rotation
scale/pivot translation scopes. Unreviewed renderers/custom ancestors return
`UnsupportedRenderer`, not guessed geometry. Omitted/hidden/unknown or stale
node generations return `MissingLayout`; fully offscreen/clipped/zero-scale
nodes return `FullyClipped`; zero-opacity ancestors return `Invisible`.
Non-finite geometry returns `InvalidGeometry`. No error falls back to raw
layout bounds for native publication.

## Actual AppKit conversion

The fixture's [geometry helper](../../../crates/wgpu/tests/a11y_host/geometry.rs)
reads the actual NSView bounds, flip state and attached NSWindow. It maps
scene logical coordinates into those view coordinates using an explicit
positive `ui_scale` (logical units per view coordinate unit), including a
nonzero bounds origin. The viewport and scaled bounds sizes must agree.
It then calls **NSView `convertRect:toView:nil`** followed by **NSWindow
`convertRectToScreen:`**. A child view's frame/bounds scaling and position
are therefore handled by AppKit, not by treating it as the content view.
AX screen frames stay in screen points: the real window's backing scale is
queried and fenced, never multiplied into the AX frame.

The stamp binds the owned view and window identities, bounds, screen bounds,
a converted unit rectangle, flip state and actual backing scale. Every view
ancestor must have zero frame/bounds rotation. Hidden views/ancestors and
window/view detachment return typed errors. Movement/resizing/reconfiguration
invalidates retained geometry; a fresh snapshot and native publication are
required before that frame can execute requests again.

The [native probe](../../../crates/wgpu/tests/a11y_host/frames.rs) reuses the
owned `NSAccessibilityElement`, NSView/NSWindow and mailbox from #791. It tests
flipped and unflipped **offset child views**, nonzero bounds origins, unequal
view-frame/bounds sizes and explicit UI scales 1 and 2. An independent
arithmetic oracle converts through the content-window coordinates to compare
the actual `accessibilityFrame` with the expected scrolled/transformed/clipped
frame. The same retained WGPU scene is painted and read back with explicit
Metal selection at 400×240, 800×480 and the actual child view’s screen-point
extent multiplied by its queried backing scale; fill samples check both the visible
scroll edge and transformed widget end. Adapter/device/readback failure is
fatal when capture is requested. Hardware execution stays opt-in through
`MIKUI_A11Y_HOST_CAPTURE_DIR`, preserving `offscreen`'s ordinary-test contract.

## Ownership, freshness and negative cases

The geometry-sensitive probe gateway revalidates the native geometry stamp
and attached publication generation **before** #791's drain. Invalid geometry
fences the mailbox, acknowledges queued work as rejected and retires the
native parent/frame/registry entry. A retained native object then has an empty
frame and cannot submit actions. Republishing valid geometry preserves native
object identity while its projected ID survives. Invalid render geometry
removes fixture host routes/current focus and retires attachment.

The original drain's mailbox `Arc` identity, local tree `Weak` identity,
complete node/action IDs, revision, owner-thread checks, session/generation
fences, live semantics, action lookup and borrow-free callback dispatch remain
in place. Frame data itself is owned historical data, not proof of freshness
or authority across trees/windows. This geometry gateway is an isolated probe,
not event integration into a production shell. A production adapter must
arrange invalidation before native queries as well as action execution.

Coverage includes nested scroll scopes with different scales, negative scale,
root scale, clamped scroll offsets, viewport-only offscreen nodes, full scroll
clipping, hidden nodes, unsupported custom renderers/rotations, zero scale and
opacity, arena generation reuse and retained snapshots. Native checks include
window movement, bounds resize, rotated/hidden views, view removal from its
window, stale owner publication without native publication, stable object
identity, rejected pending actions and cleared retained frames. The entire
existing owner/tree/replacement/reentrancy and Focus/Press proof still runs.

The shared [SDK audit](../../../crates/a11y/tests/appkit_node/audit.py) now
checks 54 exact methods on both Darwin ABIs, including the new view conversion,
geometry getters/setters and flip callback. `NSRect` returns continue to use
`objc_msgSend_stret` on x86_64; BOOL and callback encodings are audited per ABI.

## Reproduction

```sh
python3 docs/reports/native-a11y-605/host-validate.py \
  --out target/605-frames/focused --target-dir target/605-cargo
python3 docs/reports/native-a11y-605/validate.py \
  --out target/605-frames/workspace --target-dir target/605-cargo
```

Run these sequentially with the same compatible scoped cache. Both recipes
use locked/offline Cargo resolution, two jobs, no debug information and no
incremental compilation. The focused recipe tests arm64/Rosetta debug/release,
strict all-target Clippy and bitmap-only builds separately. The workspace
recipe separates incompatible showcases, Python and feature suites. The
optional Vulkan/Lavapipe GPU suite is compiled, not executed on this Metal host.
Commands, logs and PNGs stay in ignored `target/` output; no private paths are
included in the tracked evidence.

## Validation (2026-12-13)

[Machine-readable evidence](frame-projection-evidence.json) records source and
pixel SHA-256 digests, every matrix result and the exact normalized baseline
lint diagnostics. Host: macOS **15.7.3 (24G419)**, SDK **26.2**, Apple **M4 Max**
Metal, Rust **1.100.1** (native Homebrew; existing rustup Intel stdlib/toolchain).
No tools or target stdlibs were installed. The hidden window reports backing
scale **1**; its actual child-view backing capture is **320×192**. Additional
400×240 and 800×480 captures test explicit pixel ratios independently.

| Check | Result |
| --- | --- |
| Focused recipe | **16/16 pass**; both Darwin ABIs, debug/release, strict all-target Clippy and separate bitmap path |
| Extra final Rosetta debug executions | **3/3 pass**, each with real AppKit, Metal readback and original owner/tree/action regressions |
| Workspace all-target tests, initial and final | Pass; each log sums to **3,396 passed, zero failed, five existing ignored** across emitted libtest results |
| Workspace doctests | **11 passed, zero failed, eight existing ignored** |
| Workspace debug/release builds, strict all-target Clippy, warning-denied rustdoc | Pass; Clippy rerun after the standalone native probe began exercising the shared view conversion |
| Separate console/web/native showcases and Python | Tests, debug/release builds and strict all-target Clippy pass |
| Separate bitmap/Slug/backend/other feature suites and interpreter-linked Python tests | Pass |
| Optional Vulkan/Lavapipe GPU suite | Compiles; execution requires its separate Vulkan environment |
| Optional GPU strict all-feature Clippy | **Existing failure**; untouched base and current code emit the same **29** diagnostics |
| Formatting, whitespace and source scope checks | Pass; manifests/lockfile, native implementation, #676 design and entire render tree unchanged |

Main-thread custom-harness proofs also execute; their checks are not part of
libtest's numeric totals. The effective package-aware matrix passes **75/76**
checks. Its remaining Clippy failure is not presented as a fully green matrix.
The failure was reproduced from a source archive of exact base
`9f032a71bf7042758ca07d72f9c2d1cc42524a9d` (#791), then compared against this change.
Both commands use locked/offline resolution and strict `-D warnings`.
JSON diagnostics compare identically: three unused plain pipeline builders
and 26 `chunks_exact_to_as_chunks` diagnostics in unchanged optional render /
font / contrast test paths. No lint allowance or unrelated renderer/blur fix
is added. All reported diagnostic source files were independently checked
byte-identical to base.

**144 PNGs** have recorded digests: 90 from the five focused capture runs
(arm64/Rosetta debug/release plus bitmap), and 54 from three extra Rosetta
executions. These include the native view's queried backing extent as well as
1×/2× captures, and #791's initial/focused same-scene pairs. Final logs,
commands and pixels remain under `target/605-frames/acceptance/`; the final
focused directory is `focused-final/`, the 76-check matrix is `workspace/`,
and baseline comparisons, the repaired workspace Clippy gate and repeated
Intel executions are under `post/`. All Cargo compilation uses two jobs,
zero debug-info profile settings and no incremental compilation, in a
serialized stream with compatible scoped caches.

One exploratory Rosetta debug invocation exited with **SIGSEGV** before
reporting checks. Its cause is **not established**. Clean isolated-cache
uninstrumented debug/release checks and all three repetitions of the final
Intel debug binary pass; the exploratory log remains at
`target/605-frames/focused-final/x86_64-debug.log`, with its digest recorded in
the evidence. The Intel compiler also emits an environment-specific
`rust-objcopy`/`libLLVM.dylib` stripping warning; the generated executables run
successfully. These are Rosetta results on Apple Silicon; physical Intel hardware
acceptance remains untested.

## Remaining acceptance

No VoiceOver or other physical AT session, cross-process AX traversal,
notification delivery, OS keyboard/IME focus, native hit testing, visible
production-surface attachment, production invalidation/event ownership, text
editing, arbitrary transforms, overlays, collections or non-macOS accessibility
is established. Rosetta executes Intel code on Apple Silicon, not physical
Intel hardware. Pixel ratios 1 and 2 exercise render-target scale; they do not
simulate changing the physical display's backing scale. #605 remains open.
