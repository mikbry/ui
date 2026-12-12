# AppKit surface attachment probe (#676)

This standalone executable advances the thin-FFI experiments from #710,
#718 and #730 with one bounded GPU slice. A native host owns an AppKit
window and its content view. A scoped child is attached without replacing
that content view, either delegate, the application menu or activation policy.
Only the executable's initial launch selects a standalone activation policy.
There is no production backend or shared renderer change.

```sh
cargo run --locked -p appkit-surface-probe -- --interactive --require-retina
cargo run --locked -p appkit-surface-probe -- --smoke --require-retina
cargo build --locked -p appkit-surface-probe --target x86_64-apple-darwin
cargo run --locked -p appkit-surface-probe --target x86_64-apple-darwin -- --smoke --require-retina
```

The interactive run holds each of three colors (teal, blue, rose) for five
seconds; the smoke run holds each for 100 ms. Both create a visible window
and require a usable macOS application session and Metal adapter. The
optional Retina requirement fails when the measured backing scale is 1.
It enumerates the real screens and places the window on a Retina screen
when one is available; it never substitutes a synthetic backing scale.
Without it, logs report the actual scale and make no Retina claim.
GPU/runtime acceptance is explicitly invoked, outside ordinary workspace
tests. On other platforms the executable reports unsupported operation and
exits unsuccessfully; compilation there is not native runtime evidence.

Each attachment checks actual `NSView::bounds`, `convertRectToBacking:`
and the window's `backingScaleFactor` before configuring the surface. It
compares these dimensions with `CAMetalLayer::drawableSize`, `contentsScale`
and the acquired texture extent, clears one opaque frame, submits and presents
once, then waits for that submission with a five-second GPU wait limit.
It rechecks metrics immediately afterward. A visible clear color is the
visual acceptance witness; submission and completion logs alone do not
prove that a frame was visible to an operator.

The surface borrows the child lease through a private, non-`Send`, non-`Sync`
adapter. No static lifetime is fabricated. A +1 child NSView is inserted
under the retained host content view and supplies a root CAMetalLayer.
The view retains that layer. The surface and its presentation resources
are released before removing/releasing the child; the child borrows the
host, which borrows the main-thread capability. The host window is closed
and released last. An acquired texture and texture view end before the
surface. Three complete attach/detach cycles assert that the host content
pointer, child count, window/application delegates, menu and activation
policy match their original values after each detach.

`src/appkit.rs` is a private, standard-library-only FFI module. The raw
handle adapter and WGPU calls live in `src/main.rs`. The executable does
not depend on the shared renderer. Its complete Metal dependency graph
still includes renderer-side Objective-C bindings; this is not a claim
that WGPU's Metal implementation has no such dependencies. The native
window/input library's dependency graph is unchanged.

The FFI selector inventory follows the installed public NSApplication,
NSWindow, NSScreen, NSView, NSDate, NSArray, NSObject, CALayer and CAMetalLayer SDK
headers. Objective-C BOOL is `bool` on arm64 and `i8` on Intel;
NSInteger/NSUInteger are `isize`/`usize`, CGFloat is `f64`. NSRect returns
(`bounds`, `convertRectToBacking:`) use `objc_msgSend_stret` on x86_64.
The 16-byte CGSize return (`drawableSize`) uses ordinary message dispatch.
Object allocation ownership and each explicit retain by AppKit are balanced
by child detach, object release and per-turn autorelease pools. There are
no custom native callbacks or Rust unwinds across callback boundaries.

This is a fixed-size first-frame proof. Its bounded event pump dispatches
native events but is not a wake/idle scheduler proof. Resize/redraw,
display transitions, minimize/restore, arbitrary external host loops,
native input/text, materials and production promotion remain separate
acceptance work. Intel-architecture execution under Rosetta must be
reported separately from physical Intel hardware. See the
[verification record](../../docs/design/native-windowing-676.md).
