# Opt-in WebGPU worker ingress

This independent consumer recipe advances public
[#272](https://github.com/mikbry/ui/issues/272) after the native idle wake in
[#737](https://github.com/mikbry/ui/pull/737) and DOM Worker bridge in
[#752](https://github.com/mikbry/ui/pull/752). Open `worker-canvas.html` with a
package built using `worker-webgpu`. DOM remains the default; neither the
ordinary DOM entry nor the `phone-webgpu` feature selects this recipe.

Each mount owns its `AppTree`, latest-value inbox, canvas surface, device,
renderer and action registry. `worker_ingress_model.rs` contains the exact
Rust decoder, inbox and generation-checked text projector used by both DOM
and canvas. The existing `worker-ingress.js` bridge and dedicated
`worker-ingress-worker.js` are reused; no shared-memory/threaded WASM build is
needed. Workers receive permits and return bounded, owned JSON snapshots.
The final title is `Worker: 48/48 (61c11b43)`.

The canvas consumer uses the public `walk_app_tree` and `EmbeddedRenderer`
with real WebGPU adapter/device negotiation. This is a fixed 480×144 bitmap
recipe with one Text and Button; it is not an extension of `canvas::mount`.
That existing mount has no update/disposal hook suitable for this lifetime.
Keeping ownership here avoids adding a generic API merely to prove this
feature, and leaves shared canvas focus, #601, Sheet #583 and #296's live
DOM reconciliation untouched. The only bridge additions are application
hooks for split take/draw and opt-in test interleaving; DOM keeps its ordinary
single drain and projection.

## Ordering, scheduling and teardown

The owner validates the complete bounded batch before publication. One
replaceable snapshot per mount coalesces progress, with a persistent
high-water mark rejecting stale/duplicate values. It is not a command queue.
The empty-to-pending transition schedules one mount-owned animation frame,
never a render directly in the message handler. A frame clears its token,
takes/re-arms the inbox, and projects through `AppTree::set_text` before
walking/submitting/presenting the new scene. Dirty is acknowledged only after
successful acquisition and submission, and the next Worker permit follows
that draw. The initial automatic one-second startup delay lets the probe
capture a genuinely idle scene; it is a single cancelled-on-dispose timer,
not a recurring poll. The Worker's 80 ms computation delay is unchanged.
There is no idle render loop or input/resize needed to flush progress.

The `rearm` case deliberately holds the first drain between projection and
draw, gives one permit, then resumes only when a **real trusted Worker
message** arrives. Rust borrows are released across this boundary. The fresh
snapshot requests a wake while the older drain is still in flight; the bridge
remembers that wake and schedules its next frame after the first draw. There
is at most one scheduled frame, one in-flight drain and one pending snapshot;
the test-only extra permit still bounds the producer backlog. Ordinary
synchronous owner callbacks cannot receive browser messages in their middle.

Startup, decode, scheduling, stale projection and draw/acquisition failures
are terminal: capture the state for diagnosis, cancel output and close the
mount rather than acknowledging undrawn state or silently accepting more
work. Surface loss/retry and device recovery are outside this recipe.
Explicit disposal and actual `pagehide` cancel startup/frame work, release a
held drain without drawing, remove/terminate Worker delivery, abort the
canvas listener scope, clear the inbox, invalidate tree nodes/actions,
destroy the owned device and detach the canvas. Disposal is idempotent.
Monotonic session IDs reject old receive/take/draw/state/pointer handles;
a restart gets a fresh ID. One mount's teardown cannot touch another tree.

The small canvas pointer adapter uses the existing `PointerState` hit testing
and its own action registry only for Record action. It adds no keyboard or
focus behavior. It is a recipe, not a complete canvas control/input host.

## Reproduction

Use Node 22+, Chrome/Chromium, rustup's WASM target and `wasm-bindgen` CLI
matching the workspace lockfile. From the repository root:

```sh
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="$PWD/target/issue-272"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
cargo test --locked -p web-recipe-smoke --lib worker_ingress_model::tests
node --test examples/web-recipe-smoke/test-worker-ingress.mjs
cargo build --locked -p web-recipe-smoke --target wasm32-unknown-unknown --features worker-webgpu
wasm-bindgen "$CARGO_TARGET_DIR/wasm32-unknown-unknown/debug/web_recipe_smoke.wasm" \
  --target web --out-dir "$CARGO_TARGET_DIR/worker-canvas-pkg"
node examples/web-recipe-smoke/check-worker-canvas.mjs
```

`WORKER_CANVAS_PKG` and `WORKER_CANVAS_OUT` override package/evidence directories.
`CHROME_BIN` overrides the executable; `CHROME_EXTRA_ARGS` passes optional
space-separated environment launch flags. No npm dependency is required.
The runner serves an allowlisted fixture/package over loopback, uses a fresh
Chrome profile per case, and fails on missing WebGPU or browser support.
It saves a running/pass/fail JSON report and canvas screenshots. Polling
only reads state; it never receives, drains, draws or grants Worker permits.

Six browser cases cover ordinary automatic ingress, a missing-drain negative
control, disposal with a frame pending, disposal during the held drain,
recycled title generations and real Worker delivery during drain/re-arm.
Both mounts must start with an idle submitted scene and no scheduled frame.
The positive checks require three messages/frames/projections, four total
draws, correct live Rust and submitted-scene titles, stale-tail rejection,
acknowledged dirty state and stable idle counters. Screenshot comparisons
require changed nonblank **canvas text pixels**; the negative control must
fail the same live-tree assertion and keep its initial visible canvas pixels.
Mount B must progress even when A is intentionally broken or disposed.

After automatic output, trusted CDP pointer input must activate the right
Rust Button despite colliding raw action IDs. Disposal, remount, stale API
handles, detached old canvases, explicit complete teardown and actual
navigation `pagehide` cleanup are checked. Normal navigation starts with
both mounts still live and observes zero mounts/canvases afterward through a
probe observer that persists a teardown snapshot before the old page context disappears. Unit tests additionally inject startup, scheduling, projection,
draw and Worker failures; these mocks are not Chrome/WebGPU evidence.

This scope proves one desktop Chrome consumer pipeline. It does not certify
other browsers, physical devices, display presentation latency, generalized
canvas subscriptions or Console ingress, and does not close #272.


## Recorded local validation (2026-12-12)

HeadlessChrome **159.0.8154.59** passed all six canvas cases on macOS Apple
Silicon using its bundled **SwiftShader CPU WebGPU adapter**, not a hardware
GPU. Rust reported `backend: BrowserWebGpu`, `device_type: Cpu`. This host's
initial headless hardware negotiation returned no adapter; no hardware
acceptance is claimed. The successful browser flags were:

```sh
export CHROME_EXTRA_ARGS='--no-sandbox --single-process --no-zygote --use-angle=swiftshader --use-webgpu-adapter=swiftshader --disable-features=BackForwardCache'
node examples/web-recipe-smoke/check-worker-canvas.mjs
```

Each ordinary positive mount reached the exact expected tree and submitted
scene title in three messages, frames and projections, with four total draws
including initial idle. Its text region had **776 changed pixels**, from 536
initial dark pixels to 1,072 final dark pixels. The no-drain mount retained
its idle tree/scene and pending result with **zero changed pixels**, while B
completed independently. The re-arm case observed a real second Worker
message with pending progress 32 while progress 16 was projected, dirty and
not yet drawn; it completed all three draws without a lost wake. Disposal
races produced no subsequent draw. Trusted pointer actions routed per tree,
old sessions remained rejected after remount, and navigation of two live
mounts recorded zero live mounts/canvases after pagehide. Initial and final
screenshots were visually inspected.

[The JSON report](../../target/issue-272/worker-canvas/report.json) records
browser/adapter identity, initial/delivered states, counters, pixel measures,
trusted events, restart and teardown. Captures are adjacent to that report.
The original DOM Worker probe passed its three cases with both the default
DOM package and the worker-feature package, including its no-canvas check.
All seven Node adapter failure/lifetime tests and five shared Rust reducer
tests passed.

Locked workspace tests, build and strict all-target Clippy passed. The three
backend-pinned showcases were tested, built and linted separately. The
package-aware feature tests passed, including compatible crates' all-feature
legs, separate bridge/C backends, WGPU default/bitmap paths, atoms Slug/bitmap
variants and Python interpreter parity. The Vulkan-specific GPU acceptance
feature compiled with `--no-run`; it was not claimed as an executed hardware
test. Strict WASM Clippy passed for the fixture's default, `worker-webgpu`,
`phone-webgpu` and combined features, plus WebGPU libraries. Both WASM packages
built and strict workspace rustdoc passed. Formatting, JS syntax and diff
whitespace checks passed. All Cargo work used one dedicated
`target/issue-272`, jobs 2, no debug information and no incremental compilation.
Detailed command results/logs are under `target/issue-272/evidence/`.
