# Console worker-to-owner delivery (#272)

This isolated application recipe follows native [#737](https://github.com/mikbry/ui/pull/737),
DOM [#752](https://github.com/mikbry/ui/pull/752), and opt-in WebGPU canvas
[#768](https://github.com/mikbry/ui/pull/768). DOM remains the default browser
backend. This adds no application-store API or production/browser behavior.

## Owner adapter

`crates/console/examples/worker_ingress.rs` uses existing public hooks:
`Mikui::into_parts`, `AppTree::set_text`, `walk_tree_with_width`,
`RetainedPresenter::present`, and `ConsoleRenderer` terminal setup/restoration.
It supports this recipe's plain body Text and spacer rows. A text-only tree
stays alive until the producer disconnects or the owner exits. The ordinary
`Mikui::run` and `run_retained` loops are unchanged.

A background `std::thread` computes three progress batches. A mount owns one
mailbox and one local tree. Neither the tree, its NodeIds, its callbacks, nor
its presenter crosses the thread boundary. The owner blocks in `recv()` on
worker/input/disconnect/shutdown notifications, applies an owned snapshot with
a tracked setter, walks the tree, and presents the resulting terminal rows.
No timer or dirty-bit scan drives owner output.

The terminal-input thread uses a 25 ms `event::poll` timeout solely to bound
shutdown latency. A timeout does not send an event, inspect progress, or draw.
A resize presents existing owner state and never drains a worker slot. A
one-shot watchdog only stops the verification run; it never applies or draws.
Each worker batch starts after the preceding batch's output acknowledgement,
then delays 120 ms so the owner can return to a blocking receive. The report
counts worker receives blocked for at least 50 ms separately from other
worker notifications. An interactive `q`/Esc can also stop the example.

## Delivery and output contract

- **Acceptance and ordering:** publishers serialize publication, notification,
  take, and disposal with one mailbox mutex. Progress sequence numbers are
  application versions, not channel arrival order. Only a strictly newer
  version replaces the single pending snapshot; duplicates and older versions
  are successful no-ops. High-water ordering survives taking a snapshot.
- **Coalescing:** pending progress is bounded to one snapshot per mount. An
  empty-to-pending transition queues one wake. Superseded intermediate versions
  are intentionally omitted. This is unsuitable for ordered commands that must
  all execute. The host notification channel carries wakes and input, not
  unbounded copies of progress payloads.
- **Re-arm:** taking the snapshot empties the slot under the same mutex before
  projection or output. A publication during either operation schedules another
  wake. Acknowledging an earlier snapshot never clears a newer pending one.
- **Acknowledgement:** accepted publication and a dirty tree are not output
  success. The owner retains an in-flight snapshot and dirty tree across write
  or flush failure, and acknowledges only after `present` succeeds. This means
  successful submission to the terminal sink, not proof of physical display.
  Acknowledgement is a monotonic state frontier: version N covers older
  superseded progress. The recipe retries output twice immediately, without
  needing a key, resize, or another publication, then closes on persistent
  failure. A zero viewport is not acknowledged.
- **Wake failure:** failed notification closes and clears the slot, returns
  `Closed`, and releases acknowledgement waiters. Wake callbacks only enqueue;
  they must not re-enter mailbox or UI code while the mutex is held.
- **Disconnect/drop:** final publisher drop queues a disconnect notification.
  The owner can drain accepted pending state before leaving. Owner drop closes
  the slot, clears pending state, releases blocked acknowledgement waiters and
  rejects subsequent publications. Error/normal paths close the inbox before
  joining the worker, stop and join the input pump, cancel and join the
  watchdog, and attempt terminal restoration. The RAII guard also restores on
  unwinding. Cleanup errors propagate after all restoration steps are attempted.
- **Mount identity:** each sender is bound to its own mailbox; NodeIds remain
  local. Even identical raw NodeIds in two trees cannot route across mounts.
  A removed/recycled target is rejected by generation before output or ack.
  Dropping an old owner does not grant its producer access to another mount.

## Relationship to other backends

| Backend | Notification / owner adoption | Output boundary |
| --- | --- | --- |
| Native recipe (#737) | `EventLoopProxy` user event; owner applies tracked state and requests redraw | Scene/redraw and return to `Wait` are observed by that recipe; publication alone is not presentation. |
| DOM recipe (#752) | Web Worker message bridge; mount-local Rust reducer and DOM update | Mounted DOM observation; callbacks and disposal stay scoped to the mount. |
| Opt-in canvas recipe (#768) | Same worker/reducer with canvas owner drain and scheduled rendering | Actual canvas pixel change, with a disabled-drain control. |
| Console recipe (this change) | Blocking owner channel multiplexes worker and terminal input | Successful retained terminal write/flush, with a disabled-wake control and PTY screen/byte checks. |

These are application/backend-specific adapters, not one portable thread-safe
AppTree transport. In particular, native `std::thread` is not a browser Web
Worker, and successful wake is not an output acknowledgement. This recipe
advances Console adoption only; retained keyed reconciliation remains #296.
The picker code touched by #780 and all #583 Carousel sources are untouched.

## Reproduction and evidence

```sh
cargo test --locked -p mikui-console --example worker_ingress
cargo build --locked -p mikui-console --example worker_ingress
python3 crates/console/examples/worker_ingress/check_pty.py \
  "${CARGO_TARGET_DIR:-target}/debug/examples/worker_ingress"
```

The PTY harness never writes a key and sets its 80×24 viewport before launching
the child. It runs normal and `--no-wake` modes in separate sessions, feeds
stdout through a minimal terminal screen decoder, and keeps JSON diagnostics
on a separate stderr pipe. It measures the rendered screen before cleanup
clears it, plus initial/update byte counts. The normal case requires three
idle wakes, final tree/ack version 48, and `Worker: 48/48` in the terminal
frame. The control accepts/coalesces version 16 while its owner remains at
version 0: no worker receives, no update bytes, one initial draw, and the same
screen. Both cases require zero keys/resizes, clean tree state, restored
termios/cursor, all three threads joined, closed/empty mailbox, and no remaining
publishers. Counts of non-idle wakes/draws may vary with burst scheduling.

Nine Rust tests cover a real producer burst (48 versions, one
pending wake), unchanged sibling revision and zero-byte repeated frame,
publication during output, stale versions/targets, colliding mount NodeIds,
partial write/flush/zero-viewport failure without acknowledgement, retry,
failed wake, final-producer disconnect, owner drop releasing a blocked worker,
and the suppressed-notification negative path. These are unit-level output
and lifecycle evidence, not a substitute for PTY acceptance.

### Local execution status

The focused Rust tests and strict Clippy passed. The host macOS PTY run used
zero keys and resizes. Normal delivery woke the idle owner three times,
applied and acknowledged version 48, and emitted 114 update bytes. The
suppressed-wake control left version 16 pending, applied and acknowledged
nothing, and emitted zero update bytes. Both runs restored the cursor and
termios, preserved the unrelated row, cleared pending state, and joined the
worker, input pump, and watchdog. The owner loop also ran with a background
producer and an in-memory terminal sink:

| Mode | Accepted / pending | Applied / acknowledged | Idle wakes / successful draws | Sink bytes |
| --- | --- | --- | --- | --- |
| Normal | 48 / empty | 48 / 48 | 3 / 4 | 123 initial + 114 updates = 237 |
| One injected update flush failure | 48 / empty | 48 / 48 | 3 / 4, one retry | 361 including the failed submission and full retry |
| Wake suppressed | 16 / 16 | 0 / 0 | 0 / 1 | 123 initial + 0 updates |

All three used zero keys and resizes. Normal completion observed final producer
disconnect and joined the worker. The suppressed-wake owner exited on a stop
notification without draining, then closed/cleared its mailbox and released
the blocked acknowledgement waiter; the worker joined and publisher count
returned to zero. A separate burst test sent all 48 versions from a real
thread before draining: exactly one wake, version 48 applied/acknowledged,
one changed row, no sibling revision change, and zero bytes for the next
unchanged frame. The table describes headless test counts. The captured
in-memory ANSI was also decoded
with the supplied PTY harness's screen decoder: normal and retry ended at
`Worker: 48/48`, while the control stayed at `Worker: 0/48`; all retained
`Unrelated sibling` on its original row.

To capture those headless bytes independently:

```sh
MIKUI_CONSOLE_WORKER_CAPTURE_DIR=/path/to/writable/evidence \
  cargo test --locked -p mikui-console --example worker_ingress \
  actual_blocking_owner_loop -- --nocapture
```

This produces `normal.ansi`, `retry.ansi`, and `no-wake.ansi`.

### Locked local validation

All 74 initial validation legs passed. After the final example-only changes,
workspace test/build/strict Clippy, formatting and diff checks passed again
(five additional executions). Workspace test/build/Clippy used `--all-targets`
and excluded only `console-showcase`, `web-showcase`, and `native-showcase`,
which were tested, built, and linted separately. `mikui-py` was included.

The matrix also passed workspace doctests and strict rustdoc; native showcase
bitmap mode; all-features tests for core/runtime/text/web/Console/vector2d/
vector2d-wgpu; WGPU all-features compile-only tests and bitmap test/build/Clippy;
C Console/web and all five bridge backend configurations; interpreter-linked
Python parity/Console tests, build and Clippy; gamepad feature tests/build/
Clippy; explicit Slug and bitmap atoms/text/vector showcase suites; host WGPU
Slug/bitmap game/resolution-probe suites; opt-in Bevy tests/build/Clippy; and
Wasm bitmap WGPU and opt-in WebGPU build/strict Clippy. Every Cargo
build/test/Clippy/doc invocation used `--locked`; Clippy used `-D warnings`.
GPU/display-gated tests were compiled where specified, not claimed executed.
No browser or native GUI acceptance was added to this Console change.

The shared gate was occupied, so validation used the permitted disjoint target
`native-targets/368e23c91b8a517b`, with stable Rust, two build jobs, dev/test
Debug=0 and incremental compilation disabled. Cargo's existing unused
`ratatui` workspace-manifest warning remains; all strict Clippy commands
exited successfully. Command manifests, per-leg logs and optional headless
ANSI captures are in the external local cache's
`issue-272-console-validation` directory. No lockfile, production renderer,
browser source, picker/reconciliation region, or Carousel source changed.
No commit, push, public state write, or private ref was made.
