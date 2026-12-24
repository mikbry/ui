# Application-state and re-render contract audit

Audited 2026-12-12 against main `e1b12fcf73aeeb42ed2cf15d53ad2d24796a36ff`
(also the remote main tip at audit start). This is design evidence, not an
implementation of [#272](https://github.com/mikbry/ui/issues/272).
No backend app, DOM renderer, or walker integration is changed.

## Disposition

Keep #272 open. It owns application-state projection, delivery to the UI
thread, and waking an idle backend. [#296](https://github.com/mikbry/ui/issues/296)
owns applying dynamic-tree operations to retained output, including unrelated
sibling reuse. Those contracts meet at a dirty tree, but neither substitutes
for the other. Do not mark #272's worker-thread acceptance complete because
a host manually receives a channel message and calls `update_frame`.

#272's 2026-11-17 WebGPU migration paragraph is superseded by
[ADR 0013](../architecture/0013-mkui-goal-and-three-backend-bar.md#web-rendering)
and the issue's 2026-11-30 comment: DOM is the default production web backend;
canvas is opt-in. The web acceptance needs DOM coverage, with canvas coverage
for applications that select it. No issue edits are made by this audit.

## Executable paths on this revision

| Layer | Existing path | Remaining contract gap |
| --- | --- | --- |
| Core state | `core/src/state.rs::ComponentState` is a `Clone + Send + Sync` marker for headless component state. Builders lower values into `AppTree`; e.g. `Text::lower_to_tree` moves its string into a node. | No application store, subscription, or automatic re-evaluation of captured state. Making a value thread-safe does not connect it to tree props. |
| Runtime | `AppTree::set_text`, `set_class`, typed prop setters, reorder and structural operations call `touch`, updating ancestor subtree revisions and dirty. `mark_dirty` instead also bumps the global epoch. | Neither operation wakes an event loop. `get_mut` returns a raw mutable node without tracking changes; direct edits require explicit invalidation. |
| Actions | `RuntimeCtx::mark_dirty` sets its own bit and emits `RequestRedraw`. `ActionRegistry::fire` and `AppTree::fire_action` return this context. Local callbacks are `Rc<RefCell<dyn FnMut(...)>>`; remote hooks also remain local. | Caller must consume and propagate the context. `emit(RequestRedraw)` alone does not set the dirty bit. An action changes captured state only as its code specifies; dirty does not project that state back into props. “Remote” means foreign-binding callback dispatch, not a worker queue. |
| Native WGPU, host driven | `WgpuApp::core()` exposes a local `Rc<RefCell<CoreMikui>>`. `update_frame()` checks dirty, walks through `WalkCache`, replaces scene/hit tests/layouts and clears dirty on successful walk. Walk failure leaves dirty for retry. | A host must arrange delivery, apply setters on the UI thread, call `update_frame`, and submit the scene. The return value proves a new CPU scene, not a presented GPU frame or idle-loop wake. |
| Native WGPU, owned loop | `high_level::Mikui::run` creates `EventLoop::new()`. `fire_action_id` propagates dirty and returns the redraw signal. Input handlers request redraw; `WindowEvent::RedrawRequested` checks dirty before painting. `about_to_wait` uses Wait/WaitUntil for input/animation scheduling. | No application update receiver, `EventLoopProxy` ingress, or user-event dispatch. Observing dirty *after* a redraw arrives does not schedule that redraw while idle. |
| Web DOM | `high_level::Mikui::run` builds `Rc<RefCell<AppTree>>`, calls `render_tree` once, appends the wrapper. `render.rs::fire_action` propagates dirty and returns whether a redraw was requested. Component-specific handlers update controls/panels (toggle, tabs, disclosures, etc.). Each mount owns its action tree (#305). | No general subscription from tree mutation/dirty to DOM reconciliation. Existing local component updates are real behavior, but an arbitrary post-mount `set_text`/reorder is not observed. Mounted callback ownership and disposal must be retained when #296 adds updates. |
| Web canvas, opt-in | `canvas::mount` exists. `CanvasApp::rebuild_and_render` builds and draws from its owned core on input, resize, theme and specific deferred clipboard callbacks; animation timers also render. `CanvasHandle` exposes theme and debug operations. | No general public tree-update ingress/subscription. `fire_action_id` drains and drops the context without propagating its dirty bit or redraw signal. Event-specific rebuilding can mask this, but does not implement application-state delivery. There is no dirty/clear-dirty protocol in this module. |
| Console | `Mikui::run` builds initial layout; a noninteractive tree renders once and returns. Interactive iterations render then block in `crossterm::event::read`. Actions/editing/paging/resize rebuild layout. `build_layout_pass` recreates layout/selectables and restores selection by persistent identity. `render` blanks the viewport and paints it again. | No worker ingress/wake, no dirty-driven rebuild/clear lifecycle, no retained line/cell patching. The issue's “full walk every iteration” description is stale: ordinary navigation can render without rebuilding. |

Paths in the table are relative to `crates/`. Source symbols, rather than
line numbers, are the reproduction anchors. Search them with `rg -n`.

Console already preserves more than #296's original description suggests:
`build_layout_pass` restores `Selectable::id()`, with same-scroll-area fallback
and index clamp when necessary. The existing
`reordering_sibling_scroll_areas_preserves_each_areas_own_page_and_focus` test
covers reorder identity. This is partial progress on #296's minimum cursor
criterion; the vectors are still rebuilt and terminal output still repainted.
WGPU's cache tests cover sibling reuse and reorder equivalence, not worker
delivery or event-loop waking.

## Reproduce the boundary without a display or GPU

The probe below uses public APIs only. It demonstrates:

1. A real worker can send data. The old WGPU scene remains unchanged until
   the host receives the message and projects it with a setter; the following
   `update_frame` updates CPU scene text, and a second call goes quiet.
2. A lowered button action changes captured application data and returns a
   dirty context, but neither action dispatch nor coarse invalidation updates
   the already-lowered text prop. Explicit projection does.
3. Signal-only emission and raw node mutation have distinct invalidation
   behavior. These are observations to settle in the contract, not assertions
   that future implementations must preserve these gaps.

Create an independent temporary Cargo package. Run from the repository root;
choose a writable `TMPDIR` if the system temporary directory is unavailable.
This command extracts the Rust block below from this document and does not
edit workspace integration files. Its own lockfile lives in the temporary
package, seeded from the repository lock to avoid resolving newer transitive
versions; use the repository's toolchain and a cached Cargo registry.

```bash
probe_dir=$(mktemp -d "${TMPDIR:-/tmp}/mikui-272-probe.XXXXXX")
python3 - "$PWD" "$probe_dir" <<'PY'
from pathlib import Path
import json, shutil, sys
repo, probe = map(Path, sys.argv[1:])
doc = repo / 'docs/design/2026-12-12-application-state-contract-audit.md'
source = doc.read_text().split('```rust\n', 1)[1].split('\n```', 1)[0]
(probe / 'tests').mkdir()
(probe / 'tests/contract.rs').write_text(source + '\n')
(probe / 'examples').mkdir()
(probe / 'examples/app_tree_send.rs').write_text(
    'fn require_send<T: Send>() {}\n'
    'fn main() { require_send::<mikui_runtime::AppTree>(); }\n')
manifest = '[package]\nname="mikui-272-probe"\nversion="0.0.0"\nedition="2021"\n'
manifest += '[workspace]\n[dependencies]\n'
for name in ['core', 'runtime', 'wgpu']:
    manifest += 'mikui-' + name + ' = { path = ' + json.dumps(str(repo / 'crates' / name)) + ' }\n'
(probe / 'Cargo.toml').write_text(manifest)
shutil.copyfile(repo / 'Cargo.lock', probe / 'Cargo.lock')
print(probe)
PY
cargo test --offline --manifest-path "$probe_dir/Cargo.toml" --test contract
# Expected failure: E0277, AppTree cannot be sent between threads.
cargo check --offline --manifest-path "$probe_dir/Cargo.toml" --example app_tree_send
```

```rust
use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc;

use mikui_core::components::{Button, Mikui, Text};
use mikui_runtime::{AppTree, NodeKind, RuntimeCtx, RuntimeSignal};
use mikui_graphics::app::WgpuApp;
use mikui_graphics::bridge::WgpuRendererRegistry;
use mikui_graphics::types::Primitive;

fn scene_has_text(app: &WgpuApp, expected: &str) -> bool {
    app.scene().primitives.iter().any(|primitive| {
        matches!(primitive, Primitive::Text(text) if text.content == expected)
    })
}

#[test]
fn worker_data_needs_host_receive_projection_and_frame_drive() {
    let core = Mikui::new().child(Text::new("pending"));
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    assert!(app.update_frame());
    assert!(scene_has_text(&app, "pending"));
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || sender.send(String::from("ready")).unwrap())
        .join()
        .unwrap();
    // Worker completion alone neither applies props nor dirties the tree.
    assert!(!app.update_frame());
    assert!(scene_has_text(&app, "pending"));
    let value = receiver.recv().unwrap();
    {
        let mut core = app.core().unwrap().borrow_mut();
        let id = core.tree().get(core.tree().root()).unwrap().children[0];
        assert!(core.tree_mut().set_text(id, &value));
    }
    assert!(app.update_frame());
    assert!(scene_has_text(&app, "ready"));
    assert!(!app.update_frame());
}

#[test]
fn action_dirty_does_not_re_evaluate_lowered_props() {
    let state = Rc::new(Cell::new(0));
    let captured = Rc::clone(&state);
    let core = Mikui::new()
        .child(Text::new(state.get().to_string()))
        .child(Button::new("increment").on_press(move || captured.set(captured.get() + 1)));
    let (mut tree, _) = core.into_parts();
    let children = tree.get(tree.root()).unwrap().children.clone();
    let action = match &tree.get(children[1]).unwrap().kind {
        NodeKind::Button(props) => props.on_press.unwrap(),
        _ => panic!("expected button"),
    };
    tree.clear_dirty();
    let ctx = tree.fire_action(action);
    assert_eq!(state.get(), 1);
    assert!(ctx.is_dirty());
    assert!(ctx.emitted().contains(&RuntimeSignal::RequestRedraw));
    assert!(!tree.is_dirty()); // Backend must propagate the returned context.
    tree.mark_dirty();
    assert!(matches!(&tree.get(children[0]).unwrap().kind,
        NodeKind::Text(props) if props.content == "0"));
    assert!(tree.set_text(children[0], &state.get().to_string()));
    assert!(matches!(&tree.get(children[0]).unwrap().kind,
        NodeKind::Text(props) if props.content == "1"));
}

#[test]
fn signal_only_and_raw_mutation_are_not_tracked_setters() {
    let mut ctx = RuntimeCtx::default();
    ctx.emit(RuntimeSignal::RequestRedraw);
    assert!(!ctx.is_dirty());
    assert_eq!(ctx.drain_emitted(), vec![RuntimeSignal::RequestRedraw]);
    let core = Mikui::new().child(Text::new("before"));
    let (mut tree, _) = core.into_parts();
    let id = tree.get(tree.root()).unwrap().children[0];
    tree.clear_dirty();
    let revision = tree.subtree_revision(id);
    if let NodeKind::Text(props) = &mut tree.get_mut(id).unwrap().kind {
        props.content = "after".into();
    }
    assert!(!tree.is_dirty());
    assert_eq!(tree.subtree_revision(id), revision);
    let epoch = tree.epoch();
    tree.mark_dirty();
    assert_eq!(tree.epoch(), epoch + 1);
    assert!(tree.is_dirty());
    let _: AppTree = tree;
}
```

`AppTree` being non-Send is intentional and should remain so. A worker sends
owned data, not a live tree, DOM object, action closure, or renderer. The
compile-failure probe must fail for that trait bound, not because a dependency
failed to build. These probes are not evidence of an actual backend wake or
GPU submission.

## Existing regression checks to rerun

Use the local preflight environment (stable toolchain, writable temporary and
target directories, bounded build jobs). Representative focused commands:

```bash
cargo test --locked -p mikui-graphics update_frame_
cargo test --locked -p mikui-graphics cached_walk_after_a_partial_reorder_reuses_the_rows_that_did_not_move
cargo test --locked -p mikui-console reordering_sibling_scroll_areas_preserves_each_areas_own_page_and_focus
cargo test --locked -p mikui-console activate_selected_routes_a_remote_action_through_the_installed_hook
```

Native workspace tests do not execute wasm-only DOM tests. Browser checks
such as `crates/web/tests/dispatch_scope.rs` and `disclosure_dom.rs` demonstrate
mount isolation and specific interaction updates, not general post-mount
reconciliation. `wasm-pack test --headless --chrome crates/web` is the DOM
suite's browser command. Canvas needs its webgpu feature and a browser adapter;
its module's pure helper tests are not a mounted-canvas acceptance test.

## Narrow implementation sequence

1. **Shared ingress, one isolated runtime module, after design agreement.**
   Keep `AppTree` and action storage UI-thread owned. Define a per-app sender
   of owned `Send` messages and an owner-thread receiver/reducer that gets
   `&mut AppTree`. Prefer application data plus a local reducer over a second
   list of every `set_*` operation. Define accepted-send ordering, bounded
   queue/backpressure, closed/disposed receiver errors, and stale NodeId
   generation handling. Publish the message before notifying; specify how a
   failed wake is surfaced or retried. Test enqueue during draining/re-arming,
   full/disconnected queues, two apps, teardown and stale handles. Do not
   invent a thread-safe tree or call local callbacks from the producer.
2. **Backend wake adapters, separately coordinated.** Native owned loop uses
   a winit user event/proxy; host embedding accepts a host wake hook and drains
   before `update_frame`. Console must multiplex worker delivery with terminal
   input and keep a subscribed text-only app alive; blocking `event::read`
   cannot be its only wait source. Browser main-thread async tasks schedule
   owner-thread delivery; actual Web Workers require a message bridge, not an
   assumption that native `std::thread` works in ordinary wasm. DOM/canvas
   mount ownership supplies disposal and prevents updates targeting another
   mount. Do this work with the app integration owners, outside this round.
3. **Common lifecycle and backend-specific output.** Drain/reduce to tracked
   setters, coalesce invalidation, schedule output once, acknowledge only
   successful processing, preserve pending changes on failure and arrange a
   retry without an input event. Specify `RequestRedraw` without dirty (e.g.
   repaint current scene) separately from reprojecting application data.
   Release tree borrows before callbacks/reentrant delivery. DOM's general
   post-mount path and console identity/output reuse coordinate with #296;
   selective patching need not block #272's initial full-render correctness.
4. **Close acceptance with actual delivery, not manual polling.** Start one
   real backend idle, complete background work, verify a changed tree and
   backend output with no synthetic key/mouse/resize or host polling loop;
   assert it goes idle again. Use deterministic barriers/channels and bounded
   timeouts, including send during drain and teardown. Add a mounted DOM
   post-mount text update and two-mount isolation check; canvas gets an opt-in
   equivalent. #296 additionally measures stable unrelated output identity
   and console line/cell reuse across keyed reorder.

The first runtime-only seam can land independently after its wake/error
semantics are agreed, but does not close #272 without at least one real
backend adapter and idle-wake acceptance. A generic signal-consumption helper
alone would leave projection, ingress and wake unresolved; no production
helper is added speculatively in this audit.

## Recorded validation and limits

On this revision, the local workspace preflight completed successfully:

- `cargo fmt --all -- --check`.
- Workspace `cargo clippy --all-targets --locked -- -D warnings`, plus
  WGPU's `--no-default-features` Clippy leg.
- Workspace `cargo doc --no-deps --locked` with `RUSTDOCFLAGS="-D warnings"`.
- Workspace `cargo test --locked` (including doc tests) and `cargo build --locked`.
  The three mutually exclusive backend showcase packages were excluded from
  aggregate commands and each tested and built separately, as required by
  Cargo feature unification. Their strict all-target Clippy checks also passed
  separately. The focused WGPU and console tests named above ran and passed
  within the workspace suite.
- The preflight's macOS aggregate excludes `mikui-py`; its default Clippy,
  test and build commands passed separately. Default Python test targets
  contain no enabled tests. The additional
  `cargo test --locked -p mikui-py --no-default-features --features parity-test,console`
  ran 27 enabled tests successfully with Homebrew Python: 21 parity, four
  interpreter smoke and two console-dispatch tests.
- All three embedded audit tests passed. The separate `AppTree: Send`
  example failed as intended with E0277 for local callback `Rc` storage and
  the non-Send remote hook, after dependencies compiled successfully.

Recoverable setup failures were retried using the local preflight's stable
toolchain, Command Line Tools SDK, writable temporary/target directories and
Git excludes override. Seeding the temporary probe with the workspace lock
resolved an offline fresh-resolution failure involving a yanked transitive
font-parser version. macOS `xcrun` still emitted temporary-cache warnings;
these did not fail compilation or the strict Clippy invocation.

On the host, eight tests passed in headless Chrome: seven in `disclosure_dom` and
one in `dispatch_scope`. They cover mounted disclosure behavior and action
dispatch isolation between mounts with colliding IDs. Reproduce with
`wasm-pack test --headless --chrome crates/web --test disclosure_dom --test dispatch_scope`.

This Apple Silicon macOS run used CPU scene generation in the audit probe;
it created neither a native window nor a GPU device. GPU acceptance tests
behind `gpu-tests` were not enabled (the repository's GPU harness expects a
Vulkan CPU/Lavapipe adapter). No physical GPU presentation, mounted WebGPU
canvas, Web Worker bridge, or real idle-loop worker wake was verified. The
last two are missing implementation/acceptance paths, not merely unavailable
hardware. The ordinary workspace's nine ignored tests remain ignored.
