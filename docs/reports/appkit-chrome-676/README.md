# Controlled AppKit chrome and materials proof (#676)

Local follow-up to #797, based on `641a8baf`, 2026-12-13. The existing
[standalone probe](../../../examples/appkit-surface-probe/README.md) adds
`--chrome-smoke` and optional `--chrome-interactive`. No AGENTS.md was present
in this checkout or its ancestor directories. The existing package-aware CI
exclusions and compatible feature combinations are retained.

The native proof reuses the non-Send/non-Sync main-thread capability,
autorelease scopes, owned host window, typed message sends and screen/view
geometry FFI. With `--no-default-features`, its normal/build dependency tree
contains only the probe itself. No dependency, lockfile, public library API,
production window backend or shared renderer is changed. Accessibility frame
projection #605 and GPU backdrop rendering #250 remain separate work.

## Controlled window and geometry

One standalone host owns one visible diagnostic NSWindow. Three attachment
lifetimes each exercise normal → full-size → normal content, native sizes
513 × 317 and 701 × 401, hidden/transparent title configuration for full-size
content, and restoration of the original window properties and frame.
Traffic lights retain their native visibility, positions and actions.

Each observation reads bounds, window contentLayoutRect and window frame,
converts window points into content-view points, and derives left/bottom/right/
top insets and a titlebar strip. Standard close/minimize/zoom button bounds
are converted from their actual native views into that coordinate system.
Checks require visible, enabled native controls with nonzero frames inside
the measured titlebar. Native hit tests through the frame view must still
reach each button with the material installed. A native foreground button
remains above the background and receives native hit tests after every
material/fallback change.

The observed titlebar is 28 points on this host. Normal content has zero top
inset; full-size content has a measured 28-point top inset. The titlebar and
button coordinates are observations, never hard-coded layout constants.
There is no notification/KVO implementation: metrics are reread after each
scripted change and on interactive pointer ingress. Fullscreen, toolbar
accessories, automatic display transitions and general live-layout callbacks
remain acceptance work.

A separate 44-point strip immediately below the unobscured content's top
edge is the explicit custom drag region. A foreground button excludes its
own rectangle; native controls take precedence. Portable tests cover overlap,
left/bottom inclusion, right/top exclusion, adjacent outside points, NaN and
infinity. Native observations repeat the boundaries with measured geometry.
The optional pump hands only the original dequeued, same-window, single
primary mouse-down event to `performWindowDragWithEvent:`. Every other event
continues through ordinary AppKit dispatch once. No synthetic event is
posted, injected or used to initiate dragging. Native titlebar double-clicks
stay with AppKit; the custom strip does not implement titlebar double-click
preferences. The bounded pump is not a production scheduler or tracking-mode
proof and synchronous native tracking can extend its nominal deadline.

## Materials, restrictions and teardown

The lease owns an inserted container, a stable foreground NSButton and one
replaceable backdrop. NSVisualEffectView is never the content view and never
replaces the stable foreground. Sidebar (macOS 10.11+) and ContentBackground
(10.14+) are semantic requests with separate behind/within-window blending
and follows-window/active/inactive state. The proof checks the running OS,
class and exact selectors before installation. It verifies native material,
blend and state getters, parent/window relationships and ordered siblings.
Getter values establish configuration, not the compositor's effective look.
AppKit may select an appropriate visual blending behavior for a material.

The current Reduce Transparency preference is read without changing it.
Unavailable effects or reduced transparency select an explicit opaque,
layer-backed fallback, or a typed strict error. A fixture-only unavailable
capability exercises the real fallback installation on this capable host;
strict rejection must leave the previous backdrop untouched. Portable tests
also cover reduced-transparency decisions. This is not an older-OS run or a
live preference-change notification test.

Only an owned proof-window lease may change style, title transparency,
window opacity/background or initiate dragging. A borrowed-host lease may
insert within-window content but rejects chrome and behind-window effects
before mutation. These restrictions are exercised inside the same controlled
fixture, not an external application's window. Its original window snapshot
must remain identical. Neither attachment changes the application delegate,
window delegate, menu, activation policy, content identity or other children.
The standalone host alone selects its process launch policy, as in the
existing probe. No display, appearance, accessibility or system preference
is changed.

Disposal marks the lease closed before native removal, rejects further
commands, removes/releases the material before the foreground and container,
then restores the owned window's original style/title/background/opacity/
movability/button visibility/frame. The saved background is explicitly retained
until restoration. Repeated disposal is harmless. Exact host identities and
ordered children are checked while attached, after detach and after another
native turn; the host window closes last. No custom callback or global event
monitor is registered, and no native pointer escapes the private module.
These checks establish explicit removal/release and ownership ordering, not
native object deallocation timing or an arbitrary host-loop lifetime contract.

