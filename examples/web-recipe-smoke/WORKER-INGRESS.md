# DOM worker ingress

This isolated consumer advances public [#272](https://github.com/mikbry/ui/issues/272)
after [#737's native owner wake](https://github.com/mikbry/ui/pull/737).
DOM remains the default production web backend under
[ADR 0013](../../docs/architecture/0013-mkui-goal-and-three-backend-bar.md).
There is no canvas, shared renderer change, new store API, stylesheet, font
selection, retained layout work or control implementation in this proof.

`worker-ingress.html` mounts two independent trees using public
`mikui_web::render::render_tree`. Each contains plain `Text` and an existing
`Button`. Each dedicated Web Worker advances a seeded checksum through three
batches of 16 results. Without any click, resize or keyboard event, each
title must become `Worker: 48/48 (61c11b43)` in both the live Rust tree and DOM.
The host's Dispose/Restart buttons exercise the lifetime of application A;
application B remains independent. Record action increments that section's
`data-clicks` through its own mounted Rust action registry.

## Delivery contract

`worker-ingress-worker.js` computes in an actual browser Worker. It receives
only a `next` permit and posts a JSON string containing at most 17 numeric
pairs (16 progress values plus a deliberately stale tail). It has no tree,
NodeId, action, callback, WASM address, shared memory or DOM reference.
Only one permit is outstanding per worker. Another permit is sent **after**
the preceding result reaches tree and DOM, bounding browser message backlog
as well as the owner's pending state. The worker's 80 ms timer simulates
computation latency; it never polls the UI.

`worker-ingress.js` is the browser owner adapter. A real `message` event
enters `worker_ingress_receive` in the main-thread WASM instance. The complete
batch is size/shape/range checked before publication. The application-owned
portable `Inbox` in `src/worker_ingress_model.rs` holds exactly one latest snapshot.
Its high-water mark rejects old and duplicate progress even after a drain.
It is for replaceable progress, not ordered commands or transactions.
Applications have separate slots, trees and monotonically allocated session
numbers. Session numbers stay on the main thread and are never pointers.

Publication precedes scheduling. The first accepted value requests a single
`requestAnimationFrame`; subsequent values replace its pending value. The
frame callback clears its scheduling token and takes the slot **before**
projection, re-arming delivery before UI work. A result arriving after take
therefore requests another frame. Browser owner callbacks run serially;
the portable queue's re-arm test models arrival during projection explicitly.
There is no host polling loop, recurring frame or backend timer. A hidden
tab can delay its animation frame: bounded latest state remains pending and
the worker receives no next permit until the tab resumes delivery.

The local projection calls the tracked, generation-checked `AppTree::set_text`,
reads back that tree value, and updates the **known plain-text DOM element**
created at mount. It acknowledges dirty state only after that output is
applied. This fixture owns that sole mutation path. Unrelated buttons and
their mounted callbacks retain identity. This is intentionally a narrow
application projection, not general post-mount DOM reconciliation or #296's
retained layout/identity contract. Rich text, arbitrary props, dynamic trees
and renderer retry are outside this recipe.

Worker startup/error, malformed delivery, scheduling or projection failure
is terminal and visible (`data-ingress="fail"` plus the adapter error report).
The host closes the session instead of silently accepting work with no wake.
Explicit disposal and `pagehide` cancel a pending frame, remove worker
handlers, terminate the worker and remove the Rust session. Rust disposal
closes/clears the queue, clears this fixture's known button `onclick` property
before dropping its Rust closure, calls the existing public
`dispose_windowed_collections` hook to release the ordinary render scope's
listeners, removes tree nodes/actions, then detaches the wrapper. Repeat
disposal is harmless. Late delivery to a removed session errors; a restart
gets a fresh session number. No producer callback can target the remounted
tree or another mount's registry.

## Reproduce

From the repository root, with Node 22+, Chrome/Chromium, Rust's WASM target,
`wasm-pack` and a `wasm-bindgen` CLI matching `Cargo.lock`:

```sh
cargo test --locked -p web-recipe-smoke --lib worker_ingress_model::tests
node --test examples/web-recipe-smoke/test-worker-ingress.mjs
wasm-pack build examples/web-recipe-smoke --target web --dev --no-opt --out-dir ../../target/worker-ingress-pkg --locked
node examples/web-recipe-smoke/check-worker-ingress.mjs
```

`CHROME_BIN` selects the executable; optional space-separated
`CHROME_EXTRA_ARGS` selects host-specific launch flags. The runner serves
only this fixture, its two JS modules and the generated JS/WASM package on
loopback, using a fresh browser profile per case. Missing browser/WASM,
delivery, trusted input or projection fails the run; there is no passing skip.
For manual exploration, instead build with `--out-dir pkg`, serve
`examples/web-recipe-smoke` over HTTP, and open `worker-ingress.html`.

The five Rust tests cover latest-value coalescing, high-water rejection,
publication during a drain, two independent inboxes, closed sends,
bounded/malformed batches and stale node generations. The seven Node adapter tests inject scheduling/projection/startup/worker
failures and disposal races, including canvas draw failure and held-drain
disposal. Those mocks are lifecycle checks, not browser integration evidence.

The Chrome runner verifies automatic **real worker → live Rust tree → DOM**
delivery before sending any input, exactly three messages/frames/projections
for 48 values, stale-tail rejection, clean idle state, stable button identity
and no canvas. CDP browser-dispatched pointer clicks must be trusted and route
to the correct mounted Rust action despite colliding raw action IDs. It then
checks disposal isolation, restart and late-session rejection. A synthetic
click on an old detached button is used only to verify inert cleanup.
A separate case disposes with a scheduled drain still pending and requires
no subsequent projection. The missing-drain negative control must fail the
same live-tree output assertion used by the normal case. Runner polling
only observes state; it never drains a queue or drives application progress.

JSON evidence (browser version, state, counters and trusted input log) and a
screenshot are written under `target/worker-ingress/`. This proves one
desktop Chromium DOM integration. It does not certify other browsers,
physical devices, compositor presentation, canvas or console ingress, or
close all of #272.

## Recorded local validation (2026-12-12)

The five Rust and five adapter tests passed. HeadlessChrome 159.0.8154.59
passed the worker delivery/trusted pointer routing, pending-disposal and
missing-drain cases. Both live trees and DOM outputs reached the expected
checksum in three projections, with empty queues, no scheduled frames and
acknowledged dirty state before input. The screenshot was visually inspected.

Locked workspace tests, build, strict all-target Clippy and strict rustdoc
passed, with the three backend-pinned showcases and Python tested/built/linted
separately. The package-aware feature matrix passed: compatible crates'
all-feature tests, bridge/C binding backends separately, WGPU default and
bitmap paths, atoms bitmap/Slug variants, Python interpreter parity and WASM
Clippy for this fixture (default and `phone-webgpu`) and WebGPU libraries.
WGPU's Vulkan-only GPU acceptance feature was compiled with `--no-run`.
The existing native `worker-wake-test` actually ran and observed three idle
wakes, fresh tree/scene output and return to `Wait`. Affected fixture checks
were repeated after the final cleanup fix. Formatting, JS syntax and diff
whitespace checks passed.

The existing complete WASM DOM suite also passed: **142 tests**, with two
existing doctests ignored. Host restrictions required the repository's
headless shell with `--single-process --no-zygote --no-sandbox`. ChromeDriver
was attached to a fresh browser for each test binary to avoid blocked
temporary-directory creation and reuse of a browser with no open tabs.
These are real browser Worker/DOM executions, under that desktop launch
configuration; the portability and presentation limits above still apply.


The [independent opt-in WebGPU consumer](WORKER-CANVAS.md) now reuses the
same Rust reducer and Worker bridge. The DOM path and its mounted plain-text
projection remain separate from that consumer's GPU resources and lifecycle.
