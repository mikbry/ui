# AppKit surface attachment and resize probe (#676)

This standalone executable extends #747's real first frame in the same
thin-FFI surface fixture. A native host owns an AppKit window and its
content view. A scoped child is attached without replacing that content
view, either delegate, the application menu or activation policy. Only the
executable's initial launch selects a standalone activation policy. There
is no production backend, routing or shared renderer change.

```sh
cargo run --locked -p appkit-surface-probe -- --smoke
cargo run --locked -p appkit-surface-probe -- --interactive
cargo run --locked -p appkit-surface-probe -- --smoke --require-retina
cargo build --locked -p appkit-surface-probe --target x86_64-apple-darwin
cargo run --locked -p appkit-surface-probe --target x86_64-apple-darwin -- --smoke
```

Both modes create a visible window and require a usable macOS application
session and Metal adapter. The interactive run holds the initial, small and large
sizes for 1.5 seconds and the restored frame for five seconds per cycle;
the smoke run uses 100 ms holds. Clear colors alternate teal, blue and rose.
The optional Retina requirement fails when the measured backing scale is 1.
It enumerates the real screens and places the window on a Retina screen
when one is available; it never substitutes a synthetic backing scale.
Without it, logs report the actual scale and make no Retina claim.
GPU/runtime acceptance is explicitly invoked, outside ordinary workspace
tests. On other platforms the executable reports unsupported operation and
exits unsuccessfully; compilation there is not native runtime evidence.

Each of three attach/detach cycles keeps the **same surface, device and
queue** alive for the entire following sequence:

1. Present the initial 513 × 317 logical frame.
2. Ask the host NSWindow for 161 × 97, then 901 × 557 content sizes.
3. Perform twelve alternating small/large native changes without a timed
   observation pause between frames. Each GPU submission still completes
   within a five-second wait limit before the next change.
4. Apply 25 native changes before the next GPU turn, then configure/present
   once from the latest observed 641 × 389 logical bounds.
5. Restore 513 × 317 and present a final current-size frame.

`setContentSize:` requests are private to the standalone host. AppKit's
width/height autoresizing mask makes the child follow the host content
bounds. The WGPU path receives **no requested dimensions**: before every
acquire it reads actual `NSView::bounds`, `convertRectToBacking:` and the
window's `backingScaleFactor` on the process main thread. It configures
only when the observed backing extent or scale changes, and checks
`CAMetalLayer::drawableSize`, `contentsScale` and the acquired texture extent
against that configuration, both before and after submission/presentation.
The scripted nonzero stages require exactly 17 configurations and 17
completed frames per attachment; failures are explicit, without retries
that could conceal stale sizes or unavailable drawables.

The bounded final observation period also draws when measured metrics
change, and logs actual `NSView::inLiveResize`. Scripted `setContentSize:`
changes do not establish mouse-driven live-resize start/end callbacks or
tracking-mode coverage. A zero backing extent skips configure/acquire/
present; the fixture does not force a zero-sized native window. Surface
loss, minimize/restore, display transitions and zero-size restoration
remain separate acceptance work. Visual inspection is needed to establish
absence of stretched frames/flicker; completion logs alone cannot do so.

The surface borrows the child lease through a private, non-`Send`, non-`Sync`
adapter. No static lifetime is fabricated. A +1 child NSView is inserted
under the host content view and supplies a root CAMetalLayer. The view
retains that layer. Each texture/view ends within its frame call, before
any reconfiguration. Surface, queue and device are released before child
removal/release; the child borrows the host, which borrows the main-thread
capability. The host window is closed/released last. Ownership checks run
before and after frames, throughout the coalesced burst, after GPU teardown,
after detach and after another native event turn. They verify the original
content/delegate/menu/policy identities, exact ordered child pointers, child
parent/window/layer identity, and child-frame/host-bounds equality.

`src/appkit.rs` is a private, standard-library-only FFI module. The raw
handle adapter and WGPU calls live in `src/main.rs`. The executable does
not depend on the shared renderer. Its complete Metal dependency graph
still includes renderer-side Objective-C bindings; this is not a claim
that WGPU's Metal implementation has no such dependencies. The native
window/input library's dependency graph is unchanged and contains no
`objc2` dependency.

The selector inventory follows the installed public NSApplication,
NSWindow, NSScreen, NSView, NSDate, NSArray, NSObject, CALayer and CAMetalLayer
SDK headers. Added sends are `setContentSize:`/`setContentMinSize:` (void,
NSSize argument), `setAutoresizingMask:` (void, NSUInteger), `frame`
(NSRect), `superview` (object) and `inLiveResize` (BOOL). Objective-C BOOL is
`bool` on arm64 and `i8` on Intel; NSInteger/NSUInteger are `isize`/`usize`,
CGFloat is `f64`. NSRect returns use `objc_msgSend_stret` on x86_64; NSSize
arguments and the 16-byte CGSize return (`drawableSize`) use ordinary
message dispatch. No custom native callbacks or Rust unwinds across
callback boundaries are introduced.

This is bounded standalone resize/reconfiguration evidence, with no
wake/idle scheduler, arbitrary external host-loop, input/text or production
promotion claim. Actual Retina backing, physical Intel hardware and older
macOS require their own runs. Intel-architecture execution under Rosetta
must be reported separately from physical Intel hardware. See the
[resize verification record](../../docs/reports/appkit-resize-676/README.md)
and [design gates](../../docs/design/native-windowing-676.md).