## SDK and architecture evidence

Host: Apple Silicon arm64, macOS 15.7.3 (24G419), installed SDK 26.2,
Rust 1.100.1. Both real screens report backing scale 1; native convertRectToBacking dimensions
match the observed content size multiplied by that actual scale. No forced scale or
system-setting substitution is used.

The [SDK audit](../../../examples/appkit-surface-probe/tools/audit_chrome.py)
uses the existing allowlisted libclang reader. It checks 69 exact signatures
on both architectures, plus geometry/version layout, enum constants and the
SDK's material availability annotations. Generated aliases are audit-only
artifacts; runtime FFI stays handwritten. Repeated audit output is identical.
See [sdk-abi.json](sdk-abi.json) for header hashes and method metadata.

BOOL is bool on arm64 and signed byte on x86_64; NSInteger/NSUInteger are
native signed/unsigned words and CGFloat is f64. NSOperatingSystemVersion
is a three-word argument. NSRect is returned through objc_msgSend_stret on
Intel, including the rectangle-plus-view conversion. NSPoint returns and
NSRect/NSSize arguments use ordinary dispatch. Exact native dispatch runs
on both architectures; the Intel path is not a successful no-op.

[Arm64](arm64-chrome.txt) and [Rosetta](rosetta-chrome.txt) transcripts cover
the same three native lifetimes. Rosetta reports sysctl.proc_translated = 1;
this is translated x86_64 execution on Apple Silicon, not physical Intel.
The proof also compiles and runs the same native modules directly with the
standard library alone. Portable policy/text tests, strict proof Clippy,
#797 text smoke and native lifecycle regression tests run on both targets.
The seven portable text/policy tests also pass with Rust 1.87.0 and the
complete native modules compile to metadata with that compiler. This checks
the minimum Rust API surface; ABI/runtime evidence uses the current compiler.
Unsupported Linux/Wasm entry points compile; they are not native runtime
results.

## Validation and host limits

The [validation ledger](validation.json) records commands and outcomes with
checkout/toolchain paths removed. All compilations use two Cargo jobs,
disabled incremental output and debug information, and compatible scoped
targets. Workspace checks use a local clone of a matching Homebrew cache;
architecture proof checks use the installed rustup compiler and a separate
target. No shared cache is used as a build destination or deleted. Raw logs
remain ignored under target/.

The full 99-phase matrix has 98 successful phases. Optional WGPU
all-feature strict Clippy fails on existing renderer dead-code and chunk
iterator lints. An archived unchanged `641a8baf` reproduces all 28 primary
source locations with identical codes/messages, and every affected file is
byte-identical. See [baseline-comparison.json](baseline-comparison.json).
No renderer changes or lint suppressions are included. Workspace/default,
separated showcases, compatible feature combinations and the proof's strict
Clippy pass. Existing Cargo unused-workspace-dependency warnings remain.
Final aggregate checks are repeated for the final source; all outcomes are
recorded in the ledger. The matrix includes
locked offline workspace all-target tests/build/strict Clippy, release build,
doctests and strict no-dependency rustdoc; separated console/web/native
showcases and Python; compatible feature, bitmap/Slug and bridge/C-binding
suites; interpreter-linked Python parity; and compile-only optional Vulkan
GPU tests. Browser and Vulkan execution are outside this macOS proof.

A [window-only capture](window.png) succeeded during the optional 15-second
observation. It contains only the controlled proof window, native traffic
lights and foreground button. The captured backdrop is essentially uniform
dark gray and does not establish visible desktop sampling, blur, foreground
vibrancy or active/inactive appearance fidelity. Runtime observations report
visible=true and occlusion=0x2000, but active=false and key=false despite
the standalone host's activation request. No active-window visual acceptance
is inferred from the configured effect state. Native configuration and
window-only capture success are kept distinct from human visual acceptance.

No physical pointer/keyboard delivery, dragging across region boundaries,
traffic-light action, double-click preference, mouse live resize, Retina,
cross-display transition, physical Intel or older-macOS acceptance was
performed. General host attachment, production routing, GPU integration,
frame projection and custom-renderer translucency remain outside this slice.
The [G2–G5 design gates](../../design/native-windowing-676.md) remain open.
No commits, pushes, issue comments or public records were changed.

```sh
python3 examples/appkit-surface-probe/tools/validate_chrome.py
python3 examples/appkit-surface-probe/tools/validate_chrome.py --mode matrix
# --arm64-only explicitly omits Rosetta evidence when translation is unavailable.
# --host-toolchain requires a separate compatible --target-dir.
```
