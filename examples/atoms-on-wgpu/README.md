# Atoms on wgpu

`cargo run -p atoms-on-wgpu` opens the existing badge/status icon fixture. Its
builder and screenshot consumers are unchanged.

The opt-in worker recipe for [#272](https://github.com/mikbry/ui/issues/272)
after [#703](https://github.com/mikbry/ui/pull/703) runs in that same scene:

```sh
cargo run --locked -p atoms-on-wgpu --bin worker-ingress
```

Leave the window alone: a background thread advances a fixed seed in three
batches, replacing the heading through 16/48, 32/48 and 48/48. The final
heading is `Worker: 48/48 (5b9a55d53a6f4e96)`. Close the window to exit.
This recipe uses bitmap text; the default example's `slug` font selection
and existing screenshot fixture remain separate.

`worker.rs` owns this application's snapshot, reducer, and mailbox. A worker
sends only owned data. The tree, generation-bearing title NodeId, local
callbacks, and WgpuApp stay on the owner thread. The inbox holds at most one
pending snapshot and discards superseded progress; it is unsuitable for
commands that must all execute. A high-water mark rejects late/duplicate
results even after a drain. Independent applications have independent slots.

Publication precedes the `EventLoopProxy` wake. Taking the slot re-arms it
under the same mutex, then releases the lock before projecting state. A send
during projection therefore queues another wake. A failed wake closes and
clears the mailbox and returns an error; disposal also rejects future sends.
There is no silent acceptance requiring a future input event to recover.

The user-event handler drains once and calls the tracked text setter.
`WgpuApp::request_redraw` coalesces owner-thread repaint requests through
the existing `about_to_wait` pump. It does **not** wake an idle loop itself;
the proxy does that. `RedrawRequested` rebuilds dirty output before the normal
renderer call. Delivery has no polling loop or periodic backend timer.
The example's 150 ms sleeps simulate worker latency, not UI polling.

Displayless regression checks:

```sh
cargo test --locked -p atoms-on-wgpu --lib worker::tests
cargo test --locked -p mikui-graphics about_to_wait_consumes_the_redraw_requested_flag
```

A separate main-thread test requires a real native display and GPU adapter:

```sh
cargo test --locked -p atoms-on-wgpu --features worker-wake-test --test worker_wake
```

It runs the same recipe, starts each batch after the preceding redraw,
observes winit `WaitCancelled` without a timer deadline on worker delivery,
and checks the fresh title in the tree and backend scene after the redraw
callback. It exits after the final clean `ControlFlow::Wait`. A 15-second
failure watchdog bounds missing delivery; it does not drive progress. It
does not inject key, mouse, or resize events. `HEADLESS` does not bypass this
test. Passing proves real proxy delivery and backend redraw scheduling;
it does not assert compositor presentation or pixel output.

This is one native example integration, not a shared application store or
an implementation of all of #272. DOM remains the default production web
backend under [ADR 0013](../../docs/architecture/0013-mkui-goal-and-three-backend-bar.md).
DOM/canvas delivery and reconciliation, console ingress, ordered command
queues, and renderer-error retry policy remain separate work.
