# AppKit wake/idle diagnostic (#676, after #710)

This contained standalone proof uses the real `NSApplication::run` loop.
It adds no production API, dependency, renderer or window backend change.
The example and integration test share one private implementation. The test
uses `harness = false` so initialization, callbacks and teardown run on the
process main thread, including on x86_64.

```sh
cargo test --locked -p mikui-native --test macos_run_loop_probe
cargo run --locked -p mikui-native --example run_loop_probe
cargo test --locked -p mikui-native --target x86_64-apple-darwin --test macos_run_loop_probe
```

Run the last command on physical Intel hardware or an Apple Silicon machine
with the Intel Rust target and Rosetta installed. Translated execution is
separate evidence from a physical Intel run. A usable macOS application
session is required; compilation alone cannot validate the runtime checks.
The non-macOS integration entry point explicitly reports that no checks ran;
the non-macOS example exits with failure.

Each of three rounds asserts these observations:

- 64 requests queued before entering `run` produce one source callback and
  deliver only generation 64. The queue signals only on a transition from
  empty to pending. A dirty generation represents replaceable work, not a
  command stream in which every intermediate value must execute.
- A before-wait observer and `CFRunLoopIsWaiting` establish that the main
  loop blocked. During a 100 ms worker-side idle interval, the work/source
  callback count stays unchanged. The main loop has no polling timer or
  deadline. Native observer activity is allowed; this is a bounded
  quiescence check, not a CPU/power benchmark or a claim that macOS never wakes.
- A worker signals a version-zero `CFRunLoopSource` and calls
  `CFRunLoopWakeUp`, delivering generation 65 from the blocked loop. The
  callback copies pending state under a mutex and releases it before calling
  the owned work closure, on the main thread under an autorelease pool.
- After the loop blocks again, a worker requests stop. The source callback
  calls `stop:` and posts an application-defined native event to release the
  blocking event fetch. The test observes `run` actually returning and one
  stop callback, then joins the worker. Setting a Rust flag alone cannot pass.
- Another callback is queued before teardown. Teardown closes the queue,
  removes and invalidates the observer/source, and rejects further work and
  stop requests even while a proxy survives. A bounded extra native turn
  produces no additional work. Both native context retains are balanced;
  after the last proxy drops, a weak state reference expires and the closure's
  owned capture is destroyed exactly once. Repeating the round checks that
  prior registrations do not contribute callbacks to the next run.

The worker has five-second waits and exits the diagnostic process with status
2 on a stalled phase, including a stop that does not return. These are
out-of-band test watchdogs, not main-loop scheduling. The 30 ms post-teardown
turn is a separate late-callback check. No nested AppKit run loop is started.

The registration is non-`Send`/non-`Sync` through a main-thread capability.
Only retained CoreFoundation loop/source references and synchronized Rust
state cross threads. Proxy submission and main-thread invalidation share a
mutex; after closing, a proxy cannot signal a removed source. Native context
retain/release callbacks own `Arc<State>` references, rather than borrowing a
stack address. All potentially panicking source/observer callback work is
caught before it can unwind through the C boundary; failures are reported
to the watchdog and checked after loop return. The work closure and its
destructor are private to this diagnostic.

The FFI follows installed public `CFRunLoop.h`, `NSApplication.h`, `NSEvent.h`
and Objective-C runtime declarations. CoreFoundation `Boolean` is `u8` on
both targets; Objective-C `BOOL` is `bool` on arm64 and `i8` on x86_64.
Context versions and order use `CFIndex` (`isize`), activities use
`CFOptionFlags` (`usize`), event subtype is `i16`, and native word event
fields use `usize`/`isize`. The event constructor takes a 16-byte `NSPoint`
and returns an object pointer; no large-structure return is involved.

This does not validate attached host loops, event-tracking/common modes,
deadlines/animation, physical input, Retina changes, IME, GPU presentation,
surface ownership or production close policy. It creates no window, replaces
no delegate/menu and changes no activation policy. See the
[verification record](../../../../docs/design/native-windowing-676.md) for
actual target results and remaining acceptance work.
