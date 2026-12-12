# Owned AppKit input integration proof (#676, after #755)

This example and main-thread integration test reuse the existing
[window probe's decoder and owned window](../../../native/examples/window_probe/README.md).
They connect its snapshots to the existing typed `InputRouter` methods in
an isolated fixture. There is no production adapter, renderer, dependency,
feature or portable-input API change.

```sh
CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 \
  CARGO_PROFILE_TEST_DEBUG=0 cargo test --locked -p mikui-wgpu \
  --test macos_appkit_input_probe
CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 \
  cargo run --locked -p mikui-wgpu --example appkit_input_probe
```

Each run creates three hidden owned windows and uses autoreleased native
`NSEvent` constructors. Events are copied through the same decoder as the
window probe. Nothing posts events, moves the physical pointer, sends keys,
activates a window, changes display settings or dispatches the event queue.
Focus loss and disposal are explicitly synthetic state transitions.
The unsupported-platform example exits unsuccessfully; the integration test
prints that no AppKit checks ran.

The bounded proof covers:

- Primary-button click, fractional pointer position, drag capture outside
  a hit, outside misses and release after focus-loss cancellation. Window-base
  points convert through the actual content view with `convertPoint:fromView:`;
  `isFlipped` and view bounds establish top-left logical coordinates. Actual
  window scale converts to the physical coordinates the router expects.
- Physical A/W press, repeat and release ownership across text-focus changes.
  Escape and Tab use existing `RouterKey` variants; other native `u16` codes
  retain distinct physical identities in `RouterKey::Other`. Character strings
  in the native constructors are deliberately irrelevant to routing.
- Aggregate Shift state from `flagsChanged` and event snapshots, forward and
  backward Tab traversal, repeat stability, and Escape press/repeat/release
  after a modal closes. Command flags survive snapshot decoding; this fixture
  calls no text-editing API. The router consumes only the Shift bit.
- Normal focus-loss semantics: cancel pointer arming/capture while preserving
  existing key ownership and text-focus behavior. No production semantics are
  changed to make the experiment pass.
- Explicit, idempotent disposal while pointer/key state is held. Disposal
  cancels then drops the entire router before window destruction. Queued owned
  snapshots are rejected, and disposed routers remain inert across subsequent
  window lifetimes. Foreign-window and nil events are rejected at the decoder.

Pointer and focus results are compared with `InputRouter::route` receiving
normal host `WindowEvent`s. Keyboard results are compared with
`router_key_from_winit(PhysicalKey)` plus `route_keyboard`; the test does not
fabricate a `KeyEvent` with private platform fields. Assertions also specify
the required consumed/ignored verdict, clicked node, arm, hover and Tab target,
so agreement between two adapters alone cannot count as success.

The FFI stays handwritten and standard-library-only in the shared native
probe. New calls are the fixed signature `Point(Id, Sel, Point, Id)` for
`convertPoint:fromView:` and the existing architecture-specific `BOOL` return
for `isFlipped`. A point is 16 bytes with ordinary message return on both
macOS architectures; Intel rectangle-return helpers remain unchanged.
No callbacks or Objective-C classes are added.

This is native-object decoding plus synthetic router integration evidence.
It does not prove physical OS input delivery, actual focus notifications,
first-responder behavior, Retina/cross-display input, attached host loops,
text sessions, IME, global queued-event generation fencing or presentation.
Snapshots stay with one fixture attachment and are never transferred into
a replacement router. The WGPU test host already depends on winit/WGPU;
its dependency graph is not a dependency-free windowing claim. The native
window fixture itself still has no external dependency.

See the [verification record](../../../../docs/reports/appkit-input-676/README.md)
for architecture execution, ABI, workspace results and blocked physical and
Retina acceptance. #676 and its remaining gates stay open.
