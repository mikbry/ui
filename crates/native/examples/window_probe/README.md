# Native window/input probe (#676)

This standalone experiment exercises a narrow part of [ADR 0017](../../../../docs/architecture/0017-macos-native-windowing-and-input.md).
It adds no library API, dependency, feature switch, renderer or production
backend change. The implementation is shared by an example and a process-main-thread
integration test. Unsupported platforms report that no AppKit checks ran;
the example exits unsuccessfully rather than pretending to create a window.

```sh
cargo test --locked -p mikui-native --test macos_window_probe
cargo run --locked -p mikui-native --example window_probe
cargo run --locked -p mikui-native --example window_probe -- --interactive
```

The first two commands create three hidden windows, resize each to two exact
content sizes, measure view bounds, backing rectangles, content layout and
scale, then destroy them. They construct native key and pointer events and
assert press/repeat/release, Command/Shift modifiers, fractional point values,
foreign-window rejection and nil-event rejection at the snapshot decoder.
Synthetic events are decoded directly, not dispatched as physical input.

Interactive mode creates a visible fourth window and prints owned key/pointer
snapshots and changed metrics. Native events are copied before being sent to
AppKit once. The loop ends on close or after fifteen seconds between event
dispatches; synchronous native tracking can extend that deadline. It polls at
20 ms while idle solely for a bounded diagnostic run. Do not use this loop as
the proposed application's scheduler or embed it inside a host application.
It changes activation policy only in interactive mode and creates no delegate,
menu, custom content view or callback classes.

The probe deliberately reports native key codes and window-base pointer
coordinates, now including primary motion/drag and aggregate modifier snapshots.
The separate [owned input integration proof](../../../graphics/examples/appkit_input_probe/README.md)
reuses this decoder and window fixture to validate the existing host router,
including content-view coordinate conversion and synthetic focus/disposal.
Neither probe interprets text, implements text sessions or establishes general
queued-event provenance.
There is no GPU surface or raw handle lease. Hidden-window success does not
prove presentation, physical input, live resize, focus, IME, materials,
host attachment, generation fencing or render-before-view teardown.

## ABI and ownership inventory

Signatures were checked against public `NSWindow.h`, `NSView.h`, `NSEvent.h`,
`NSApplication.h`, `NSObjCRuntime.h` and Objective-C runtime headers in the
installed macOS SDK. All selectors below are fixed typed calls; no variadic
Objective-C call is made. The only supported macOS architectures here are
arm64 and x86_64.

| Messages | ABI |
| --- | --- |
| `alloc`, `sharedApplication`, `contentView`, `windowNumber`, `type`, `keyCode`, `modifierFlags`, `isARepeat`, `isVisible`, `backingScaleFactor` | No arguments; object pointer, signed/unsigned native word, `u16`, architecture-specific `BOOL`, or `f64` result as declared |
| `bounds`, `contentLayoutRect` | 32-byte `NSRect`: ordinary message send on arm64; `objc_msgSend_stret` with an explicit result pointer on Intel |
| `convertRectToBacking:` | `NSRect` argument and result; same architecture-specific result convention |
| `locationInWindow` | 16-byte `NSPoint`, ordinary message send on both architectures |
| `convertPoint:fromView:` | `NSPoint` and nullable object arguments; 16-byte `NSPoint` result via ordinary message send on both architectures |
| `isFlipped` | No arguments, architecture-specific `BOOL` result |
| `initWithContentRect:styleMask:backing:defer:` | `NSRect`, two unsigned native words, `BOOL`; retained object result |
| `setContentSize:` | 16-byte `NSSize` argument, void result |
| `setReleasedWhenClosed:`, `activateIgnoringOtherApps:` | `BOOL` argument, void result |
| `setActivationPolicy:` | Signed native word argument, `BOOL` result |
| `stringWithUTF8String:`, `setTitle:`, `orderOut:`, `makeKeyAndOrderFront:`, `sendEvent:` | Pointer argument; object or void result |
| `dateWithTimeIntervalSinceNow:` | `f64` argument, autoreleased object result |
| `nextEventMatchingMask:untilDate:inMode:dequeue:` | Unsigned native word, two object pointers, `BOOL`; nullable borrowed event result |
| Native key/mouse constructors | Exact signatures in `NSEvent.h`; key code is `u16`, mouse pressure is `f32`, timestamp is `f64`, event/window/click numbers are signed native words |
| `finishLaunching`, `updateWindows`, `close`, `release` | No arguments, void result |

`CGFloat` is `f64`; point/size/rectangle are `repr(C)`. `BOOL` is Rust `bool`
on arm64 and `i8` on Intel. The window owns the initializer's +1 and disables
release-on-close so user closing and Rust destruction cannot both release it.
Drop hides/closes/releases before its enclosing autorelease pool ends.
Nested pools drain each interactive turn. A main-thread capability containing
`PhantomData<Rc<()>>` prevents moving the window/pool to another thread.
No native pointer escapes this private module and no Rust callback crosses FFI.

This is partial G1 evidence and a precursor to G2, not completion of either
gate. See the [verification record](../../../../docs/design/native-windowing-676.md)
for the local results and remaining hardware work.

The optional [header-to-Rust FFI proof](../../tools/ffi/README.md) uses selected
signatures from this inventory to compare the installed SDK's aarch64 and
x86_64 ABI metadata. It runs independently and does not generate this probe's
implementation.

The separate [wake/idle diagnostic](../run_loop_probe/README.md) exercises
actual AppKit run/stop, blocked-loop wake, coalescing and owned callback
teardown. Its scheduling checks do not use this window probe's interactive
polling pump.
