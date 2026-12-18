# Native windowing/input design and verification gates (#676)

The controlled [chrome/materials follow-up after #797](../reports/appkit-chrome-676/README.md)
adds normal/full-size geometry, native control hit tests, explicit drag
boundaries, checked native effects/fallback and owned/borrowed teardown
evidence in the existing standalone probe. Its scale-1 and translated Intel
checks do not complete the hardware/visual gates below. It does not change
production routing, accessibility frame projection or renderer backdrop work.

Proposed 2026-12-12, based on `d5da9e85`; accompanies
[ADR 0017](../architecture/0017-macos-native-windowing-and-input.md).
Names below describe a contract to review, not implemented Rust APIs.
This document uses public upstream sources and this checkout only.

The [host-owned view attachment follow-up after #802](../reports/appkit-attachment-676/README.md)
reuses that probe's owned host, text receiver and scoped Metal adapter. It
adds typed borrowed target lifetimes, A → B → A replacement, immutable session
generations and reversible nested-view teardown. This is diagnostic evidence;
arbitrary external host-loop and production adoption gates remain open.

## Local evidence and boundaries

| Evidence in this checkout | Design implication |
| --- | --- |
| [`native/src/macos.rs`](../../crates/native/src/macos.rs): typed message sends, architecture-specific `BOOL`, autorelease scopes, main-thread assertions, shared menu target and action queue | Reuse conventions after audit; generic send helpers alone do not prove struct-return ABI correctness |
| [`native/src/lib.rs`](../../crates/native/src/lib.rs): host menu installation timing, tray handle cleanup, non-macOS no-ops | Preserve #555 integration; host controls process-wide menus; window creation must report unsupported operation rather than succeed as a no-op |
| [`wgpu/src/app.rs`](../../crates/graphics/src/app.rs): `ApplicationHandler`, logical viewport conversion, current-size sync before draw, resize pump, embedded-titlebar attributes, Command modifier suppression | Keep existing shell intact during prototype; replay #93/#97/#99/#101/#329 behavior before migration |
| [`wgpu/src/render/mod.rs`](../../crates/graphics/src/render/mod.rs): `Arc<Window>`, `Surface<'static>`, Metal `presentsWithTransaction` hook | Current renderer is coupled to winit; split surface hosting only after lifetime/presentation prototype proves the replacement |
| [`wgpu/src/render/embedded.rs`](../../crates/graphics/src/render/embedded.rs), [ADR 0012](../architecture/0012-host-owned-gpu-embedding.md) | Reuse borrowed-device/encoder rendering in a prototype, with surface management outside it |
| [`wgpu/src/input_router.rs`](../../crates/graphics/src/input_router.rs), [ADR 0011](../architecture/0011-input-routing-contract.md) | Preserve `Routed`, press/repeat/release ownership, gesture capture, modal priority and focus-loss cancellation when adapting native events |
| [`core/src/headless/text_edit.rs`](../../crates/core/src/headless/text_edit.rs), [`textarea.rs`](../../crates/core/src/headless/textarea.rs) | Existing UTF-8 edit/preedit models are reusable; they do not establish native session provenance |
| [`macos_embedded_titlebar.rs`](../../crates/graphics/tests/macos_embedded_titlebar.rs) | Existing structural test verifies native buttons/content layout on arm64; Intel takes a no-op path, so its successful exit is not Intel evidence |
| [`appkit-surface-probe --text-smoke`](../../examples/appkit-surface-probe/README.md) | Bounded handwritten NSTextInputClient callbacks, immutable native session receivers, UTF-16/UTF-8 conversion, synthetic responder/commit/cancel/teardown and single-caret screen geometry; does not establish physical IME or production integration |

At this revision the standalone shell has no `WindowEvent::Ime` dispatch;
the headless edit model must not be mistaken for completed native IME wiring.
Reconcile with ongoing AppKit/IME changes before implementing this proposal.

## Interface and ownership

Proposed `mikui-core::input` vocabulary: `NativeInput`, `TextSessionId`,
`TextBatch`, and existing `Routed`. Include window generation, physical
key, logical key, modifiers, repeat/synthetic flags, pointer identity,
logical position, wheel units and phase. Avoid winit types in this contract.
An event envelope carries window identity and sequence; text additionally
carries session identity assigned at the native ingress point.

Proposed native interface:

```text
NativeApplication::standalone(main_thread, policy) -> Result<Application>
NativeApplication::attach(main_thread, host_registration) -> Result<Attachment>
Application/Attachment::create_window(WindowConfig) -> Result<OwnedWindow>
Attachment::attach_view(host_view_lease, options) -> Result<AttachedView>
Window::metrics() -> WindowMetrics { logical_size, physical_size, scale,
                                    content_insets, generation }
Window::set_chrome(Chrome) -> Result<AppliedChrome>
Window::set_material(MaterialRequest) -> Result<AppliedMaterial>
Window::begin_text(owner, snapshot, caret_rect) -> Result<TextSession>
TextSession::update(snapshot, caret_rect) / finish(Commit | Cancel)
Window::request_redraw() / request_close()
HostRegistration::dispatch(event) -> Routed
SurfaceLease::with_raw_handles(...)  // separate raw-window-handle adapter
```

These are platform facilities, not a component API: put implementations
and configuration in `mikui-native`, without WGPU dependencies. Keep a
small raw-window-handle adapter for GPU consumers. `mikui-graphics` consumes
metrics/redraw and leases, and owns GPU configuration and present work.

Use a non-`Send`, non-`Sync` main-thread capability for application,
window, view, menu and session mutation/destruction. A thread-safe wake
proxy may enqueue commands identified by window generation; it exposes no
AppKit pointers. Register Objective-C classes once with namespaced names.
Own delegates explicitly (AppKit delegate references need not retain them).
Use per-turn autorelease pools, typed selector signatures and checked nil
results. Prevent Rust unwinding through Objective-C callbacks; queue owned
events and release native borrows before calling application code.

Standalone mode owns launch policy, delegate, event-loop run/stop and
last-window behavior. Closing the last window need not quit a tray app.
Attached mode borrows the existing application/loop, never starts a second
loop, changes activation policy, or replaces the application's delegate or
menu implicitly. Host registration supplies wake/drain and termination
coordination. Do not equate winit's pump API with arbitrary host-loop safety.
Reuse #555 menu installation only at a host-agreed point after launch;
preserve explicit action polling and menu/quit ownership.

`OwnedWindow` owns its NSWindow, container/content view and delegates.
`AttachedView` owns only its inserted child/observers; the host retains
window, parent view and its delegate. Require a host lifetime lease plus
explicit detach before host destruction. Never swap a host content view
or delegate implicitly. A borrowed pointer alone is not a lifetime contract.
Raw AppKit handles identify the rendering child NSView, not its material
container; do not fabricate `'static` from them. Prove a safe retained
surface target or use a scoped unsafe adapter with a documented lease.

Close/detach order: mark closing and reject new commands; invalidate text
sessions/capture; unregister callbacks and stop new frames; release any
acquired frame and surface/presentation resources; then remove/release the
view, delegates and owned window on the main thread. A queued event for an
old window generation is discarded. Host rendering must acknowledge detach
before the lease ends. Hiding a window may precede final GPU teardown.

Audit arm64 and x86_64 `BOOL`, `NSInteger`, `CGFloat`, `NSRange`, `NSPoint`,
`NSSize`, `NSRect`, callback encodings, ownership and return conventions
against SDK headers. Intel large-struct returns may require
`objc_msgSend_stret`; never copy arm64 rectangle helpers unchanged.
Keep unsafe FFI private and narrowly typed, with no `objc2` dependency.

## Chrome, materials and rendering

`Chrome` controls full-size content, transparent/hidden titlebar, standard
traffic-light visibility, content insets and explicit drag regions. Preserve
#557's native close/minimize/zoom controls; custom button offsets are a
separately negotiated capability. Report measured content-layout insets
after titlebar/fullscreen/scale changes. Native controls and interactive UI
win hit-testing over drag regions; begin native dragging from the original
pointer-down event, including native double-click preferences.

`MaterialRequest` separates semantic material (for example sidebar/content),
behind-window vs in-window blending, and active-state policy. Return actual
applied capability/fallback, allowing an explicit opaque fallback or strict
unsupported error. Check class/selector and OS availability before using
new system effects; retain semantic requests rather than OS enum integers.
Use public AppKit APIs. Keep a stable rendering child alongside the visual
effect view and preserve its raw handle while changing materials.

[NSVisualEffectView](https://developer.apple.com/documentation/appkit/nsvisualeffectview)
provides native materials whose appearance depends on system settings.
It does not automatically make custom GPU content vibrant. Verify alpha,
layer opacity, view ordering, activation and Reduce Transparency; report
native backdrop material support separately from foreground vibrancy.
Reconcile #558/PR #657 before adding a competing material implementation.
Host-rendered GPU backdrop blur (#250) remains a render-pass concern; it
cannot promise sampling of the desktop behind a native window.

## Resize, scale and scheduling

Map AppKit live-resize start/end, resize, screen/backing-properties and
occlusion notifications into ordered metric generations. These hooks are
documented by [NSWindowDelegate](https://developer.apple.com/documentation/appkit/nswindowdelegate).
Take authoritative view/backing metrics before acquiring a drawable;
coalesce queued sizes to the newest generation, so deferred work cannot
overwrite newer dimensions. Compute layout from physical size / display
scale / user UI scale, applying each factor once. Regenerate hit tests,
caret geometry, attachments and surface configuration together.

Skip acquire/configure/present at zero size or while unavailable; recover
surface loss explicitly and request one fresh frame after restoration.
Create/configure and draw the first frame from actual metrics (#93/#97).
During live resize, coordinate AppKit transaction timing with the existing
Metal presentation policy. Preserve the current bounded resize bridge
until measurements justify replacing it with native lifecycle signals.
After resize ends, drain one final current-size frame and return to dirty
or deadline-driven wakeups. Caret/animation timers may wake when due;
an idle window must not enter an unbounded polling loop.

## Text sessions and input delivery

Implement the rendering/input view as an
[NSTextInputClient](https://developer.apple.com/documentation/appkit/nstextinputclient).
Support marked/selected ranges, marked-text update/unmark, insertion with
replacement range, attributed substring queries, point/index queries and
candidate rectangles. Convert caret/view coordinates through window to
screen points, accounting for flipped views, scrolling and display scale.
Refresh candidate geometry after layout, move and scale changes.

One session owns `(window generation, seat, focused node generation)`.
Create a new session when ownership changes, including A → none → A;
caret, content and selection updates within a session do not rotate it.
Keep the edit snapshot/revision with the session. Convert AppKit UTF-16
`NSRange` to checked UTF-8 boundaries and back; handle `NSNotFound`,
out-of-bounds ranges, surrogate pairs, combining marks and emoji without
panics. Replacement semantics must identify the snapshot they apply to.
Do not apply native document offsets to a later unrelated edit snapshot.

Marking/preedit updates are provisional. A native insert is a commit even
without previous preedit (Character Viewer and other commit-only input).
Empty preedit is not proof of cancellation or a new session. Explicit
finish-commit applies once to the old owner before transfer; blur, removal,
window deactivation/close and detach default to cancel. Invalidate the old
token before native discard/disable callbacks can reenter. A finish-commit
may accept synchronous completion for its old token while closing it;
queued late results must never be reassigned to the new owner.

Use AppKit key interpretation and command selectors without also inserting
the same raw key text. Preserve #329: Command-modified shortcut keys do
not insert text. Menu key equivalents and routed host shortcuts execute
once; key press/repeat/release ownership remains latched per ADR 0011.
While composing, let the input method interpret cancellation/navigation
before ordinary editing; distinguish composition cancellation from modal
Escape so one press does not accidentally dismiss both. Test this ordering
against existing modal/router behavior rather than replacing it speculatively.

### Wayland fence (required independently of macOS)

The pinned [0.30.13 handler](https://github.com/rust-windowing/winit/blob/v0.30.13/src/platform_impl/linux/wayland/seat/text_input/mod.rs)
matches `Done { .. }`, losing the serial. The checked
[beta.5 handler](https://github.com/rust-windowing/winit/blob/v0.31.0-beta.5/winit-wayland/src/seat/text_input/mod.rs)
does too. Neither window-level stream can distinguish a queued A commit
from fresh commit-only input to B. A router-only token added at delivery,
or a rule requiring preedit first, cannot solve that ambiguity.

Prototype a narrow Wayland backend patch/adapter where protocol events are
still available. Per text-input object/seat, track the commit request
counter and a bounded history mapping serials to enabled session epochs,
including disable tombstones. Associate each completed batch with that
history before queuing it. Deliver its token and ordered preedit/delete/
commit operations atomically; recheck the token when applying to the model.
On field ownership transfer within the same surface, issue committed
disable/enable transitions so the protocol history has a real epoch boundary;
changing only a router's focused node cannot establish that boundary.
Preserve history across queued batches; define wraparound and retirement
without comparing wrapping serials with plain integer ordering.

The [text-input-v3 protocol](https://wayland.app/protocols/text-input-unstable-v3#zwp_text_input_v3:event:done)
defines the serial as the compositor's known client commit count. It also
requires evaluating input for an older serial: serial inequality alone is
not a reason to drop text. Cursor/content commits keep the same session
mapping; only ownership/enable/disable boundaries change epochs. Follow
protocol batch order and state-update rules while rejecting application
edits belonging to a retired owner. Unknown provenance must not be
relabelled as current focus; document any recovery/reset limitation.
Real compositor traces must prove this model before claiming a fence.

The [opt-in Linux probe and trace](../../examples/wayland-ime-probe/README.md)
exercise this boundary on headless Sway with a separate scripted
input-method-v2 client. The probe resolves real text-input-v3 serials before
queueing and checks ownership again at the Mikui edit model. It records
the two transfer paths, a negative control, delayed same-session edits,
leave/reenter and atomic edits on two seats. The production winit path
still loses this provenance.

## Fallback and migration gates

Keep winit as the production compatibility adapter for Windows, X11 and
Wayland, plus an explicit macOS rollback while native remains experimental.
Unsupported native features return capabilities/errors; no silent fake
windows. Preserve existing winit-taking APIs and add adapters before
deprecation. Backend choice is fixed before creating a loop/window; do not
switch an active window after failure. Web/console contracts remain intact.
The legacy Wayland path remains usable but must not claim session-fence
conformance until its protocol adapter passes the proof.

| Gate | Required evidence before promotion | Current status |
| --- | --- | --- |
| G0: design review | Agree lifecycle, safe handle leases, session boundary and platform capability behavior; reconcile ongoing changes | Proposed here |
| G1: dependency/ABI | Standalone native window/input graph contains no `objc2` on arm64 and Intel; audited selector ledger and architecture tests | Existing menu/tray graph checked; new backend pending |
| G2: isolated prototype | Small opt-in WGPU window using this interface and borrowed-device renderer; owned-loop and host-loop modes; explicit teardown | Partial: standalone first-frame/surface lease proof; bounded resize fixture below awaits visible native execution; host-loop and renderer embedding pending |
| G3: physical macOS | Matrix below on unlocked Apple Silicon and Intel hardware, oldest supported deployment OS and current OS | Pending |
| G4: session fence | Deterministic queued-batch tests plus real Wayland compositor/input-method trace | [Isolated Sway proof](../../examples/wayland-ime-probe/README.md#observed-trace) passed on two headless seats. Production migration remains in G5. |
| G5: migration | Adapter parity on macOS/Windows/X11/Wayland, host embedding, documented rollout/rollback; review before changing defaults | Pending |

For G1, isolate winit from the native-only macOS graph, including feature
unification and example dependencies. Check the windowing package alone
and the full WGPU prototype separately with `cargo tree --locked --target
<target> -e normal,build` and inverse queries for each resolved `objc2`
version. The full prototype may retain WGPU's `wgpu-hal`/`raw-window-metal`
path. Record paths rather than requiring the entire WGPU binary to have
zero `objc2`; replacing that renderer belongs to a future Metal effort.

For G2, compare exact locked 0.30.13 with an exact beta.5 experiment behind
the same fixture. Record API/handle changes and which workarounds remain
necessary. Do not patch production AppKit/IME or bump workspace dependencies
as a prerequisite to reviewing this design. If native handle/host parity
fails, revisit the FFI fork with a bounded selector/API inventory and rebase
budget before implementation.

## Verification record and pending hardware work

This pass performed read-only source/release inspection and successful
`cargo tree --locked --offline` queries for `mikui-native` and inverse
`objc2@0.5.2`/`objc2@0.6.4` paths from `mikui-graphics` on both
`aarch64-apple-darwin` and `x86_64-apple-darwin`. These resolve graphs;
they do not compile, exercise ABI or prove Intel support. No GUI, GPU,
compile, IME or compositor acceptance tests ran in this docs-only pass.

`df -h .` reported 98% disk use, approximately 11 GiB available. The
physical console is reported locked; it was not unlocked or tested here.
Do not delete shared build caches to make room. Provision build space and
an unlocked interactive console before prototype builds/visual acceptance.

Pending operator steps, with logs, machine/OS/architecture, backend/version,
input method, metrics/event trace and a recording where visual evidence is
needed:

1. Build the isolated prototype after G0/G1; run native menu/tray structural
   tests on the process main thread (`macos_appkit`, `macos_status_item_only`)
   and embedded-titlebar checks. Add genuine Intel ABI/rectangle checks;
   the existing Intel titlebar skip does not count.
2. Verify first presentation, rapid shrink/grow from every edge/corner,
   minimum/zero size, minimize/restore, fullscreen/Spaces, occlusion and
   cross-display Retina scale changes. Check for stretched stale frames,
   flicker and stale hit tests; measure wakeups after settling idle.
3. Exercise transparent/full-size titlebar, native buttons, measured insets,
   drag vs interactive regions, material changes, activation, appearance
   and Reduce Transparency. Verify handle stability and alpha composition.
4. With Japanese/Chinese input, dead keys and emoji/Character Viewer, check
   marked ranges, replacement, commit-only input, candidate placement,
   scrolling/scale changes, focus A → B and A → none → B, cancel/commit,
   deactivation, close and Command shortcuts. Verify one insertion/action
   per native event and no old-owner edit to B.
5. In a separate host-owned AppKit loop, attach/detach repeatedly while
   rendering; verify host delegate/menu/activation policy survives, GPU
   resources end before views, and queued callbacks cannot reach dead state.
6. On a real Wayland compositor with a text-input-v3 input method, record
   enable/disable/commit counters and `Done` batches for A → B, A → none → B,
   old queued preedit/delete/commit, and fresh B commit-only input. Also
   check delayed same-session input after cursor/surrounding-text commits,
   multiple seats, leave/reenter and counter-wrap simulation. Add a negative
   control that removes provenance and reproduces misdelivery.
7. Replay Windows and X11 routing/text/resize behavior with the fallback
   adapter. Capture unsupported capability results and macOS rollback.

Keep #676 open until these gates have actual evidence. This checkout-only
design pass does not publish an issue update or claim prototype completion.

## Isolated window/input probe follow-up

An independently runnable [native probe](../../crates/native/examples/window_probe/README.md)
now implements hidden window creation, authoritative logical/backing metrics,
resize, owned key/pointer snapshots, and repeated native teardown. Its optional
interactive mode is a bounded diagnostic pump. The existing library and
production backend remain unchanged, with no manifest dependency or lockfile
change. The example and `macos_window_probe` integration test share the same
implementation; the test runs on the process main thread on both macOS
architectures, with an explicit Intel rectangle-return ABI path.

This is a precursor to G2, which still requires rendering, safe surface leases,
owned-loop/host-loop behavior and teardown evidence. It does not implement
the portable contract proposed above or establish text/session conformance.
The historical design-pass verification record above remains distinct from
the follow-up's implementation checks.

Follow-up verification on 2026-12-12, arm64 macOS 15.7.3 (24G419):

- Native workspace `cargo test --locked --all-targets`, doctests, build and
  `clippy --all-targets -- -D warnings` passed. The aggregate used
  `--workspace --exclude console-showcase --exclude web-showcase --exclude
  native-showcase --exclude mikui-py`, as required by the backend and Python
  link constraints. One profiling test and eight doctests remain ignored by
  their existing annotations.
- Each of `console-showcase`, `web-showcase` and `native-showcase` separately
  passed native all-target tests, build and strict all-target Clippy. Python
  separately passed tests/build/strict Clippy with
  `--no-default-features --features parity-test,console`. These checks do not
  cover browser execution or Python extension packaging.
- The final standalone hidden-window example passed on arm64. The Intel
  main-thread probe also passed under Rosetta, exercising `objc_msgSend_stret`
  for both no-argument and rectangle-argument messages, plus point/size and
  `BOOL` calls. Intel all-target build and strict Clippy passed using the
  installed rustup compiler and Clippy driver. This is translated execution,
  not physical Intel acceptance.
- Locked offline normal/build dependency trees for `mikui-native` on both
  macOS targets contain only the package itself. No dependency or lockfile
  changed. Renderer dependency removal remains a separate effort.
- Formatting and diff whitespace checks passed. Existing unused-workspace-
  dependency manifest warnings remain; strict Rust/Clippy diagnostics passed.

Equipped local preflight used the installed Command Line Tools via
`DEVELOPER_DIR`, `SDKROOT` and target linker settings. The default selected
Xcode SDK and home Git ignore were inaccessible to this session; checkout-local
`GIT_CONFIG_GLOBAL` (`core.excludesFile = /dev/null`), `XDG_CONFIG_HOME` and
`TMPDIR` resolved the build permission failures without editing global config.
The Homebrew compiler lacked the Intel standard library; the already-installed
rustup compiler/Clippy supplied it. Build settings were
`CARGO_INCREMENTAL=0`, `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0`
and `CARGO_BUILD_JOBS=2`. Logs and preflight scripts remain ignored under
`target/validation-676` and `target/`; no shared caches were deleted.

No interactive run or unlocked-console acceptance session was performed.
Hidden windows reported scale 1, so physical key/pointer delivery, Retina and
cross-display changes, visual resize/chrome behavior and native close-button
interaction remain unverified. Physical Intel hardware and oldest-supported-OS
coverage are unavailable in this run. IME/session fences, host-loop attachment,
GPU presentation and surface-before-view teardown are outside this probe and
still require implementation and acceptance evidence. The earlier G2–G5 gates
remain pending; this follow-up does not switch a backend or close #676.

## Contained wake/idle follow-up after #710

The separate [run-loop diagnostic](../../crates/native/examples/run_loop_probe/README.md)
adds a process-main-thread `macos_run_loop_probe` integration test and a
standalone `run_loop_probe` example. It drives actual `NSApplication::run`
and observes return after a worker-requested stop, including the native
event needed to unblock event retrieval. A version-zero CoreFoundation
source delivers replaceable dirty generations; 64 queued requests coalesce
into one delivery, and another worker request wakes the blocked loop.

Before-wait observation plus the native waiting-state query establish a
blocked loop. A bounded idle interval checks that no work/source callback
runs; no main-loop polling timer or deadline is installed. This establishes
a small quiescence proof rather than a CPU/power result. A worker-side
watchdog makes missing wake/stop progress fail the test process explicitly.

The callback owns its capture through retained native `Arc` contexts.
Teardown closes submissions, removes/invalidates native registrations and
suppresses a callback queued before removal. A surviving proxy rejects work
and stop; a further native turn produces no callback. Native retain/release
counts, a weak state reference and a destructor witness check final cleanup.
Three complete cycles check repeated registration and stop behavior.

The implementation remains private diagnostic code with no library API,
dependency, lockfile, feature, production renderer or window backend change.
It covers the default standalone run-loop mode only. Attached host loops,
event tracking, animation deadlines, physical input/display changes, text
sessions, GPU presentation and surface-before-view teardown remain open.
This adds scheduling evidence toward G2 without completing it or closing #676.

Wake/idle verification on 2026-12-12 used arm64 macOS 15.7.3 (24G419),
the installed Command Line Tools SDK 26.2 and rustup stable 1.100.1:

- The actual `macos_run_loop_probe` integration executable and standalone
  example passed on arm64. Each of three rounds reported three source
  entries, deliveries `[64, 65]`, a blocked idle interval of at least 100 ms,
  one stop, observed loop return, balanced native contexts `2/2` and exactly
  one callback-capture drop. The queued generation 66 never dispatched;
  the post-teardown native turn reached its deadline without source or
  observer callbacks. No runtime check is ignored or architecture-skipped.
- The same integration executable passed on x86_64 under Rosetta, including
  all three rounds. Native all-target Intel build and strict all-target
  Clippy also passed. This is translated execution on Apple Silicon,
  not physical Intel acceptance or an Intel workspace-wide build.
- Locked offline workspace all-target tests, doctests, all-target build,
  strict all-target Clippy and strict no-dependency rustdoc passed. The
  aggregate used `--workspace --exclude console-showcase --exclude
  web-showcase --exclude native-showcase --exclude mikui-py`. The workspace
  reported 3,226 ordinary tests plus the harness-free native executables;
  one existing GPU profiling test and eight existing doctests stayed ignored.
  Final workspace tests/build/strict Clippy were repeated after tightening
  the late-callback counters.
- All three excluded showcases separately passed all-target tests, builds
  and strict all-target Clippy. Python separately passed its default
  all-target tests/build/strict Clippy and embedded tests with
  `--no-default-features --features parity-test,console`. The WGPU
  no-default-features tests and strict all-target Clippy passed as well.
- `mikui-native --all-targets` cross-checks passed for
  `wasm32-unknown-unknown` and `x86_64-unknown-linux-gnu`. These compile the
  unsupported-platform entry points; they are not AppKit runtime evidence.
  Normal/build dependency trees for both macOS targets still contain only
  `mikui-native`. Formatting and diff whitespace checks passed.

Validation used the equipped shared-host preflight's exclusive gate with
two Cargo jobs, disabled incremental/debug output, a writable temporary
directory, installed SDK/linker selection and a process-local Git ignore
override. The gate was queued for rather than removed, and no shared caches
or global configuration were changed. Logs/scripts remain ignored under
`target/validation-676` and contain no Cargo inputs.

External host limitations were process-list inspection, terminal allocation,
terminal interrupt control and process signalling being denied; inspection,
allocation and signalling retries with escalation were also denied. Plain
process execution through the shared gate completed the checks. The default
selected Xcode library was inaccessible;
explicit Command Line Tools selection supplied the SDK. Initial links emitted
nonfatal `rust-objcopy` debug-stripping warnings because its loader did not
find `libLLVM.dylib`; the executables still ran and passed. The final validation
environment supplied the installed toolchain library search path. Existing
unused-dependency manifest warnings were not suppressed; strict Rust/Clippy
checks passed.

Physical Intel hardware and older macOS hosts were unavailable. Physical
input and display acceptance were not performed. This windowless diagnostic
does not establish interactive Retina, tracking-mode, text, attached-host or GPU
behavior. Windows execution was not performed. No browser or rendering feature
gate is affected by this diagnostic-only change; native host tests and the
unsupported-platform cross-checks do not claim real-browser coverage.

## Contained AppKit surface attachment after #710/#718/#730

The standalone [AppKit surface probe](../../examples/appkit-surface-probe/README.md)
adds a real thin-FFI-owned NSWindow, an attached rendering child and a scoped
raw-handle surface adapter. The native host module has only standard-library
imports; the executable owns WGPU directly and does not use or change the
shared renderer. Production backend routing and the native library API stay
unchanged. No native input or text implementation is added.

The #747 slice verified one first-frame submission/presentation per attachment.
It compares logical bounds and `convertRectToBacking:` with the measured
window backing scale, configured CAMetalLayer drawable size/contents scale
and actual acquired texture extent. The surface adapter's borrow prevents
the rendering child and its host from ending before the surface; a
main-thread marker prevents moving the adapter to another thread. Three
attach/present/detach cycles check surface-before-child-before-window
teardown and preservation of the host content view, child count, delegates,
menu and activation policy. Only initial standalone launch chooses policy.

At #747 the window deliberately had fixed dimensions. The bounded native
event pump kept it interactive during observation, with no scheduler/idle
claim. Dynamic resize/redraw was left for the next slice below. Arbitrary
external host loops, display/backing transitions, minimize/restore, text
sessions and migration remain pending. That first-frame evidence did not
complete G2–G5 or justify changing production routing.

The [surface verification record](../reports/appkit-surface-676/README.md)
summarizes the arm64 captures and runtime checks. On Apple M4
Max/macOS 15.7.3, all three first frames and teardown cycles passed at the
session's actual scale 1. Both available screens reported scale 1;
`--require-retina` failed explicitly. Live Retina acceptance remains open.
The final Intel-architecture probe built, passed strict Clippy and completed
all three cycles under Rosetta (`sysctl.proc_translated = 1`); physical Intel
and older macOS remain untested. Workspace tests/build/strict Clippy with
separated showcases, Python and the recorded compatible feature combinations
passed. No commits or remote mutations were made.

## Contained AppKit resize/reconfiguration after #747

The same [surface probe](../../examples/appkit-surface-probe/README.md) now
keeps one Metal surface/device/queue per attachment across native host
content resizes. AppKit's autoresizing mask makes the child follow the host;
main-thread observed view/backing metrics alone size the GPU configuration.
The bounded sequence covers small/large sizes, twelve rapid alternating
changes, 25 native requests coalesced into one observed-size frame and a
restored final frame. Each of three attachments requires 17 completed
frames and 17 configurations. Acquired presentation resources end before
the next resize, then the surface/device/queue end before the child, and
the host window ends last.

Checks now preserve exact host child identities and order, content pointer,
delegates, menu and policy throughout attachment and after another native
turn following detach. The child keeps its parent/window/layer identities
and matches the actual host content bounds. Requested sizes remain in the
host fixture; the surface never consumes them. No production routing,
shared renderer, native window/input dependency or public API changes.

The [resize verification record](../reports/appkit-resize-676/README.md)
distinguishes native Metal runtime evidence from compile checks and pending
hardware/visual acceptance. Scripted resizing does not prove mouse-driven
live-resize lifecycle callbacks, event-tracking modes, all edges/corners,
zero-size restoration, surface-loss recovery, minimize/restore, fullscreen,
cross-display backing transitions or an idle scheduler. The bounded final
observation logs actual `inLiveResize` and redraws changed bounds; it does
not replace those acceptance gates. Retina backing, physical Intel and
older macOS remain explicit limits. This advances G2 without completing
G2–G5 or changing production routing.

In this pass the real Metal adapter was available, but first drawable
acquisition returned `Occluded` on arm64 and under Rosetta, as did the
unchanged #747 first-frame source in the same session. The new native
resize/presentation acceptance remains blocked on a visible macOS session;
regression checks and compilation do not substitute for that runtime proof.

## Contained owned input integration after #755

The [input integration example and main-thread test](../../crates/graphics/examples/appkit_input_probe/README.md)
reuse the existing owned window probe's native snapshot decoder. Native
primary-button/motion, physical key down/repeat/up and modifier objects feed
the existing typed `InputRouter` methods. Content-view conversion establishes
top-left logical pointer coordinates before applying actual backing scale.
Results are checked against ordinary host pointer/focus routing and the
existing typed physical-key adapter, with explicit expected outcomes.

The fixture checks capture outside the hit, focus-loss pointer cancellation,
press/repeat/release ownership across text-focus changes, Shift+Tab and Escape.
Focus loss and disposal are explicit synthetic transitions. Disposal cancels
and drops the attachment's router before its owned window ends; queued
snapshots cannot reenter that disposed router. Three complete window lifetimes
check repeated teardown. No event is posted, injected or dispatched, and no
display setting is changed.

The shared native fixture remains standard-library-only with handwritten
typed FFI; the host proof uses the WGPU crate's existing dependencies. This
does not claim removal of dependencies from the existing host backend.
No production routing, text/IME implementation, renderer, dependency or
lockfile changes are included. The [verification record](../reports/appkit-input-676/README.md)
separates architecture/ABI and synthetic integration evidence from physical
input, real focus delivery, Retina and presentation acceptance. G2–G5 remain
open; this bounded proof does not switch backends or complete #676.
